mod common;

use common::{FakeApi, OWNER};
use drift_report::report::{markdown, run, to_json};
use drift_report::{Label, Standard, Status, build, load_standard};
use serde_json::json;

const PIN: &str = "fixture-owner/release-policy/.github/workflows/attribution-policy.yml@d7039efe6d8c441f1f213c674902909e80535599";
const HOOK_BLOB: &str = "9b961cd5ed5f4b19a5612a1bd9a363024b651e5d";

fn ok() -> Status {
    Status::Ok
}

fn drift(detail: &str) -> Status {
    Status::Drift(detail.to_owned())
}

fn unreadable(detail: &str) -> Status {
    Status::Unreadable(detail.to_owned())
}

fn label(name: &str, color: &str, description: &str) -> Label {
    Label {
        name: name.to_owned(),
        color: color.to_owned(),
        description: description.to_owned(),
    }
}

#[test]
fn standard_comes_from_the_reference_repository() {
    let standard = load_standard(&FakeApi::load("clean"), OWNER).expect("standard");
    assert_eq!(
        standard,
        Standard {
            labels: vec![
                label("bug", "990024", "Something isn't working"),
                label("enhancement", "66023c", "New feature or request"),
                label("question", "e5e4e2", "Further information is requested"),
            ],
            caller: PIN.to_owned(),
            hook: HOOK_BLOB.to_owned(),
        }
    );
}

#[test]
fn clean_repositories_report_no_drift_across_pages() {
    let report = build(&FakeApi::load("clean"), OWNER).expect("report");
    let names: Vec<&str> = report
        .repositories
        .iter()
        .map(|repo| repo.name.as_str())
        .collect();
    assert_eq!(
        names,
        [".github", "tidy"],
        "forks and archived repositories are skipped"
    );
    for repo in &report.repositories {
        assert_eq!(repo.items, [ok(), ok(), ok(), ok(), ok()], "{}", repo.name);
        assert!(!repo.drifts());
    }
    assert_eq!(
        markdown(&report),
        "## Drift from fixture-owner/.github\n\n0 of 2 repositories drift from the standard.\n\n\
         | Repository | Labels | Dependabot | Attribution caller | Commit hook | Required check |\n\
         | --- | --- | --- | --- | --- | --- |\n\
         | .github | ok | ok | ok | ok | ok |\n\
         | tidy | ok | ok | ok | ok | ok |\n"
    );
}

#[test]
fn each_kind_of_drift_is_reported() {
    let report = build(&FakeApi::load("drift"), OWNER).expect("report");
    let rows: Vec<(&str, &[Status; 5])> = report
        .repositories
        .iter()
        .map(|repo| (repo.name.as_str(), &repo.items))
        .collect();
    let no_token = || unreadable("not readable with this token");
    let empty = || drift("empty repository");
    let huge = || unreadable("tree too large to list");
    let expected: Vec<(&str, [Status; 5])> = vec![
        (
            "caller-unread",
            [
                ok(),
                drift("missing"),
                unreadable(
                    "GET repos/fixture-owner/caller-unread/contents/.github/workflows/no-ai-attribution.yml?ref=main: HTTP 404",
                ),
                ok(),
                no_token(),
            ],
        ),
        (
            "empty",
            [
                drift("bug missing; enhancement missing; question missing"),
                empty(),
                empty(),
                empty(),
                no_token(),
            ],
        ),
        ("huge", [ok(), huge(), huge(), huge(), no_token()]),
        (
            "labels-off",
            [
                drift("bug: colour d73a4a not 990024, description differs; question missing"),
                drift("missing"),
                drift("missing"),
                drift("missing"),
                no_token(),
            ],
        ),
        (
            "no-call",
            [ok(), ok(), drift("calls no attribution policy"), ok(), ok()],
        ),
        (
            "other-target",
            [
                ok(),
                ok(),
                drift("calls someone-else/release-policy/.github/workflows/attribution-policy.yml"),
                ok(),
                ok(),
            ],
        ),
        (
            "pinned-off",
            [
                ok(),
                drift("no cargo entry; no docker entry"),
                drift("pinned to 0123456789ab, standard d7039efe6d8c"),
                drift("blob abcdef012345 differs"),
                drift("Attribution policy not required"),
            ],
        ),
        (
            "unpinned",
            [
                unreadable("GET repos/fixture-owner/unpinned/labels?per_page=100: HTTP 500"),
                unreadable(
                    "GET repos/fixture-owner/unpinned/contents/.github/dependabot.yml?ref=main: HTTP 404",
                ),
                drift("not pinned by SHA (main)"),
                ok(),
                drift("Attribution policy not required"),
            ],
        ),
    ];
    let expected: Vec<(&str, &[Status; 5])> = expected
        .iter()
        .map(|(name, items)| (*name, items))
        .collect();
    assert_eq!(rows, expected);
    let huge_row = report
        .repositories
        .iter()
        .find(|repo| repo.name == "huge")
        .expect("huge");
    assert!(!huge_row.drifts(), "an unreadable item is not drift");
    assert!(markdown(&report).contains("7 of 8 repositories drift"));
}

