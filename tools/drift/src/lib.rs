//! Reports which of an owner's repositories drift from the standard its `.github`
//! repository sets: the labels the issue forms apply, a Dependabot entry for each
//! ecosystem in the tree, the attribution caller's pin, the commit-msg hook, the
//! required attribution check, declared binaries, immutable releases, push protection and
//! the default branch's deletion and force push blocks. It sends GET requests only,
//! except under `--apply --open-prs`, which [`apply`] confines to a branch, a file and a draft
//! pull request.

pub mod api;
pub mod apply;
pub mod binaries;
pub mod labels;
pub mod report;

use api::{Api, get_all, get_json, get_raw, json, success};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The commit-msg hook every repository copies from the reference.
pub const HOOK: &str = ".githooks/commit-msg";
/// The workflow that calls the shared attribution policy.
pub const CALLER: &str = ".github/workflows/no-ai-attribution.yml";
/// The reusable workflow the caller pins.
const CALLED: &str = "/attribution-policy.yml";
/// The status check the attribution caller reports, required on each default branch.
pub const REQUIRED_CHECK: &str = "Attribution policy";
/// The repository that sets the standard.
const REFERENCE: &str = ".github";

/// A label's name, colour and description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    pub color: String,
    pub description: String,
}

/// What every repository should match, read from the owner's `.github` repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standard {
    /// The labels the issue forms apply, as the reference repository defines them.
    pub labels: Vec<Label>,
    /// The caller's `uses:` value: the reusable workflow and its commit.
    pub caller: String,
    /// The hook's Git blob SHA.
    pub hook: String,
}

/// How one repository stands on one standard item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    /// Satisfied in a form other than the standard's, for the reason given.
    Accepted(String),
    Drift(String),
    Unreadable(String),
}

/// One repository's standing on each item, in the order of [`report::ITEMS`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoReport {
    pub name: String,
    pub items: [Status; 9],
}

impl RepoReport {
    #[must_use]
    pub fn drifts(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, Status::Drift(_)))
    }
}

/// How a Git tree blob entry is stored.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlobKind {
    Regular,
    Symlink,
    Other,
}

/// One blob in a repository's Git tree.
pub(crate) struct Blob {
    pub(crate) sha: String,
    pub(crate) kind: BlobKind,
}

/// A repository's files: each blob's path, Git SHA and blob kind.
pub(crate) type Tree = BTreeMap<String, Blob>;

fn blob_kind(mode: Option<&str>) -> BlobKind {
    match mode {
        Some("100644" | "100755") => BlobKind::Regular,
        Some("120000") => BlobKind::Symlink,
        _ => BlobKind::Other,
    }
}

pub(crate) fn tree(
    api: &dyn Api,
    owner: &str,
    repo: &str,
    branch: &str,
) -> Result<Option<Tree>, String> {
    let path = format!("repos/{owner}/{repo}/git/trees/{branch}?recursive=1");
    let response = api.get(&path, false)?;
    if response.status == 409 {
        return Ok(None);
    }
    let body = json(&success(response, &path)?.body, &path)?;
    if body["truncated"] == true {
        return Err("tree too large to list".to_owned());
    }
    let entries = body["tree"]
        .as_array()
        .ok_or_else(|| format!("GET {path}: expected a tree array"))?;
    Ok(Some(
        entries
            .iter()
            .filter(|entry| entry["type"] == "blob")
            .map(|entry| {
                (
                    text(&entry["path"]),
                    Blob {
                        sha: text(&entry["sha"]),
                        kind: blob_kind(entry["mode"].as_str()),
                    },
                )
            })
            .collect(),
    ))
}

pub(crate) fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

pub(crate) fn contents(owner: &str, repo: &str, path: &str, branch: &str) -> String {
    format!("repos/{owner}/{repo}/contents/{path}?ref={branch}")
}

fn blob_path(owner: &str, repo: &str, sha: &str) -> String {
    format!("repos/{owner}/{repo}/git/blobs/{sha}")
}

