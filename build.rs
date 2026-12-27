//! Stamps the commit the binary was built from into it, so `flowlite status` can say
//! which binary is serving rather than only which release it claims to be. The version
//! in Cargo.toml does not change between builds, so on its own it cannot tell a rebuild
//! from a stale process still holding the old executable.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

fn main() {
    // A build from a source tarball has no .git; say so rather than failing the build.
    let build = match git(&["rev-parse", "--short", "HEAD"]) {
        Some(sha) => {
            // Uncommitted changes mean the SHA alone would misreport what is running.
            let dirty = git(&["status", "--porcelain"]).is_some();
            if dirty { format!("{sha}-dirty") } else { sha }
        }
        None => "unknown".to_string(),
    };

    println!("cargo:rustc-env=FLOWLITE_BUILD={build}");

    // Rebuild when the checked-out commit changes, so the stamp cannot go stale.
    for path in [".git/HEAD", ".git/index"] {
        if std::path::Path::new(path).exists() {
            println!("cargo:rerun-if-changed={path}");
        }
    }
}
