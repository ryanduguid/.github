//! Convert the existing LCOV and Cobertura reports to Sonar's generic format.
//! Read entries in memory. Never extract a build artifact into the source tree.
use crate::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Seek, Write};
use std::path::Path;

#[derive(Default)]
struct Line {
    covered: bool,
    branches: BTreeMap<(String, String), bool>,
    conditions: (u32, u32),
}

#[derive(Default)]
pub(crate) struct Coverage(BTreeMap<String, BTreeMap<u32, Line>>);

fn relative(name: &str, repo: &str) -> Result<String> {
    let path = name.replace('\\', "/");
    let path = path
        .strip_prefix(&format!("/home/runner/work/{repo}/{repo}/"))
        .or_else(|| path.strip_prefix(&format!("D:/a/{repo}/{repo}/")))
        .unwrap_or(&path);
    let mut parts = Vec::new();
    if path.starts_with('/')
        || path.contains(':')
        || path.chars().any(char::is_control)
        || path
            .split('/')
            .any(|part| part.eq_ignore_ascii_case(".git"))
    {
        return Err("foreign source path".into());
    }
    for part in path.split('/') {
        match part {
            "" | "." => (),
            ".." => {
                parts.pop().ok_or("source outside checkout")?;
            }
            _ => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}

fn field<'a>(it: &mut impl Iterator<Item = &'a str>) -> Result<&'a str> {
    Ok(it.next().filter(|s| !s.is_empty()).ok_or("missing field")?)
}

impl Coverage {
    pub(crate) fn read(&mut self, input: impl Read + Seek, repo: &str) -> Result<()> {
        let mut zip = zip::ZipArchive::new(input)?;
        let mut count = 0;
        let mut remaining = 128 * 1024 * 1024;
        for i in 0..zip.len() {
            let entry = zip.by_index(i)?;
            let file = entry.name()?;
            let xml = file.ends_with(".xml");
            if !xml && !file.ends_with(".lcov") && !file.ends_with(".info") {
                continue;
            }
            let mut text = String::new();
            let size = entry.take(remaining + 1).read_to_string(&mut text)? as u64;
            if size == 0 || size > remaining {
                return Err("empty or oversized coverage input".into());
            }
            remaining -= size;
            if xml {
                self.cobertura(&text, repo)?;
            } else {
                self.lcov(&text, repo)?;
            }
            count += 1;
        }
        if count == 0 {
            return Err("no supported coverage reports".into());
        }
        Ok(())
    }

    fn lcov(&mut self, input: &str, repo: &str) -> Result<()> {
        let mut file = None;
        let mut records = 0;
        for row in input.lines() {
            if let Some(path) = row.strip_prefix("SF:") {
                if file.is_some() {
                    return Err("unterminated source record".into());
                }
                // Remember a named file without line records for the omission check.
                let path = relative(path, repo)?;
                self.0.entry(path.clone()).or_default();
                file = Some(path);
            } else if let Some(data) = row.strip_prefix("DA:") {
                let mut fields = data.split(',');
                let line = field(&mut fields)?.parse()?;
                let hits = field(&mut fields)?.parse::<u64>()?;
                let path = file.as_ref().ok_or("line outside source")?;
                self.0
                    .entry(path.clone())
                    .or_default()
                    .entry(line)
                    .or_default()
                    .covered |= hits > 0;
                records += 1;
            } else if let Some(data) = row.strip_prefix("BRDA:") {
                let path = file.as_ref().ok_or("branch outside source")?;
                let mut fields = data.split(',');
                let line = field(&mut fields)?.parse()?;
                let key = (
                    field(&mut fields)?.to_owned(),
                    field(&mut fields)?.to_owned(),
                );
                let hits = field(&mut fields)?;
                let l = self
                    .0
                    .entry(path.clone())
                    .or_default()
                    .entry(line)
                    .or_default();
                *l.branches.entry(key).or_default() |= hits != "-" && hits.parse::<u64>()? > 0;
            } else if row == "end_of_record" {
                file.take().ok_or("unexpected end_of_record")?;
            } else if row.starts_with("end_of_record") {
                return Err("joined LCOV records".into());
            }
        }
        if records == 0 || file.is_some() {
            return Err("empty or incomplete LCOV".into());
        }
        Ok(())
    }