/// Reads the standard from the owner's `.github` repository.
///
/// # Errors
///
/// Fails when a request fails or the reference lacks the hook, the caller or a label
/// one of its issue forms applies.
pub fn load_standard(api: &dyn Api, owner: &str) -> Result<Standard, String> {
    let repo = get_json(api, &format!("repos/{owner}/{REFERENCE}"))?;
    let branch = text(&repo["default_branch"]);
    let files = tree(api, owner, REFERENCE, &branch)?.ok_or("the reference repository is empty")?;
    let hook = &files
        .get(HOOK)
        .ok_or(format!("the reference repository has no {HOOK}"))?
        .sha;
    let caller = get_raw(api, &contents(owner, REFERENCE, CALLER, &branch))?;
    let caller = uses(&caller).ok_or(format!(
        "{CALLER} in the reference calls no attribution policy"
    ))?;
    let defined = get_all(
        api,
        &format!("repos/{owner}/{REFERENCE}/labels?per_page=100"),
    )?;
    let mut names = BTreeSet::new();
    for path in files.keys().filter(|path| is_form(path)) {
        names.extend(form_labels(&get_raw(
            api,
            &contents(owner, REFERENCE, path, &branch),
        )?));
    }
    let labels = names
        .into_iter()
        .map(|name| {
            let found = defined.iter().find(|label| label["name"] == name.as_str());
            let found = found.ok_or(format!("the reference repository has no label {name}"))?;
            Ok(label(found))
        })
        .collect::<Result<_, String>>()?;
    Ok(Standard {
        labels,
        caller,
        hook: hook.clone(),
    })
}

pub(crate) fn label(value: &Value) -> Label {
    Label {
        name: text(&value["name"]),
        color: text(&value["color"]).to_ascii_lowercase(),
        description: text(&value["description"]),
    }
}

fn is_form(path: &str) -> bool {
    path.strip_prefix(".github/ISSUE_TEMPLATE/")
        .is_some_and(|name| {
            name != "config.yml" && (name.ends_with(".yml") || name.ends_with(".yaml"))
        })
}

/// The labels an issue form applies, from `labels: [a, b]` or a block list.
#[must_use]
pub fn form_labels(form: &str) -> Vec<String> {
    let mut lines = form.lines();
    let Some(rest) = lines.find_map(|line| line.strip_prefix("labels:")) else {
        return Vec::new();
    };
    let rest = strip_comment(rest).trim();
    if rest.is_empty() {
        lines
            .map_while(|line| line.trim().strip_prefix("- "))
            .map(unquote)
            .collect()
    } else {
        rest.trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(unquote)
            .filter(|name| !name.is_empty())
            .collect()
    }
}

/// Drops a YAML comment: a `#` after a space or tab (or at the start), outside quotes.
/// Inside double quotes a backslash escapes the next character.
pub(crate) fn strip_comment(value: &str) -> &str {
    let mut quote = None;
    let mut previous = ' ';
    let mut escaped = false;
    for (index, character) in value.char_indices() {
        match quote {
            Some(_) if escaped => escaped = false,
            Some('"') if character == '\\' => escaped = true,
            Some(open) if character == open => quote = None,
            Some(_) => {}
            None if character == '"' || character == '\'' => quote = Some(character),
            None if character == '#' && previous.is_whitespace() => return &value[..index],
            None => {}
        }
        previous = character;
    }
    value
}

/// A YAML scalar without its comment, surrounding space and quotes.
fn unquote(value: &str) -> String {
    strip_comment(value)
        .trim()
        .trim_matches(['"', '\''])
        .to_owned()
}

/// The `uses:` value of the step or job that calls the attribution policy.
#[must_use]
pub fn uses(workflow: &str) -> Option<String> {
    workflow.lines().find_map(|line| {
        let line = line.trim().trim_start_matches('-').trim_start();
        let value = unquote(line.strip_prefix("uses:")?);
        let target = value
            .rsplit_once('@')
            .map_or(value.as_str(), |(target, _)| target);
        target.ends_with(CALLED).then_some(value)
    })
}

