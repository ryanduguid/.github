mod common;

use common::{FakeApi, NoWrites, OWNER, run_args};
use drift_report::report::{markdown, to_json};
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
            [ok(), ok(), ok(), ok(), ok(), ok(), ok(), ok(), ok()],
            "{}",
            repo.name
        );
        assert!(!repo.drifts());
    }
    assert_eq!(
        markdown(&report),
        "## Drift from fixture-owner/.github\n\n0 of 2 repositories drift from the standard.\n\n\
         | Repository | Labels | Dependabot | Attribution caller | Commit hook | Required check | Declared binaries | Immutable releases | Push protection | Branch ruleset |\n\
         | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |\n\
         | .github | ok | ok | ok | ok | ok | ok | ok | ok | ok |\n\
         | tidy | ok | ok | ok | ok | ok | ok | ok | ok | ok |\n"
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
    let rendered = markdown(&report);
    assert!(rendered.contains("7 of 8 repositories drift"));
    assert!(rendered.contains("assets/BINARIES.md missing (card.png)"));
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
    run_args(api, &NoWrites, args.iter().copied())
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

fn blob_at(path: &str, sha: &str, mode: Option<&str>) -> Value {
    match mode {
        Some(mode) => json!({ "path": path, "type": "blob", "sha": sha, "mode": mode }),
        None => json!({ "path": path, "type": "blob", "sha": sha }),
    }
}

fn at(path: &str, sha: &str) -> Value {
    blob_at(path, sha, Some("100644"))
}

fn blob(path: &str, mode: Option<&str>) -> Value {
    blob_at(
        path,
        "0000000000000000000000000000000000000001",
        Some(mode.unwrap_or("100644")),
    )
}

fn tree_entry(path: &str, kind: &str, mode: &str) -> Value {
    json!({
        "path": path,
        "type": kind,
        "mode": mode,
        "sha": "0000000000000000000000000000000000000002",
    })
}

fn ok_blob<'a>(sha: &'a str, text: &str) -> (&'a str, u16, Value) {
    (sha, 200, json!(text))
}

fn tidy_api(entries: &[Value], blobs: &[(&str, u16, Value)]) -> FakeApi {
    let mut api = FakeApi::load("clean");
    let tree_path = "repos/fixture-owner/tidy/git/trees/trunk?recursive=1";
    let mut body: Value = serde_json::from_str(&api.responses[tree_path].body).expect("tree");
    body["tree"]
        .as_array_mut()
        .expect("array")
        .extend_from_slice(entries);
    api.set(tree_path, 200, &body);
    for (sha, status, content) in blobs {
        api.set(
            &format!("repos/fixture-owner/tidy/git/blobs/{sha}"),
            *status,
            content,
        );
    }
    api
}

fn tidy_with_blobs(entries: &[Value], blobs: &[(&str, u16, Value)]) -> Status {
    let api = tidy_api(entries, blobs);
    let report = build(&api, OWNER).expect("report");
    let tidy = report.repositories.iter().find(|repo| repo.name == "tidy");
    tidy.expect("tidy").items[5].clone()
}

#[test]
fn declared_binaries_in_containing_folders_pass_and_svgs_need_no_manifest() {
    let (s1, s2, s3) = ("11110001", "11110002", "11110003");
    let entries = [
        blob_at("sheet.xlsx", "11110000", Some("100755")),
        at("BINARIES.md", s1),
        blob("docs/guide.PDF", None),
        blob_at("docs/BINARIES.md", s2, Some("100755")),
        blob("assets/banner.svg", None),
        at("empty/BINARIES.md", s3),
    ];
    let blobs = [
        ok_blob(s1, "- `sheet.xlsx`: Workbook.\n"),
        ok_blob(s2, "# Docs\n\n- `guide.PDF`: Guide.\n"),
        ok_blob(s3, "# Empty\n"),
    ];
    assert_eq!(tidy_with_blobs(&entries, &blobs), ok());
}

#[test]
fn undeclared_wrong_folder_and_case_mismatch_binaries_drift() {
    let (s1, s2, s3) = ("22220001", "22220002", "22220003");
    let entries = [
        blob("docs/chart.png", None),
        blob("brand/Logo.png", None),
        at("brand/BINARIES.md", s1),
        blob("imgs/a.webp", None),
        blob("imgs/b.gif", None),
        at("imgs/BINARIES.md", s2),
        at("BINARIES.md", s3),
    ];
    let blobs = [
        ok_blob(s3, "- `chart.png`: Wrong folder.\n"),
        ok_blob(s1, "- `logo.png`: Wrong case.\n"),
        ok_blob(s2, "- `a.webp`: Present.\n"),
    ];
    assert_eq!(
        tidy_with_blobs(&entries, &blobs),
        Status::Drift(
            "BINARIES.md lists missing chart.png; \
             brand/Logo.png undeclared; \
             brand/BINARIES.md lists missing logo.png; \
             docs/BINARIES.md missing (chart.png); \
             imgs/b.gif undeclared"
                .to_owned()
        )
    );
}

