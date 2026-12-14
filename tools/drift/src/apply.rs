//! `--apply`: plans the Dependabot file each drifting repository needs and, with
//! `--open-prs`, opens one draft pull request per repository for it.
//!
//! Labels are not applied: the standard keeps them as repository labels read through
//! the API, not as a file a workflow syncs, so the plan lists their drift and nothing
//! more. The only writes are a branch, one file on it and a draft pull request, each
//! through [`Writer`], which names no other endpoint.

use crate::api::{Api, GhCli, get_json, get_raw, json};
use crate::{
    DEPENDABOT_PATHS, RepoReport, Report, Status, Tree, configured_ecosystems, contents, covered,
    needed, strip_comment, text, tree,
};
use serde_json::json;
use std::collections::BTreeSet;
use std::io::Write;

/// The branch this tool creates. Branches from older runs began with this and a date.
pub const BRANCH: &str = "ryan/drift-apply-dependabot";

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

/// A fixed length, so it never passes GitHub's title limit; the pairs go in the body.
const TITLE: &str = "Add missing Dependabot entries";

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
            "message": TITLE,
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
            "title": TITLE,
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
#[must_use]
pub fn base64(bytes: &[u8]) -> String {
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

fn entry((ecosystem, directory): &(&str, String), eol: &str) -> String {
    format!(
        "  - package-ecosystem: {ecosystem}\n    directory: \"{directory}\"\n    schedule:\n      interval: weekly\n    cooldown:\n      default-days: 7\n"
    )
    .replace('\n', eol)
}

/// A manifest directory this tool writes into YAML, a commit message and a pull request:
/// ASCII letters, digits and `. _ - /`, no leading `-` or `..` in a part, a bounded length.
fn safe_directory(directory: &str) -> bool {
    directory.len() <= 100
        && directory
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
        && directory
            .split('/')
            .all(|part| !part.starts_with('-') && !part.contains(".."))
}

/// Replaces what would act on a terminal, so a name from a repository cannot.
pub(crate) fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || crate::binaries::is_format(c) {
                '?'
            } else {
                c
            }
        })
        .collect()
}

/// The line ending to append with, when entries can be appended in the standard's layout:
/// plain block style, one document, one line ending throughout, no tabs, `updates:` the
/// last top-level key and holding at least one `  - package-ecosystem: <word>` entry.
fn appendable(config: &str) -> Option<&'static str> {
    let (crlf, lf) = (config.matches("\r\n").count(), config.matches('\n').count());
    if config.contains('\t') || config.matches('\r').count() != crlf || (crlf > 0 && crlf != lf) {
        return None;
    }
    let lines: Vec<&str> = config.lines().collect();
    let last = lines
        .iter()
        .rposition(|line| !line.trim().is_empty() && !line.starts_with([' ', '#']))?;
    if strip_comment(lines[last]).trim_end() != "updates:" {
        return None;
    }
    let mut seen = false;
    for line in &lines[..last] {
        if line.starts_with("...") || (seen && line.starts_with("---")) {
            return None;
        }
        seen |= !line.trim().is_empty() && !line.starts_with('#');
    }
    let mut entries = 0;
    for line in &lines[last + 1..] {
        if let Some(word) = line.strip_prefix("  - package-ecosystem: ") {
            let word = strip_comment(word).trim_end();
            if word.is_empty() || !word.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
                return None;
            }
            entries += 1;
        } else if !line.trim().is_empty()
            && !line.trim_start().starts_with('#')
            && (entries == 0 || !line.starts_with("    "))
        {
            return None;
        }
    }
    (entries > 0).then_some(if crlf > 0 { "\r\n" } else { "\n" })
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
    if let Some((_, directory)) = missing.iter().find(|(_, d)| !safe_directory(d)) {
        return Err(format!(
            "the manifest directory `{}` has a name this tool does not write; edit by hand",
            printable(directory)
        ));
    }
    let mut head = "version: 2\nupdates:".to_owned();
    let mut eol = "\n";
    if let Some(config) = existing {
        eol = appendable(config).ok_or_else(|| {
            "its Dependabot file does not end with the standard updates list; edit it by hand"
                .to_owned()
        })?;
        head = config.trim_end().to_owned();
    }
    let entries: String = missing.iter().map(|m| entry(m, eol)).collect();
    let content = format!("{head}{eol}{entries}");
    let adds = missing
        .iter()
        .map(|(ecosystem, directory)| format!("{ecosystem} {directory}"))
        .collect();
    Ok((content, adds))
}

