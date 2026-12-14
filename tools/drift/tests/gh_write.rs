//! `GhCli` reads and writes against a stand-in `gh` script, so no request leaves the machine.
#![cfg(unix)]

use drift_report::api::{Api, GhCli, Response};
use drift_report::apply::{Change, Writer};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const FAKE_GH_GET: &str = r#"#!/bin/sh
printf '%s\n' "$@" > "$(dirname "$0")/args"
case "$*" in
  *missing*) echo "gh: Not Found (HTTP 404)" >&2; exit 1 ;;
  *bad-utf8*) printf 'HTTP/2.0 200 OK\r\n\r\n- `a.png`: \377\n'; exit 0 ;;
  *utf8-ok*) printf 'HTTP/2.0 200 OK\r\n\r\n- `café.png`: OK\n'; exit 0 ;;
esac
printf 'HTTP/2.0 200 OK\r\nLink: <https://api.github.com/next?page=2>; rel="next"\r\n\r\nbody'
"#;

const FAKE_GH: &str = r#"#!/bin/sh
d="$(dirname "$0")"
printf '%s\n' "$*" >> "$d/calls"
cat > "$d/stdin"
case "$*" in
  */broken/*) echo "gh: boom" >&2; exit 1 ;;
  */denied/*) printf 'HTTP/2.0 403 Forbidden\r\n\r\n%s' '{"message":"Not allowed\u001b here"}'; exit 0 ;;
  */bare/*) printf 'HTTP/2.0 500 Error\r\n\r\n{}'; exit 0 ;;
  */nourl/pulls) printf 'HTTP/2.0 201 Created\r\n\r\n{}'; exit 0 ;;
  */pulls) printf 'HTTP/2.0 201 Created\r\n\r\n{"html_url":"https://github.com/o/r/pull/9"}'; exit 0 ;;
esac
printf 'HTTP/2.0 201 Created\r\n\r\n{}'
"#;

fn change(repo: &str, content: &str, existing_sha: Option<&str>) -> Change {
    Change {
        owner: "o".to_owned(),
        repo: repo.to_owned(),
        base: "main".to_owned(),
        base_sha: "b".repeat(40),
        branch: "ryan/drift-apply-dependabot".to_owned(),
        path: ".github/dependabot.yml".to_owned(),
        content: content.to_owned(),
        existing_sha: existing_sha.map(str::to_owned),
        adds: vec!["cargo /".to_owned(), "npm /app".to_owned()],
    }
}

fn setup(name: &str, script: &str) -> (GhCli, std::path::PathBuf) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let program = dir.join("gh");
    let tmp = dir.join("gh.tmp");
    // Write and chmod the script in a short-lived child so this process never holds a
    // writable fd to the executable inode across a sibling test's fork/exec (ETXTBSY).
    let mut child = Command::new("/bin/sh")
        .args([
            "-c",
            "cat > \"$1\" && chmod 0755 \"$1\" && mv -f \"$1\" \"$2\"",
            "--",
        ])
        .arg(&tmp)
        .arg(&program)
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn sh");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(script.as_bytes())
        .expect("write script");
    assert!(child.wait().expect("wait sh").success(), "install script");
    (GhCli { program }, dir)
}

fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).expect(name)
}

#[test]
fn gh_is_asked_for_a_get_and_its_output_parsed() {
    let (gh, dir) = setup("fake-gh", FAKE_GH_GET);
    let args = || read(&dir, "args");

    let want = Response {
        status: 200,
        next: Some("next?page=2".to_owned()),
        body: "body".to_owned(),
    };
    assert_eq!(gh.get("repos/o/r/contents/f", true), Ok(want.clone()));
    assert_eq!(
        args(),
        "api\n--method\nGET\n--include\n--header\nAccept: application/vnd.github.raw\nrepos/o/r/contents/f\n"
    );
    assert_eq!(gh.get("repos/o/r", false), Ok(want));
    assert_eq!(args(), "api\n--method\nGET\n--include\nrepos/o/r\n");
    assert_eq!(
        gh.get("missing", false),
        Err("GET missing: gh: Not Found (HTTP 404)".to_owned())
    );
    assert_eq!(
        gh.get("bad-utf8", true),
        Err("GET bad-utf8: response is not valid UTF-8".to_owned())
    );
    assert_eq!(
        gh.get("utf8-ok", true).map(|r| r.body),
        Ok("- `café.png`: OK\n".to_owned())
    );

    let absent = GhCli {
        program: dir.join("absent"),
    };
    let error = absent.get("user", false).expect_err("no program");
    assert!(
        error.starts_with(&format!("cannot run {}", dir.join("absent").display())),
        "{error}"
    );
    std::fs::remove_dir_all(&dir).expect("clean up");
}

