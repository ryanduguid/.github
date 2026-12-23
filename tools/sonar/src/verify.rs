use super::{Project, Result, Value, command, env, fs, sha, text};
use std::{
    cell::LazyCell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// Tests, examples, benchmarks and test modules that the coverage tools skip.
const SKIPPED: &str =
    "**/tests/**,**/examples/**,**/benches/**,**/tests.rs,**/*_tests.rs,**/*-tests.rs";

/// Source types the reader measures, as Git pathspecs.
pub(crate) const SOURCES: [&str; 9] = [
    "*.rs", "*.py", "*.js", "*.mjs", "*.cjs", "*.ts", "*.tsx", "*.rb", "*.ps1",
];

/// How long a new default branch commit has to finish its build and import.
/// Most finish within 45 minutes, but a few have taken 3 to 4 hours.
const IMPORT_WINDOW: &str = "2 hours ago";

/// Return the analysed revision if every later commit on the default branch
/// was committed after `cutoff`, so its import may still be running. Only first
/// parents count, as a merged topic commit is never analysed on this branch.
pub(crate) fn analysed<'a>(commits: &'a Value, latest: &Value, cutoff: &str) -> Result<&'a str> {
    let commits = commits.as_array().ok_or("no commits")?;
    let mut next = commits.first().ok_or("no commits")?["sha"].as_str();
    for commit in commits {
        let revision = commit["sha"]
            .as_str()
            .filter(|s| sha(s))
            .ok_or("unknown branch revision")?;
        if next != Some(revision) {
            continue;
        }
        if latest == revision {
            return Ok(revision);
        }
        let date = commit["commit"]["committer"]["date"].as_str();
        if date.ok_or("no commit date")? <= cutoff {
            break;
        }
        next = commit["parents"][0]["sha"].as_str();
    }
    Err("SonarCloud revision mismatch".into())
}

fn get(path: &str) -> Result<Value> {
    let url = format!("https://sonarcloud.io/api/{path}");
    let data = command("curl", &["-fsS", "--max-time", "30", "--retry", "2", &url])?;
    Ok(serde_json::from_slice(&data)?)
}

fn measure(component: &Value, key: &str) -> Option<f64> {
    let row = component["measures"]
        .as_array()?
        .iter()
        .find(|m| m["metric"] == key)?;
    row["value"]
        .as_str()
        .or_else(|| row["period"]["value"].as_str())
        .or_else(|| row["periods"][0]["value"].as_str())?
        .parse()
        .ok()
}

/// Read one side of a hunk header, such as `-3,2` or `+4` (a count of 1).
fn side(range: Option<&str>, sign: char) -> Result<(u32, u32)> {
    let range = range
        .and_then(|r| r.strip_prefix(sign))
        .ok_or("invalid diff hunk")?;
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    Ok(start
        .parse()
        .ok()
        .zip(count.parse().ok())
        .ok_or("invalid diff hunk")?)
}

/// Map each new path to its added line ranges. File headers count only between
/// `diff --git` and the first hunk, and each hunk consumes exactly the lines
/// its header counts, so changed content cannot pose as a header.
fn changed(diff: &str) -> Result<BTreeMap<&str, Vec<std::ops::Range<u32>>>> {
    let mut ranges = BTreeMap::<_, Vec<_>>::new();
    let (mut file, mut header, mut removed, mut added) = (None, false, 0, 0);
    for line in diff.lines() {
        if removed > 0 || added > 0 {
            match line.as_bytes().first() {
                Some(b'-') if removed > 0 => removed -= 1,
                Some(b'+') if added > 0 => added -= 1,
                Some(b'\\') => (),
                _ => return Err("invalid diff hunk".into()),
            }
        } else if line.starts_with("diff --git ") {
            (file, header) = (None, true);
        } else if line.starts_with("@@ ") {
            let mut parts = line.split(' ');
            let (_, old, new, close) = (parts.next(), parts.next(), parts.next(), parts.next());
            let ((_, old_count), (start, new_count)) = (side(old, '-')?, side(new, '+')?);
            let end = start.checked_add(new_count).ok_or("invalid diff range")?;
            let path = file.ok_or("diff hunk outside a file")?;
            if close != Some("@@") {
                return Err("invalid diff hunk".into());
            }
            ranges.entry(path).or_default().push(start..end);
            (header, removed, added) = (false, old_count, new_count);
        } else if header {
            if let Some(path) = line.strip_prefix("+++ ") {
                // Git appends a tab to a name with a space and quotes a name
                // with a quotation mark, backslash, tab or newline, so a
                // quoted name lacks the `b/` prefix. Lossy decoding turns each
                // invalid byte into U+FFFD, so 2 names could share one key.
                let path = path.strip_suffix('\t').unwrap_or(path);
                let path = match path {
                    "/dev/null" => Some(path),
                    _ => path.strip_prefix("b/"),
                };
                file = Some(
                    path.filter(|p| !p.contains('\u{FFFD}'))
                        .ok_or("unsupported diff path")?,
                );
            }
        } else if !line.starts_with('\\') {
            return Err("invalid diff line".into());
        }
    }
    if removed > 0 || added > 0 {
        return Err("truncated diff hunk".into());
    }
    Ok(ranges)
}