/// Lists the owner's repositories that are neither forks nor archived, by name.
///
/// The authenticated user's own listing includes private repositories; any other
/// token sees the public ones.
///
/// # Errors
///
/// Fails when a page of the listing fails.
pub fn list_repos(api: &dyn Api, owner: &str) -> Result<Vec<Value>, String> {
    // Only a token that cannot name its user falls back to the public listing; any
    // other failure stops the report rather than silently dropping private repositories.
    let user = api.get("user", false)?;
    let own = match user.status {
        401 | 403 => false,
        _ => json(&success(user, "user")?.body, "user")?["login"]
            .as_str()
            .is_some_and(|login| login.eq_ignore_ascii_case(owner)),
    };
    let path = if own {
        "user/repos?affiliation=owner&per_page=100".to_owned()
    } else {
        format!("users/{owner}/repos?type=owner&per_page=100")
    };
    let mut repos = get_all(api, &path)?;
    repos.retain(|repo| repo["fork"] != true && repo["archived"] != true);
    repos.sort_by_key(|repo| text(&repo["name"]));
    Ok(repos)
}

/// Checks one repository against the standard.
#[must_use]
pub fn check_repo(api: &dyn Api, owner: &str, repo: &Value, standard: &Standard) -> RepoReport {
    let name = text(&repo["name"]);
    let branch = text(&repo["default_branch"]);
    let labels = match get_all(api, &format!("repos/{owner}/{name}/labels?per_page=100")) {
        Ok(found) => label_status(&standard.labels, &found),
        Err(error) => Status::Unreadable(error),
    };
    let [dependabot, caller, hook, declared_binaries] = match tree(api, owner, &name, &branch) {
        Ok(Some(files)) => {
            let read = |path: &str| get_raw(api, &contents(owner, &name, path, &branch));
            let read_blob = |sha: &str| get_raw(api, &blob_path(owner, &name, sha));
            [
                dependabot_status(&files, read),
                caller_status(&files, &standard.caller, &format!("{owner}/{name}/"), read),
                hook_status(&files, &standard.hook),
                binaries::status(&files, read_blob),
            ]
        }
        Ok(None) => std::array::from_fn(|_| Status::Drift("empty repository".to_owned())),
        Err(error) => std::array::from_fn(|_| Status::Unreadable(error.clone())),
    };
    let rules = get_all(
        api,
        &format!("repos/{owner}/{name}/rules/branches/{branch}?per_page=100"),
    );
    let protection = protection(api, owner, &name, &branch);
    let required = required_status(protection.as_ref(), &rules);
    RepoReport {
        items: [
            labels,
            dependabot,
            caller,
            hook,
            required,
            declared_binaries,
            immutable_status(api, owner, &name),
            push_protection_status(api, owner, &name),
            ruleset_status(&rules, protection.as_ref()),
        ],
        name,
    }
}

/// A setting this token cannot read: shown as unknown, neither ok nor drift.
fn unknown(reason: &str) -> Status {
    Status::Unreadable(format!("unknown: {reason}"))
}

/// Whether releases are immutable. The endpoint needs administration read; without it
/// GitHub answers 401, 403 or 404, which say nothing about the setting.
fn immutable_status(api: &dyn Api, owner: &str, name: &str) -> Status {
    match read_json(api, &format!("repos/{owner}/{name}/immutable-releases")) {
        Some((200, body)) => match body["enabled"].as_bool() {
            Some(true) => Status::Ok,
            Some(false) => Status::Drift("disabled".to_owned()),
            None => unknown("no enabled field"),
        },
        Some((401 | 403 | 404, _)) => unknown("needs administration read"),
        _ => unknown("not readable with this token"),
    }
}

