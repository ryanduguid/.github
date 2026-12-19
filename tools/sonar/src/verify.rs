use super::{Project, Result, Value, command, env, fs, sha, text};
use std::collections::{BTreeMap, BTreeSet};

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

fn changed(diff: &str) -> Result<BTreeMap<&str, Vec<std::ops::Range<u32>>>> {
    let mut ranges = BTreeMap::<_, Vec<_>>::new();
    let mut file = "";
    for line in diff.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            file = path;
        } else if line.starts_with("@@ ") {
            let plus = line
                .split_whitespace()
                .nth(2)
                .and_then(|s| s.strip_prefix('+'))
                .ok_or("invalid diff")?;
            let (start, count) = plus.split_once(',').unwrap_or((plus, "1"));
            let start = start.parse::<u32>()?;
            let end = start
                .checked_add(count.parse()?)
                .ok_or("invalid diff range")?;
            ranges.entry(file).or_default().push(start..end);
        }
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

impl Project {
    pub(super) fn health(&self) -> Result<()> {
        let tip = self.get(&format!("branches/{}", self.default))?;
        let revision = tip["commit"]["sha"]
            .as_str()
            .filter(|s| sha(s))
            .ok_or("unknown branch revision")?;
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
            let comparison = env::var("COMPARISON")?;
            if !sha(&comparison) {
                return Err("invalid comparison".into());
            }
            Some(text(
                "git",
                &[
                    "-C",
                    "source",
                    "diff",
                    "--no-ext-diff",
                    "--no-renames",
                    "-U0",
                    &format!("{comparison}...HEAD"),
                ],
            )?)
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
