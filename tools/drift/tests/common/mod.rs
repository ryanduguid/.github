//! A stand-in API that answers from recorded responses, trimmed to the fields the tool
//! reads. It makes no network call: a path without a fixture is a transport error.

#![allow(dead_code, reason = "each test crate uses a different part")]

use drift_report::api::{Api, Response};
use drift_report::apply::{Change, Writer};
use drift_report::report::{Args, Parser, run};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;

pub const OWNER: &str = "fixture-owner";

pub struct FakeApi {
    pub responses: BTreeMap<String, Response>,
}

impl Api for FakeApi {
    fn get(&self, path: &str, _raw: bool) -> Result<Response, String> {
        self.responses
            .get(path)
            .cloned()
            .ok_or_else(|| format!("no fixture for {path}"))
    }
}

impl FakeApi {
    /// The reference repository's responses plus those of the named scenario.
    pub fn load(scenario: &str) -> Self {
        let mut responses = BTreeMap::new();
        for name in ["reference", scenario] {
            let path = format!("{}/tests/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
            let text = std::fs::read_to_string(&path).expect("fixture exists");
            let entries: BTreeMap<String, Value> =
                serde_json::from_str(&text).expect("fixture is a JSON object");
            for (key, entry) in entries {
                responses.insert(key, response(&entry));
            }
        }
        Self { responses }
    }

    /// Replaces one path's response.
    pub fn set(&mut self, path: &str, status: u16, body: &Value) {
        self.responses.insert(
            path.to_owned(),
            response(&serde_json::json!({ "status": status, "body": body })),
        );
    }
}

fn response(entry: &Value) -> Response {
    let body = match &entry["body"] {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    Response {
        status: u16::try_from(entry["status"].as_u64().expect("status")).expect("u16 status"),
        next: entry["next"].as_str().map(str::to_owned),
        body,
    }
}

/// A writer for tests that must make no write: any call fails the test.
pub struct NoWrites;

impl Writer for NoWrites {
    fn create_branch(&self, _: &Change) -> Result<(), String> {
        panic!("create_branch called")
    }
    fn put_file(&self, _: &Change) -> Result<(), String> {
        panic!("put_file called")
    }
    fn open_draft_pr(&self, _: &Change) -> Result<String, String> {
        panic!("open_draft_pr called")
    }
}

/// A writer that records each call and fails the one named by `fail_on`.
#[derive(Default)]
pub struct Recorder {
    pub calls: RefCell<Vec<(String, Change)>>,
    pub fail_on: Option<&'static str>,
}

impl Recorder {
    fn record(&self, call: &'static str, change: &Change) -> Result<(), String> {
        self.calls
            .borrow_mut()
            .push((call.to_owned(), change.clone()));
        if self.fail_on == Some(call) {
            Err(format!("{call} refused"))
        } else {
            Ok(())
        }
    }
}

impl Writer for Recorder {
    fn create_branch(&self, change: &Change) -> Result<(), String> {
        self.record("create_branch", change)
    }
    fn put_file(&self, change: &Change) -> Result<(), String> {
        self.record("put_file", change)
    }
    fn open_draft_pr(&self, change: &Change) -> Result<String, String> {
        self.record("open_draft_pr", change)?;
        Ok(format!("https://example.test/{}/pull/1", change.repo))
    }
}

pub const DATE: &str = "2026-12-04";
pub const BRANCH: &str = "ryan/drift-apply-dependabot-2026-12-04";
pub const PREFIX: &str = "ryan/drift-apply-dependabot-";

/// One fixture repository: its manifests and its Dependabot file.
pub struct Repo {
    pub name: &'static str,
    pub paths: &'static [&'static str],
    pub dependabot: Option<(&'static str, &'static str)>,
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
pub fn api_with(repos: &[Repo]) -> FakeApi {
    let mut api = FakeApi::load("clean");
    api.set(
        "user/repos?affiliation=owner&per_page=100",
        200,
        &listing(repos),
    );
    for repo in repos {
        let base = format!("repos/{OWNER}/{}", repo.name);
        let mut paths = repo.paths.to_vec();
        paths.extend(repo.dependabot.map(|(path, _)| path));
        let answers = [
            ("", 200, json!({ "default_branch": "main" })),
            ("/labels?per_page=100", 200, labels(repo.name)),
            ("/git/trees/main?recursive=1", 200, blobs(&paths)),
            ("/rules/branches/main?per_page=100", 200, json!([])),
            (
                "/branches/main/protection",
                404,
                json!({ "message": "Branch not protected" }),
            ),
            (
                "/branches/main",
                200,
                json!({ "commit": { "sha": "b".repeat(40) } }),
            ),
        ];
        for (suffix, status, body) in answers {
            api.set(&format!("{base}{suffix}"), status, &body);
        }
        if let Some((path, body)) = repo.dependabot {
            api.set(
                &format!("{base}/contents/{path}?ref=main"),
                200,
                &json!(body),
            );
        }
        api.set(
            &format!("{base}/git/matching-refs/heads/{PREFIX}"),
            200,
            &json!([]),
        );
    }
    api
}

pub fn go(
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
pub fn dependabot_section(out: &str) -> &str {
    out.split("### Labels").next().expect("a section")
}

pub const TIDY: &str =
    "version: 2\nupdates:\n  - package-ecosystem: github-actions\n    directory: /\n";

pub fn estate() -> Vec<Repo> {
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