#[test]
fn non_binary_symlink_and_unreadable_manifests_are_handled() {
    let (s1, s2, s3) = ("33330001", "33330002", "33330003");
    let entries = [
        blob("links/link.png", Some("120000")),
        at("links/BINARIES.md", s1),
        at("docs/BINARIES.md", s2),
        blob("docs/notes.md", None),
        blob("sub/BINARIES.md", Some("120000")),
    ];
    let blobs = [
        ok_blob(s1, "- `link.png`: Symlink.\n"),
        ok_blob(s2, "- `notes.md`: Text file.\n- `../x.png`: Bad path.\n"),
    ];
    assert_eq!(
        tidy_with_blobs(&entries, &blobs),
        Status::Drift(
            "links/link.png is a symlink; \
             docs/BINARIES.md line 2: invalid declaration; \
             docs/BINARIES.md lists non-binary notes.md; \
             sub/BINARIES.md is a symlink"
                .to_owned()
        )
    );
    let unread = tidy_with_blobs(&[at("BINARIES.md", s3)], &[(s3, 500, json!("err"))]);
    assert_eq!(
        unread,
        unreadable(&format!(
            "GET repos/fixture-owner/tidy/git/blobs/{s3}: HTTP 500"
        ))
    );
}

#[test]
fn confirmed_drift_beats_unreadable_manifest_in_either_order() {
    let sha = "44440001";
    let err = format!("GET repos/fixture-owner/tidy/git/blobs/{sha}: HTTP 500");
    let drift_first = tidy_with_blobs(
        &[blob("a/photo.png", None), at("z/BINARIES.md", sha)],
        &[(sha, 500, json!("err"))],
    );
    assert_eq!(
        drift_first,
        Status::Drift(format!("a/BINARIES.md missing (photo.png); {err}"))
    );
    let unread_first = tidy_with_blobs(
        &[at("a/BINARIES.md", sha), blob("z/photo.png", None)],
        &[(sha, 500, json!("err"))],
    );
    assert_eq!(
        unread_first,
        Status::Drift(format!("z/BINARIES.md missing (photo.png); {err}"))
    );
    let symlink_and_unread = tidy_with_blobs(
        &[at("a/BINARIES.md", sha), blob("z/bad.png", Some("120000"))],
        &[(sha, 500, json!("err"))],
    );
    assert_eq!(
        symlink_and_unread,
        Status::Drift(format!("z/bad.png is a symlink; {err}"))
    );
}

#[test]
fn manifests_fetch_by_exact_blob_sha_for_special_and_unicode_paths() {
    let (s1, s2, s3, s4) = ("55550001", "55550002", "55550003", "55550004");
    let entries = [
        blob("docs%20archive/a.png", None),
        at("docs%20archive/BINARIES.md", s1),
        blob("docs archive/b.png", None),
        at("docs archive/BINARIES.md", s2),
        blob("a#b?c/c.png", None),
        at("a#b?c/BINARIES.md", s3),
        blob("café/d.png", None),
        at("café/BINARIES.md", s4),
    ];
    let blobs = [
        ok_blob(s1, "- `a.png`: Encoded folder.\n"),
        ok_blob(s2, "- `b.png`: Spaced folder.\n"),
        ok_blob(s3, "- `c.png`: Fragment and query.\n"),
        ok_blob(s4, "- `d.png`: Unicode folder.\n"),
    ];
    assert_eq!(tidy_with_blobs(&entries, &blobs), ok());
}