    fn cobertura(&mut self, input: &str, repo: &str) -> Result<()> {
        let doc = roxmltree::Document::parse_with_options(
            input,
            roxmltree::ParsingOptions {
                nodes_limit: 2_000_000,
                ..Default::default()
            },
        )?;
        let mut roots = doc.descendants().filter(|n| n.has_tag_name("source"));
        let raw = roots.next().and_then(|n| n.text()).unwrap_or("");
        if roots.next().is_some() || !doc.root_element().has_tag_name("coverage") {
            return Err("ambiguous coverage source".into());
        }
        let prefix = if raw.is_empty() {
            String::new()
        } else {
            relative(&format!("{raw}/"), repo)?
        };
        let mut records = 0;
        for class in doc.descendants().filter(|n| n.has_tag_name("class")) {
            let name = relative(class.attribute("filename").ok_or("missing filename")?, repo)?;
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let lines = self.0.entry(path).or_default();
            for row in class.descendants().filter(|n| n.has_tag_name("line")) {
                let line = row.attribute("number").ok_or("missing line")?.parse()?;
                let hits = row
                    .attribute("hits")
                    .ok_or("missing hits")?
                    .parse::<u64>()?;
                let l = lines.entry(line).or_default();
                l.covered |= hits > 0;
                if let Some(cov) = row.attribute("condition-coverage") {
                    l.conditions = l.conditions.max(branch_counts(cov)?);
                }
                records += 1;
            }
        }
        if records == 0 {
            return Err("empty Cobertura report".into());
        }
        Ok(())
    }

    /// Every file the reports name, including those without line records.
    pub(crate) fn names(&self) -> String {
        let files: String = self
            .0
            .keys()
            .map(|file| format!("<file path=\"{}\"/>", escape(file)))
            .collect();
        format!("<coverage version=\"1\">{files}</coverage>")
    }

    pub(crate) fn write(&self, root: &Path, mut out: impl Write) -> Result<BTreeSet<String>> {
        let mut covered = BTreeSet::new();
        writeln!(out, "<coverage version=\"1\">")?;
        for (file, lines) in self.0.iter().filter(|(_, lines)| !lines.is_empty()) {
            let path = root.join(file);
            if !path.is_file() || path.canonicalize()? != path {
                return Err("report source absent from verified tree".into());
            }
            let source = std::fs::read(&path)?;
            let length = source.split_inclusive(|b| *b == b'\n').count();
            writeln!(out, "<file path=\"{}\">", escape(file))?;
            for (&n, l) in lines {
                if n == 0 || n as usize > length {
                    return Err("invalid coverage line number".into());
                }
                if l.covered {
                    covered.insert(file.clone());
                }
                write_line(&mut out, n, l)?;
            }
            writeln!(out, "</file>")?;
        }
        writeln!(out, "</coverage>")?;
        out.flush()?;
        if covered.is_empty() {
            return Err("no executed lines in coverage".into());
        }
        Ok(covered)
    }
}

fn escape(name: &str) -> String {
    name.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn branch_counts(cov: &str) -> Result<(u32, u32)> {
    let (hit, total) = cov
        .split_once('(')
        .and_then(|(_, x)| x.strip_suffix(')'))
        .and_then(|x| x.split_once('/'))
        .ok_or("invalid branch coverage")?;
    let pair = (total.parse()?, hit.parse()?);
    if pair.1 > pair.0 {
        return Err("invalid branch total".into());
    }
    Ok(pair)
}

fn write_line(mut out: impl Write, n: u32, l: &Line) -> Result<()> {
    let (total, hits) = if l.branches.is_empty() {
        l.conditions
    } else {
        (
            l.branches.len() as u32,
            l.branches.values().filter(|&&b| b).count() as u32,
        )
    };
    write!(
        out,
        "<lineToCover lineNumber=\"{n}\" covered=\"{}\"",
        l.covered
    )?;
    if total > 0 {
        write!(
            out,
            " branchesToCover=\"{total}\" coveredBranches=\"{hits}\""
        )?;
    }
    writeln!(out, "/>")?;
    Ok(())
}
