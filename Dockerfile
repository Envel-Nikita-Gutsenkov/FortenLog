# syntax=docker/dockerfile:1

# --- Build Stage ---
# rust:1.89 satisfies the MSRV of the locked dependency set (rusqlite 0.43 and
# libsqlite3-sys 0.40 require Rust 1.88/1.89; Cargo.lock is format v4).
FROM rust:1.89-alpine AS builder

WORKDIR /usr/src/fortenlog

# Build-only toolchain. build-base supplies the C compiler/make needed for the
# bundled SQLite and zstd C sources; ring (used by rustls) also needs perl to
# generate assembly. No OpenSSL development package is needed because reqwest
# is built with rustls.
RUN apk add --no-cache build-base perl pkgconfig

COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY ui ./ui

# Build metadata embedded into the binary by build.rs. Pass these as
# --build-arg when git history is not available (e.g. deployed from a tarball).
ARG FORTENLOG_GIT_COMMIT=
ARG FORTENLOG_BUILD_DATE=
ENV FORTENLOG_GIT_COMMIT=${FORTENLOG_GIT_COMMIT} \
    FORTENLOG_BUILD_DATE=${FORTENLOG_BUILD_DATE}

# Block publication if the reviewed route inventory or access checks fail.
# Debug mode includes the development-only seed route. Keep test artifacts out of image layers.
RUN cargo test --locked --bin forten_log router_tests:: && rm -rf target/debug
RUN cargo build --release --locked

# Create the data directory that will be owned by the non-root runtime user.
RUN mkdir -p /app/data

# --- Runtime Stage ---
# Minimal runtime: no compiler/build tools, no curl, no OpenSSL libraries.
FROM alpine:3.22

WORKDIR /app

# ca-certificates: outbound HTTPS verification (rustls uses system roots).
# sqlite: the sqlite3 CLI is required by deployment/backup.sh for hot backups.
# libgcc: runtime helper library used by Rust std/ring on musl; no C++ runtime
# or OpenSSL is required by this application.
# busybox already provides sh, wget (healthcheck), tar, gzip and mktemp.
RUN apk add --no-cache ca-certificates sqlite libgcc

COPY --from=builder /usr/src/fortenlog/target/release/forten_log /app/forten_log

# Data directory ownership matches non-root UID/GID 65534 (nobody) so a named
# volume mounted at /app/data is writable on first initialization. The app
# keeps SQLite WAL files, backups and bootstrap state only inside this path.
COPY --from=builder --chown=65534:65534 /app/data /app/data
RUN chmod 700 /app/data

# Run as a non-root user even if the runtime caller omits compose user settings.
USER 65534:65534

# Environment variables
ENV RUST_LOG=info \
    PORT=3000 \
    FORTENLOG_DATABASE_URL=/app/data/fortenlog.db

EXPOSE 3000

# Public health endpoint; busybox wget avoids shipping curl in the runtime image.
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD wget -q -O /dev/null http://127.0.0.1:3000/api/system/health || exit 1

STOPSIGNAL SIGTERM

CMD ["/app/forten_log"]
