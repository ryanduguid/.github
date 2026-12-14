//! `--apply --labels`: deterministic label diff preview with optional per-repository
//! overrides. Read-only by construction: takes [`Api`] only and never writes to GitHub
//! repository settings.

use crate::api::{Api, get_all};
use crate::apply::{printable, unknown_repo};
use crate::{Label, Report, label};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

/// Per-label field overrides for one repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabelOverride {
    pub color: Option<String>,
    pub description: Option<String>,
}

/// Per-repository label overrides, keyed by repository name then label name.
pub type LabelOverrides = BTreeMap<String, BTreeMap<String, LabelOverride>>;

/// One label difference between a repository's current state and its effective standard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LabelDiff {
    Add(Label),
    Update { current: Label, desired: Label },
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn parse_label_override(repo: &str, name: &str, value: &Value) -> Result<LabelOverride, String> {
    let (repo, name) = (printable(repo), printable(name));
    let fields = value
        .as_object()
        .ok_or_else(|| format!("{repo}.{name}: expected a JSON object"))?;
    let mut parsed = LabelOverride::default();
    for (key, field) in fields {
        match key.as_str() {
            "color" => {
                let raw = field
                    .as_str()
                    .ok_or_else(|| format!("{repo}.{name}.color: expected a string"))?;
                if !is_hex_color(raw) {
                    return Err(format!(
                        "{repo}.{name}.color: expected 6 hex digits without `#`"
                    ));
                }
                parsed.color = Some(raw.to_ascii_lowercase());
            }
            "description" => {
                let raw = field
                    .as_str()
                    .ok_or_else(|| format!("{repo}.{name}.description: expected a string"))?;
                parsed.description = Some(raw.to_owned());
            }
            other => {
                return Err(format!(
                    "{repo}.{name}: unknown override field `{}`",
                    printable(other)
                ));
            }
        }
    }
    if parsed.color.is_none() && parsed.description.is_none() {
        return Err(format!(
            "{repo}.{name}: override must set `color` or `description`"
        ));
    }
    Ok(parsed)
}

/// Parses a per-repository label overrides JSON document.
///
/// # Errors
///
/// Fails when the JSON is malformed or violates the overrides schema.
pub fn parse_overrides(text: &str) -> Result<LabelOverrides, String> {
    let root: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let repos = root
        .as_object()
        .ok_or_else(|| "expected a top-level JSON object keyed by repository name".to_owned())?;
    let mut overrides = LabelOverrides::new();
    for (repo, labels_value) in repos {
        let labels = labels_value.as_object().ok_or_else(|| {
            format!(
                "{}: expected a JSON object keyed by label name",
                printable(repo)
            )
        })?;
        let mut repo_overrides = BTreeMap::new();
        for (name, value) in labels {
            repo_overrides.insert(name.clone(), parse_label_override(repo, name, value)?);
        }
        overrides.insert(repo.clone(), repo_overrides);
    }
    Ok(overrides)
}

/// Ensures every overridden repository is in `report` and every overridden label name
/// exists in its standard.
///
/// # Errors
///
/// Fails when an override names a repository not in `report` or a label not in its standard.
pub fn validate_overrides(report: &Report, overrides: &LabelOverrides) -> Result<(), String> {
    let known_repos: BTreeSet<&str> = report
        .repositories
        .iter()
        .map(|repo| repo.name.as_str())
        .collect();
    let known_labels: BTreeSet<&str> = report
        .standard
        .labels
        .iter()
        .map(|item| item.name.as_str())
        .collect();
    for (repo, labels) in overrides {
        if !known_repos.contains(repo.as_str()) {
            return Err(format!(
                "{}: override names unknown repository (not in {}'s report)",
                printable(repo),
                printable(&report.owner)
            ));
        }
        for name in labels.keys() {
            if !known_labels.contains(name.as_str()) {
                return Err(format!(
                    "{}: override names unknown label `{}` (not in standard)",
                    printable(repo),
                    printable(name)
                ));
            }
        }
    }
    Ok(())
}

