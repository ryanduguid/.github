mod common;

use common::{FakeApi, NoWrites, OWNER, Recorder};
use drift_report::api::{Api, Response};
use drift_report::apply::{BRANCH_PREFIX, base64, civil_date};
use drift_report::report::{Args, Parser, run};
use serde_json::{Value, json};

const DATE: &str = "2026-12-04";
const BRANCH: &str = "ryan/drift-apply-dependabot-2026-12-04";
const PREFIX: &str = "ryan/drift-apply-dependabot-";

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
        api.set(
            &format!("{base}/git/matching-refs/heads/{PREFIX}"),
            200,
            &json!([]),
        );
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
            "  - package-ecosystem: cargo\n    directory: \"/\"\n    schedule:\n      interval: weekly\n    cooldown:\n      default-days: 7\n",
            "  - package-ecosystem: github-actions\n    directory: \"/\"\n    schedule:\n      interval: weekly\n    cooldown:\n      default-days: 7\n",
            "  - package-ecosystem: npm\n    directory: \"/app\"\n    schedule:\n      interval: weekly\n    cooldown:\n      default-days: 7\n",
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
        "version: 2\nupdates:\n  [{\"package-ecosystem\": \"npm\", \"directory\": \"/\"}]\n",
        "version: 2\nupdates:\n  - \"package-ecosystem\": npm\n",
        "version: 2\nupdates:\n  - package-ecosystem: &eco npm\n",
        "version: 2\nupdates:\n  - package-ecosystem: \"npm\"\n",
        "version: 2\nupdates:\n  - package-ecosystem: npm\n\tdirectory: /\n",
        "version: 2\r\nupdates:\n  - package-ecosystem: npm\n",
        "version: 2\rupdates:\n  - package-ecosystem: npm\n",
        "version: 2\nupdates:\n  - package-ecosystem: npm\n...\n",
        "a: 1\n---\nversion: 2\nupdates:\n  - package-ecosystem: npm\n",
        "version: 2\nupdates:\n",
        "version: 2\nupdates: []\n",
        "version: 2\nupdates: &list\n  - package-ecosystem: npm\n",
        "version: 2\nupdates:\n  - directory: /\n    package-ecosystem: npm\n",
        "version: 2\nupdates:\n  - package-ecosystem: npm\n  directory: /\n",
        "# only a comment\n",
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
    assert!(
        calls[0].1.content.starts_with(&format!(
            "{}\n  - package-ecosystem: cargo\n",
            body.trim_end()
        )),
        "{}",
        calls[0].1.content
    );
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
