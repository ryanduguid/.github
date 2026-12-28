//! Exercise the compiled command offline. The test binary doubles as the
//! external commands in an isolated PATH. Each response is consumed once.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::{Command, exit},
};

type Check<'a> = dyn FnMut(&[&str], &[(&str, &str)], &[(&str, Value)], bool) -> String + 'a;
fn main() {
    if let Some(name) = env::args()
        .next()
        .and_then(|s| PathBuf::from(s).file_stem().map(|n| n.to_owned()))
        && name != "cli"
        && !name.to_string_lossy().starts_with("cli-")
    {
        let index = (0..100)
            .find(|i| !std::path::Path::new(&format!("done{i}")).exists())
            .unwrap();
        let path = format!("reply{index}");
        let expected = fs::read_to_string(format!("call{index}")).unwrap();
        let cmd = format!(
            "{} {}",
            name.to_string_lossy(),
            env::args().skip(1).collect::<Vec<_>>().join(" ")
        );
        assert!(cmd.contains(&expected), "{cmd} must contain {expected}");
        let reply = fs::read(&path).unwrap();
        fs::rename(path, format!("done{index}")).unwrap();
        if reply == b"failure" {
            exit(1);
        }
        io::stdout().write_all(&reply).unwrap();
        return;
    }
    run_tests();
}