#[test]
fn markdown_escapes_control_format_and_delimiter_characters() {
    let weird = "bad/a\nb\rc\td\x07e\u{202e}f\\g|h`i*j_k[l]m<n>o~p.png";
    let mut report = build(&tidy_api(&[blob(weird, None)], &[]), OWNER).expect("report");
    let rendered = markdown(&report);
    let row = rendered
        .lines()
        .find(|line| line.starts_with("| tidy |"))
        .expect("tidy row");
    let expected = "bad/BINARIES.md missing (a\\nb\\rc\\td\\u{7}e\\u{202e}f\\\\g\\|h\\`i\\*j\\_k\\[l\\]m\\<n\\>o\\~p.png)";
    assert_eq!(
        row,
        format!("| tidy | ok | ok | ok | ok | ok | {expected} | ok | ok | ok |")
    );
    report.repositories[1].items[5] = Status::Accepted("ok|note*1&lrm;\nline2".to_owned());
    assert!(
        markdown(&report)
            .contains("| tidy | ok | ok | ok | ok | ok | ok: ok\\|note\\*1&amp;lrm;\\nline2 |")
    );
    let entities = build(
        &tidy_api(&[blob("bidi/&#x202e;a&lrm;b.png", None)], &[]),
        OWNER,
    )
    .expect("report");
    let entity_row = markdown(&entities)
        .lines()
        .find(|line| line.starts_with("| tidy |"))
        .expect("tidy row")
        .to_owned();
    assert!(entity_row.contains("bidi/BINARIES.md missing (&amp;#x202e;a&amp;lrm;b.png)"));
    assert!(!entity_row.contains("&#x202e;") && !entity_row.contains("&lrm;"));
}

#[test]
fn fail_on_drift_exits_one_when_only_declared_binaries_drifts() {
    let drift_api = tidy_api(&[blob("docs/undeclared.png", None)], &[]);
    assert_eq!(run_with(&drift_api, &[OWNER, "--fail-on-drift"]).0, 1);
    let sha = "66660001";
    let mixed = tidy_api(
        &[at("a/BINARIES.md", sha), blob("z/undeclared.png", None)],
        &[(sha, 500, json!("err"))],
    );
    assert_eq!(run_with(&mixed, &[OWNER, "--fail-on-drift"]).0, 1);
}

#[test]
fn submodules_dirs_non_regular_modes_and_malformed_trees() {
    let ignored = [
        tree_entry("sub/mod/BINARIES.md", "commit", "160000"),
        tree_entry("vendor/app.png", "commit", "160000"),
        tree_entry("dir.png", "tree", "040000"),
        tree_entry("sub.png/BINARIES.md", "tree", "040000"),
    ];
    assert_eq!(tidy_with_blobs(&ignored, &[]), ok());
    let non_regular = [
        blob_at("badmode/file.png", "77770001", None),
        blob_at("badbin/BINARIES.md", "77770002", Some("160000")),
    ];
    assert_eq!(
        tidy_with_blobs(&non_regular, &[]),
        Status::Drift(
            "badmode/file.png is not a regular file; badbin/BINARIES.md is not a regular file"
                .to_owned()
        )
    );
    let tree_path = "repos/fixture-owner/tidy/git/trees/trunk?recursive=1";
    for bad in [json!({}), json!({ "tree": "bad" })] {
        let mut api = FakeApi::load("clean");
        api.set(tree_path, 200, &bad);
        let tidy = build(&api, OWNER).expect("report").repositories.remove(1);
        assert_eq!(
            tidy.items[5],
            unreadable(&format!("GET {tree_path}: expected a tree array"))
        );
    }
}

#[test]
fn unicode_form_and_bom_in_manifests() {
    let (s1, s2, s3) = ("88880001", "88880002", "88880003");
    let entries = [
        blob("nfc/café.png", None),
        at("nfc/BINARIES.md", s1),
        blob("nfd/café.png", None),
        at("nfd/BINARIES.md", s2),
        blob("bom/a.png", None),
        at("bom/BINARIES.md", s3),
    ];
    let blobs = [
        ok_blob(s1, "- `café.png`: NFC match.\n"),
        ok_blob(s2, "- `cafe\u{0301}.png`: NFD.\n"),
        ok_blob(s3, "\u{feff}- `a.png`: BOM.\n"),
    ];
    assert_eq!(
        tidy_with_blobs(&entries, &blobs),
        Status::Drift(
            "bom/BINARIES.md line 1: expected '- `file`: reason'; \
             bom/a.png undeclared; \
             nfd/café.png undeclared; \
             nfd/BINARIES.md lists missing cafe\u{0301}.png"
                .to_owned()
        )
    );
}

