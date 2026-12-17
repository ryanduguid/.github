use super::{Project, Result, Value, command, env, fs, sha, text};

fn branch(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
}
fn matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => name.starts_with(prefix) && name.len() > prefix.len(),
        None => pattern == name,
    }
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    Ok(v[key].as_str().ok_or("missing GitHub field")?)
}

fn tested_merge(run: &Value) -> Result<(u64, &str, &str, &str)> {
    let stamp = field(run, "display_title")?;
    let fields: Vec<_> = stamp.split_ascii_whitespace().collect();
    let ["PR", number, branch_name, comparison, tested] = fields[..] else {
        return Err("missing tested merge".into());
    };
    let number = number.parse::<u64>()?;
    if number == 0 || !branch(branch_name) || !sha(comparison) || !sha(tested) {
        return Err("invalid tested merge".into());
    }
    Ok((number, branch_name, comparison, tested))
}

impl Project {
    pub(super) fn target(&self) -> Result<()> {
        let id = env::var("RUN_ID")?.parse::<u64>()?;
        let mode = env::var("MODE")?;
        if !matches!(mode.as_str(), "verify" | "live") {
            return Err("unexpected analysis mode".into());
        }
        let manual = env::var("GITHUB_EVENT_NAME")? == "workflow_dispatch";
        let run = self.get(&format!("actions/runs/{id}"))?;
        let result = self.select(&run, id, manual && mode == "verify", |path| self.get(path))?;
        match result {
            Some(meta) => println!(
                "key={}\norg={}\ndefault={}\n{meta}",
                self.key, self.org, self.default
            ),
            None if manual => return Err("not a current coverage run".into()),
            None => eprintln!("No current target for this completed build"),
        }
        Ok(())
    }

    pub(crate) fn select(
        &self,
        run: &Value,
        id: u64,
        replay: bool,
        get: impl Fn(&str) -> Result<Value>,
    ) -> Result<Option<String>> {
        let repo = &run["repository"];
        let head = field(run, "head_sha")?;
        if run["id"] != id
            || repo["id"] != self.id
            || repo["full_name"] != self.repo
            || repo["private"] != false
            || run["conclusion"] != "success"
            || !sha(head)
            || run["path"] != format!(".github/workflows/{}", self.workflow)
        {
            return Err("unverified coverage producer".into());
        }
        let name = field(run, "head_branch")?;
        match field(run, "event")? {
            "push" if name == self.default && run["head_repository"]["id"] == self.id => {
                let tip = get(&format!("branches/{name}"))?;
                let current = field(&tip["commit"], "sha")?;
                if !sha(current) {
                    return Err("invalid default branch".into());
                }
                Ok((head == current).then(|| format!("sha={head}\nbase={name}")))
            }
            "pull_request" => {
                let owner = field(&run["head_repository"]["owner"], "login")?;
                if !branch(name) || !branch(owner) {
                    return Err("unsupported ref name".into());
                }
                let pulls = get(&format!("pulls?state=all&head={owner}:{name}&per_page=100"))?;
                self.pull(run, &pulls, replay)
            }
            _ => Ok(None),
        }
    }

    fn pull(&self, run: &Value, pulls: &Value, replay: bool) -> Result<Option<String>> {
        let (number, branch_name, comparison, tested) = tested_merge(run)?;
        let mut found = None;
        let rows = pulls.as_array().ok_or("missing pull requests")?;
        let linked = run["pull_requests"]
            .as_array()
            .ok_or("missing run linkage")?;
        let head_id = run["head_repository"]["id"]
            .as_u64()
            .ok_or("unknown head repository")?;
        if rows.len() >= 100 {
            return Err("ambiguous pull request history".into());
        }
        for p in rows {
            let head = &p["head"];
            if (!replay && p["state"] != "open")
                || p["base"]["repo"]["id"] != self.id
                || head["repo"]["id"] != head_id
                || head["sha"] != run["head_sha"]
                || head["ref"] != run["head_branch"]
            {
                continue;
            }
            let n = p["number"].as_u64().ok_or("missing pull request number")?;
            let name = field(head, "ref")?;
            let commit = field(head, "sha")?;
            let base = field(&p["base"], "ref")?;
            if n != number {
                continue;
            }
            if base != branch_name || found.is_some() {
                return Err("retargeted or ambiguous pull request".into());
            }
            if !linked.is_empty()
                && !linked.iter().any(|row| {
                    row["number"] == n && row["head"]["sha"] == commit && row["base"]["ref"] == base
                })
            {
                return Err("wrong workflow pull request".into());
            }
            found = Some(format!(
                "pr={n}\nsha={commit}\nbranch={name}\nbase={base}\ncomparison={comparison}\ntested={tested}"
            ));
        }
        Ok(found)
    }

