mod common;

use common::{NoWrites, OWNER, api_with, estate, go};
use drift_report::Label;
use drift_report::labels::{LabelDiff, LabelOverride, diff_labels, parse_overrides};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn write_temp(name: &str, content: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, content).expect("write temp file");
    path
}

#[test]
fn apply_labels_previews_missing_and_changed_labels_deterministically_without_writing() {
    let mut api = api_with(&estate());
    api.set(
        &format!("repos/{OWNER}/short/labels?per_page=100"),
        200,
        &json!([
            { "name": "bug", "color": "000000", "description": "Something isn't working" },
            { "name": "question", "color": "111111", "description": "Local\u{1b} question" },
            { "name": "enhancement", "color": "66023c", "description": "Different description" },
        ]),
    );

    let (code, out, err) = go(&api, &NoWrites, &["--apply", "--labels"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(
        out.contains("## Label diff preview for fixture-owner"),
        "{out}"
    );
    assert!(
        out.contains("Dry run: nothing is written. Labels are repository settings"),
        "{out}"
    );
    assert!(out.contains("### fresh\n"), "{out}");
    assert!(
        out.contains("- `+ bug` (color: `990024`, description: `Something isn't working`)"),
        "{out}"
    );
    assert!(out.contains("### short\n"), "{out}");
    assert!(
        out.contains("- `~ bug`\n  - color: `000000` -> `990024`\n- `~ enhancement`"),
        "{out}"
    );
    assert!(
        out.contains(
            "- `~ enhancement`\n  - description: `Different description` -> `New feature or request`\n"
        ),
        "{out}"
    );
    assert!(
        out.contains(
            "- `~ question`\n  - color: `111111` -> `e5e4e2`\n  - description: `Local? question` -> `Further information is requested`\n"
        ),
        "{out}"
    );
    assert!(!out.contains("### fine\n"), "{out}");
}

fn override_file() -> PathBuf {
    write_temp(
        "label-overrides-ok.json",
        r#"{
            "short": {
                "question": {
                    "color": "0052CC",
                    "description": "Ask a local question"
                }
            }
        }"#,
    )
}

#[test]
fn per_repository_overrides_clear_accepted_local_differences_and_apply_custom_targets() {
    let mut api = api_with(&estate());
    api.set(
        &format!("repos/{OWNER}/short/labels?per_page=100"),
        200,
        &json!([
            { "name": "enhancement", "color": "66023c", "description": "New feature or request" },
            { "name": "question", "color": "0052cc", "description": "Ask a local question" },
        ]),
    );
    let file = override_file();
    let path = file.to_str().expect("utf-8");
    let args = [
        "--apply",
        "--labels",
        "--repo",
        "short",
        "--label-overrides",
        path,
    ];

    let (code, out, err) = go(&api, &NoWrites, &args);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(
        out.contains("### short\n") && out.contains("- `+ bug`"),
        "{out}"
    );
    assert!(!out.contains("question"), "{out}");

    api.set(
        &format!("repos/{OWNER}/short/labels?per_page=100"),
        200,
        &json!([
            { "name": "bug", "color": "990024", "description": "Something isn't working" },
            { "name": "enhancement", "color": "66023c", "description": "New feature or request" },
            { "name": "question", "color": "0052cc", "description": "Ask a local question" },
        ]),
    );
    let (code, out, err) = go(&api, &NoWrites, &args);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.contains("No repository needs a label change."), "{out}");
    std::fs::remove_file(&file).expect("clean up");
}

