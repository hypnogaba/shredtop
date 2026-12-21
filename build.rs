//! Build script: stamps the binary with the git commit it was built from.
//!
//! Sets `SHREDTOP_VERSION` to `<crate version> (<commit>)`, for example
//! `2.2.0 (a6d0883c1f2e)` or `2.2.0 (a6d0883c1f2e-dirty)` when tracked files
//! had uncommitted changes. Builds outside a git checkout get `unknown`.
//! Set `SHREDTOP_GIT_HASH` at build time to supply the commit yourself
//! (for example in a container build without `.git`).

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8(out.stdout).ok()?;
    let s = s.trim();
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

/// True when the git checkout we see is this crate's own, not some outer
/// repository that happens to contain an unpacked source tarball.
fn in_own_checkout() -> bool {
    let (Some(top), Ok(manifest)) = (
        git(&["rev-parse", "--show-toplevel"]),
        std::env::var("CARGO_MANIFEST_DIR"),
    ) else {
        return false;
    };
    match (std::fs::canonicalize(top), std::fs::canonicalize(manifest)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Files the binary is built from. Only these decide `-dirty`: a changed
/// `probe.toml` (which `discover` writes into the working directory) or README
/// does not change the binary.
const BUILD_INPUTS: &[&str] = &[
    "build.rs",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "src",
    "crates",
];

/// Tell Cargo to rerun this script when `path` changes. Cargo treats a path
/// that does not exist as changed on every build, which would rebuild the
/// binary (fat LTO included) each time, so only existing paths are emitted.
fn watch(path: &str) {
    if std::path::Path::new(path).exists() {
        println!("cargo:rerun-if-changed={path}");
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=SHREDTOP_GIT_HASH");
    // Source changes can flip the dirty flag.
    for path in BUILD_INPUTS {
        watch(path);
    }
    let own_checkout = in_own_checkout();
    if own_checkout {
        // Commits, checkouts and resets all append to logs/HEAD; HEAD and the
        // branch ref cover repositories without a reflog. packed-refs or the
        // loose ref may be missing (e.g. after `git gc`); `watch` skips them.
        let mut git_paths: Vec<String> = ["HEAD", "logs/HEAD", "packed-refs"]
            .map(String::from)
            .to_vec();
        if let Some(head_ref) = git(&["symbolic-ref", "-q", "HEAD"]) {
            git_paths.push(head_ref);
        }
        for name in &git_paths {
            if let Some(p) = git(&["rev-parse", "--git-path", name]) {
                watch(&p);
            }
        }
    }

    let commit = match std::env::var("SHREDTOP_GIT_HASH") {
        // Goes into `cargo:` lines below, so allow only what a hash or a
        // version label needs: a newline would add a directive of its own.
        Ok(v) if !v.trim().is_empty() => {
            let v = v.trim();
            assert!(
                v.len() <= 64
                    && v.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '_')),
                "SHREDTOP_GIT_HASH must be at most 64 letters, digits or . + - _"
            );
            v.to_string()
        }
        _ => match own_checkout
            .then(|| git(&["rev-parse", "--short=12", "HEAD"]))
            .flatten()
        {
            Some(hash) => {
                // Tracked build inputs only: untracked files and edits to
                // anything else (probe.toml, docs) do not count.
                let mut args = vec!["status", "--porcelain", "--untracked-files=no", "--"];
                args.extend_from_slice(BUILD_INPUTS);
                let dirty = git(&args).is_some();
                if dirty {
                    format!("{hash}-dirty")
                } else {
                    hash
                }
            }
            None => "unknown".to_string(),
        },
    };

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    println!("cargo:rustc-env=SHREDTOP_GIT_HASH={commit}");
    println!("cargo:rustc-env=SHREDTOP_VERSION={version} ({commit})");
}
