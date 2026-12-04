use std::process::Command;

fn drift_report(args: &[&str]) -> (Option<i32>, String, String) {
    // An empty PATH means no `gh` can be found, so no request is ever sent.
    let output = Command::new(env!("CARGO_BIN_EXE_drift-report"))
        .args(args)
        .env("PATH", "")
        .output()
        .expect("the binary runs");
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).expect("utf-8");
    (
        output.status.code(),
        text(output.stdout),
        text(output.stderr),
    )
}

#[test]
fn version_prints_the_crate_version() {
    let (code, out, _) = drift_report(&["--version"]);
    assert_eq!(
        (code, out.as_str()),
        (
            Some(0),
            concat!("drift-report ", env!("CARGO_PKG_VERSION"), "\n")
        )
    );
}

#[test]
fn an_unknown_flag_is_a_usage_error() {
    let (code, _, err) = drift_report(&["owner", "--write"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("--write"), "{err}");
}

#[test]
fn a_missing_gh_means_no_report() {
    let (code, out, err) = drift_report(&["owner"]);
    assert_eq!((code, out.as_str()), (Some(3), ""));
    assert!(err.starts_with("drift-report: cannot run gh"), "{err}");
}

#[test]
fn apply_needs_a_report_and_the_write_flag_needs_apply() {
    let (code, out, err) = drift_report(&["owner", "--apply", "--open-prs"]);
    assert_eq!((code, out.as_str()), (Some(3), ""));
    assert!(err.starts_with("drift-report: cannot run gh"), "{err}");
    let (code, _, err) = drift_report(&["owner", "--open-prs"]);
    assert_eq!(code, Some(2));
    assert!(err.contains("--apply"), "{err}");
}
