use std::{
    process::Command,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("--git-dir=.git")
        .args(args)
        .output()
        .ok()?;
    let line = std::str::from_utf8(&output.stdout)
        .ok()?
        .trim_end_matches('\n');
    (output.status.success() && !line.contains(['\r', '\n'])).then(|| line.into())
}

fn main() {
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    // HEAD follows checkouts. Its symbolic target follows commits on that branch.
    let branch = git(&["symbolic-ref", "-q", "HEAD"]);
    for name in [Some("HEAD"), branch.as_deref()].into_iter().flatten() {
        if let Some(path) = git(&["rev-parse", "--git-path", name]) {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    const INPUTS: [&str; 5] = ["src", "crates", "Cargo.toml", "Cargo.lock", "build.rs"];
    for path in INPUTS {
        println!("cargo:rerun-if-changed={path}");
    }
    let time = match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(value) => {
            UNIX_EPOCH + Duration::from_secs(value.parse().expect("invalid SOURCE_DATE_EPOCH"))
        }
        Err(_) => SystemTime::now(),
    };
    let mut revision =
        git(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_else(|| "unknown".into());
    if revision != "unknown"
        && Command::new("git")
            .arg("--git-dir=.git")
            .args(["diff", "--quiet", "HEAD", "--"])
            .args(INPUTS)
            .status()
            .is_ok_and(|status| status.code() == Some(1))
    {
        revision.push_str("-dirty");
    }
    println!(
        "cargo:rustc-env=MGBROWSER_COMPILED={}",
        httpdate::fmt_http_date(time)
    );
    println!("cargo:rustc-env=MGBROWSER_REVISION={revision}");
}
