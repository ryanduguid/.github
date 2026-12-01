mod common;

use common::{FakeApi, OWNER};
use drift_report::report::{Args, Parser, markdown, run, to_json};
use drift_report::{Label, Standard, Status, build, load_standard};
use serde_json::{Value, json};

const PIN: &str = "fixture-owner/release-policy/.github/workflows/attribution-policy.yml@d7039efe6d8c441f1f213c674902909e80535599";
const HOOK_BLOB: &str = "9b961cd5ed5f4b19a5612a1bd9a363024b651e5d";

fn ok() -> Status {
    Status::Ok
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
        assert_eq!(
            repo.items,
            [ok(), ok(), ok(), ok(), ok(), ok()],
            "{}",
            repo.name
        );
        assert!(!repo.drifts());
    }
    assert_eq!(
        markdown(&report),
        "## Drift from fixture-owner/.github\n\n0 of 2 repositories drift from the standard.\n\n\
         | Repository | Labels | Dependabot | Attribution caller | Commit hook | Required check | Declared binaries |\n\
         | --- | --- | --- | --- | --- | --- | --- |\n\
         | .github | ok | ok | ok | ok | ok | ok |\n\
         | tidy | ok | ok | ok | ok | ok | ok |\n"
    );
}

#[test]
fn each_kind_of_drift_is_reported() {
    let report = build(&FakeApi::load("drift"), OWNER).expect("report");
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/drift-expected.json"
    );
    let text = std::fs::read_to_string(path).expect("expected rows");
    let expected: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(to_json(&report)["repositories"], expected);
    let huge = report
        .repositories
        .iter()
        .find(|repo| repo.name == "huge")
        .expect("huge");
    assert_eq!(huge.items[1], unreadable("tree too large to list"));
    assert_eq!(huge.items[5], unreadable("tree too large to list"));
    assert!(!huge.drifts(), "an unreadable item is not drift");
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

