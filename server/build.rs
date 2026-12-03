//! The build identifier, in the same form as the editor's: `WF_BUILD_ID` when a published build sets it,
//! otherwise dev-<short hash>.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let o = Command::new("git").args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn main() {
    println!("cargo:rerun-if-env-changed=WF_BUILD_ID");
    if let Some(dir) = git(&["rev-parse", "--git-dir"]) {
        println!("cargo:rerun-if-changed={dir}/HEAD");
    }
    // a commit moves the branch, not HEAD; in a worktree the branches live in the common folder
    if let Some(common) = git(&["rev-parse", "--git-common-dir"]) {
        println!("cargo:rerun-if-changed={common}/refs/heads");
        println!("cargo:rerun-if-changed={common}/packed-refs");
    }
    let id = std::env::var("WF_BUILD_ID").ok().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| format!("dev-{}", git(&["rev-parse", "--short=7", "HEAD"]).unwrap_or_else(|| "unknown".into())));
    println!("cargo:rustc-env=WF_BUILD_ID={id}");
}