/// Computes the deterministic label diff for one repository against `standard` plus any
/// repository-specific overrides.
#[must_use]
pub fn diff_labels(
    standard: &[Label],
    found: &[Label],
    overrides: Option<&BTreeMap<String, LabelOverride>>,
) -> Vec<LabelDiff> {
    let mut ordered: Vec<&Label> = standard.iter().collect();
    ordered.sort_by(|left, right| left.name.cmp(&right.name));
    ordered
        .into_iter()
        .filter_map(|base| {
            let mut desired = base.clone();
            if let Some(local) = overrides.and_then(|map| map.get(&base.name)) {
                if let Some(color) = &local.color {
                    desired.color.clone_from(color);
                }
                if let Some(description) = &local.description {
                    desired.description.clone_from(description);
                }
            }
            let Some(current) = found.iter().find(|have| have.name == desired.name) else {
                return Some(LabelDiff::Add(desired));
            };
            if current.color != desired.color || current.description != desired.description {
                Some(LabelDiff::Update {
                    current: current.clone(),
                    desired,
                })
            } else {
                None
            }
        })
        .collect()
}

fn write_diff(out: &mut dyn Write, repo: &str, diffs: &[LabelDiff]) {
    let _ = writeln!(out, "### {}\n", printable(repo));
    for diff in diffs {
        match diff {
            LabelDiff::Add(want) => {
                let _ = writeln!(
                    out,
                    "- `+ {}` (color: `{}`, description: `{}`)",
                    printable(&want.name),
                    printable(&want.color),
                    printable(&want.description),
                );
            }
            LabelDiff::Update { current, desired } => {
                let _ = writeln!(out, "- `~ {}`", printable(&desired.name));
                if current.color != desired.color {
                    let _ = writeln!(
                        out,
                        "  - color: `{}` -> `{}`",
                        printable(&current.color),
                        printable(&desired.color),
                    );
                }
                if current.description != desired.description {
                    let _ = writeln!(
                        out,
                        "  - description: `{}` -> `{}`",
                        printable(&current.description),
                        printable(&desired.description),
                    );
                }
            }
        }
    }
    let _ = writeln!(out);
}

fn load_overrides(
    report: &Report,
    path: Option<&Path>,
    err: &mut dyn Write,
) -> Result<LabelOverrides, u8> {
    let Some(path) = path else {
        return Ok(LabelOverrides::new());
    };
    let text = std::fs::read_to_string(path).map_err(|error| {
        let _ = writeln!(err, "drift-report: {}: {error}", path.display());
        3
    })?;
    let parsed = parse_overrides(&text).map_err(|error| {
        let _ = writeln!(err, "drift-report: {}: {error}", path.display());
        2
    })?;
    validate_overrides(report, &parsed).map_err(|error| {
        let _ = writeln!(err, "drift-report: {error}");
        2
    })?;
    Ok(parsed)
}

fn preview_repo(
    api: &dyn Api,
    owner: &str,
    repo: &str,
    standard: &[Label],
    overrides: Option<&BTreeMap<String, LabelOverride>>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<bool, ()> {
    let path = format!("repos/{owner}/{repo}/labels?per_page=100");
    let found: Vec<Label> = match get_all(api, &path) {
        Ok(raw) => raw.iter().map(label).collect(),
        Err(error) => {
            let _ = writeln!(
                err,
                "drift-report: {repo}: labels not read: {}",
                printable(&error)
            );
            return Err(());
        }
    };
    let diffs = diff_labels(standard, &found, overrides);
    if diffs.is_empty() {
        return Ok(false);
    }
    write_diff(out, repo, &diffs);
    Ok(true)
}

/// Prints the deterministic label diff preview for `report`. Never writes to GitHub.
/// Returns 0 when done, 2 on invalid input or overrides, 3 when an overrides file or
/// repository's labels could not be read.
pub fn run(
    api: &dyn Api,
    report: &Report,
    only: &[String],
    overrides_path: Option<&Path>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    if let Some(reason) = unknown_repo(report, only) {
        let _ = writeln!(err, "drift-report: {reason}");
        return 2;
    }
    let overrides = match load_overrides(report, overrides_path, err) {
        Ok(overrides) => overrides,
        Err(code) => return code,
    };
    let owner = &report.owner;
    let _ = writeln!(
        out,
        "## Label diff preview for {owner}\n\nDry run: nothing is written. Labels are repository settings, so `--apply --labels` previews changes only and never writes to GitHub.\n"
    );
    let (mut any_diff, mut failed) = (false, false);
    for repo in report
        .repositories
        .iter()
        .filter(|r| only.is_empty() || only.contains(&r.name))
    {
        match preview_repo(
            api,
            owner,
            &repo.name,
            &report.standard.labels,
            overrides.get(&repo.name),
            out,
            err,
        ) {
            Ok(changed) => any_diff |= changed,
            Err(()) => failed = true,
        }
    }
    if !any_diff && !failed {
        let _ = writeln!(out, "No repository needs a label change.");
    }
    u8::from(failed) * 3
}