pub(crate) fn expected(xml: &str, diff: Option<&str>) -> Result<BTreeSet<String>> {
    let changes = changed(diff.unwrap_or_default())?;
    let mut paths = BTreeSet::new();
    let report = roxmltree::Document::parse(xml)?;
    for file in report
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("file"))
    {
        let path = file.attribute("path").ok_or("missing path")?;
        for line in file.children().filter(|n| n.has_tag_name("lineToCover")) {
            let n = line
                .attribute("lineNumber")
                .ok_or("missing number")?
                .parse::<u32>()?;
            let eligible = match diff {
                None => line.attribute("covered") == Some("true"),
                Some(_) => changes
                    .get(path)
                    .is_some_and(|ranges| ranges.iter().any(|r| r.contains(&n))),
            };
            if eligible {
                paths.insert(path.to_owned());
                break;
            }
        }
    }
    Ok(paths)
}

/// Match one path segment against a pattern with `*` and `?`.
fn wildcard(pattern: &[u8], name: &[u8]) -> bool {
    match (pattern.split_first(), name.split_first()) {
        (Some((b'*', rest)), _) => {
            wildcard(rest, name) || (!name.is_empty() && wildcard(pattern, &name[1..]))
        }
        (Some((&p, rest)), Some((&n, tail))) => (p == b'?' || p == n) && wildcard(rest, tail),
        (p, n) => p.is_none() && n.is_none(),
    }
}

/// Match path segments against a pattern whose `**` spans any number of them.
fn glob(pattern: &[&str], path: &[&str]) -> bool {
    match (pattern.split_first(), path.split_first()) {
        (Some((&"**", rest)), _) => {
            glob(rest, path) || (!path.is_empty() && glob(pattern, &path[1..]))
        }
        (Some((p, rest)), Some((n, tail))) => {
            wildcard(p.as_bytes(), n.as_bytes()) && glob(rest, tail)
        }
        (p, n) => p.is_none() && n.is_none(),
    }
}

/// Apply the skipped paths and the default branch's Sonar scope settings.
/// A build script is skipped unless it sits under a `src` directory.
fn excluded(settings: &str, path: &str) -> bool {
    let path: Vec<_> = path.split('/').collect();
    let keys = [
        "sonar.exclusions",
        "sonar.test.inclusions",
        "sonar.coverage.exclusions",
    ];
    let patterns = settings
        .lines()
        .filter_map(|row| row.split_once('='))
        .filter(|(key, _)| keys.contains(&key.trim()))
        .map(|(_, value)| value);
    (path.last() == Some(&"build.rs") && !path.contains(&"src"))
        || [SKIPPED]
            .into_iter()
            .chain(patterns)
            .flat_map(|value| value.split(','))
            .any(|p| glob(&p.trim().split('/').collect::<Vec<_>>(), &path))
}

