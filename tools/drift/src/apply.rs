//! `--apply`: plans the Dependabot file each drifting repository needs and, with
//! `--open-prs`, opens one draft pull request per repository for it.
//!
//! Labels are not applied: the standard keeps them as repository labels read through
//! the API, not as a file a workflow syncs, so the plan lists their drift and nothing
//! more. The only writes are a branch, one file on it and a draft pull request, each
//! through [`Writer`], which names no other endpoint.

use crate::api::{Api, GhCli, get_json, get_raw, json};
use crate::{
    RepoReport, Report, Status, Tree, configured_ecosystems, contents, covered, needed,
    strip_comment, text, tree,
};
use serde_json::json;
use std::collections::BTreeSet;
use std::io::Write;

/// Every branch this tool creates starts with this, then what it changes and the date.
pub const BRANCH_PREFIX: &str = "ryan/drift-apply-";
const PATHS: [&str; 2] = [".github/dependabot.yml", ".github/dependabot.yaml"];

/// One file change in one repository, with the branch that carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub owner: String,
    pub repo: String,
    /// The default branch: the pull request's base and where the branch starts.
    pub base: String,
    pub base_sha: String,
    pub branch: String,
    pub path: String,
    pub content: String,
    /// The existing file's blob SHA, when the change replaces a file.
    pub existing_sha: Option<String>,
    /// What the change adds, as `ecosystem directory` pairs.
    pub adds: Vec<String>,
}

/// The writes `--apply` may make, and no others.
pub trait Writer {
    /// Creates `change.branch` at `change.base_sha`.
    ///
    /// # Errors
    ///
    /// Fails when the request fails.
    fn create_branch(&self, change: &Change) -> Result<(), String>;
    /// Commits `change.content` to `change.path` on `change.branch`.
    ///
    /// # Errors
    ///
    /// Fails when the request fails.
    fn put_file(&self, change: &Change) -> Result<(), String>;
    /// Opens a draft pull request from `change.branch` into `change.base` and returns its URL.
    ///
    /// # Errors
    ///
    /// Fails when the request fails or the answer has no URL.
    fn open_draft_pr(&self, change: &Change) -> Result<String, String>;
}

fn title(change: &Change) -> String {
    format!("Add Dependabot entries for {}", change.adds.join(", "))
}

impl Writer for GhCli {
    fn create_branch(&self, change: &Change) -> Result<(), String> {
        let path = format!("repos/{}/{}/git/refs", change.owner, change.repo);
        let body =
            json!({ "ref": format!("refs/heads/{}", change.branch), "sha": change.base_sha });
        self.send("POST", &path, &body).map(drop)
    }

    fn put_file(&self, change: &Change) -> Result<(), String> {
        let path = format!(
            "repos/{}/{}/contents/{}",
            change.owner, change.repo, change.path
        );
        let mut body = json!({
            "message": title(change),
            "content": base64(change.content.as_bytes()),
            "branch": change.branch,
        });
        if let Some(sha) = &change.existing_sha {
            body["sha"] = json!(sha);
        }
        self.send("PUT", &path, &body).map(drop)
    }

    fn open_draft_pr(&self, change: &Change) -> Result<String, String> {
        let path = format!("repos/{}/{}/pulls", change.owner, change.repo);
        let body = json!({
            "title": title(change),
            "head": change.branch,
            "base": change.base,
            "draft": true,
            "body": format!(
                "The drift report found ecosystems in this repository with no Dependabot entry. This adds one for each ({}), weekly with a 7 day cooldown, the standard in {}/.github.",
                change.adds.join(", "),
                change.owner
            ),
        });
        let sent = self.send("POST", &path, &body)?;
        json(&sent.body, &path)?["html_url"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("POST {path}: no html_url in the answer"))
    }
}

