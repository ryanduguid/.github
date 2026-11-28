//! A stand-in API that answers from recorded responses, trimmed to the fields the tool
//! reads. It makes no network call: a path without a fixture is a transport error.

#![allow(dead_code, reason = "each test crate uses a different part")]

use drift_report::api::{Api, Response};
use serde_json::Value;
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