/// One edit to the recorded responses.
type Change = Box<dyn FnOnce(&mut FakeApi)>;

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
    let cases: Vec<(Change, &str)> = vec![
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
        Args::try_parse_from(std::iter::once("drift-report").chain(args.iter().copied())),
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
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("json-output");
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

#[test]
fn a_failed_user_lookup_stops_the_report_instead_of_dropping_private_repositories() {
    let mut api = FakeApi::load("clean");
    api.set("user", 500, &json!({ "message": "Server Error" }));
    let (code, out, err) = run_with(&api, &[OWNER]);
    assert_eq!((code, out.as_str()), (3, ""));
    assert_eq!(err, "drift-report: GET user: HTTP 500\n");
    api.set(
        "user",
        403,
        &json!({ "message": "Resource not accessible by integration" }),
    );
    api.responses.insert(
        "users/fixture-owner/repos?type=owner&per_page=100".to_owned(),
        api.responses["user/repos?affiliation=owner&per_page=100&page=2"].clone(),
    );
    let report = build(&api, OWNER).expect("the public listing");
    let names: Vec<&str> = report
        .repositories
        .iter()
        .map(|repo| repo.name.as_str())
        .collect();
    assert_eq!(
        names,
        [".github"],
        "a token that cannot name its user sees the public listing"
    );
}

/// Adds a repository named `name` to the drift listing, answering as `pinned-off` does
/// except that its caller file is `caller`.
fn add_repo(api: &mut FakeApi, name: &str, caller: &str) {
    let listing = "users/fixture-owner/repos?type=owner&per_page=100";
    let mut repos: Value = serde_json::from_str(&api.responses[listing].body).expect("JSON");
    repos
        .as_array_mut()
        .expect("listing")
        .push(json!({ "name": name, "default_branch": "main", "fork": false, "archived": false }));
    api.set(listing, 200, &repos);
    let from = "repos/fixture-owner/pinned-off/";
    let copies: Vec<(String, _)> = api
        .responses
        .iter()
        .filter_map(|(path, response)| {
            let rest = path.strip_prefix(from)?;
            Some((
                format!("repos/fixture-owner/{name}/{rest}"),
                response.clone(),
            ))
        })
        .collect();
    api.responses.extend(copies);
    let path = format!(
        "repos/fixture-owner/{name}/contents/.github/workflows/no-ai-attribution.yml?ref=main"
    );
    api.set(&path, 200, &json!(caller));
}

#[test]
fn only_the_hosting_repository_may_call_the_policy_locally() {
    let local = "jobs:\n  a:\n    uses: ./.github/workflows/attribution-policy.yml\n";
    let mut api = FakeApi::load("drift");
    add_repo(&mut api, "release-policy", local);
    add_repo(&mut api, "local-elsewhere", local);
    let report = build(&api, OWNER).expect("report");
    let caller = |name: &str| {
        let repo = report.repositories.iter().find(|repo| repo.name == name);
        repo.expect(name).items[2].clone()
    };
    assert_eq!(
        caller("release-policy"),
        Status::Accepted("hosts the policy and calls it locally".to_owned())
    );
    assert_eq!(
        caller("local-elsewhere"),
        Status::Drift("calls ./.github/workflows/attribution-policy.yml".to_owned())
    );
    assert!(markdown(&report).contains("| ok: hosts the policy and calls it locally |"));
    let row = to_json(&report)["repositories"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|repo| repo["name"] == "release-policy")
        .expect("release-policy")["items"]["attribution_caller"]
        .clone();
    assert_eq!(
        row,
        json!({ "status": "ok", "detail": "hosts the policy and calls it locally" })
    );
}

/// The required-check item for `pinned-off` given its ruleset, protection and (when
/// given) public branch answers.
fn required(rules: (u16, Value), protection: (u16, Value), branch: Option<(u16, Value)>) -> Status {
    let mut api = FakeApi::load("drift");
    let base = "repos/fixture-owner/pinned-off";
    let path = format!("{base}/rules/branches/main?per_page=100");
    api.set(&path, rules.0, &rules.1);
    let path = format!("{base}/branches/main/protection");
    api.set(&path, protection.0, &protection.1);
    if let Some((status, body)) = branch {
        api.set(&format!("{base}/branches/main"), status, &body);
    }
    let report = build(&api, OWNER).expect("report");
    let repo = report
        .repositories
        .iter()
        .find(|repo| repo.name == "pinned-off");
    repo.expect("pinned-off").items[4].clone()
}

fn message(status: u16, text: &str) -> (u16, Value) {
    (status, json!({ "message": text }))
}

#[test]
fn only_branch_not_protected_reads_as_not_required() {
    let none = (200, json!([]));
    let check = json!([{ "context": "Attribution policy" }]);
    let rule = json!([{ "parameters": { "required_status_checks": check } }]);
    let protected = json!({ "required_status_checks": { "contexts": ["Attribution policy"] } });
    let drift = Status::Drift("Attribution policy not required".to_owned());
    let blind = unreadable("not readable with this token");
    let not_protected = message(404, "Branch not protected");
    let cases = [
        (none.clone(), not_protected.clone(), drift),
        (none.clone(), (200, protected), ok()),
        (none.clone(), message(404, "Not Found"), blind.clone()),
        (
            none.clone(),
            message(403, "Resource not accessible by integration"),
            blind.clone(),
        ),
        (
            none.clone(),
            (404, json!("Branch not protected")),
            blind.clone(),
        ),
        (none, message(500, "Branch not protected"), blind.clone()),
        (message(403, "Forbidden"), not_protected, blind),
        (
            (200, rule),
            message(403, "Must have admin rights to Repository."),
            ok(),
        ),
    ];
    for (rules, protection, expected) in cases {
        let label = format!("{rules:?} {protection:?}");
        assert_eq!(required(rules, protection, None), expected, "{label}");
    }
}

#[test]
fn the_public_branch_answer_stands_in_for_unreadable_protection() {
    let none = (200, json!([]));
    let denied = message(403, "Resource not accessible by integration");
    let contexts = |names: Value| json!({ "protected": true, "protection": { "required_status_checks": { "contexts": names } } });
    let drift = Status::Drift("Attribution policy not required".to_owned());
    let blind = unreadable("not readable with this token");
    let cases = [
        (
            (200, contexts(json!(["build", "Attribution policy"]))),
            ok(),
        ),
        ((200, contexts(json!(["build"]))), drift.clone()),
        ((200, json!({ "protected": false })), drift),
        ((200, json!({ "protected": true })), blind.clone()),
        (
            (200, json!({ "protected": true, "protection": {} })),
            blind.clone(),
        ),
        (message(404, "Branch not found"), blind.clone()),
        ((200, json!("not json")), blind),
    ];
    for (branch, expected) in cases {
        let label = format!("{branch:?}");
        let status = required(none.clone(), denied.clone(), Some(branch));
        assert_eq!(status, expected, "{label}");
    }
    let rules_denied = required(
        message(403, "Forbidden"),
        denied,
        Some((200, json!({ "protected": false }))),
    );
    assert_eq!(rules_denied, unreadable("not readable with this token"));
}

fn tidy_with_tree(entries: &[Value], manifests: &[(&str, u16, Value)]) -> Status {
    let mut api = FakeApi::load("clean");
    let tree_path = "repos/fixture-owner/tidy/git/trees/trunk?recursive=1";
    let mut body: Value = serde_json::from_str(&api.responses[tree_path].body).expect("tree");
    body["tree"]
        .as_array_mut()
        .expect("array")
        .extend_from_slice(entries);
    api.set(tree_path, 200, &body);
    for (path, status, content) in manifests {
        api.set(
            &format!("repos/fixture-owner/tidy/contents/{path}?ref=trunk"),
            *status,
            content,
        );
    }
    let report = build(&api, OWNER).expect("report");
    let tidy = report.repositories.iter().find(|repo| repo.name == "tidy");
    tidy.expect("tidy").items[5].clone()
}

fn blob(path: &str, mode: Option<&str>) -> Value {
    match mode {
        Some(mode) => {
            json!({ "path": path, "type": "blob", "sha": "0000000000000000000000000000000000000001", "mode": mode })
        }
        None => {
            json!({ "path": path, "type": "blob", "sha": "0000000000000000000000000000000000000001" })
        }
    }
}

#[test]
fn declared_binaries_in_containing_folders_pass_and_svgs_need_no_manifest() {
    let entries = [
        blob("sheet.xlsx", None),
        blob("BINARIES.md", None),
        blob("docs/guide.PDF", None),
        blob("docs/BINARIES.md", None),
        blob("assets/banner.svg", None),
        blob("empty/BINARIES.md", None),
    ];
    let manifests = [
        ("BINARIES.md", 200, json!("- `sheet.xlsx`: Workbook.\n")),
        (
            "docs/BINARIES.md",
            200,
            json!("# Docs\n\n- `guide.PDF`: Guide.\n"),
        ),
        ("empty/BINARIES.md", 200, json!("# Empty\n")),
    ];
    assert_eq!(tidy_with_tree(&entries, &manifests), ok());
}

#[test]
fn undeclared_wrong_folder_and_case_mismatch_binaries_drift() {
    let entries = [
        blob("docs/chart.png", None),
        blob("assets/Logo.png", None),
        blob("assets/BINARIES.md", None),
        blob("imgs/a.webp", None),
        blob("imgs/b.gif", None),
        blob("imgs/BINARIES.md", None),
        blob("BINARIES.md", None),
    ];
    let manifests = [
        ("BINARIES.md", 200, json!("- `chart.png`: Wrong folder.\n")),
        (
            "assets/BINARIES.md",
            200,
            json!("- `logo.png`: Wrong case.\n"),
        ),
        ("imgs/BINARIES.md", 200, json!("- `a.webp`: Present.\n")),
    ];
    assert_eq!(
        tidy_with_tree(&entries, &manifests),
        Status::Drift(
            "BINARIES.md lists missing chart.png; \
             assets/Logo.png undeclared; \
             assets/BINARIES.md lists missing logo.png; \
             docs/BINARIES.md missing (chart.png); \
             imgs/b.gif undeclared"
                .to_owned()
        )
    );
}

#[test]
fn non_binary_symlink_and_unreadable_manifests_are_handled() {
    let entries = [
        blob("assets/link.png", Some("120000")),
        blob("assets/BINARIES.md", None),
        blob("docs/BINARIES.md", None),
        blob("docs/notes.md", None),
        blob("sub/BINARIES.md", Some("120000")),
    ];
    let manifests = [
        ("assets/BINARIES.md", 200, json!("- `link.png`: Symlink.\n")),
        (
            "docs/BINARIES.md",
            200,
            json!("- `notes.md`: Text file.\n- `../x.png`: Bad path.\n"),
        ),
    ];
    assert_eq!(
        tidy_with_tree(&entries, &manifests),
        Status::Drift(
            "assets/link.png is a symlink; \
             docs/BINARIES.md line 2: invalid declaration; \
             docs/BINARIES.md lists non-binary notes.md; \
             sub/BINARIES.md is a symlink"
                .to_owned()
        )
    );
    let unread = tidy_with_tree(
        &[blob("BINARIES.md", None)],
        &[("BINARIES.md", 500, json!("err"))],
    );
    assert_eq!(
        unread,
        unreadable("GET repos/fixture-owner/tidy/contents/BINARIES.md?ref=trunk: HTTP 500")
    );
}