/// Whether secret scanning push protection is on. GitHub shows `security_and_analysis`
/// only to a repository admin, so its absence is unknown, not disabled.
fn push_protection_status(api: &dyn Api, owner: &str, name: &str) -> Status {
    let repo = match get_json(api, &format!("repos/{owner}/{name}")) {
        Ok(repo) => repo,
        Err(error) => return unknown(&error),
    };
    match repo["security_and_analysis"]["secret_scanning_push_protection"]["status"].as_str() {
        Some("enabled") => Status::Ok,
        Some("disabled") => Status::Drift("disabled".to_owned()),
        _ => unknown("needs admin access"),
    }
}

/// The actions each default branch must block: the ruleset rule type that blocks one,
/// the classic protection flag that blocks it when `enabled` is false, and its name.
const RULESET_RULES: [(&str, &str, &str); 2] = [
    ("deletion", "allow_deletions", "deletion"),
    ("non_fast_forward", "allow_force_pushes", "force push"),
];

/// Whether active rulesets or classic branch protection block deletion of, and force
/// pushes to, the default branch. An action is reported as not blocked only when both
/// sources were read; otherwise it is unknown.
fn ruleset_status(rules: &Result<Vec<Value>, String>, protection: Option<&Protection>) -> Status {
    let mut problems = Vec::new();
    let mut reason = None;
    for (kind, flag, what) in RULESET_RULES {
        let by_ruleset = rules
            .as_ref()
            .map(|rules| rules.iter().any(|rule| rule["type"] == kind))
            .map_err(String::as_str);
        let by_classic = match protection {
            Some(Protection::Unprotected) => Ok(false),
            Some(Protection::Admin(body)) => Ok(body[flag]["enabled"] == false),
            Some(Protection::Public(_)) => Err("classic protection flags need admin read"),
            None => Err("branch protection not readable with this token"),
        };
        match (by_ruleset, by_classic) {
            (Ok(true), _) | (_, Ok(true)) => {}
            (Ok(false), Ok(false)) => problems.push(format!("{what} not blocked")),
            (Err(error), _) | (_, Err(error)) => {
                reason.get_or_insert(error);
            }
        }
    }
    // Readability is per source, so an unread source leaves no action reported as not
    // blocked.
    match reason {
        Some(reason) => unknown(reason),
        None => verdict(problems),
    }
}

fn label_status(standard: &[Label], found: &[Value]) -> Status {
    let found: Vec<Label> = found.iter().map(label).collect();
    let problems: Vec<String> = standard
        .iter()
        .filter_map(|want| {
            let Some(have) = found.iter().find(|have| have.name == want.name) else {
                return Some(format!("{} missing", want.name));
            };
            let mut differs = Vec::new();
            if have.color != want.color {
                differs.push(format!("colour {} not {}", have.color, want.color));
            }
            if have.description != want.description {
                differs.push("description differs".to_owned());
            }
            (!differs.is_empty()).then(|| format!("{}: {}", want.name, differs.join(", ")))
        })
        .collect();
    verdict(problems)
}

fn verdict(problems: Vec<String>) -> Status {
    if problems.is_empty() {
        Status::Ok
    } else {
        Status::Drift(problems.join("; "))
    }
}

/// The Dependabot ecosystem a file in the tree needs, if any.
///
/// Files under test fixtures and vendored code are skipped: their manifests are data.
#[must_use]
pub fn ecosystem(path: &str) -> Option<&'static str> {
    let skipped = [
        "fixtures",
        "testdata",
        "tests",
        "test",
        "node_modules",
        "vendor",
    ];
    if path.split('/').any(|part| skipped.contains(&part)) {
        return None;
    }
    if path.starts_with(".github/workflows/") {
        return Some("github-actions");
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    match name {
        "Cargo.toml" => Some("cargo"),
        "rust-toolchain" | "rust-toolchain.toml" => Some("rust-toolchain"),
        "package.json" => Some("npm"),
        "pyproject.toml" | "setup.py" | "Pipfile" => Some("pip"),
        "go.mod" => Some("gomod"),
        "Gemfile" => Some("bundler"),
        "composer.json" => Some("composer"),
        "pom.xml" => Some("maven"),
        "build.gradle" | "build.gradle.kts" => Some("gradle"),
        _ if name.starts_with("requirements") && name.ends_with(".txt") => Some("pip"),
        _ if name.starts_with("Dockerfile") => Some("docker"),
        _ if name.ends_with(".csproj") => Some("nuget"),
        _ if name.ends_with(".tf") => Some("terraform"),
        _ => None,
    }
}