fn run_tests() {
    let root = env::temp_dir().join(format!("coverage-cli-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    // Windows searches the executable's own directory before System32.
    let reader = root.join(format!("reader{}", env::consts::EXE_SUFFIX));
    fs::copy(env!("CARGO_BIN_EXE_sonar-coverage"), &reader).unwrap();
    for cmd in ["gh", "curl", "git", "sha256sum", "date"] {
        let path = root.join(format!("{cmd}{}", env::consts::EXE_SUFFIX));
        fs::copy(env::current_exe().unwrap(), path).unwrap();
    }
    let sha = "a".repeat(40);
    let mut n = 0;
    let mut check =
        |args: &[&str], vars: &[(&str, &str)], responses: &[(&str, Value)], ok: bool| {
            n += 1;
            let dir = root.join(n.to_string());
            prepare(&dir, args, vars, responses);
            execute(&dir, args, vars, responses.len(), ok, &reader)
        };
    targets(&mut check, &sha);
    publication(&mut check, &sha);
    invalid_inputs(&mut check, &sha);
    archive(&mut check, &sha);
    invalid_archives(&mut check, &sha);
    companion_reports(&mut check, &sha);
    grouped_reports(&mut check, &sha);
    omissions(&mut check, &sha);
    binary_diffs(&mut check, &sha);
    fs::remove_dir_all(root).unwrap();
}

fn omissions(check: &mut Check<'_>, sha: &str) {
    let vars = [("PR", "7"), ("COMPARISON", sha)];
    let args = ["report", ".", ".", "output.xml"];
    let call = "-c core.quotePath=false diff --text --no-ext-diff --no-textconv --no-color --no-renames --inter-hunk-context=0 --dst-prefix=b/ -U0";
    let diff = json!(
        "diff --git a/lib.rs b/lib.rs\n+++ b/lib.rs\n@@ -0,0 +1 @@\n+fn run() {}\ndiff --git a/consts.rs b/consts.rs\n+++ b/consts.rs\n@@ -0,0 +1 @@\n+const X: u8 = 1;\n"
    );
    let err = check(
        &args,
        &vars,
        &[(call, diff.clone()), ("show", json!("failure"))],
        false,
    );
    assert!(err.contains("omits changed sources: lib.rs\""), "{err}");
    let excluded = json!("sonar.exclusions=lib.rs\n");
    check(
        &args,
        &vars,
        &[(call, diff), ("show origin/main:.sonarcloud", excluded)],
        true,
    );
}

/// Binary and other non-UTF-8 content in the diff must not fail either step.
fn binary_diffs(check: &mut Check<'_>, sha: &str) {
    let call = format!("-U0 {sha}...HEAD -- *.rs *.py *.js *.mjs *.cjs *.ts *.tsx *.rb *.ps1");
    let mut diff =
        b"diff --git a/book.xlsx b/book.xlsx\n--- a/book.xlsx\n+++ b/book.xlsx\n".to_vec();
    diff.extend(b"@@ -1 +1 @@\n-PK\x03\x04\xff\xfe\n+PK\x03\x04\x00\x9c\n");
    diff.extend(
        b"diff --git a/lib.rs b/lib.rs\n+++ b/lib.rs\n@@ -0,0 +1 @@\n+fn run() {} // \xe9\n",
    );
    let vars = [("PR", "7"), ("COMPARISON", sha)];
    let args = ["report", ".", ".", "output.xml"];
    let err = check(
        &args,
        &vars,
        &[(call.as_str(), json!(diff)), ("show", json!("failure"))],
        false,
    );
    assert!(err.contains("omits changed sources: lib.rs\""), "{err}");
    let excluded = json!("sonar.exclusions=lib.rs\n");
    check(
        &args,
        &vars,
        &[
            (call.as_str(), json!(diff)),
            ("show origin/main:", excluded),
        ],
        true,
    );
    check(&["verify"], &vars, &[(call.as_str(), json!(diff))], true);
}

fn prepare(
    dir: &std::path::Path,
    args: &[&str],
    vars: &[(&str, &str)],
    responses: &[(&str, Value)],
) {
    fs::create_dir(dir).unwrap();
    fs::write(dir.join("app.rs"), "fn main() {}\n").unwrap();
    fs::write(dir.join("lib.rs"), "fn run() {}\n").unwrap();
    fs::write(dir.join("consts.rs"), "const X: u8 = 1;\n").unwrap();
    fs::write(dir.join("sonar-coverage.xml"),r#"<coverage version="1"><file path="app.rs"><lineToCover lineNumber="1" covered="true"/></file></coverage>"#).unwrap();
    if args.last() == Some(&"bad.xml") {
        fs::write(dir.join("bad.zip"), "invalid").unwrap();
    }
    if args[0] == "verify" && vars.contains(&("MODE", "live")) && vars.contains(&("PR", "")) {
        fs::write(dir.join("sonar-coverage.xml"), "<coverage version=\"1\"/>").unwrap();
    }
    if args[0] == "report" {
        let zip = fs::File::create(dir.join("test.zip")).unwrap();
        let mut writer = zip::ZipWriter::new(zip);
        writer
            .start_file("line.lcov", zip::write::SimpleFileOptions::default())
            .unwrap();
        let renamed = vars.contains(&("GITHUB_REPOSITORY", "ryanduguid/renamed"));
        let root = ["", "/home/runner/work/renamed/renamed/"][usize::from(renamed)];
        writeln!(writer, "SF:{root}app.rs\nDA:1,1\nend_of_record").unwrap();
        writer
            .start_file("coverage.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        write!(writer,r#"<coverage><source>.</source><class filename="app.rs"><line number="1" hits="1" condition-coverage="50% (1/2)"/></class></coverage>"#).unwrap();
        writer.finish().unwrap();
    }
    for (i, (cmd, data)) in responses.iter().enumerate() {
        fs::write(dir.join(format!("call{i}")), cmd).unwrap();
        // A reply given as a byte array is written raw, so it can hold invalid UTF-8.
        let bytes = serde_json::from_value::<Vec<u8>>(data.clone()).unwrap_or_else(|_| {
            data.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| data.to_string())
                .into_bytes()
        });
        fs::write(dir.join(format!("reply{i}")), bytes).unwrap();
    }
}

fn execute(
    dir: &std::path::Path,
    args: &[&str],
    vars: &[(&str, &str)],
    responses: usize,
    ok: bool,
    reader: &std::path::Path,
) -> String {
    let sha = "a".repeat(40);
    let n = dir.display();
    let output = Command::new(reader)
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
        .current_dir(dir)
        .args(args)
        .env("PATH", reader.parent().unwrap())
        .env("MODE", "verify")
        .env("GITHUB_REPOSITORY", "ryanduguid/.github")
        .env("GITHUB_REPOSITORY_ID", "1352502182")
        .env("GITHUB_EVENT_NAME", "workflow_run")
        .env("RUN_ID", "5")
        .env("SHA", &sha)
        .env("PR", "")
        .env("BASE", "main")
        .env("COMPARISON", &sha)
        .env("TESTED", &sha)
        .envs(vars.iter().copied())
        .output()
        .unwrap();
    assert_eq!(
        output.status.success(),
        ok,
        "case {n} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    for i in 0..responses {
        assert!(
            dir.join(format!("done{i}")).exists(),
            "case {n} missing response {i}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn fork_target(check: &mut Check<'_>, sha: &str, repo: &Value, run: &Value) {
    let target = "actions/runs/5";
    let fork = json!({"id":10,"owner":{"login":"fork"}});
    let mut pr_run = run.clone();
    pr_run["head_repository"] = fork.clone();
    pr_run["event"] = json!("pull_request");
    pr_run["head_branch"] = json!("topic");
    pr_run["display_title"] = json!(format!("PR 7 main {sha} {sha}"));
    pr_run["pull_requests"] =
        json!([{"number":7,"head":{"sha":sha},"base":{"ref":"main","sha":sha}}]);
    let open = json!([{"number":7,"state":"open","base":{"repo":repo,"ref":"main","sha":sha},"head":{"repo":fork,"ref":"topic","sha":sha}}]);
    check(
        &["target"],
        &[],
        &[(target, pr_run), ("head=fork:topic", open)],
        true,
    );
}

fn targets(check: &mut Check<'_>, sha: &str) {
    let repo = json!({"id":1352502182,"full_name":"ryanduguid/.github","private":false});
    let run = json!({"id":5,"repository":repo,"head_repository":repo,"head_sha":sha,"head_branch":"main","event":"push","conclusion":"success","path":".github/workflows/drift-tool.yml"});
    let main = json!({"commit":{"sha":sha}});
    let stale = json!({"commit":{"sha":"b".repeat(40)}});
    let target = "actions/runs/5";
    fork_target(check, sha, &repo, &run);
    check(
        &["target"],
        &[],
        &[(target, run.clone()), ("branches/main", main)],
        true,
    );
    check(
        &["target"],
        &[],
        &[(target, run.clone()), ("branches/main", stale.clone())],
        true,
    );
    check(
        &["target"],
        &[("GITHUB_EVENT_NAME", "workflow_dispatch")],
        &[(target, run), ("branches/main", stale)],
        false,
    );
    check(&["target"], &[("MODE", "off")], &[], false);
    check(&["target"], &[], &[(target, json!("failure"))], false);
    daily(check, sha);
}

/// The newest commit is still being imported, so the one before it counts.
fn daily(check: &mut Check<'_>, sha: &str) {
    let commit = |sha: &str, date: &str| json!({"sha":sha,"commit":{"committer":{"date":date}},"parents":[{"sha":"a".repeat(40)}]});
    let commits = json!([
        commit(&"b".repeat(40), "2026-01-02T11:30:00Z"),
        commit(sha, "2026-01-02T09:00:00Z"),
    ]);
    let analyses = json!({"analyses":[{"revision":sha}]});
    let metrics =
        json!([{"metric":"lines_to_cover","value":"2"},{"metric":"coverage","value":"50"}]);
    let calls = |cutoff: &str| {
        vec![
            ("project_analyses/search", analyses.clone()),
            ("commits?sha=main", commits.clone()),
            ("-u -d 2 hours ago +%FT%TZ", json!(format!("{cutoff}\n"))),
        ]
    };
    let mut current = calls("2026-01-02T10:00:00Z");
    current.extend([
        ("project_analyses/search", analyses.clone()),
        (
            "component?",
            json!({"component":{"key":"ryanduguid_.github","measures":metrics}}),
        ),
        (
            "component_tree?",
            json!({"components":[{"path":"app.rs","measures":metrics}],"paging":{"total":1}}),
        ),
    ]);
    check(&["health"], &[], &current, true);
    let err = check(&["health"], &[], &calls("2026-01-02T12:00:00Z"), false);
    assert!(err.contains("SonarCloud revision mismatch"), "{err}");
}

fn publication(check: &mut Check<'_>, sha: &str) {
    for is_pr in [false, true] {
        let mut vars = vec![("MODE", "live")];
        let mut replies = Vec::new();
        let prefix = if is_pr {
            vars.extend([("PR", "7"), ("COMPARISON", sha)]);
            replies.push((
                "diff",
                json!("diff --git a/app.rs b/app.rs\n+++ b/app.rs\n@@ -0,0 +1 @@\n+line\n"),
            ));
            replies.push((
                "project_pull_requests/list",
                json!({"pullRequests":[{"key":"7","commit":{"sha":sha}}]}),
            ));
            "new_"
        } else {
            replies.push((
                "project_analyses/search",
                json!({"analyses":[{"revision":sha}]}),
            ));
            ""
        };
        let metrics = json!([{"metric":format!("{prefix}lines_to_cover"),"value":"2"},{"metric":format!("{prefix}coverage"),"periods":[{"value":"50"}]}]);
        replies.push((
            "component?",
            json!({"component":{"key":"ryanduguid_.github","measures":metrics}}),
        ));
        replies.push((
            "component_tree?",
            json!({"components":[{"path":"app.rs","measures":metrics}]}),
        ));
        check(&["verify"], &vars, &replies, true);
    }
}

fn invalid_inputs(check: &mut Check<'_>, sha: &str) {
    check(&["verify"], &[], &[], true);
    check(
        &["verify"],
        &[("MODE", "live")],
        &[("project_analyses/search", json!({}))],
        false,
    );
    check(&["verify"], &[("MODE", "off")], &[], false);
    check(&["verify"], &[("SHA", "bad")], &[], false);
    check(
        &["verify"],
        &[("PR", "7"), ("COMPARISON", "bad")],
        &[],
        false,
    );
    check(
        &["verify"],
        &[("PR", "7"), ("COMPARISON", sha)],
        &[(
            "diff",
            json!("diff --git a/app.rs b/app.rs\n+++ b/app.rs\n@@ -0,0 +1 @@\n+text\n"),
        )],
        true,
    );
    check(&["report", ".", ".", "output.xml"], &[], &[], true);
    // A renamed repository keeps its ID, and its runner paths use the new name.
    check(
        &["report", ".", ".", "output.xml"],
        &[("GITHUB_REPOSITORY", "ryanduguid/renamed")],
        &[],
        true,
    );
    check(
        &["report", ".", ".", "output.xml"],
        &[("GITHUB_REPOSITORY_ID", "1491016161")],
        &[],
        false,
    );
    check(&["unknown"], &[], &[], false);
    check(&["verify"], &[("MODE", "live"), ("PR", "")], &[], false);
    check(&["report", ".", ".", "bad.xml"], &[], &[], false);
    check(&["fetch"], &[("SHA", "bad")], &[], false);
}

fn archive(check: &mut Check<'_>, sha: &str) {
    let repo = json!({"id":1352502182,"full_name":"ryanduguid/.github","private":false});
    let art = json!({"id":22,"name":"coverage-drift","size_in_bytes":3,"digest":"sha256:test","expired":false,"workflow_run":{"id":5,"head_sha":sha,"repository_id":repo["id"]}});
    let list = |a: Value| json!({"total_count":1,"artifacts":[a]});
    let artifacts = "actions/runs/5/artifacts";
    let zip = "actions/artifacts/22/zip";
    let companion = json!({"workflow_runs":[{"id":6,"status":"completed","conclusion":"success","head_branch":"main","event":"push","head_sha":sha,
        "repository":repo,"path":".github/workflows/sonar-reader.yml"}]});
    let mut extra = art.clone();
    extra["name"] = json!("coverage-sonar-reader");
    extra["workflow_run"]["id"] = json!(6);
    check(
        &["fetch"],
        &[],
        &[
            (artifacts, list(art.clone())),
            (zip, json!("zip")),
            ("sha256sum", json!("test")),
            ("sonar-reader.yml", companion),
            ("runs/6/artifacts", list(extra)),
            (zip, json!("zip")),
            ("sha256sum", json!("test")),
        ],
        true,
    );
}

fn invalid_archives(check: &mut Check<'_>, sha: &str) {
    let repo = json!({"id":1352502182,"full_name":"ryanduguid/.github","private":false});
    let art = json!({"id":22,"name":"coverage-drift","size_in_bytes":3,"digest":"sha256:test","expired":false,"workflow_run":{"id":5,"head_sha":sha,"repository_id":repo["id"]}});
    let list = |a: Value| json!({"total_count":1,"artifacts":[a]});
    let artifacts = "actions/runs/5/artifacts";
    let zip = "actions/artifacts/22/zip";
    let other = json!({"name":"test-logs"});
    check(&["fetch"], &[], &[(artifacts, list(other))], false);
    check(
        &["fetch"],
        &[],
        &[(artifacts, json!({"total_count":2,"artifacts":[]}))],
        false,
    );
    check(
        &["fetch"],
        &[],
        &[(artifacts, list(art.clone())), (zip, json!("bad length"))],
        false,
    );
    check(
        &["fetch"],
        &[],
        &[
            (artifacts, list(art.clone())),
            (zip, json!("zip")),
            ("sha256sum", json!("wrong")),
        ],
        false,
    );
    let mut invalid = art;
    invalid["expired"] = json!(true);
    check(&["fetch"], &[], &[(artifacts, list(invalid))], false);
}

fn companion_reports(check: &mut Check<'_>, sha: &str) {
    let repo = json!({"id":1352502182,"full_name":"ryanduguid/.github","private":false});
    let list = |a: Value| json!({"total_count":1,"artifacts":[a]});
    let artifacts = "actions/runs/5/artifacts";
    let empty = json!({"total_count":0,"artifacts":[]});
    for (id, workflow) in [
        ("1341781147", "boundaries.yml"), // ryanduguid/australian-accounting
        ("1466432863", "test.yml"),       // yungSNAT/Puritanical
    ] {
        check(
            &["fetch"],
            &[("PR", "8"), ("GITHUB_REPOSITORY_ID", id)],
            &[
                (artifacts, empty.clone()),
                (workflow, json!({"workflow_runs":[]})),
            ],
            false,
        );
    }
    check(
        &["fetch"],
        &[("PR", "8"), ("GITHUB_REPOSITORY_ID", "1327342413")],
        &[(artifacts, list(json!({"name":"coverage-other"})))],
        true,
    );
    let linked = json!({"id":6,"status":"completed","conclusion":"success","event":"pull_request","head_sha":sha,
         "repository":repo,"path":".github/workflows/sonar-reader.yml","display_title":format!("PR 7 main {sha} {sha}")});
    for pr in ["7", "8"] {
        let mut calls = vec![
            (artifacts, empty.clone()),
            ("sonar-reader.yml", json!({"workflow_runs":[linked]})),
        ];
        if pr == "7" {
            calls.push(("artifacts", empty.clone()));
        }
        check(&["fetch"], &[("PR", pr)], &calls, pr == "7");
    }
}

fn grouped_reports(check: &mut Check<'_>, sha: &str) {
    let empty = json!({"total_count":0,"artifacts":[]});
    let owner = [("GITHUB_REPOSITORY_ID", "1341781147")];
    let repo_id = 1341781147;
    let batch = |run: u64, names: &[&str]| {
        let items:Vec<_>=names.iter().enumerate().map(|(i,name)|json!({"id":i+22,"name":name,"size_in_bytes":3,
          "digest":"sha256:test","expired":false,"workflow_run":{"id":run,"head_sha":sha,"repository_id":repo_id}})).collect();
        let mut calls = vec![(
            "artifacts",
            json!({"total_count":items.len(),"artifacts":items}),
        )];
        for _ in names {
            calls.extend([("/zip", json!("zip")), ("sha256sum", json!("test"))]);
        }
        calls
    };
    let mut calls = batch(
        5,
        &[
            "coverage-codecov",
            "coverage-codecov-rust-example",
            "coverage-codecov-tool-example",
            "coverage-codecov-lodgment-calendar",
        ],
    );
    let done = |id: u64, file: &str| {
        json!({"workflow_runs":[{"id":id,"status":"completed","conclusion":"success","head_branch":"main","event":"push","head_sha":sha,
        "repository":{"id":repo_id},"path":format!(".github/workflows/{file}")}]})
    };
    calls.push(("boundaries.yml", done(6, "boundaries.yml")));
    calls.push(("artifacts", empty.clone()));
    check(&["fetch"], &owner, &calls, false);
    calls.pop();
    calls.extend(batch(6, &["coverage-codecov-ci-tools"]));
    calls.push((
        "ci-lodgeit-adapter.yml",
        json!({"workflow_runs":[{"status":"in_progress"}]}),
    ));
    calls.push(("ci-lodgeit-adapter.yml", done(7, "ci-lodgeit-adapter.yml")));
    calls.extend(batch(
        7,
        &["coverage-codecov-rust-lodgeit-calculator-adapter"],
    ));
    calls.push(("calculators-npm.yml", json!({"workflow_runs":[]})));
    check(&["fetch"], &owner, &calls, true);
}