#[test]
fn each_write_is_one_typed_request_to_a_branch_contents_or_pull_endpoint() {
    let (gh, dir) = setup("fake-gh-write", FAKE_GH);
    gh.create_branch(&change("r", "", None)).expect("branch");
    assert_eq!(
        read(&dir, "stdin"),
        format!(
            "{{\"ref\":\"refs/heads/ryan/drift-apply-dependabot\",\"sha\":\"{}\"}}",
            "b".repeat(40)
        )
    );
    gh.put_file(&change("r", "foobar", None)).expect("file");
    let put = read(&dir, "stdin");
    assert!(put.contains("\"content\":\"Zm9vYmFy\""), "{put}");
    assert!(
        put.contains("\"branch\":\"ryan/drift-apply-dependabot\""),
        "{put}"
    );
    assert!(
        put.contains("\"message\":\"Add missing Dependabot entries\""),
        "{put}"
    );
    assert!(!put.contains("\"sha\""), "{put}");
    gh.put_file(&change("r", "f", Some("abc"))).expect("file");
    let put = read(&dir, "stdin");
    assert!(
        put.contains("\"content\":\"Zg==\"") && put.contains("\"sha\":\"abc\""),
        "{put}"
    );
    gh.put_file(&change("r", "fo", None)).expect("file");
    assert!(read(&dir, "stdin").contains("\"content\":\"Zm8=\""));
    std::fs::remove_dir_all(&dir).expect("clean up");
}

#[test]
fn the_pull_request_is_a_draft_into_the_base_and_only_three_endpoints_are_used() {
    let (gh, dir) = setup("fake-gh-write-pull", FAKE_GH);
    gh.create_branch(&change("r", "", None)).expect("branch");
    gh.put_file(&change("r", "", None)).expect("file");
    let url = gh.open_draft_pr(&change("r", "", None)).expect("pull");
    assert_eq!(url, "https://github.com/o/r/pull/9");
    let pull = read(&dir, "stdin");
    assert!(
        pull.contains("\"draft\":true") && pull.contains("\"base\":\"main\""),
        "{pull}"
    );
    assert!(pull.contains("the standard in o/.github"), "{pull}");

    let calls = read(&dir, "calls");
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(
        lines,
        [
            "api --method POST --include --input - repos/o/r/git/refs",
            "api --method PUT --include --input - repos/o/r/contents/.github/dependabot.yml",
            "api --method POST --include --input - repos/o/r/pulls",
        ]
    );
    for line in lines {
        for settings in [
            "labels",
            "rulesets",
            "rules",
            "protection",
            "secrets",
            "actions",
            "hooks",
            "DELETE",
        ] {
            assert!(!line.contains(settings), "{line}");
        }
    }
    std::fs::remove_dir_all(&dir).expect("clean up");
}

#[test]
fn a_refusal_or_a_missing_url_is_an_error() {
    let (gh, dir) = setup("fake-gh-write-errors", FAKE_GH);
    assert_eq!(
        gh.create_branch(&change("broken", "", None)),
        Err("POST repos/o/broken/git/refs: gh: boom".to_owned())
    );
    assert_eq!(
        gh.put_file(&change("denied", "", None)),
        Err(
            "PUT repos/o/denied/contents/.github/dependabot.yml: HTTP 403: Not allowed? here"
                .to_owned()
        )
    );
    assert_eq!(
        gh.put_file(&change("bare", "", None)),
        Err("PUT repos/o/bare/contents/.github/dependabot.yml: HTTP 500".to_owned())
    );
    assert_eq!(
        gh.open_draft_pr(&change("nourl", "", None)),
        Err("POST repos/o/nourl/pulls: no html_url in the answer".to_owned())
    );
    let absent = GhCli {
        program: dir.join("absent"),
    };
    let error = absent
        .create_branch(&change("r", "", None))
        .expect_err("no program");
    assert!(error.starts_with("cannot run"), "{error}");
    std::fs::remove_dir_all(&dir).expect("clean up");
}

#[test]
fn the_title_and_message_keep_one_length_however_many_pairs_are_added() {
    let (gh, dir) = setup("fake-gh-write-many", FAKE_GH);
    let mut many = change("r", "", None);
    many.adds = (0..12)
        .map(|n| format!("cargo /crates/member-{n}"))
        .collect();
    gh.put_file(&many).expect("file");
    let put = read(&dir, "stdin");
    gh.open_draft_pr(&many).expect("pull");
    let pull = read(&dir, "stdin");
    for sent in [&put, &pull] {
        let sent: serde_json::Value = serde_json::from_str(sent).expect("json");
        let title = sent["title"].as_str().or(sent["message"].as_str());
        assert_eq!(title, Some("Add missing Dependabot entries"));
    }
    let pull: serde_json::Value = serde_json::from_str(&pull).expect("json");
    let body = pull["body"].as_str().expect("body");
    for pair in &many.adds {
        assert!(body.contains(pair.as_str()), "{body}");
    }
    std::fs::remove_dir_all(&dir).expect("clean up");
}