/// The `package-ecosystem` values a Dependabot configuration names.
#[must_use]
pub fn configured_ecosystems(config: &str) -> BTreeSet<String> {
    config
        .lines()
        .filter_map(|line| {
            line.trim()
                .trim_start_matches('-')
                .trim_start()
                .strip_prefix("package-ecosystem:")
        })
        .map(unquote)
        .collect()
}

pub(crate) fn covered(needed: &str, configured: &BTreeSet<String>) -> bool {
    configured.contains(needed)
        || (needed == "pip" && configured.contains("uv"))
        || (needed == "npm" && configured.contains("bun"))
}

/// Each Dependabot ecosystem the tree needs, with the directory of each manifest.
pub(crate) fn needed(files: &Tree) -> BTreeSet<(&'static str, String)> {
    files
        .keys()
        .filter_map(|path| {
            let name = ecosystem(path)?;
            let dir = path
                .rsplit_once('/')
                .filter(|_| name != "github-actions")
                .map_or("", |(dir, _)| dir);
            Some((name, format!("/{dir}")))
        })
        .collect()
}

pub(crate) const DEPENDABOT_PATHS: [&str; 2] =
    [".github/dependabot.yml", ".github/dependabot.yaml"];

fn dependabot_status(files: &Tree, read: impl Fn(&str) -> Result<String, String>) -> Status {
    let Some(path) = DEPENDABOT_PATHS
        .into_iter()
        .find(|path| files.contains_key(*path))
    else {
        return Status::Drift("missing".to_owned());
    };
    let configured = match read(path) {
        Ok(config) => configured_ecosystems(&config),
        Err(error) => return Status::Unreadable(error),
    };
    let missing: BTreeSet<&str> = needed(files)
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| !covered(name, &configured))
        .collect();
    verdict(
        missing
            .into_iter()
            .map(|name| format!("no {name} entry"))
            .collect(),
    )
}