#[test]
fn clean_estate_reports_no_label_changes() {
    let api = api_with(&estate()[2..]);
    let (code, out, err) = go(&api, &NoWrites, &["--apply", "--labels"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.contains("No repository needs a label change."), "{out}");
}

#[test]
fn label_flag_constraints_and_unknown_repo_are_rejected() {
    let api = api_with(&estate());
    let (code, _, err) = go(&api, &NoWrites, &["--labels"]);
    assert_eq!(code, 2);
    assert!(err.contains("--apply"), "{err}");

    let (code, _, err) = go(&api, &NoWrites, &["--apply", "--labels", "--open-prs"]);
    assert_eq!(code, 2);
    assert!(err.contains("cannot be used with"), "{err}");

    let (code, _, err) = go(&api, &NoWrites, &["--apply", "--label-overrides", "x.json"]);
    assert_eq!(code, 2);
    assert!(err.contains("--labels"), "{err}");

    let (code, out, err) = go(&api, &NoWrites, &["--apply", "--labels", "--repo", "ghost"]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(
        err.contains("ghost is not one of fixture-owner's repositories"),
        "{err}"
    );
}

#[test]
fn invalid_overrides_schema_returns_clear_errors() {
    let invalid_cases = [
        ("{not json", "key must be a string"),
        ("[]", "top-level JSON object"),
        (r#"{"short": []}"#, "short: expected a JSON object"),
        (
            r#"{"short": {"bug": []}}"#,
            "short.bug: expected a JSON object",
        ),
        (
            r#"{"short": {"bug": {"color": 123}}}"#,
            "short.bug.color: expected a string",
        ),
        (
            r##"{"short": {"bug": {"color": "#990024"}}}"##,
            "expected 6 hex digits",
        ),
        (
            r#"{"short": {"bug": {"description": 42}}}"#,
            "short.bug.description: expected a string",
        ),
        (
            r#"{"short": {"bug": {"extra": "x"}}}"#,
            "unknown override field `extra`",
        ),
        (
            r#"{"short": {"bug": {}}}"#,
            "must set `color` or `description`",
        ),
    ];
    for (index, (body, expected)) in invalid_cases.iter().enumerate() {
        let err = parse_overrides(body).expect_err(body);
        assert!(err.contains(expected), "case {index}: {err}");
    }
}

#[test]
fn missing_or_rejected_overrides_files_return_exit_codes() {
    let api = api_with(&estate());
    let missing = Path::new(env!("CARGO_TARGET_TMPDIR")).join("does-not-exist-overrides.json");
    let (code, _, err) = go(
        &api,
        &NoWrites,
        &[
            "--apply",
            "--labels",
            "--label-overrides",
            missing.to_str().expect("utf-8"),
        ],
    );
    assert_eq!(code, 3);
    assert!(err.contains("does-not-exist-overrides.json"), "{err}");

    for (name, body, expected) in [
        (
            "label-overrides-bad.json",
            r#"{"short": {"bug": {}}}"#,
            "must set `color` or `description`",
        ),
        (
            "label-overrides-unknown.json",
            r#"{"short": {"triage": {"description": "Local"}}}"#,
            "unknown label `triage`",
        ),
        (
            "label-overrides-unknown-repo.json",
            r#"{"shrot": {"bug": {"description": "Local"}}}"#,
            "shrot: override names unknown repository",
        ),
    ] {
        let file = write_temp(name, body);
        let (code, _, err) = go(
            &api,
            &NoWrites,
            &[
                "--apply",
                "--labels",
                "--label-overrides",
                file.to_str().expect("utf-8"),
            ],
        );
        assert_eq!(code, 2, "{name}");
        assert!(err.contains(expected), "{name}: {err}");
        std::fs::remove_file(&file).expect("clean up");
    }
}

#[test]
fn unreadable_labels_fail_that_repository_and_continue() {
    let mut api = api_with(&estate());
    api.set(
        &format!("repos/{OWNER}/short/labels?per_page=100"),
        500,
        &json!({}),
    );
    let (code, out, err) = go(&api, &NoWrites, &["--apply", "--labels"]);
    assert_eq!(code, 3);
    assert!(
        err.contains("short: labels not read: ") && err.contains("HTTP 500"),
        "{err}"
    );
    assert!(out.contains("### fresh\n"), "{out}");
    assert!(!out.contains("### short\n"), "{out}");
}

#[test]
fn diff_labels_sorts_deterministically_by_label_name() {
    let standard = vec![
        Label {
            name: "z-label".to_owned(),
            color: "aaaaaa".to_owned(),
            description: "Z".to_owned(),
        },
        Label {
            name: "a-label".to_owned(),
            color: "bbbbbb".to_owned(),
            description: "A".to_owned(),
        },
    ];
    let mut overrides = BTreeMap::new();
    overrides.insert(
        "a-label".to_owned(),
        LabelOverride {
            color: Some("cccccc".to_owned()),
            description: None,
        },
    );
    overrides.insert(
        "z-label".to_owned(),
        LabelOverride {
            color: None,
            description: Some("Local Z".to_owned()),
        },
    );
    let diffs = diff_labels(&standard, &[], Some(&overrides));
    assert_eq!(
        diffs,
        vec![
            LabelDiff::Add(Label {
                name: "a-label".to_owned(),
                color: "cccccc".to_owned(),
                description: "A".to_owned(),
            }),
            LabelDiff::Add(Label {
                name: "z-label".to_owned(),
                color: "aaaaaa".to_owned(),
                description: "Local Z".to_owned(),
            }),
        ]
    );
}

#[test]
fn unreadable_only_repository_does_not_claim_no_label_changes() {
    let mut api = api_with(&estate());
    api.set(
        &format!("repos/{OWNER}/short/labels?per_page=100"),
        500,
        &json!({}),
    );
    let (code, out, err) = go(&api, &NoWrites, &["--apply", "--labels", "--repo", "short"]);
    assert_eq!(code, 3);
    assert!(err.contains("short: labels not read:"), "{err}");
    assert!(
        !out.contains("No repository needs a label change."),
        "{out}"
    );
}

#[test]
fn overrides_drive_add_and_update_diffs_without_affecting_other_repositories() {
    let mut api = api_with(&estate());
    api.set(
        &format!("repos/{OWNER}/short/labels?per_page=100"),
        200,
        &json!([
            { "name": "enhancement", "color": "66023c", "description": "New feature or request" },
            { "name": "question", "color": "e5e4e2", "description": "Further information is requested" },
        ]),
    );
    let file = write_temp(
        "label-overrides-isolated.json",
        r#"{
            "short": {
                "bug": { "color": "123456", "description": "Short bug" },
                "question": { "description": "Short question" }
            }
        }"#,
    );
    let (code, out, err) = go(
        &api,
        &NoWrites,
        &[
            "--apply",
            "--labels",
            "--label-overrides",
            file.to_str().expect("utf-8"),
        ],
    );
    assert_eq!((code, err.as_str()), (0, ""));
    let (fresh_part, short_part) = out.split_once("### short\n").expect("short section");
    assert!(
        fresh_part.contains("- `+ bug` (color: `990024`, description: `Something isn't working`)"),
        "{fresh_part}"
    );
    assert!(
        short_part.contains("- `+ bug` (color: `123456`, description: `Short bug`)"),
        "{short_part}"
    );
    assert!(
        short_part.contains(
            "- `~ question`\n  - description: `Further information is requested` -> `Short question`\n"
        ),
        "{short_part}"
    );
    std::fs::remove_file(&file).expect("clean up");
}

#[test]
fn override_errors_sanitise_control_characters_in_keys() {
    let cases = [
        (
            r#"{"bad\u001brepo": []}"#,
            "bad?repo: expected a JSON object",
        ),
        (
            r#"{"bad\u001brepo": {"lbl\u001b": {"fld\u001b": "x"}}}"#,
            "bad?repo.lbl?: unknown override field `fld?`",
        ),
    ];
    for (body, expected) in cases {
        let err = parse_overrides(body).expect_err(body);
        assert!(err.contains(expected), "{err}");
        assert!(!err.contains('\u{1b}'), "{err:?}");
    }
    let api = api_with(&estate());
    for (name, body, expected) in [
        (
            "label-overrides-ctrl-repo.json",
            r#"{"bad\u001brepo": {"bug": {"description": "x"}}}"#,
            "bad?repo: override names unknown repository",
        ),
        (
            "label-overrides-ctrl-lbl.json",
            r#"{"short": {"bad\u001blbl": {"description": "x"}}}"#,
            "short: override names unknown label `bad?lbl`",
        ),
    ] {
        let file = write_temp(name, body);
        let (code, _, err) = go(
            &api,
            &NoWrites,
            &[
                "--apply",
                "--labels",
                "--label-overrides",
                file.to_str().expect("utf-8"),
            ],
        );
        assert_eq!(code, 2, "{name}");
        assert!(err.contains(expected), "{name}: {err}");
        assert!(!err.contains('\u{1b}'), "{name}: {err:?}");
        std::fs::remove_file(&file).expect("clean up");
    }
}