fn plan_dependabot(api: &dyn Api, owner: &str, name: &str) -> Result<Plan, String> {
    let base = text(&get_json(api, &format!("repos/{owner}/{name}"))?["default_branch"]);
    let Some(files) = tree(api, owner, name, &base)? else {
        return Ok(Plan::Skip("empty repository".to_owned()));
    };
    let path = DEPENDABOT_PATHS
        .into_iter()
        .find(|path| files.contains_key(*path));
    let existing = path
        .map(|path| get_raw(api, &contents(owner, name, path, &base)))
        .transpose()?;
    let (content, adds) = match new_config(&files, existing.as_deref()) {
        Ok(found) => found,
        Err(reason) => return Ok(Plan::Skip(reason)),
    };
    if let Some(skip) = earlier_run(api, owner, name)? {
        return Ok(Plan::Skip(skip));
    }
    let head = get_json(api, &format!("repos/{owner}/{name}/branches/{base}"))?;
    Ok(Plan::Change(Box::new(Change {
        owner: owner.to_owned(),
        repo: name.to_owned(),
        base,
        base_sha: text(&head["commit"]["sha"]),
        branch: BRANCH.to_owned(),
        path: path.unwrap_or(DEPENDABOT_PATHS[0]).to_owned(),
        content,
        existing_sha: path.and_then(|path| files.get(path).map(|blob| blob.sha.clone())),
        adds,
    })))
}

/// A branch from any earlier run: skip when it has an open pull request, fail when it
/// has none (a write that stopped part way).
fn earlier_run(api: &dyn Api, owner: &str, name: &str) -> Result<Option<String>, String> {
    let path = format!("repos/{owner}/{name}/git/matching-refs/heads/{BRANCH}");
    let refs = get_json(api, &path)?;
    let mut stranded = None;
    for found in refs.as_array().into_iter().flatten() {
        let branch = text(&found["ref"])
            .trim_start_matches("refs/heads/")
            .to_owned();
        let pulls = format!("repos/{owner}/{name}/pulls?state=open&head={owner}:{branch}");
        let open = get_json(api, &pulls)?;
        if open.as_array().is_some_and(|open| !open.is_empty()) {
            return Ok(Some(format!(
                "branch {branch} already has an open pull request"
            )));
        }
        stranded.get_or_insert(branch);
    }
    stranded.map_or(Ok(None), |branch| {
        Err(format!(
            "stranded branch, no PR: {branch} exists with no open pull request; delete it or open the pull request by hand"
        ))
    })
}

/// What `--apply` was asked for.
pub struct Options<'a> {
    pub open_prs: bool,
    /// Repositories to limit it to; each must be in the report.
    pub only: &'a [String],
}

/// The plan's line for one repository, after opening its pull request when asked.
fn plan_line(
    api: &dyn Api,
    writer: &dyn Writer,
    (owner, name): (&str, &str),
    options: &Options,
) -> Result<String, String> {
    let change = match plan_dependabot(api, owner, name)? {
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

/// Names the first repository in `only` that is not in `report`, if any.
pub(crate) fn unknown_repo(report: &Report, only: &[String]) -> Option<String> {
    let owner = &report.owner;
    let names: BTreeSet<&str> = report
        .repositories
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    only.iter()
        .find(|name| !names.contains(name.as_str()))
        .map(|unknown| format!("{unknown} is not one of {owner}'s repositories in the report"))
}

/// Why the run must not start, if it must not: a repository outside the report, or a
/// write run for an account other than the signed-in one.
fn refusal(api: &dyn Api, report: &Report, options: &Options) -> Option<String> {
    if let Some(reason) = unknown_repo(report, options.only) {
        return Some(reason);
    }
    (options.open_prs && !signed_in_as(api, &report.owner))
        .then(|| "--open-prs writes only to the signed-in account's own repositories".to_owned())
}

fn print_header(out: &mut dyn Write, owner: &str, open_prs: bool) {
    let _ = writeln!(
        out,
        "## Drift apply plan for {owner}\n\n{}\n\n### Dependabot\n",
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
            let _ = writeln!(out, "- {}: {}", repo.name, printable(detail));
        }
    }
}

/// The repositories whose Dependabot status is drift, and whether any other could not
/// be read, each named on `err`.
fn split_unreadable<'a>(
    chosen: &[&'a RepoReport],
    err: &mut dyn Write,
) -> (Vec<&'a RepoReport>, bool) {
    let mut drifting = Vec::new();
    let mut unread = false;
    for repo in chosen {
        match &repo.items[1] {
            Status::Drift(_) => drifting.push(*repo),
            Status::Unreadable(detail) => {
                unread = true;
                let _ = writeln!(
                    err,
                    "drift-report: {}: Dependabot not read: {}",
                    repo.name,
                    printable(detail)
                );
            }
            _ => {}
        }
    }
    (drifting, unread)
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
    let (drifting, mut failed) = split_unreadable(&chosen, err);
    if drifting.is_empty() {
        let _ = writeln!(out, "No repository needs a Dependabot change.");
    }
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