fn is_sha(reference: &str) -> bool {
    reference.len() == 40 && reference.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn short(sha: &str) -> &str {
    sha.get(..12).unwrap_or(sha)
}

/// `home` is the checked repository's `owner/name/`: the repository that hosts the
/// policy can only call it locally, as `./<path>`, so that call satisfies the standard.
fn caller_status(
    files: &Tree,
    standard: &str,
    home: &str,
    read: impl Fn(&str) -> Result<String, String>,
) -> Status {
    if !files.contains_key(CALLER) {
        return Status::Drift("missing".to_owned());
    }
    let found = match read(CALLER) {
        Ok(workflow) => uses(&workflow),
        Err(error) => return Status::Unreadable(error),
    };
    let Some(found) = found else {
        return Status::Drift("calls no attribution policy".to_owned());
    };
    let (want_target, want_ref) = standard.rsplit_once('@').unwrap_or((standard, ""));
    let (target, reference) = found.rsplit_once('@').unwrap_or((&found, ""));
    if found == standard {
        Status::Ok
    } else if found
        .strip_prefix("./")
        .is_some_and(|path| want_target.strip_prefix(home) == Some(path))
    {
        Status::Accepted("hosts the policy and calls it locally".to_owned())
    } else if target != want_target {
        Status::Drift(format!("calls {target}"))
    } else if is_sha(reference) {
        Status::Drift(format!(
            "pinned to {}, standard {}",
            short(reference),
            short(want_ref)
        ))
    } else {
        Status::Drift(format!("not pinned by SHA ({reference})"))
    }
}

fn hook_status(files: &Tree, standard: &str) -> Status {
    match files.get(HOOK) {
        None => Status::Drift("missing".to_owned()),
        Some(blob) if blob.sha == standard => Status::Ok,
        Some(blob) => Status::Drift(format!("blob {} differs", short(&blob.sha))),
    }
}

/// A response's status and JSON body, or `None` when it failed or is not JSON.
fn read_json(api: &dyn Api, path: &str) -> Option<(u16, Value)> {
    let response = api.get(path, false).ok()?;
    Some((response.status, json(&response.body, path).ok()?))
}

/// The default branch's classic protection, as far as the token can read it.
enum Protection {
    Unprotected,
    /// The protection endpoint's answer, which needs admin read.
    Admin(Value),
    /// The public branch answer's `protection` object: the required checks without the
    /// deletion and force push flags.
    Public(Value),
}

/// The default branch's classic protection, or `None` when no answer can be read. The
/// protection endpoint needs admin read; the public branch answer stands in for it.
fn protection(api: &dyn Api, owner: &str, name: &str, branch: &str) -> Option<Protection> {
    let base = format!("repos/{owner}/{name}/branches/{branch}");
    match read_json(api, &format!("{base}/protection")) {
        Some((200, body)) => return Some(Protection::Admin(body)),
        Some((404, body)) if body["message"] == "Branch not protected" => {
            return Some(Protection::Unprotected);
        }
        _ => {}
    }
    match read_json(api, &base)? {
        (200, body) if body["protected"] == false && body["protection"]["enabled"] != true => {
            Some(Protection::Unprotected)
        }
        (200, mut body) => Some(Protection::Public(body["protection"].take())),
        _ => None,
    }
}

/// The contexts the default branch's protection requires, or `None` when they cannot
/// be read.
fn protection_contexts(protection: Option<&Protection>) -> Option<Vec<String>> {
    match protection? {
        Protection::Unprotected => Some(Vec::new()),
        Protection::Admin(body) => {
            let checks = body["required_status_checks"]["contexts"].as_array();
            Some(checks.into_iter().flatten().map(text).collect())
        }
        Protection::Public(body) => body["required_status_checks"]["contexts"]
            .as_array()
            .map(|checks| checks.iter().map(text).collect()),
    }
}

/// Whether the default branch requires the attribution check, from its rulesets and
/// its branch protection. A check neither source shows, when either cannot be read,
/// is reported as not readable rather than not required.
fn required_status(protection: Option<&Protection>, rules: &Result<Vec<Value>, String>) -> Status {
    let mut contexts = BTreeSet::new();
    let mut readable = true;
    match rules {
        Ok(rules) => {
            for rule in rules {
                let checks = rule["parameters"]["required_status_checks"].as_array();
                contexts.extend(
                    checks
                        .into_iter()
                        .flatten()
                        .map(|check| text(&check["context"])),
                );
            }
        }
        Err(_) => readable = false,
    }
    match protection_contexts(protection) {
        Some(found) => contexts.extend(found),
        None => readable = false,
    }
    if contexts.contains(REQUIRED_CHECK) {
        Status::Ok
    } else if readable {
        Status::Drift(format!("{REQUIRED_CHECK} not required"))
    } else {
        Status::Unreadable("not readable with this token".to_owned())
    }
}

/// The whole report: the standard and each repository's standing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub owner: String,
    pub standard: Standard,
    pub repositories: Vec<RepoReport>,
}

/// Builds the report for `owner`.
///
/// # Errors
///
/// Fails when the standard or the repository listing cannot be read.
pub fn build(api: &dyn Api, owner: &str) -> Result<Report, String> {
    let standard = load_standard(api, owner)?;
    let repositories = list_repos(api, owner)?
        .iter()
        .map(|repo| check_repo(api, owner, repo, &standard))
        .collect();
    Ok(Report {
        owner: owner.to_owned(),
        standard,
        repositories,
    })
}
