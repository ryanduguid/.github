mod common;

use common::{FakeApi, NoWrites, OWNER, Recorder};
use drift_report::api::{Api, Response};
use drift_report::apply::{BRANCH_PREFIX, civil_date};
use drift_report::report::{Args, Parser, run};
use serde_json::{Value, json};

const DATE: &str = "2026-12-04";
const BRANCH: &str = "ryan/drift-apply-dependabot-2026-12-04";

/// One fixture repository: its manifests and its Dependabot file.
struct Repo {
    name: &'static str,
    paths: &'static [&'static str],
    dependabot: Option<(&'static str, &'static str)>,
}

fn blobs(paths: &[&str]) -> Value {
    let tree: Vec<Value> = paths
        .iter()
        .map(
            |path| json!({ "path": path, "type": "blob", "mode": "100644", "sha": "a".repeat(40) }),
        )
        .collect();
    json!({ "truncated": false, "tree": tree })
}

/// A repository's labels: the standard's for `fine`, none for the rest.
fn labels(name: &str) -> Value {
    if name == "fine" {
        json!([
            { "name": "bug", "color": "990024", "description": "Something isn't working" },
            { "name": "enhancement", "color": "66023c", "description": "New feature or request" },
            { "name": "question", "color": "e5e4e2", "description": "Further information is requested" },
        ])
    } else {
        json!([])
    }
}

fn listing(repos: &[Repo]) -> Value {
    let listed: Vec<Value> = repos
        .iter()
        .map(|repo| json!({ "name": repo.name, "default_branch": "main", "fork": false, "archived": false }))
        .collect();
    json!(listed)
}

/// The clean scenario with its repositories replaced by `repos`, each on `main`.
fn api_with(repos: &[Repo]) -> FakeApi {
    let mut api = FakeApi::load("clean");
    api.set(
        "user/repos?affiliation=owner&per_page=100",
        200,
        &listing(repos),
    );
    for repo in repos {
        let base = format!("repos/{OWNER}/{}", repo.name);
        api.set(&base, 200, &json!({ "default_branch": "main" }));
        api.set(
            &format!("{base}/labels?per_page=100"),
            200,
            &labels(repo.name),
        );
        let mut paths = repo.paths.to_vec();
        paths.extend(repo.dependabot.map(|(path, _)| path));
        api.set(
            &format!("{base}/git/trees/main?recursive=1"),
            200,
            &blobs(&paths),
        );
        if let Some((path, body)) = repo.dependabot {
            api.set(
                &format!("{base}/contents/{path}?ref=main"),
                200,
                &json!(body),
            );
        }
        api.set(
            &format!("{base}/rules/branches/main?per_page=100"),
            200,
            &json!([]),
        );
        api.set(
            &format!("{base}/branches/main/protection"),
            404,
            &json!({ "message": "Branch not protected" }),
        );
        api.set(
            &format!("{base}/branches/main"),
            200,
            &json!({ "commit": { "sha": "b".repeat(40) } }),
        );
        api.set(&format!("{base}/git/ref/heads/{BRANCH}"), 404, &json!({}));
    }
    api
}

fn go(
    api: &FakeApi,
    writer: &dyn drift_report::apply::Writer,
    args: &[&str],
) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(
        Args::try_parse_from(
            ["drift-report", OWNER]
                .into_iter()
                .chain(args.iter().copied()),
        ),
        api,
        writer,
        DATE,
        &mut out,
        &mut err,
    );
    (
        code,
        String::from_utf8(out).expect("utf-8"),
        String::from_utf8(err).expect("utf-8"),
    )
}

/// The plan's Dependabot section, without the label drift after it.
fn dependabot_section(out: &str) -> &str {
    out.split("### Labels").next().expect("a section")
}

const TIDY: &str =
    "version: 2\nupdates:\n  - package-ecosystem: github-actions\n    directory: /\n";

fn estate() -> Vec<Repo> {
    vec![
        Repo {
            name: "fresh",
            paths: &["Cargo.toml", "app/package.json", ".github/workflows/ci.yml"],
            dependabot: None,
        },
        Repo {
            name: "short",
            paths: &["Cargo.toml", ".github/workflows/ci.yml"],
            dependabot: Some((".github/dependabot.yaml", TIDY.trim_end())),
        },
        Repo {
            name: "fine",
            paths: &[".github/workflows/ci.yml"],
            dependabot: Some((".github/dependabot.yml", TIDY)),
        },
    ]
}