/// RFC 4648 base64, which the contents API takes.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |n, (i, byte)| n | (u32::from(*byte) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// The date as `YYYY-MM-DD` (UTC) for a count of seconds since the Unix epoch.
#[must_use]
pub fn civil_date(seconds: u64) -> String {
    let z = seconds / 86_400 + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn entry((ecosystem, directory): &(&str, String)) -> String {
    format!(
        "  - package-ecosystem: {ecosystem}\n    directory: {directory}\n    schedule:\n      interval: weekly\n    cooldown:\n      default-days: 7\n"
    )
}

/// Whether entries can be appended in the standard's layout: the `updates:` list is the
/// last top-level key and every entry already starts `  - package-ecosystem:`.
fn appendable(config: &str) -> bool {
    let last = config
        .lines()
        .rfind(|line| !line.trim().is_empty() && !line.starts_with([' ', '\t', '#']));
    last.is_some_and(|line| strip_comment(line).trim_end() == "updates:")
        && config
            .lines()
            .filter(|line| line.contains("package-ecosystem:"))
            .all(|line| line.starts_with("  - package-ecosystem:"))
}

enum Plan {
    Change(Box<Change>),
    Skip(String),
}

/// The Dependabot file's new content and what it adds, or why it cannot be made.
fn new_config(files: &Tree, existing: Option<&str>) -> Result<(String, Vec<String>), String> {
    let configured = existing.map(configured_ecosystems);
    let missing: Vec<_> = needed(files)
        .into_iter()
        .filter(|(ecosystem, _)| {
            !configured
                .as_ref()
                .is_some_and(|configured| covered(ecosystem, configured))
        })
        .collect();
    if missing.is_empty() {
        return Err("no ecosystem to add".to_owned());
    }
    let entries: String = missing.iter().map(entry).collect();
    let content = match existing {
        None => format!("version: 2\nupdates:\n{entries}"),
        Some(config) if appendable(config) => {
            let newline = if config.ends_with('\n') { "" } else { "\n" };
            format!("{config}{newline}{entries}")
        }
        Some(_) => {
            return Err(
                "its Dependabot file does not end with the standard updates list; edit it by hand"
                    .to_owned(),
            );
        }
    };
    let adds = missing
        .iter()
        .map(|(ecosystem, directory)| format!("{ecosystem} {directory}"))
        .collect();
    Ok((content, adds))
}

fn plan_dependabot(api: &dyn Api, owner: &str, name: &str, date: &str) -> Result<Plan, String> {
    let base = text(&get_json(api, &format!("repos/{owner}/{name}"))?["default_branch"]);
    let Some(files) = tree(api, owner, name, &base)? else {
        return Ok(Plan::Skip("empty repository".to_owned()));
    };
    let path = PATHS.into_iter().find(|path| files.contains_key(*path));
    let existing = path
        .map(|path| get_raw(api, &contents(owner, name, path, &base)))
        .transpose()?;
    let (content, adds) = match new_config(&files, existing.as_deref()) {
        Ok(found) => found,
        Err(reason) => return Ok(Plan::Skip(reason)),
    };
    let branch = format!("{BRANCH_PREFIX}dependabot-{date}");
    let ref_path = format!("repos/{owner}/{name}/git/ref/heads/{branch}");
    match api.get(&ref_path, false)?.status {
        404 => {}
        200 => return Ok(Plan::Skip(format!("branch {branch} already exists"))),
        status => return Err(format!("GET {ref_path}: HTTP {status}")),
    }
    let head = get_json(api, &format!("repos/{owner}/{name}/branches/{base}"))?;
    Ok(Plan::Change(Box::new(Change {
        owner: owner.to_owned(),
        repo: name.to_owned(),
        base,
        base_sha: text(&head["commit"]["sha"]),
        branch,
        path: path.unwrap_or(PATHS[0]).to_owned(),
        content,
        existing_sha: path.and_then(|path| files.get(path).map(|blob| blob.sha.clone())),
        adds,
    })))
}

/// What `--apply` was asked for.
pub struct Options<'a> {
    pub open_prs: bool,
    /// Repositories to limit it to; each must be in the report.
    pub only: &'a [String],
    pub date: &'a str,
}

