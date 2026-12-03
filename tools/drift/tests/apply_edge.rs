mod common;

use common::{
    BRANCH, NoWrites, OWNER, PREFIX, Recorder, Repo, api_with, dependabot_section, estate, go,
};
use drift_report::apply::base64;
use serde_json::{Value, json};

fn refs(branches: &[&str]) -> Value {
    json!(
        branches
            .iter()
            .map(|branch| json!({ "ref": format!("refs/heads/{branch}") }))
            .collect::<Vec<_>>()
    )
}

fn open_pulls(branch: &str, repo: &str) -> String {
    format!("repos/{OWNER}/{repo}/pulls?state=open&head={OWNER}:{branch}")
}

fn refs_path(repo: &str) -> String {
    format!("repos/{OWNER}/{repo}/git/matching-refs/heads/{PREFIX}")
}

#[test]
fn a_branch_from_any_date_with_an_open_pull_request_is_skipped() {
    let earlier = "ryan/drift-apply-dependabot-2026-12-03";
    let mut api = api_with(&estate());
    api.set(&refs_path("fresh"), 200, &refs(&[earlier]));
    api.set(
        &open_pulls(earlier, "fresh"),
        200,
        &json!([{ "number": 7 }]),
    );
    api.set(&refs_path("short"), 500, &json!({}));
    let writer = Recorder::default();
    let (code, out, err) = go(&api, &writer, &["--apply", "--open-prs"]);
    assert_eq!(code, 3);
    assert!(
        out.contains(&format!(
            "- fresh: skipped, branch {earlier} already has an open pull request"
        )),
        "{out}"
    );
    assert!(
        err.contains(&format!("short: GET {}: HTTP 500", refs_path("short"))),
        "{err}"
    );
    assert!(writer.calls.borrow().is_empty());
}

#[test]
fn a_branch_stranded_without_a_pull_request_fails_the_run() {
    let mut api = api_with(&estate()[..1]);
    api.set(&refs_path("fresh"), 200, &refs(&[BRANCH]));
    api.set(&open_pulls(BRANCH, "fresh"), 200, &json!([]));
    let writer = Recorder::default();
    let (code, out, err) = go(&api, &writer, &["--apply", "--open-prs"]);
    assert_eq!(code, 3);
    assert!(
        err.contains(&format!("fresh: stranded branch, no PR: {BRANCH} exists")),
        "{err}"
    );
    assert!(!dependabot_section(&out).contains("- fresh:"), "{out}");
    assert!(writer.calls.borrow().is_empty());
}

fn written_for(body: &'static str) -> String {
    let api = api_with(&[Repo {
        name: "odd",
        paths: &["Cargo.toml"],
        dependabot: Some((".github/dependabot.yml", body)),
    }]);
    let writer = Recorder::default();
    go(&api, &writer, &["--apply", "--open-prs"]);
    let calls = writer.calls.into_inner();
    calls[0].1.content.clone()
}

#[test]
fn a_crlf_file_gets_crlf_entries_and_one_trailing_newline() {
    let content =
        written_for("version: 2\r\nupdates:\r\n  - package-ecosystem: github-actions\r\n\r\n\r\n");
    assert!(content.ends_with("default-days: 7\r\n"), "{content:?}");
    assert!(!content.replace("\r\n", "").contains('\n'), "{content:?}");
    assert!(
        content.contains("github-actions\r\n  - package-ecosystem: cargo\r\n"),
        "{content:?}"
    );
}

#[test]
fn an_lf_file_with_odd_endings_is_left_with_one_trailing_newline() {
    for body in [
        "version: 2\nupdates:\n  - package-ecosystem: github-actions",
        "version: 2\nupdates:\n  - package-ecosystem: github-actions # keep\n\n\n# end\n\n",
    ] {
        let content = written_for(body);
        assert!(content.ends_with("default-days: 7\n"), "{content:?}");
        assert!(!content.ends_with("\n\n"), "{content:?}");
        assert!(
            content.contains("\n  - package-ecosystem: cargo\n"),
            "{content:?}"
        );
    }
}

#[test]
fn a_manifest_directory_with_an_odd_name_leaves_the_repository_for_a_person() {
    let long = format!("{}/package.json", "a".repeat(120));
    let cases = [
        "docs: site/package.json",
        "Chapter #1/package.json",
        "evil\nregistries:/package.json",
        "esc\u{1b}[31m/package.json",
        "-x/package.json",
        "a/../b/package.json",
        "packages/@scope/pkg/package.json",
        long.as_str(),
    ];
    for path in cases {
        let paths: &'static [&'static str] =
            Box::leak(Box::new([
                Box::leak(path.to_owned().into_boxed_str()) as &'static str
            ]));
        let api = api_with(&[Repo {
            name: "odd",
            paths,
            dependabot: None,
        }]);
        let (code, out, _) = go(&api, &NoWrites, &["--apply", "--open-prs"]);
        assert_eq!(code, 0, "{path}");
        assert!(
            out.contains("- odd: skipped, the manifest directory `"),
            "{path}: {out}"
        );
        assert!(out.contains("edit by hand\n"), "{path}: {out:?}");
        assert!(!out.contains('\u{1b}'), "{path}: {out:?}");
        assert!(!out.contains("\nregistries"), "{path}: {out:?}");
    }
    let api = api_with(&[Repo {
        name: "fine",
        paths: &["packages/ok-1.2_x/package.json"],
        dependabot: None,
    }]);
    let writer = Recorder::default();
    go(&api, &writer, &["--apply", "--open-prs"]);
    assert!(
        writer.calls.borrow()[0]
            .1
            .content
            .contains("directory: \"/packages/ok-1.2_x\"")
    );
}

#[test]
fn apply_and_fail_on_drift_cannot_be_combined() {
    let api = api_with(&estate());
    let (code, _, err) = go(&api, &NoWrites, &["--apply", "--fail-on-drift"]);
    assert_eq!(code, 2);
    assert!(err.contains("cannot be used with"), "{err}");
}

#[test]
fn base64_matches_the_rfc_4648_vectors() {
    for (plain, encoded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64(plain.as_bytes()), encoded);
    }
    assert_eq!(base64(&[0xfb, 0xff, 0xbf]), "+/+/");
}

#[test]
fn an_unreadable_pull_request_list_fails_that_repository() {
    let mut api = api_with(&estate()[..1]);
    api.set(&refs_path("fresh"), 200, &refs(&[BRANCH]));
    let (code, _, err) = go(&api, &NoWrites, &["--apply", "--open-prs"]);
    assert_eq!(code, 3);
    assert!(err.contains("fresh: no fixture for"), "{err}");
}