    pub(super) fn fetch(&self) -> Result<()> {
        let id = env::var("RUN_ID")?.parse::<u64>()?;
        let head = env::var("SHA")?;
        let pr = env::var("PR")?;
        let main = pr.is_empty();
        let stamp = if main {
            String::new()
        } else {
            format!(
                "PR {pr} {} {} {}",
                env::var("BASE")?,
                env::var("COMPARISON")?,
                env::var("TESTED")?
            )
        };
        if !sha(&head) {
            return Err("invalid head".into());
        }
        fs::create_dir("reports")?;
        self.download(id, &head, self.groups, main)?;
        for &(file, group) in self.companions() {
            self.companion(&head, &stamp, file, group)?;
        }
        Ok(())
    }

    fn companions(&self) -> &'static [(&'static str, &'static str)] {
        match self.repo {
            "ryanduguid/.github" => &[("sonar-reader.yml", "coverage-sonar-reader")],
            "yungSNAT/Puritanical" => &[("test.yml", "node-coverage")],
            "ryanduguid/australian-accounting" => &[
                ("boundaries.yml", "coverage-codecov-ci-tools"),
                (
                    "ci-lodgeit-adapter.yml",
                    "coverage-codecov-rust-lodgeit-calculator-adapter",
                ),
                (
                    "calculators-npm.yml",
                    "coverage-codecov-payg-withholding-npm",
                ),
            ],
            _ => &[],
        }
    }

    fn companion(&self, head: &str, stamp: &str, file: &str, group: &str) -> Result<()> {
        let main = stamp.is_empty();
        let event = if main { "push" } else { "pull_request" };
        let path =
            format!("actions/workflows/{file}/runs?event={event}&head_sha={head}&per_page=1");
        // Some companions finish after the primary workflow. Wait only for
        // pending work. A completed failure must never turn into partial coverage.
        let mut runs = self.get(&path)?;
        for attempt in 1..=32 {
            let run = &runs["workflow_runs"][0];
            if run.is_null() || run["status"] == "completed" {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs((attempt * attempt).min(20)));
            runs = self.get(&path)?;
        }
        let run = &runs["workflow_runs"][0];
        if run.is_null() && file == "calculators-npm.yml" && main {
            return Ok(()); // Path-filtered pushes.
        }
        if (!main && run["display_title"] != stamp)
            || (main && run["head_branch"] != self.default)
            || run["conclusion"] != "success"
            || run["event"] != event
            || run["head_sha"] != head
            || run["repository"]["id"] != self.id
            || run["path"] != format!(".github/workflows/{file}")
        {
            return Err("missing or unsuccessful companion workflow".into());
        }
        self.download(
            run["id"].as_u64().ok_or("unknown run")?,
            head,
            group,
            main && file != "calculators-npm.yml",
        )?;
        Ok(())
    }

    fn download(&self, id: u64, head: &str, patterns: &str, required: bool) -> Result<()> {
        let response = self.get(&format!("actions/runs/{id}/artifacts?per_page=100"))?;
        let artifacts = response["artifacts"]
            .as_array()
            .ok_or("missing build artifacts")?;
        if response["total_count"] != artifacts.len() {
            return Err("incomplete artifact list".into());
        }
        let mut missing: Vec<_> = patterns.split(',').collect();
        for art in artifacts {
            let name = field(art, "name")?;
            if !patterns.split(',').any(|p| matches(p, name)) {
                continue;
            }
            let src = &art["workflow_run"];
            let n = art["id"].as_u64().ok_or("missing artifact id")?;
            if art["expired"] != false
                || src["id"] != id
                || src["head_sha"] != head
                || src["repository_id"] != self.id
                || !art["size_in_bytes"]
                    .as_u64()
                    .is_some_and(|s| s > 0 && s <= 64 * 1024 * 1024)
            {
                return Err("stale or invalid build artifact".into());
            }
            let digest = field(art, "digest")?
                .strip_prefix("sha256:")
                .ok_or("missing digest")?;
            let path = format!("reports/{n}.zip");
            let uri = format!("repos/{}/actions/artifacts/{n}/zip", self.repo);
            let bytes = command("gh", &["api", &uri, "--allow-escape-sequences"])?;
            if art["size_in_bytes"] != bytes.len() {
                return Err("artifact size mismatch".into());
            }
            fs::write(&path, bytes)?;
            if text("sha256sum", &[&path])?.split_whitespace().next() != Some(digest) {
                return Err("artifact digest mismatch".into());
            }
            missing.retain(|p| !matches(p, name));
        }
        if required && !missing.is_empty() {
            return Err(format!("missing reports {missing:?}").into());
        }
        Ok(())
    }
}
