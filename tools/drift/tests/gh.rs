//! `GhCli` against a stand-in `gh` script, so no request leaves the machine.
#![cfg(unix)]

use drift_report::api::{Api, GhCli, Response};
use std::os::unix::fs::PermissionsExt;

const FAKE_GH: &str = r#"#!/bin/sh
printf '%s\n' "$@" > "$(dirname "$0")/args"
case "$*" in
  *missing*) echo "gh: Not Found (HTTP 404)" >&2; exit 1 ;;
  *bad-utf8*) printf 'HTTP/2.0 200 OK\r\n\r\n- `a.png`: \377\n'; exit 0 ;;
  *utf8-ok*) printf 'HTTP/2.0 200 OK\r\n\r\n- `café.png`: OK\n'; exit 0 ;;
esac
printf 'HTTP/2.0 200 OK\r\nLink: <https://api.github.com/next?page=2>; rel="next"\r\n\r\nbody'
"#;

#[test]
fn gh_is_asked_for_a_get_and_its_output_parsed() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("fake-gh");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let program = dir.join("gh");
    std::fs::write(&program, FAKE_GH).expect("script");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    let gh = GhCli {
        program: program.clone(),
    };
    let args = || std::fs::read_to_string(dir.join("args")).expect("args");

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