#[test]
fn the_default_is_a_dry_run_that_prints_the_plan_and_writes_nothing() {
    let api = api_with(&estate());
    let (code, out, err) = go(&api, &NoWrites, &["--apply"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.contains("Dry run: nothing is written"), "{out}");
    assert!(
        out.contains(&format!(
            "- fresh: create `.github/dependabot.yml`: cargo /, github-actions /, npm /app on `{BRANCH}`"
        )),
        "{out}"
    );
    assert!(
        out.contains(&format!(
            "- short: append to `.github/dependabot.yaml`: cargo / on `{BRANCH}`"
        )),
        "{out}"
    );
    assert!(!dependabot_section(&out).contains("- fine:"), "{out}");
    assert!(out.contains("### Labels (plan only)"), "{out}");
    assert!(!out.contains("- fine: bug"), "{out}");
    assert!(out.contains("- fresh: bug missing"), "{out}");
    assert!(!out.contains("; draft pull request"), "{out}");
}

#[test]
fn the_write_flag_opens_one_draft_pull_request_per_drifting_repository() {
    let api = api_with(&estate());
    let writer = Recorder::default();
    let (code, out, err) = go(&api, &writer, &["--apply", "--open-prs"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(
        out.contains("; draft pull request https://example.test/fresh/pull/1"),
        "{out}"
    );
    let calls = writer.calls.borrow();
    let names: Vec<&str> = calls.iter().map(|(call, _)| call.as_str()).collect();
    assert_eq!(
        names,
        ["create_branch", "put_file", "open_draft_pr"].repeat(2)
    );
    let (_, fresh) = &calls[0];
    assert_eq!(
        fresh.content,
        concat!(
            "version: 2\nupdates:\n",
            "  - package-ecosystem: cargo\n    directory: /\n    schedule:\n      interval: weekly\n    cooldown:\n      default-days: 7\n",
            "  - package-ecosystem: github-actions\n    directory: /\n    schedule:\n      interval: weekly\n    cooldown:\n      default-days: 7\n",
            "  - package-ecosystem: npm\n    directory: /app\n    schedule:\n      interval: weekly\n    cooldown:\n      default-days: 7\n",
        )
    );
    assert_eq!(fresh.existing_sha, None);
    let (_, short) = &calls[3];
    assert_eq!(short.existing_sha.as_deref(), Some("a".repeat(40).as_str()));
    assert!(short.content.starts_with(TIDY), "{}", short.content);
    assert!(short.content.contains("package-ecosystem: cargo"));
}

#[test]
fn a_branch_is_never_the_default_branch_and_always_carries_the_prefix() {
    let api = api_with(&estate());
    let writer = Recorder::default();
    go(&api, &writer, &["--apply", "--open-prs"]);
    let calls = writer.calls.borrow();
    assert!(!calls.is_empty());
    for (_, change) in calls.iter() {
        assert_eq!(change.base, "main");
        assert_ne!(change.branch, change.base);
        assert_eq!(change.branch, BRANCH);
        assert!(change.branch.starts_with(BRANCH_PREFIX));
        assert_eq!(change.base_sha, "b".repeat(40));
        assert_eq!(change.owner, OWNER);
    }
}

#[test]
fn a_repository_outside_the_report_is_refused_before_any_write() {
    let api = api_with(&estate());
    let writer = Recorder::default();
    let (code, out, err) = go(
        &api,
        &writer,
        &[
            "--apply",
            "--open-prs",
            "--repo",
            "fresh",
            "--repo",
            "stranger",
        ],
    );
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(
        err.contains("stranger is not one of fixture-owner's repositories"),
        "{err}"
    );
    assert!(writer.calls.borrow().is_empty());
}

#[test]
fn repo_limits_the_plan_to_the_named_repositories() {
    let api = api_with(&estate());
    let writer = Recorder::default();
    let (code, out, _) = go(&api, &writer, &["--apply", "--open-prs", "--repo", "short"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("- short:") && !out.contains("- fresh:"),
        "{out}"
    );
    assert_eq!(writer.calls.borrow().len(), 3);
}

#[test]
fn the_write_flag_needs_apply_and_apply_alone_needs_no_write_flag() {
    let api = api_with(&estate());
    let (code, _, err) = go(&api, &NoWrites, &["--open-prs"]);
    assert_eq!(code, 2);
    assert!(err.contains("--apply"), "{err}");
    let (code, _, err) = go(&api, &NoWrites, &["--repo", "fresh"]);
    assert_eq!(code, 2);
    assert!(err.contains("--apply"), "{err}");
}

/// Answers each path once from `api`, then with `later` instead: a login or a file that
/// changes or goes missing between the report and the plan.
struct Later {
    api: FakeApi,
    seen: std::cell::RefCell<Vec<String>>,
    later: (&'static str, Result<Response, String>),
}

impl Api for Later {
    fn get(&self, path: &str, raw: bool) -> Result<Response, String> {
        if path == self.later.0 && self.seen.borrow().iter().any(|seen| seen == path) {
            return self.later.1.clone();
        }
        self.seen.borrow_mut().push(path.to_owned());
        self.api.get(path, raw)
    }
}

fn later(api: FakeApi, path: &'static str, answer: Result<Response, String>) -> Later {
    Later {
        api,
        seen: std::cell::RefCell::default(),
        later: (path, answer),
    }
}

fn login(name: &str) -> Result<Response, String> {
    Ok(Response {
        status: 200,
        next: None,
        body: json!({ "login": name }).to_string(),
    })
}

#[test]
fn writes_go_only_to_the_signed_in_accounts_repositories() {
    for answer in [login("someone-else"), Err("offline".to_owned())] {
        let api = later(api_with(&estate()), "user", answer);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(
            Args::try_parse_from(["drift-report", OWNER, "--apply", "--open-prs"]),
            &api,
            &NoWrites,
            DATE,
            &mut out,
            &mut err,
        );
        assert_eq!((code, out.as_slice()), (2, b"".as_slice()));
        assert!(
            String::from_utf8(err)
                .expect("utf-8")
                .contains("signed-in account")
        );
    }
}

#[test]
fn a_file_that_vanishes_after_the_report_fails_that_repository() {
    let path = "repos/fixture-owner/short/contents/.github/dependabot.yaml?ref=main";
    let api = later(api_with(&estate()), path, Err("gone".to_owned()));
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(
        Args::try_parse_from(["drift-report", OWNER, "--apply"]),
        &api,
        &NoWrites,
        DATE,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 3);
    assert!(
        String::from_utf8(err)
            .expect("utf-8")
            .contains("short: gone")
    );
}

#[test]
fn a_failed_write_is_reported_and_the_next_repository_still_runs() {
    let api = api_with(&estate());
    for stage in ["create_branch", "put_file", "open_draft_pr"] {
        let writer = Recorder {
            fail_on: Some(stage),
            ..Recorder::default()
        };
        let (code, _, err) = go(&api, &writer, &["--apply", "--open-prs"]);
        assert_eq!(code, 3, "{stage}");
        assert!(err.contains(&format!("fresh: {stage} refused")), "{err}");
        assert!(err.contains(&format!("short: {stage} refused")), "{err}");
    }
}

#[test]
fn a_dependabot_file_it_cannot_extend_is_left_for_a_person() {
    let cases = [
        "version: 2\nupdates:\n  - package-ecosystem: github-actions\nregistries: {}\n",
        "version: 2\nupdates:\n- package-ecosystem: github-actions\n",
        "version: 2\nupdates:\n    - package-ecosystem: github-actions\n",
        "version: 2\n",
    ];
    for body in cases {
        let api = api_with(&[Repo {
            name: "odd",
            paths: &["Cargo.toml"],
            dependabot: Some((".github/dependabot.yml", body)),
        }]);
        let (code, out, _) = go(&api, &NoWrites, &["--apply", "--open-prs"]);
        assert_eq!(code, 0, "{body}");
        assert!(
            out.contains(
                "- odd: skipped, its Dependabot file does not end with the standard updates list"
            ),
            "{out}"
        );
    }
}

#[test]
fn a_commented_updates_line_still_takes_entries() {
    let body =
        "# Dependabot\nversion: 2\nupdates:  # the list\n  - package-ecosystem: github-actions\n\n";
    let api = api_with(&[Repo {
        name: "chatty",
        paths: &["Cargo.toml"],
        dependabot: Some((".github/dependabot.yml", body)),
    }]);
    let writer = Recorder::default();
    go(&api, &writer, &["--apply", "--open-prs"]);
    let calls = writer.calls.borrow();
    assert!(calls[0].1.content.starts_with(body));
}

#[test]
fn nothing_to_add_and_empty_repositories_are_skipped() {
    let mut api = api_with(&[
        Repo {
            name: "bare",
            paths: &["README.md"],
            dependabot: None,
        },
        Repo {
            name: "void",
            paths: &[],
            dependabot: None,
        },
    ]);
    api.set(
        &format!("repos/{OWNER}/void/git/trees/main?recursive=1"),
        409,
        &json!({}),
    );
    let (code, out, _) = go(&api, &NoWrites, &["--apply", "--open-prs"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("- bare: skipped, no ecosystem to add"),
        "{out}"
    );
    assert!(out.contains("- void: skipped, empty repository"), "{out}");
}

#[test]
fn an_existing_branch_is_skipped_and_an_unreadable_one_fails_the_run() {
    let mut api = api_with(&estate());
    api.set(
        &format!("repos/{OWNER}/fresh/git/ref/heads/{BRANCH}"),
        200,
        &json!({}),
    );
    api.set(
        &format!("repos/{OWNER}/short/git/ref/heads/{BRANCH}"),
        500,
        &json!({}),
    );
    let writer = Recorder::default();
    let (code, out, err) = go(&api, &writer, &["--apply", "--open-prs"]);
    assert_eq!(code, 3);
    assert!(
        out.contains(&format!("- fresh: skipped, branch {BRANCH} already exists")),
        "{out}"
    );
    assert!(err.contains("short: GET repos/fixture-owner/short/git/ref/heads/ryan/drift-apply-dependabot-2026-12-04: HTTP 500"), "{err}");
    assert!(writer.calls.borrow().is_empty());
}

#[test]
fn a_repository_that_cannot_be_read_is_not_planned() {
    let mut api = api_with(&estate());
    api.set(
        &format!("repos/{OWNER}/short/git/trees/main?recursive=1"),
        500,
        &json!({}),
    );
    api.responses.remove(&format!("repos/{OWNER}/fresh"));
    let (code, out, err) = go(&api, &NoWrites, &["--apply"]);
    assert_eq!(code, 3);
    assert!(!dependabot_section(&out).contains("- short:"), "{out}");
    assert!(
        err.contains("fresh: no fixture for repos/fixture-owner/fresh"),
        "{err}"
    );
}

#[test]
fn apply_leaves_label_and_other_settings_endpoints_unrequested() {
    // A path with no fixture is an error, so a settings call would fail the run.
    let api = api_with(&estate());
    let (code, out, err) = go(&api, &NoWrites, &["--apply"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(out.contains("never changes them"), "{out}");
}

#[test]
fn the_json_file_is_still_written_under_apply() {
    let api = api_with(&estate());
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("apply.json");
    let (code, _, _) = go(
        &api,
        &NoWrites,
        &["--apply", "--json", file.to_str().expect("utf-8")],
    );
    assert_eq!(code, 0);
    assert!(
        std::fs::read_to_string(&file)
            .expect("written")
            .contains("\"fresh\"")
    );
    std::fs::remove_file(&file).expect("clean up");
}

#[test]
fn civil_date_converts_epoch_seconds() {
    for (seconds, date) in [
        (3661, "1970-01-01"),
        (951_872_461, "2000-03-01"),
        (1_709_168_461, "2024-02-29"),
        (1_796_346_061, "2026-12-04"),
        (4_102_362_061, "2099-12-31"),
    ] {
        assert_eq!(civil_date(seconds), date);
    }
}

#[test]
fn a_clean_estate_has_an_empty_dependabot_plan() {
    let api = api_with(&estate()[2..]);
    let (code, out, _) = go(&api, &NoWrites, &["--apply", "--open-prs"]);
    assert_eq!(code, 0);
    assert!(
        out.contains("No repository needs a Dependabot change."),
        "{out}"
    );
}