#[test]
fn duplicates_stale_and_multiple_unreadable_manifests() {
    let (s1, s2, u1, u2) = ("99990001", "99990002", "99990003", "99990004");
    let entries = [
        blob("dup/a.png", None),
        at("dup/BINARIES.md", s1),
        at("stale/BINARIES.md", s2),
    ];
    let blobs = [
        ok_blob(s1, "- `a.png`: One.\n- `a.png`: Two.\n"),
        ok_blob(s2, "- `gone.png`: Gone.\n- `BINARIES.md`: Self.\n"),
    ];
    assert_eq!(
        tidy_with_blobs(&entries, &blobs),
        Status::Drift(
            "dup/BINARIES.md line 2: duplicate entry a.png; \
             stale/BINARIES.md lists non-binary BINARIES.md; \
             stale/BINARIES.md lists missing gone.png"
                .to_owned()
        )
    );
    let multi = tidy_with_blobs(
        &[at("u1/BINARIES.md", u1), at("u2/BINARIES.md", u2)],
        &[(u1, 500, json!("err")), (u2, 404, json!("missing"))],
    );
    assert_eq!(
        multi,
        unreadable(&format!(
            "GET repos/fixture-owner/tidy/git/blobs/{u1}: HTTP 500; \
             GET repos/fixture-owner/tidy/git/blobs/{u2}: HTTP 404"
        ))
    );
}

/// `tidy` in the clean scenario after `path` (relative to the repository) answers
/// `status` with `body`.
fn tidy_answering(path: &str, status: u16, body: &Value) -> drift_report::RepoReport {
    let mut api = FakeApi::load("clean");
    api.set(&format!("repos/fixture-owner/tidy{path}"), status, body);
    let report = build(&api, OWNER).expect("report");
    let tidy = report
        .repositories
        .into_iter()
        .find(|repo| repo.name == "tidy");
    tidy.expect("tidy")
}

fn drift(detail: &str) -> Status {
    Status::Drift(detail.to_owned())
}

/// Immutable releases pass only on `enabled: true` and drift only on `enabled: false`;
/// a missing field or a refusal (including the 404 GitHub also gives a token without
/// administration read) is unknown, which is not drift.
#[test]
fn immutable_releases_read_enabled_disabled_absent_and_denied() {
    let path = "/immutable-releases";
    let cases = [
        (200, json!({ "enabled": true }), ok()),
        (200, json!({ "enabled": false }), drift("disabled")),
        (200, json!({}), unreadable("unknown: no enabled field")),
        (
            403,
            json!({ "message": "Resource not accessible by integration" }),
            unreadable("unknown: needs administration read"),
        ),
        (
            404,
            json!({ "message": "Not Found" }),
            unreadable("unknown: needs administration read"),
        ),
    ];
    for (status, body, expected) in cases {
        let tidy = tidy_answering(path, status, &body);
        assert_eq!(
            tidy.drifts(),
            matches!(expected, Status::Drift(_)),
            "{body}"
        );
        assert_eq!(tidy.items[6], expected, "{status} {body}");
    }
}

/// Push protection passes only on `enabled` and drifts only on `disabled`; without the
/// admin-only `security_and_analysis` block, or when the repository cannot be read, it
/// is unknown.
#[test]
fn push_protection_reads_enabled_disabled_absent_and_denied() {
    let setting = |status: &str| json!({ "security_and_analysis": { "secret_scanning_push_protection": { "status": status } } });
    let cases = [
        (200, setting("enabled"), ok()),
        (200, setting("disabled"), drift("disabled")),
        (
            200,
            json!({ "name": "tidy" }),
            unreadable("unknown: needs admin access"),
        ),
        (
            403,
            json!({ "message": "Forbidden" }),
            unreadable("unknown: GET repos/fixture-owner/tidy: HTTP 403"),
        ),
    ];
    for (status, body, expected) in cases {
        let tidy = tidy_answering("", status, &body);
        assert_eq!(
            tidy.drifts(),
            matches!(expected, Status::Drift(_)),
            "{body}"
        );
        assert_eq!(tidy.items[7], expected, "{status} {body}");
    }
}

/// The default branch passes only when active rules block both deletion and force
/// pushes; a rule without a `type` blocks nothing, and refused rules are unknown.
#[test]
fn branch_ruleset_reads_covered_uncovered_absent_and_denied() {
    let path = "/rules/branches/trunk?per_page=100";
    let both = json!([{ "type": "deletion" }, { "type": "non_fast_forward" }]);
    let cases = [
        (200, both, ok()),
        (
            200,
            json!([{ "type": "deletion" }]),
            drift("force push not blocked"),
        ),
        (
            200,
            json!([{ "ruleset_id": 1 }]),
            drift("deletion not blocked; force push not blocked"),
        ),
        (
            403,
            json!({ "message": "Forbidden" }),
            unreadable(&format!(
                "unknown: GET repos/fixture-owner/tidy{path}: HTTP 403"
            )),
        ),
    ];
    for (status, body, expected) in cases {
        let tidy = tidy_answering(path, status, &body);
        assert_eq!(tidy.items[8], expected, "{status} {body}");
    }
}

