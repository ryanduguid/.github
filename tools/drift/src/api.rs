//! Access to the GitHub REST API through the `gh` CLI: GET through [`Api`], and the few
//! writes `--apply` makes through [`crate::apply::Writer`].

use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// One HTTP response: its status, the `rel="next"` page if there is one, and the body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub next: Option<String>,
    pub body: String,
}

/// A source of GET responses. GET is its only method, so nothing built on it can write.
pub trait Api {
    /// Sends a GET for `path`, relative to the API root; `raw` asks for a file's content.
    ///
    /// # Errors
    ///
    /// Fails when no HTTP response came back at all.
    fn get(&self, path: &str, raw: bool) -> Result<Response, String>;
}

/// The `gh` CLI, which authenticates with `GH_TOKEN`, `GITHUB_TOKEN` or its stored login.
pub struct GhCli {
    pub program: PathBuf,
}

impl Api for GhCli {
    fn get(&self, path: &str, raw: bool) -> Result<Response, String> {
        let mut command = Command::new(&self.program);
        command.args(["api", "--method", "GET", "--include"]);
        if raw {
            command.args(["--header", "Accept: application/vnd.github.raw"]);
        }
        self.finish(command.arg(path), "GET", path, None)
    }
}

impl GhCli {
    /// Sends `body` as JSON with `method`. Only [`crate::apply`] calls it.
    pub(crate) fn send(&self, method: &str, path: &str, body: &Value) -> Result<Response, String> {
        let mut command = Command::new(&self.program);
        command.args(["api", "--method", method, "--include", "--input", "-"]);
        let response = self.finish(command.arg(path), method, path, Some(body.to_string()))?;
        let reason = serde_json::from_str::<Value>(&response.body)
            .ok()
            .and_then(|sent| sent["message"].as_str().map(crate::apply::printable));
        success_for(response, method, path).map_err(|error| match reason {
            Some(reason) => format!("{error}: {reason}"),
            None => error,
        })
    }

    fn finish(
        &self,
        command: &mut Command,
        method: &str,
        path: &str,
        input: Option<String>,
    ) -> Result<Response, String> {
        let output = command
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
                    let _ = stdin.write_all(input.as_bytes());
                }
                child.wait_with_output()
            })
            .map_err(|error| format!("cannot run {}: {error}", self.program.display()))?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8(output.stdout)
            .map_err(|_| format!("{method} {path}: response is not valid UTF-8"))?;
        parse_included(&stdout).ok_or_else(|| format!("{method} {path}: {}", stderr.trim()))
    }
}

/// Splits `gh api --include` output into the status, the next page and the body.
#[must_use]
pub fn parse_included(text: &str) -> Option<Response> {
    let mut rest = text;
    let mut head = Vec::new();
    loop {
        let (line, tail) = rest.split_once('\n')?;
        rest = tail;
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            break;
        }
        head.push(line);
    }
    let status = head.first()?.split_whitespace().nth(1)?.parse().ok()?;
    let next = head
        .iter()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("link"))
        .and_then(|(_, value)| next_page(value));
    Some(Response {
        status,
        next,
        body: rest.to_owned(),
    })
}

/// The `rel="next"` target of a `Link` header, as a path relative to the API root.
fn next_page(link: &str) -> Option<String> {
    let part = link.split(',').find(|part| part.contains("rel=\"next\""))?;
    let url = part.split_once('<')?.1.split_once('>')?.0;
    Some(
        url.strip_prefix("https://api.github.com/")
            .unwrap_or(url)
            .to_owned(),
    )
}

/// The response's body, or an error naming the request and status when it is not a success.
///
/// # Errors
///
/// Fails on a status outside 200 to 299.
pub fn success(response: Response, path: &str) -> Result<Response, String> {
    success_for(response, "GET", path)
}

pub(crate) fn success_for(
    response: Response,
    method: &str,
    path: &str,
) -> Result<Response, String> {
    if (200..300).contains(&response.status) {
        Ok(response)
    } else {
        Err(format!("{method} {path}: HTTP {}", response.status))
    }
}

/// A JSON body.
///
/// # Errors
///
/// Fails when the body is not JSON.
pub fn json(body: &str, path: &str) -> Result<Value, String> {
    serde_json::from_str(body).map_err(|error| format!("GET {path}: {error}"))
}

/// One JSON document.
///
/// # Errors
///
/// Fails when the request fails, the status is not a success or the body is not JSON.
pub fn get_json(api: &dyn Api, path: &str) -> Result<Value, String> {
    json(&success(api.get(path, false)?, path)?.body, path)
}

/// A file's raw content.
///
/// # Errors
///
/// Fails when the request fails or the status is not a success.
pub fn get_raw(api: &dyn Api, path: &str) -> Result<String, String> {
    Ok(success(api.get(path, true)?, path)?.body)
}

/// Every item of a paginated list, following each `rel="next"` link.
///
/// # Errors
///
/// Fails when a page fails or is not a JSON array.
pub fn get_all(api: &dyn Api, path: &str) -> Result<Vec<Value>, String> {
    let mut items = Vec::new();
    let mut page = Some(path.to_owned());
    while let Some(current) = page {
        let response = success(api.get(&current, false)?, &current)?;
        let Value::Array(batch) = json(&response.body, &current)? else {
            return Err(format!("GET {current}: expected a JSON array"));
        };
        items.extend(batch);
        page = response.next;
    }
    Ok(items)
}