#[test]
fn json_names_each_item() {
    let report = build(&FakeApi::load("drift"), OWNER).expect("report");
    let value = to_json(&report);
    assert_eq!(value["owner"], "fixture-owner");
    assert_eq!(
        value["standard"]["labels"],
        json!(["bug", "enhancement", "question"])
    );
    assert_eq!(value["standard"]["attribution_caller"], PIN);
    assert_eq!(value["standard"]["commit_hook_blob"], HOOK_BLOB);
    let unpinned = &value["repositories"][7];
    assert_eq!(unpinned["name"], "unpinned");
    assert_eq!(unpinned["drift"], true);
    assert_eq!(unpinned["items"]["commit_hook"], json!({ "status": "ok" }));
    assert_eq!(
        unpinned["items"]["attribution_caller"],
        json!({ "status": "drift", "detail": "not pinned by SHA (main)" })
    );
    assert_eq!(unpinned["items"]["labels"]["status"], "unreadable");
    assert_eq!(value["repositories"][2]["drift"], false);
}

#[test]
fn a_pipe_in_a_detail_is_escaped() {
    let mut api = FakeApi::load("drift");
    api.set(
        "repos/fixture-owner/unpinned/contents/.github/workflows/no-ai-attribution.yml?ref=main",
        200,
        &json!("uses: fixture-owner/release-policy/.github/workflows/attribution-policy.yml@a|b\n"),
    );
    let report = build(&api, OWNER).expect("report");
    assert!(markdown(&report).contains("not pinned by SHA (a\\|b)"));
}

fn standard_error(change: impl FnOnce(&mut FakeApi)) -> String {
    let mut api = FakeApi::load("clean");
    change(&mut api);
    load_standard(&api, OWNER).expect_err("the standard cannot load")
}

#[test]
fn a_broken_reference_is_an_error() {
    let tree = "repos/fixture-owner/.github/git/trees/main?recursive=1";
    let caller =
        "repos/fixture-owner/.github/contents/.github/workflows/no-ai-attribution.yml?ref=main";
    let labels = "repos/fixture-owner/.github/labels?per_page=100";
    let cases: Vec<(Box<dyn FnOnce(&mut FakeApi)>, &str)> = vec![
        (
            Box::new(|api| api.set(tree, 409, &json!({}))),
            "the reference repository is empty",
        ),
        (
            Box::new(|api| api.set(tree, 200, &json!({ "tree": [] }))),
            "the reference repository has no .githooks/commit-msg",
        ),
        (
            Box::new(|api| api.set(caller, 200, &json!("jobs: {}\n"))),
            ".github/workflows/no-ai-attribution.yml in the reference calls no attribution policy",
        ),
        (
            Box::new(|api| {
                api.set(
                    "repositories/42/labels?per_page=100&page=2",
                    200,
                    &json!([]),
                )
            }),
            "the reference repository has no label question",
        ),
        (
            Box::new(|api| api.set(labels, 200, &json!({}))),
            "GET repos/fixture-owner/.github/labels?per_page=100: expected a JSON array",
        ),
        (
            Box::new(|api| api.set("repos/fixture-owner/.github", 500, &json!({}))),
            "GET repos/fixture-owner/.github: HTTP 500",
        ),
        (
            Box::new(|api| api.set("repos/fixture-owner/.github", 200, &json!("not json"))),
            "GET repos/fixture-owner/.github: expected",
        ),
    ];
    for (change, message) in cases {
        let error = standard_error(change);
        assert!(error.starts_with(message), "{error}");
    }
}

fn run_with(api: &FakeApi, args: &[&str]) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(
        std::iter::once("drift-report").chain(args.iter().copied()),
        api,
        &mut out,
        &mut err,
    );
    (
        code,
        String::from_utf8(out).expect("utf-8"),
        String::from_utf8(err).expect("utf-8"),
    )
}

#[test]
fn report_mode_exits_zero_and_fail_on_drift_exits_one() {
    let api = FakeApi::load("drift");
    let (code, out, err) = run_with(&api, &[OWNER]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.starts_with("## Drift from fixture-owner/.github"));
    assert_eq!(run_with(&api, &[OWNER, "--fail-on-drift"]).0, 1);
    assert_eq!(
        run_with(&FakeApi::load("clean"), &[OWNER, "--fail-on-drift"]).0,
        0
    );
}

#[test]
fn json_is_written_to_the_named_file() {
    let dir = std::env::temp_dir().join(format!("drift-report-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join("drift.json");
    let path_text = path.to_str().expect("utf-8 path");
    let (code, _, _) = run_with(&FakeApi::load("clean"), &[OWNER, "--json", path_text]);
    assert_eq!(code, 0);
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("written")).expect("JSON");
    assert_eq!(written["repositories"][1]["name"], "tidy");
    let (code, _, err) = run_with(
        &FakeApi::load("clean"),
        &[OWNER, "--json", dir.to_str().expect("utf-8 path")],
    );
    assert_eq!(code, 3, "a directory cannot be written as a file");
    assert!(err.starts_with("drift-report: "), "{err}");
    std::fs::remove_dir_all(&dir).expect("clean up");
}

#[test]
fn usage_help_and_failures_have_their_exit_codes() {
    let api = FakeApi::load("clean");
    let (code, out, _) = run_with(&api, &["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("--fail-on-drift"));
    let (code, _, err) = run_with(&api, &[]);
    assert_eq!(code, 2);
    assert!(err.contains("<OWNER>"), "{err}");
    let mut broken = FakeApi::load("clean");
    broken
        .responses
        .remove("user/repos?affiliation=owner&per_page=100");
    let (code, out, err) = run_with(&broken, &[OWNER]);
    assert_eq!((code, out.as_str()), (3, ""));
    assert_eq!(
        err,
        "drift-report: no fixture for user/repos?affiliation=owner&per_page=100\n"
    );
}
