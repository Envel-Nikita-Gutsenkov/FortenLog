use std::process::Command;

fn main() {
    // Tell Cargo to re-run the build script if any file in the ui directory changes.
    // This ensures that rust-embed always packages the latest frontend files.
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-env-changed=FORTENLOG_GIT_COMMIT");
    println!("cargo:rerun-if-env-changed=FORTENLOG_BUILD_DATE");

    let commit = std::env::var("FORTENLOG_GIT_COMMIT")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            Command::new("git")
                .args(["rev-parse", "--short", "HEAD"])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| String::from_utf8(out.stdout).ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "unknown".to_string());

    let build_date = std::env::var("FORTENLOG_BUILD_DATE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            Command::new("date")
                .args(["-u", "+%Y-%m-%d %H:%M:%S UTC"])
                .output()
                .ok()
                .filter(|out| out.status.success())
                .and_then(|out| String::from_utf8(out.stdout).ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "unknown".to_string());

    println!("cargo:rustc-env=FORTENLOG_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=FORTENLOG_BUILD_DATE={build_date}");
}
