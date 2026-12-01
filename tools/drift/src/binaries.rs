//! Declared-binaries check: every `.pdf`, raster image, `.xlsx` or `.docx` in a
//! repository must be declared in its containing folder's `BINARIES.md`.

use crate::{Status, Tree, verdict};
use std::collections::{BTreeMap, BTreeSet};

/// Filename of the per-folder binary manifest.
pub const MANIFEST: &str = "BINARIES.md";

const BINARY_EXTENSIONS: &[&str] = &[
    "avif", "bmp", "docx", "gif", "ico", "jpeg", "jpg", "pdf", "png", "tif", "tiff", "webp", "xlsx",
];

fn split_parent(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn join_path(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_owned()
    } else {
        format!("{dir}/{name}")
    }
}

/// Whether `path` has a checked binary extension (case-insensitive on the extension).
///
/// SVGs are XML text rather than opaque binaries and are intentionally excluded.
#[must_use]
pub fn is_binary_path(path: &str) -> bool {
    let (_, name) = split_parent(path);
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    BINARY_EXTENSIONS
        .iter()
        .any(|known| ext.eq_ignore_ascii_case(known))
}

fn is_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|&byte| byte == b'#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with(' ')
}

fn valid_filename(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\', '`', '*', '?', '[', ']', '\0'])
        && !name.chars().any(char::is_control)
}

/// Parses one `BINARIES.md` manifest, returning valid declared filenames and format errors.
///
/// Allowed non-blank lines are `#` Markdown headings and top-level `- \`<file>\`: <reason>`
/// bullets naming one file in the manifest's own folder.
#[must_use]
pub fn parse_manifest(manifest_path: &str, text: &str) -> (BTreeSet<String>, Vec<String>) {
    let mut declared = BTreeSet::new();
    let mut problems = Vec::new();
    for (index, raw) in text.split('\n').enumerate() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() || is_heading(line) {
            continue;
        }
        let number = index + 1;
        let Some((name, reason)) = line
            .strip_prefix("- `")
            .and_then(|rest| rest.split_once("`: "))
        else {
            problems.push(format!(
                "{manifest_path} line {number}: expected '- `file`: reason'"
            ));
            continue;
        };
        if !valid_filename(name) || reason.trim().is_empty() {
            problems.push(format!(
                "{manifest_path} line {number}: invalid declaration"
            ));
        } else if !declared.insert(name.to_owned()) {
            problems.push(format!(
                "{manifest_path} line {number}: duplicate entry {name}"
            ));
        }
    }
    (declared, problems)
}

fn check_folder(
    files: &Tree,
    dir: &str,
    present: &BTreeSet<&str>,
    manifest_symlink: Option<bool>,
    read: &impl Fn(&str) -> Result<String, String>,
    problems: &mut Vec<String>,
) -> Result<(), String> {
    let manifest_path = join_path(dir, MANIFEST);
    match manifest_symlink {
        Some(true) => {
            problems.push(format!("{manifest_path} is a symlink"));
            return Ok(());
        }
        None => {
            let names: Vec<&str> = present.iter().copied().collect();
            problems.push(format!("{manifest_path} missing ({})", names.join(", ")));
            return Ok(());
        }
        Some(false) => {}
    }
    let text = read(&manifest_path)?;
    let (declared, mut errors) = parse_manifest(&manifest_path, &text);
    problems.append(&mut errors);
    for name in present {
        if !declared.contains(*name) {
            problems.push(format!("{} undeclared", join_path(dir, name)));
        }
    }
    for name in &declared {
        if !present.contains(name.as_str()) {
            let full = join_path(dir, name);
            if !files.contains_key(&full) {
                problems.push(format!("{manifest_path} lists missing {name}"));
            } else if !is_binary_path(&full) {
                problems.push(format!("{manifest_path} lists non-binary {name}"));
            }
        }
    }
    Ok(())
}

/// Checks that every committed binary in `files` is declared in its containing folder's `BINARIES.md`.
pub(crate) fn status(files: &Tree, read: impl Fn(&str) -> Result<String, String>) -> Status {
    let mut dir_bins: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut manifests: BTreeMap<&str, bool> = BTreeMap::new();
    let mut problems = Vec::new();
    for (path, blob) in files {
        let (dir, name) = split_parent(path);
        if name == MANIFEST {
            manifests.insert(dir, blob.symlink);
        } else if is_binary_path(path) {
            if blob.symlink {
                problems.push(format!("{path} is a symlink"));
            } else {
                dir_bins.entry(dir).or_default().insert(name);
            }
        }
    }
    let dirs: BTreeSet<&str> = dir_bins.keys().chain(manifests.keys()).copied().collect();
    let empty = BTreeSet::new();
    for dir in dirs {
        let present = dir_bins.get(dir).unwrap_or(&empty);
        if let Err(error) = check_folder(
            files,
            dir,
            present,
            manifests.get(dir).copied(),
            &read,
            &mut problems,
        ) {
            return Status::Unreadable(error);
        }
    }
    verdict(problems)
}