/// Rust coverage omits files without a function body. Comment lines are
/// ignored, as is a `;` inside an array type such as `[u8; 32]`.
fn has_body(text: &str) -> bool {
    let text = text
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    text.match_indices("fn ").any(|(i, _)| {
        let mut depth = 0;
        !text[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_')
            && text[i..].chars().find(|&c| {
                match c {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    _ => (),
                }
                c == '{' || c == '}' || (c == ';' && depth <= 0)
            }) == Some('{')
    })
}

/// Whether a parent module declares this Rust file under a `cfg` attribute.
fn gated(path: &str, read: &impl Fn(&str) -> Option<String>) -> bool {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let (dir, name) = match file.strip_suffix(".rs").unwrap_or(file) {
        "mod" => dir.rsplit_once('/').unwrap_or(("", dir)),
        name => (dir, name),
    };
    let declaration = format!("mod {name};");
    let parents = [
        format!("{dir}/lib.rs"),
        format!("{dir}/main.rs"),
        format!("{dir}/mod.rs"),
        format!("{dir}.rs"),
    ];
    parents
        .iter()
        .filter_map(|p| read(p.trim_start_matches('/')))
        .any(|text| {
            let lines: Vec<_> = text.lines().map(str::trim).collect();
            lines.iter().enumerate().any(|(i, line)| {
                line.ends_with(&declaration)
                    && lines[..i]
                        .iter()
                        .rev()
                        .take_while(|l| l.starts_with("#[") || l.starts_with("//"))
                        .filter(|l| l.starts_with("#["))
                        .chain([line])
                        .any(|l| l.contains("cfg("))
            })
        })
}

/// Fail when the report leaves out a changed source in a directory it measures.
pub(crate) fn omitted(
    xml: &str,
    diff: &str,
    settings: impl FnOnce() -> String,
    read: impl Fn(&str) -> Option<String>,
) -> Result<()> {
    let report = roxmltree::Document::parse(xml)?;
    let mut reported = BTreeSet::new();
    for file in report
        .root_element()
        .children()
        .filter(|n| n.has_tag_name("file"))
    {
        reported.insert(Path::new(file.attribute("path").ok_or("missing path")?));
    }
    let settings = LazyCell::new(settings);
    let mut missing: Vec<_> = changed(diff)?
        .into_iter()
        .filter(|(path, ranges)| {
            let path = Path::new(path);
            ranges.iter().any(|r| !r.is_empty())
                && !reported.contains(path)
                && reported
                    .iter()
                    .any(|r| r.parent() == path.parent() && r.extension() == path.extension())
        })
        .map(|(path, _)| path)
        .collect();
    missing.retain(|path| {
        !excluded(&settings, path)
            && (!path.ends_with(".rs")
                || read(path).is_none_or(|text| {
                    has_body(&text) && !text.contains("#![cfg(") && !gated(path, &read)
                }))
    });
    if !missing.is_empty() {
        return Err(format!(
            "coverage report omits changed sources: {}",
            missing.join(", ")
        )
        .into());
    }
    Ok(())
}

/// Read the pull request's changes to measured source types without its Git
/// attributes or the runner's diff settings, so that every changed file
/// appears under its own name. A stray non-UTF-8 byte must not fail the run.
fn diff(root: &str) -> Result<String> {
    let comparison = env::var("COMPARISON")?;
    if !sha(&comparison) {
        return Err("invalid comparison".into());
    }
    let range = format!("{comparison}...HEAD");
    let mut args = vec![
        "-C",
        root,
        "-c",
        "core.quotePath=false",
        "diff",
        "--text",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--inter-hunk-context=0",
        "--dst-prefix=b/",
        "-U0",
        &range,
        "--",
    ];
    args.extend(SOURCES);
    Ok(String::from_utf8_lossy(&command("git", &args)?).into_owned())
}

impl Project {
    /// Check a pull request's report, including the files it names without
    /// line records, before those files are left out of the written report.
    pub(super) fn omissions(&self, root: &Path, names: &str) -> Result<()> {
        let tree = root.to_string_lossy();
        // Scope comes from the default branch, as for the scanner, never the PR.
        let settings = format!("origin/{}:.sonarcloud.properties", self.default);
        omitted(
            names,
            &diff(&tree)?,
            || text("git", &["-C", &tree, "show", &settings]).unwrap_or_default(),
            |p| fs::read_to_string(root.join(p)).ok(),
        )
    }

    pub(super) fn health(&self) -> Result<()> {
        let (key, branch) = (self.key, self.default);
        let analyses = get(&format!(
            "project_analyses/search?project={key}&branch={branch}&ps=1"
        ))?;
        let commits = self.get(&format!("commits?sha={branch}&per_page=100"))?;
        let cutoff = text("date", &["-u", "-d", IMPORT_WINDOW, "+%FT%TZ"])?;
        let revision = analysed(
            &commits,
            &analyses["analyses"][0]["revision"],
            cutoff.trim(),
        )?;
        // A scheduled check must work even after the run artifacts expire.
        self.confirm(revision, "", &BTreeSet::new(), get)
    }

    pub(super) fn verify(&self) -> Result<()> {
        let revision = env::var("SHA")?;
        let pr = env::var("PR")?;
        if !sha(&revision) {
            return Err("invalid revision".into());
        }
        let diff = if pr.is_empty() {
            None
        } else {
            Some(diff("source")?)
        };
        let xml = fs::read_to_string("sonar-coverage.xml")?;
        let mut paths = expected(&xml, diff.as_deref())?;
        if paths.iter().any(|p| p.ends_with(".rs")) {
            paths.retain(|p| p.ends_with(".rs"));
        }
        if paths.is_empty() && pr.is_empty() {
            return Err("missing default-branch evidence".into());
        }
        println!("{} relevant measured sources at {revision}", paths.len());
        match env::var("MODE")?.as_str() {
            "verify" => Ok(()),
            "live" => self.confirm(&revision, &pr, &paths, get),
            _ => Err("invalid mode".into()),
        }
    }

    fn revision(
        &self,
        revision: &str,
        pr: &str,
        get: &impl Fn(&str) -> Result<Value>,
    ) -> Result<String> {
        let key = self.key;
        let (revision_ok, selector) = if pr.is_empty() {
            let branch = self.default;
            let result = get(&format!(
                "project_analyses/search?project={key}&branch={branch}&ps=1"
            ))?;
            (
                result["analyses"][0]["revision"] == revision,
                format!("branch={branch}"),
            )
        } else {
            let id = pr.parse::<u64>()?;
            let result = get(&format!("project_pull_requests/list?project={key}"))?;
            let matched = result["pullRequests"]
                .as_array()
                .ok_or("missing pull requests")?
                .iter()
                .any(|p| p["key"] == pr && p["commit"]["sha"] == revision);
            (matched, format!("pullRequest={id}"))
        };
        if !revision_ok {
            return Err("SonarCloud revision mismatch".into());
        }
        Ok(selector)
    }

    pub(crate) fn confirm(
        &self,
        revision: &str,
        pr: &str,
        paths: &BTreeSet<String>,
        get: impl Fn(&str) -> Result<Value>,
    ) -> Result<()> {
        let key = self.key;
        let selector = self.revision(revision, pr, &get)?;
        let prefix = if pr.is_empty() { "" } else { "new_" };
        let metric = format!("{prefix}coverage");
        let lines = format!("{prefix}lines_to_cover");
        let query = format!("component={key}&{selector}&metricKeys={lines},{metric}");
        let totals = get(&format!("measures/component?{query}"))?;
        let project = &totals["component"];
        if project["key"] != key {
            return Err("wrong SonarCloud project".into());
        }
        let measures = project["measures"].as_array();
        let missing = |k: &str| measures.is_some_and(|rows| rows.iter().all(|m| m["metric"] != k));
        let count = measure(project, &lines);
        let coverage = measure(project, &metric);
        if !pr.is_empty() && paths.is_empty() && missing(&metric) {
            let confirmed_zero = match count {
                Some(c) => c == 0.0,
                // SonarCloud omits new_lines_to_cover entirely when a PR touches no source files.
                None if missing(&lines) => {
                    let tree = get(&format!(
                        "measures/component_tree?{query}&qualifiers=FIL&ps=1"
                    ))?;
                    tree["baseComponent"]["key"] == key
                        && tree["paging"]["total"].as_u64() == Some(0)
                        && tree["components"].as_array().is_some_and(Vec::is_empty)
                }
                None => false,
            };
            if confirmed_zero {
                println!("No new coverable lines");
                return Ok(());
            }
        }
        if !count.is_some_and(|c| c > 0.0) || !coverage.is_some_and(|c| c > 0.0 && c <= 100.0) {
            return Err("missing or zero coverage on SonarCloud".into());
        }
        if !pr.is_empty() && paths.is_empty() {
            return Err("no measured change corresponds to the PR totals".into());
        }
        let suffix = if self.repo == "yungSNAT/homebrew-tap" {
            ".rb"
        } else {
            ".rs"
        };
        confirm_file(&query, &metric, paths, suffix, &get)?;
        println!(
            "Published {}% coverage for {key} at {revision}",
            coverage.ok_or("no coverage")?
        );
        Ok(())
    }
}

fn confirm_file(
    query: &str,
    metric: &str,
    paths: &BTreeSet<String>,
    suffix: &str,
    get: &impl Fn(&str) -> Result<Value>,
) -> Result<()> {
    let filter = if paths.iter().all(|p| p.ends_with(suffix)) {
        format!("&q={suffix}")
    } else {
        String::new()
    };
    for page in 1..=200 {
        let files = get(&format!(
            "measures/component_tree?{query}&qualifiers=FIL{filter}&ps=100&p={page}"
        ))?;
        for item in files["components"].as_array().ok_or("no files")? {
            let path = item["path"].as_str().ok_or("no path")?;
            let relevant = if paths.is_empty() {
                path.ends_with(suffix)
            } else {
                paths.contains(path)
            };
            if relevant && measure(item, metric).is_some_and(|m| m > 0.0 && m <= 100.0) {
                return Ok(());
            }
        }
        if page * 100
            >= files["paging"]["total"]
                .as_u64()
                .ok_or("missing page count")?
        {
            break;
        }
    }
    Err("no covered source matched the imported report".into())
}