/// The branch ruleset item for `tidy` given its ruleset, protection and (when given)
/// public branch answers.
fn blocks(rules: (u16, Value), protection: (u16, Value), branch: Option<(u16, Value)>) -> Status {
    let mut api = FakeApi::load("clean");
    let base = "repos/fixture-owner/tidy";
    api.set(
        &format!("{base}/rules/branches/trunk?per_page=100"),
        rules.0,
        &rules.1,
    );
    api.set(
        &format!("{base}/branches/trunk/protection"),
        protection.0,
        &protection.1,
    );
    if let Some((status, body)) = branch {
        api.set(&format!("{base}/branches/trunk"), status, &body);
    }
    let report = build(&api, OWNER).expect("report");
    let tidy = report
        .repositories
        .into_iter()
        .find(|repo| repo.name == "tidy");
    tidy.expect("tidy").items[8].clone()
}

type BlocksCase = ((u16, Value), (u16, Value), Option<(u16, Value)>, Status);

fn assert_blocks(cases: Vec<BlocksCase>) {
    for (rules, protection, branch, expected) in cases {
        let label = format!("{rules:?} {protection:?} {branch:?}");
        assert_eq!(blocks(rules, protection, branch), expected, "{label}");
    }
}

fn no_rules() -> (u16, Value) {
    (200, json!([]))
}

fn deletion_rule() -> (u16, Value) {
    (200, json!([{ "type": "deletion" }]))
}

fn rules_denied() -> (u16, Value) {
    (403, json!({ "message": "Forbidden" }))
}

/// The protection endpoint's answer with the deletion and force push flags.
fn classic(deletions: bool, force: bool) -> (u16, Value) {
    let flags = json!({
        "allow_deletions": { "enabled": deletions },
        "allow_force_pushes": { "enabled": force },
    });
    (200, flags)
}

fn protection_denied() -> (u16, Value) {
    message(403, "Resource not accessible by integration")
}

fn both_allowed() -> Status {
    drift("deletion not blocked; force push not blocked")
}

/// Each action counts as blocked when a ruleset or classic protection blocks it, and
/// as not blocked only when both sources were read and neither blocks it.
#[test]
fn branch_ruleset_counts_rulesets_and_classic_protection() {
    let both = json!([{ "type": "deletion" }, { "type": "non_fast_forward" }]);
    let not_protected = message(404, "Branch not protected");
    let force = drift("force push not blocked");
    assert_blocks(vec![
        // Ruleset only.
        ((200, both), not_protected.clone(), None, ok()),
        // Classic only.
        (no_rules(), classic(false, false), None, ok()),
        (rules_denied(), classic(false, false), None, ok()),
        // Mixed.
        (deletion_rule(), classic(true, false), None, ok()),
        (deletion_rule(), classic(true, true), None, force.clone()),
        (no_rules(), classic(false, true), None, force),
        (no_rules(), classic(true, true), None, both_allowed()),
        (no_rules(), (200, json!({})), None, both_allowed()),
        // Unprotected.
        (no_rules(), not_protected, None, both_allowed()),
        (
            no_rules(),
            protection_denied(),
            Some((200, json!({ "protected": false }))),
            both_allowed(),
        ),
    ]);
}

/// A protected branch whose classic flags cannot be read, or rules that cannot be read,
/// leave an action that is not otherwise blocked unknown: never ok or not blocked.
#[test]
fn branch_ruleset_is_unknown_when_a_source_is_unreadable() {
    let both = json!([{ "type": "deletion" }, { "type": "non_fast_forward" }]);
    let protected = || Some((200, json!({ "protected": true, "protection": {} })));
    let enabled = json!({ "protected": false, "protection": { "enabled": true } });
    let need_admin = unreadable("unknown: classic protection flags need admin read");
    let rules_unread = unreadable(
        "unknown: GET repos/fixture-owner/tidy/rules/branches/trunk?per_page=100: HTTP 403",
    );
    assert_blocks(vec![
        ((200, both), protection_denied(), protected(), ok()),
        (
            no_rules(),
            protection_denied(),
            protected(),
            need_admin.clone(),
        ),
        (
            deletion_rule(),
            protection_denied(),
            protected(),
            need_admin.clone(),
        ),
        (
            no_rules(),
            protection_denied(),
            Some((200, enabled)),
            need_admin,
        ),
        (
            no_rules(),
            protection_denied(),
            Some(message(403, "Forbidden")),
            unreadable("unknown: branch protection not readable with this token"),
        ),
        (
            rules_denied(),
            classic(false, true),
            None,
            rules_unread.clone(),
        ),
        (
            rules_denied(),
            message(404, "Branch not protected"),
            None,
            rules_unread,
        ),
    ]);
}
