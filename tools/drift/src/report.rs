//! The report as a Markdown table and as JSON, and the command line.

use crate::api::Api;
use crate::apply::{self, Writer};
use crate::labels;
use crate::{Report, Status, build};
pub use clap::Parser;
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::io::Write;
use std::path::PathBuf;

/// Each item's JSON key and column title, in the order of [`crate::RepoReport::items`].
pub const ITEMS: [(&str, &str); 9] = [
    ("labels", "Labels"),
    ("dependabot", "Dependabot"),
    ("attribution_caller", "Attribution caller"),
    ("commit_hook", "Commit hook"),
    ("required_check", "Required check"),
    ("declared_binaries", "Declared binaries"),
    ("immutable_releases", "Immutable releases"),
    ("push_protection", "Push protection"),
    ("branch_ruleset", "Branch ruleset"),
];

fn escape_cell(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() || crate::binaries::is_format(ch) => {
                let _ = write!(out, "\\u{{{:x}}}", ch as u32);
            }
            '&' => out.push_str("&amp;"),
            '\\' | '|' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '~' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn cell(status: &Status) -> String {
    match status {
        Status::Ok => "ok".to_owned(),
        Status::Accepted(detail) => format!("ok: {}", escape_cell(detail)),
        Status::Drift(detail) | Status::Unreadable(detail) => escape_cell(detail),
    }
}

/// The report as a Markdown section with one table row per repository.
#[must_use]
pub fn markdown(report: &Report) -> String {
    let drifting = report
        .repositories
        .iter()
        .filter(|repo| repo.drifts())
        .count();
    let mut out = format!(
        "## Drift from {}/.github\n\n{drifting} of {} repositories drift from the standard.\n\n",
        report.owner,
        report.repositories.len()
    );
    let titles: Vec<&str> = ITEMS.iter().map(|(_, title)| *title).collect();
    out += &format!("| Repository | {} |\n", titles.join(" | "));
    out += &format!("| --- |{}\n", " --- |".repeat(ITEMS.len()));
    for repo in &report.repositories {
        let cells: Vec<String> = repo.items.iter().map(cell).collect();
        out += &format!("| {} | {} |\n", repo.name, cells.join(" | "));
    }
    out
}

fn status_json(status: &Status) -> Value {
    match status {
        Status::Ok => json!({ "status": "ok" }),
        Status::Accepted(detail) => json!({ "status": "ok", "detail": detail }),
        Status::Drift(detail) => json!({ "status": "drift", "detail": detail }),
        Status::Unreadable(detail) => json!({ "status": "unreadable", "detail": detail }),
    }
}

/// The report as JSON.
#[must_use]
pub fn to_json(report: &Report) -> Value {
    let repositories: Vec<Value> = report
        .repositories
        .iter()
        .map(|repo| {
            let items: serde_json::Map<String, Value> = ITEMS
                .iter()
                .zip(&repo.items)
                .map(|((key, _), status)| ((*key).to_owned(), status_json(status)))
                .collect();
            json!({ "name": repo.name, "drift": repo.drifts(), "items": items })
        })
        .collect();
    let labels: Vec<&str> = report
        .standard
        .labels
        .iter()
        .map(|label| label.name.as_str())
        .collect();
    json!({
        "owner": report.owner,
        "standard": {
            "labels": labels,
            "attribution_caller": report.standard.caller,
            "commit_hook_blob": report.standard.hook,
        },
        "repositories": repositories,
    })
}

/// Report which of an owner's repositories drift from its .github standard.
/// It reads with GET requests; only `--apply --open-prs` writes, a branch, one file and a draft pull request.
#[derive(Parser)]
#[command(version)]
pub struct Args {
    /// The account whose repositories to check; its .github repository sets the standard.
    owner: String,
    /// Also write the report as JSON to this file.
    #[arg(long, value_name = "FILE")]
    json: Option<PathBuf>,
    /// Exit 1 when any repository drifts.
    #[arg(long)]
    fail_on_drift: bool,
    /// Print the plan to add the missing Dependabot entries to each drifting repository,
    /// and the label drift, which it never changes. A dry run: nothing is written.
    #[arg(long, conflicts_with = "fail_on_drift")]
    apply: bool,
    /// With `--apply`, push a branch and open one draft pull request per repository.
    #[arg(long, requires = "apply")]
    open_prs: bool,
    /// With `--apply`, preview the label diff for each repository without changing settings.
    #[arg(long, requires = "apply", conflicts_with = "open_prs")]
    labels: bool,
    /// With `--apply --labels`, read per-repository label overrides from this JSON file.
    #[arg(long, requires = "labels", value_name = "FILE")]
    label_overrides: Option<PathBuf>,
    /// With `--apply`, limit it to this repository, which must be in the report; repeatable.
    #[arg(long = "repo", requires = "apply", value_name = "NAME")]
    repos: Vec<String>,
}

/// Runs the parsed command line: 0 for a report, 1 for drift under `--fail-on-drift`, 2 for a
/// usage error and 3 when no report could be made. Under `--apply` it prints the plan
/// instead of the table, as [`apply::run`] describes.
pub fn run(
    parsed: Result<Args, clap::Error>,
    api: &dyn Api,
    writer: &dyn Writer,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    let args = match parsed {
        Ok(args) => args,
        Err(error) if error.use_stderr() => {
            let _ = write!(err, "{error}");
            return 2;
        }
        Err(error) => {
            let _ = write!(out, "{error}");
            return 0;
        }
    };
    let written = build(api, &args.owner).and_then(|report| {
        if let Some(path) = &args.json {
            let text = serde_json::to_string_pretty(&to_json(&report)).unwrap_or_default();
            std::fs::write(path, text + "\n")
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        Ok(report)
    });
    match written {
        Ok(report) if args.apply && args.labels => labels::run(
            api,
            &report,
            &args.repos,
            args.label_overrides.as_deref(),
            out,
            err,
        ),
        Ok(report) if args.apply => {
            let options = apply::Options {
                open_prs: args.open_prs,
                only: &args.repos,
            };
            apply::run(api, writer, &report, &options, out, err)
        }
        Ok(report) => {
            let _ = write!(out, "{}", markdown(&report));
            let drift = report.repositories.iter().any(crate::RepoReport::drifts);
            u8::from(args.fail_on_drift && drift)
        }
        Err(error) => {
            let _ = writeln!(err, "drift-report: {error}");
            3
        }
    }
}
