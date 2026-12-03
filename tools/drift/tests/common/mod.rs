//! A stand-in API that answers from recorded responses, trimmed to the fields the tool
//! reads. It makes no network call: a path without a fixture is a transport error.

#![allow(dead_code, reason = "each test crate uses a different part")]

use drift_report::api::{Api, Response};
use drift_report::apply::{Change, Writer};
use serde_json::Value;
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