/// The plan's line for one repository, after opening its pull request when asked.
fn plan_line(
    api: &dyn Api,
    writer: &dyn Writer,
    (owner, name): (&str, &str),
    options: &Options,
) -> Result<String, String> {
    let change = match plan_dependabot(api, owner, name, options.date)? {
        Plan::Skip(reason) => return Ok(format!("skipped, {reason}")),
        Plan::Change(change) => change,
    };
    let what = format!(
        "{} `{}`: {} on `{}`",
        if change.existing_sha.is_some() {
            "append to"
        } else {
            "create"
        },
        change.path,
        change.adds.join(", "),
        change.branch
    );
    if !options.open_prs {
        return Ok(what);
    }
    writer.create_branch(&change)?;
    writer.put_file(&change)?;
    Ok(format!(
        "{what}; draft pull request {}",
        writer.open_draft_pr(&change)?
    ))
}

/// Whether the signed-in login is `owner`; one that cannot be read is not.
fn signed_in_as(api: &dyn Api, owner: &str) -> bool {
    get_json(api, "user").is_ok_and(|user| text(&user["login"]).eq_ignore_ascii_case(owner))
}

/// Why the run must not start, if it must not: a repository outside the report, or a
/// write run for an account other than the signed-in one.
fn refusal(api: &dyn Api, report: &Report, options: &Options) -> Option<String> {
    let owner = &report.owner;
    let names: BTreeSet<&str> = report
        .repositories
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    if let Some(unknown) = options
        .only
        .iter()
        .find(|name| !names.contains(name.as_str()))
    {
        return Some(format!(
            "{unknown} is not one of {owner}'s repositories in the report"
        ));
    }
    (options.open_prs && !signed_in_as(api, owner))
        .then(|| "--open-prs writes only to the signed-in account's own repositories".to_owned())
}

fn print_header(out: &mut dyn Write, owner: &str, open_prs: bool) {
    let _ = writeln!(
        out,
        "## Drift apply plan for {owner}
"
    );
    let _ = writeln!(
        out,
        "{}

### Dependabot
",
        if open_prs {
            "Opening one draft pull request per repository."
        } else {
            "Dry run: nothing is written. Add `--open-prs` to push a branch and open one draft pull request per repository."
        }
    );
}

/// The label drift, listed and never applied.
fn print_labels(out: &mut dyn Write, repos: &[&RepoReport]) {
    let _ = writeln!(
        out,
        "
### Labels (plan only)

Labels are repository settings read through the API, not a file a workflow syncs, so `--apply` never changes them. To bring a repository in line, set these by hand:
"
    );
    for repo in repos {
        if let Status::Drift(detail) = &repo.items[0] {
            let _ = writeln!(out, "- {}: {detail}", repo.name);
        }
    }
}

/// Prints the plan for `report` and, with `open_prs`, carries it out. Returns the exit
/// code: 0 done, 2 for a usage error or a login that is not the owner, 3 when a
/// repository could not be planned or opened.
pub fn run(
    api: &dyn Api,
    writer: &dyn Writer,
    report: &Report,
    options: &Options,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    if let Some(reason) = refusal(api, report, options) {
        let _ = writeln!(err, "drift-report: {reason}");
        return 2;
    }
    let owner = &report.owner;
    print_header(out, owner, options.open_prs);
    let chosen: Vec<_> = report
        .repositories
        .iter()
        .filter(|repo| options.only.is_empty() || options.only.contains(&repo.name))
        .collect();
    let drifting: Vec<_> = chosen
        .iter()
        .filter(|repo| matches!(repo.items[1], Status::Drift(_)))
        .collect();
    if drifting.is_empty() {
        let _ = writeln!(out, "No repository needs a Dependabot change.");
    }
    let mut failed = false;
    for repo in drifting {
        match plan_line(api, writer, (owner, &repo.name), options) {
            Ok(line) => {
                let _ = writeln!(out, "- {}: {line}", repo.name);
            }
            Err(error) => {
                failed = true;
                let _ = writeln!(err, "drift-report: {}: {error}", repo.name);
            }
        }
    }
    print_labels(out, &chosen);
    u8::from(failed) * 3
}
