# FortenLog User Interface Guide

FortenLog's UI is a single-page vanilla JS application served from the Rust binary. Routes are path-based (for example `/issues`, `/analytics`, `/ai`, `/settings/ai_settings`) and state is kept in the URL where supported. The interface has a dark and light theme.

## Navigation

The left sidebar contains the primary sections:

- **Issues** — error grouping and stack traces (Sentry-style events)
- **Analytics** — per-project usage insights and breakdowns (PostHog-style events)
- **Uptime** — HTTP(S) monitors and availability history
- **Users** — user administration (admin). Create-user and reset-password dialogs include an optional **Generate** button for a random 20-character password meeting the policy.
- **AI** — AI assistant chat workspace
- **Settings** — profile, security, storage, audit, API keys, AI settings (admin sections depend on role)
- **Docs** — Platform Documentation

A project selector appears where a screen is project-scoped. **Analytics and dashboards are per project only**; the "all projects" option is not supported for analytics.

## Issues

- Issue list with filters (status, search) and sorting; status and suppression controls, resolved version.
- Issue detail view with an event navigator (newer/older, copyable event ID), debounced search and facet filters (environment, release, OS, browser, region, event type, IP), and tabs: Highlights, Stack Trace, Breadcrumbs, Tags, Context, Events, Users and raw JSON.
- Individual event payload metadata (OS, browser, release, environment, request, device/equipment), exception chain, stack frames with in-app/library hints, frame search, order toggle, optional code context and local variables, plus breadcrumb level/category/search/order filters and affected-user search/sorting (via HWID/distinct id).
- Sample events in an issue with the decompressed JSON payload (when still retained).
- Actions such as resolving an issue (optionally in a version), unsuppressing, or deleting, depending on permissions. These actions are audited.

## Analytics & Insights

- Requires selecting a project; otherwise the page explains that analytics are available per project.
- Summary KPIs (events, issues, crash-free sessions, etc.), OS/browser share bars shown as **percentages of unique users**, event distribution cards, and a release table with stability/adoption information.
- Values come from aggregated queries over project events, not live dashboards here; for custom charts use the **Dashboard Builder** (available from the Issues/Analytics area), where widgets, presets, templates and JSON import/export live.
- The dashboard builder is documented in [WIDGET_SCHEMA.md](WIDGET_SCHEMA.md) and in the in-app **Platform Documentation → Dashboards & Widgets**.

## Uptime

- Lists monitors with current status, latest latency, 24-hour uptime percentage and a recent probe history bar.
- Admins can add monitors (name, URL, interval) and delete them. New monitor URLs are validated to block private/loopback/link-local targets unless explicitly allowed by deployment configuration.
- Each monitor is checked on its own configured interval. A first failed probe is retried after 3 seconds without being logged as downtime; confirmed failures back off to 1 minute, 5 minutes, then every 10 minutes until recovery. The page does not auto-refresh so expanded logs, filters, charts and scroll position stay intact; use the global refresh button or reload to fetch new data.
- Probe logs older than 30 days are pruned. State changes are logged to the system log (`[SYSTEM_ALERT]` / `[SYSTEM_INFO]`); there is no built-in SMTP/webhook notification delivery.

## Settings

- **Profile / Security**: password change, TOTP setup (setup/verify flow exists; note that TOTP is not currently enforced at login — see README limitations), WebAuthn passkey registration (the mock authenticator is disabled unless `FORTENLOG_ALLOW_MOCK_WEBAUTHN=true`).
- **Projects**: create/edit projects, view DSN and ingestion API key, retention days, per-project cache size, optional GitHub repository (`owner/repo`), copy DSN.
- **Storage** (admin): per-project database sizes, event counts, free disk space, last vacuum, per-project backup/vacuum actions, system backup/list/delete/restore, and system vacuum.
- **Audit** (admin): view system audit log entries; administrators can clear the audit log (the action itself is audited).
- **API Keys** (admin): create/rotate/revoke personal access tokens for `/v1`, with scopes, project binding, optional expiry and IP allowlist. Tokens are shown once.
- **AI Settings** (admin): configure the AI provider/endpoint/model, API key storage, GitHub token, limits (context, output, monthly budget, history TTL, compaction, rollback window), test connection and view token usage statistics by period.
- **Notifications**: SMTP and webhook configuration forms exist in settings; they store settings only. No alert delivery worker is implemented.

## AI Assistant

The **AI** section is a chat workspace with multiple conversations:

- Create chats (optionally associated with a project or issue), switch between them, clear messages, delete chats.
- Ask questions about issues, metrics and the app UI; the assistant can call read-only tools (projects, issues, dashboards, metric queries, GitHub file browsing when a repository is linked to the project).
- For multi-part tasks the assistant plans the work and executes it step by step. While it works, the send button shows **Working…**, the UI polls the chat and renders a collapsible **Agent activity** panel with every tool step (pending, done or error) and elapsed time.
- The chat view is full-height: the chat list is a narrow sidebar, messages fill the remaining area, and the composer stays pinned at the bottom.
- It can propose dashboards/widgets. Proposals appear in the chat with **Accept** and **Reject**; accepted changes can be **Reverted** within the configured rollback window (default 60 minutes) unless overwritten by later edits.
- Usage/budget status is shown; requests fail with a budget error when the monthly token limit is reached.
- Defaults: context limit 100,000 tokens, compaction at 80%, 24-hour history TTL, monthly token limit 50,000,000 — all configurable in AI Settings. Provider request format is auto-selected (OpenAI chat or Anthropic messages) based on provider and model, with explicit `cache_control` blocks for the Anthropic-message format and session headers required by commandcode/opencode providers.

## Users

Admin screen for creating/editing users, roles and allowed projects. Session auth is cookie-based; non-admin users only see projects assigned to them.

## Docs

In-app **Platform Documentation** with quickstart, API, data collection, dashboards, AI, integrations (Next.js, Electron, Python, Java, C#, Go, Rust), security, databases, monitoring, deployment and troubleshooting. It includes search, a table of contents per section, deep links to sections via `#doc-<section>` and copy buttons on code examples.

## Not present in the UI

- No raw SQL console.
- No world map visualization.
- Optional stealth mode (`FORTENLOG_STEALTH_MODE=true`) returns 404 instead of 401 for failed admin-API authentication; it does not hide the static UI, ingestion routes or the `/v1` API.
- No fake RPS/binary-size claims in the UI docs.
