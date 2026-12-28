//! Run only from a pinned copy of the shared workflow. No caller build scripts.
mod report;
mod target;
#[cfg(test)]
mod tests;
mod verify;

use serde_json::Value;
use std::{env, fs, path::Path, process::Command};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn command(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let result = Command::new(program).args(args).output()?;
    if !result.status.success() {
        return Err(format!("{program} failed ({})", result.status).into());
    }
    Ok(result.stdout)
}

fn text(program: &str, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(command(program, args)?)?.replace("\r\n", "\n"))
}

fn sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Debug)]
struct Project {
    repo: &'static str,
    id: u64,
    org: &'static str,
    key: &'static str,
    default: &'static str,
    workflow: &'static str,
    groups: &'static str,
}

impl Project {
    /// Find the caller by its numeric ID, which a repository keeps when renamed.
    fn lookup(id: &str) -> Result<Self> {
        Self::from_table(id, include_str!("../projects.tsv"))
    }

    fn from_table(wanted: &str, table: &'static str) -> Result<Self> {
        for row in table.lines() {
            let fields: Vec<_> = row.split('\t').collect();
            let [name, id, org, key, default, workflow, groups] = fields[..] else {
                return Err("bad project table".into());
            };
            if wanted == id {
                return Ok(Self {
                    repo: name,
                    id: id.parse()?,
                    org,
                    key,
                    default,
                    workflow,
                    groups,
                });
            }
        }
        Err("repository outside coverage programme".into())
    }
    fn get(&self, path: &str) -> Result<Value> {
        let response = command("gh", &["api", &format!("repos/{}/{path}", self.repo)])?;
        Ok(serde_json::from_slice(&response)?)
    }
    fn import(&self, source: &Path, reports: &Path, output: &Path) -> Result<()> {
        let root = source.canonicalize()?;
        // Runners check out to a folder named after the repository's current name.
        let caller = env::var("GITHUB_REPOSITORY")?;
        let name = caller.split('/').nth(1).ok_or("repository name")?;
        let mut data = report::Coverage::default();
        for file in fs::read_dir(reports)? {
            let file = file?;
            if file.path().extension().is_some_and(|e| e == "zip") && file.file_type()?.is_file() {
                data.read(fs::File::open(file.path())?, name)?;
            }
        }
        let files = data.write(&root, std::io::BufWriter::new(fs::File::create(output)?))?;
        let pr = env::var("PR").unwrap_or_default();
        if !pr.is_empty() {
            self.omissions(source, &data.names())?;
        }
        let ext = if self.repo == "yungSNAT/homebrew-tap" {
            ".rb"
        } else {
            ".rs"
        };
        if pr.is_empty() && !files.iter().any(|s| s.ends_with(ext)) {
            return Err("no covered application files in the primary language".into());
        }
        println!("Validated {} covered files for {}", files.len(), self.repo);
        Ok(())
    }
}

fn main() -> Result<()> {
    let project = Project::lookup(&env::var("GITHUB_REPOSITORY_ID")?)?;
    let args: Vec<_> = env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    match arg(0) {
        "target" => project.target(),
        "fetch" => project.fetch(),
        "report" if args.len() == 4 => {
            project.import(Path::new(arg(1)), Path::new(arg(2)), Path::new(arg(3)))
        }
        "verify" => project.verify(),
        "health" => project.health(),
        _ => Err("expected target, fetch, report ROOT ZIP_DIR OUTPUT, verify or health".into()),
    }
}
