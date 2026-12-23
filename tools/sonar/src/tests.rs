use super::*;
use serde_json::json;
use std::collections::BTreeSet;
use std::io::{Cursor, Write};

fn project() -> Project {
    Project::lookup("ryanduguid/.github").unwrap()
}

#[test]
fn public_bindings_are_unique_and_closed() {
    for name in ["other/repo", "other/.github", "owner/private", ""] {
        assert!(Project::lookup(name).is_err());
    }
    assert!(Project::from_table("owner/repo", "missing columns").is_err());
    let mut ids = BTreeSet::new();
    let mut keys = BTreeSet::new();
    for row in include_str!("../projects.tsv").lines() {
        let p = Project::lookup(row.split('\t').next().unwrap()).unwrap();
        assert!(ids.insert(p.id) && keys.insert(p.key));
        assert!(p.workflow.ends_with(".yml") && !p.groups.is_empty());
    }
    assert_eq!(ids.len(), 20);
}

fn build() -> Value {
    let p = project();
    json!({"id":9,"repository":{"id":p.id,"full_name":p.repo,"private":false},
       "path":format!(".github/workflows/{}",p.workflow),"conclusion":"success",
       "event":"push","head_sha":"a".repeat(40),"head_branch":"main",
       "head_repository":{"id":p.id,"owner":{"login":"ryanduguid"}},"pull_requests":[]})
}

#[test]
fn only_current_successful_public_builds() -> Result<()> {
    let p = project();
    let run = build();
    let target = |r: &Value| {
        p.select(r, 9, false, |path| {
            assert_eq!(path, "branches/main");
            Ok(json!({"commit":{"sha":"a".repeat(40)}}))
        })
    };
    assert!(target(&run)?.unwrap().ends_with("base=main"));
    assert!(
        p.select(&run, 9, false, |_| Ok(json!({"commit":{"sha":"bad"}})))
            .is_err()
    );
    let mut other = run.clone();
    other["event"] = json!("schedule");
    assert!(target(&other)?.is_none());
    other = run.clone();
    other["head_sha"] = json!("b".repeat(40));
    assert!(target(&other)?.is_none());
    for (key, value) in [
        ("id", json!(77)),
        ("conclusion", json!("failure")),
        ("path", json!("other")),
        ("head_sha", json!("short")),
    ] {
        let mut bad = run.clone();
        bad[key] = value;
        assert!(target(&bad).is_err());
    }
    for (key, value) in [
        ("id", json!(0)),
        ("private", json!(true)),
        ("full_name", json!("other/repo")),
    ] {
        let mut bad = run.clone();
        bad["repository"][key] = value;
        assert!(target(&bad).is_err());
    }
    Ok(())
}

fn fork_run() -> (Value, Value) {
    let p = project();
    let mut run = build();
    run["event"] = json!("pull_request");
    run["head_branch"] = json!("feature/one");
    run["head_repository"] = json!({"id":10,"owner":{"login":"contributor"}});
    let pr = json!({"number":7,"state":"open","base":{"repo":{"id":p.id},"ref":"main","sha":"b".repeat(40)},
       "head":{"repo":{"id":10},"ref":"feature/one","sha":run["head_sha"]}});
    (run, pr)
}

fn select(r: &Value, rows: Value, replay: bool) -> Result<Option<String>> {
    project().select(r, 9, replay, |path| {
        assert!(path.contains("head=contributor:feature/one&"));
        Ok(rows.clone())
    })
}

#[test]
fn forks_require_one_matching_head_and_a_trusted_base() -> Result<()> {
    let (mut run, mut pr) = fork_run();
    assert!(select(&run, json!([pr]), false).is_err());
    run["display_title"] = json!("older build");
    assert!(select(&run, json!([pr]), false).is_err());
    run["display_title"] = json!("PR 7 main bad merge");
    assert!(select(&run, json!([pr]), false).is_err());
    run["display_title"] = json!(format!("PR 7 main {} {}", "c".repeat(40), "d".repeat(40)));
    let mut retargeted = pr.clone();
    retargeted["base"]["ref"] = json!("another");
    assert!(select(&run, json!([retargeted]), false).is_err());
    retargeted["number"] = json!(8);
    assert!(select(&run, json!([retargeted]), false)?.is_none());
    assert!(
        select(&run, json!([pr]), false)?
            .unwrap()
            .starts_with("pr=7\n")
    );
    assert!(select(&run, json!([pr, pr]), false).is_err());
    run["pull_requests"] = json!([{"number":7,"head":{"sha":run["head_sha"]},"base":{"ref":"main","sha":"c".repeat(40)}}]);
    assert!(
        select(&run, json!([pr]), false)?
            .unwrap()
            .contains(&format!(
                "comparison={}\ntested={}",
                "c".repeat(40),
                "d".repeat(40)
            ))
    );
    assert!(select(&run, Value::Array(vec![pr.clone(); 100]), false).is_err());
    let mut mismatched = run.clone();
    mismatched["pull_requests"][0]["head"]["sha"] = json!("d".repeat(40));
    assert!(select(&mismatched, json!([pr]), false).is_err());
    mismatched["pull_requests"][0]["number"] = json!(99);
    assert!(select(&mismatched, json!([pr]), false).is_err());
    pr["state"] = json!("closed");
    assert!(select(&run, json!([pr]), false)?.is_none());
    assert!(select(&run, json!([pr]), true)?.is_some());
    pr["head"]["repo"]["id"] = json!(12);
    assert!(select(&run, json!([pr]), true)?.is_none());
    run["head_branch"] = json!("invalid\nref");
    assert!(select(&run, json!([]), false).is_err());
    Ok(())
}

fn data(name: &str, content: &str) -> Result<report::Coverage> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    out.start_file(name, zip::write::SimpleFileOptions::default())?;
    out.write_all(content.as_bytes())?;
    let mut data = report::Coverage::default();
    data.read(out.finish()?, "repo")?;
    Ok(data)
}

fn convert(name: &str, s: &str) -> Result<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    let mut out = Vec::new();
    data(name, s)?.write(&root, &mut out)?;
    Ok(String::from_utf8(out)?)
}

#[test]
fn union_lines_and_branches_preserves_uncovered_lines() -> Result<()> {
    let xml = convert(
        "coverage.info",
        concat!(
            "SF:/home/runner/work/repo/repo/src/main.rs\nDA:1,0\nDA:2,0\nBRDA:1,0,1,-\nend_of_record\n",
            "SF:D:\\a\\repo\\repo\\src\\x\\..\\main.rs\r\nDA:1,2\r\nBRDA:1,0,1,1\r\nBRDA:1,0,0,0\r\nend_of_record"
        ),
    )?;
    assert_eq!(xml.matches("<file ").count(), 1);
    assert!(xml.contains(r#"covered="true" branchesToCover="2" coveredBranches="1""#));
    assert!(xml.contains(r#"lineNumber="2" covered="false""#));
    assert!(verify::expected(&xml, None)?.contains("src/main.rs"));
    let changes = |hunk: &str| verify::expected(&xml, Some(&section("src/main.rs", hunk)));
    assert!(changes("2")?.contains("src/main.rs"));
    assert!(changes("3,9")?.is_empty());
    assert!(changes("1,0")?.is_empty());
    assert!(changes("invalid").is_err());
    assert!(verify::expected(&xml.replace("lineNumber=\"1\"", "lineNumber=\"x\""), None).is_err());
    let report = data(
        "file.info",
        "SF:src/main.rs\nDA:1,1\nBRDA:1,0,0,1\nend_of_record",
    )?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize()?;
    let mut valid = Vec::new();
    report.write(&root, &mut valid)?;
    let valid = String::from_utf8(valid)?;
    for part in ["lineNumber", "branchesToCover"] {
        let mut limited = vec![0; valid.find(part).unwrap()];
        assert!(report.write(&root, limited.as_mut_slice()).is_err());
    }
    Ok(())
}

#[test]
fn cobertura_counts_branches_and_rejects_ambiguous_or_invalid_xml() -> Result<()> {
    let report = r#"<coverage><source>src</source><class filename="main.rs"><line hits="1" number="1" condition-coverage="50% (1/2)"/></class></coverage>"#;
    let xml = convert("coverage.xml", report)?;
    assert!(data("bad.xml", &report.replace("hits=\"1\"", "hits=\"x\"")).is_err());
    assert!(xml.contains(r#"path="src/main.rs""#));
    assert!(xml.contains(r#"branchesToCover="2" coveredBranches="1""#));
    for text in [
        report.replace("1/2", "3/2"),
        report.replace("src", "../parent"),
        report.replace("<source>", "<source/><source>"),
        "<coverage/>".into(),
        "<wrong/>".into(),
    ] {
        assert!(data("x.xml", &text).is_err());
    }
    Ok(())
}

#[test]
fn malformed_joined_foreign_or_empty_inputs_fail_closed() {
    assert!(data("empty.txt", "irrelevant").is_err());
    assert!(
        data(
            "empty.info",
            "TN:sample\nSF:src/main.rs\nDA:1,1\nLF:1\nend_of_record"
        )
        .is_ok()
    );
    assert!(convert("simple.xml",r#"<coverage><class filename="src/main.rs"><line hits="1" number="1"/></class></coverage>"#).is_ok());
    for input in [
        "",
        "DA:1,1",
        "BRDA:1,1,0,0",
        "end_of_record",
        "SF:s\nSF:t",
        "SF:src/main.rs\nDA:1,1",
        "SF:src/main.rs\nDA:1,1\nend_of_recordSF:t\nDA:1,1\nend_of_record",
        "SF:../elsewhere\nDA:1,1\nend_of_record",
        "SF:.git/HEAD\nDA:1,1\nend_of_record",
        "SF:/other/src/main.rs\nDA:1,1\nend_of_record",
        "SF:missing.rs\nDA:1,1\nend_of_record",
        "SF:src/main.rs\nDA:1,0\nend_of_record",
        "SF:src/main.rs\nDA:0,1\nend_of_record",
        "SF:src/main.rs\nDA:9999999,1\nend_of_record",
    ] {
        assert!(convert("a.lcov", input).is_err());
    }
}

#[test]
fn cloud_checks_require_the_exact_project_revision_and_measured_file() {
    let p = project();
    let revision = "c".repeat(40);
    let files = BTreeSet::from(["src/main.rs".to_string()]);
    let confirm = |key: &str, rev: &str, measure: &str, name: &str, value: &str| {
        p.confirm(&revision,"",&files,|query|{
            assert!(query.contains(p.key) && query.contains("branch=main"));
            if query.starts_with("project_analyses/") {
                Ok(json!({"analyses":[{"revision":rev}]}))
            } else if query.starts_with("measures/component_tree?") {
                Ok(json!({"components":[{"path":name,"measures":[{"metric":"coverage","value":value}]}],"paging":{"total":1}}))
            } else {
                Ok(json!({"component":{"key":key,"measures":[{"metric":"lines_to_cover","value":"4"},{"metric":"coverage","value":measure}]}}))
            }
        })
    };
    assert!(confirm(p.key, &revision, "25", "src/main.rs", "50").is_ok());
    for (key, rev, m, file, v) in [
        ("wrong", &revision, "25", "src/main.rs", "50"),
        (p.key, &"b".repeat(40), "25", "src/main.rs", "50"),
        (p.key, &revision, "0", "src/main.rs", "50"),
        (p.key, &revision, "", "src/main.rs", "50"),
        (p.key, &revision, "25", "wrong.rs", "50"),
        (p.key, &revision, "25", "src/main.rs", "0"),
    ] {
        assert!(confirm(key, rev, m, file, v).is_err());
    }
}

#[test]
fn pr_zero_lines_requires_a_report_with_no_changed_measured_lines() {
    let p = project();
    let revision = "a".repeat(40);
    let check_with_tree = |paths: &BTreeSet<String>, metrics: Value, tree: Result<Value>| {
        p.confirm(&revision, "8", paths, |url| {
            if url.starts_with("project_pull_requests") {
                Ok(json!({"pullRequests":[{"key":"8","commit":{"sha":revision}}]}))
            } else if url.starts_with("measures/component_tree?") {
                assert!(
                    url.contains(&format!("component={}", p.key))
                        && url.contains("pullRequest=8")
                        && url.contains("qualifiers=FIL")
                        && url.contains("ps=1")
                );
                tree.as_ref()
                    .map(Clone::clone)
                    .map_err(|e| e.to_string().into())
            } else {
                assert!(url.contains("pullRequest=8"));
                Ok(json!({"component":{"key":p.key,"measures":metrics},"components":[{"path":"src/main.rs","measures":metrics}]}))
            }
        })
    };
    let check = |paths: &BTreeSet<String>, metrics: Value| {
        check_with_tree(
            paths,
            metrics,
            Ok(
                json!({"baseComponent":{"key":p.key},"paging":{"total":1},"components":[{"path":"src/main.rs"}]}),
            ),
        )
    };
    let none = BTreeSet::new();
    let changed = BTreeSet::from(["src/main.rs".to_string()]);
    let zero = json!([{"metric":"new_lines_to_cover","periods":[{"value":"0"}]}]);
    assert!(check_with_tree(&none, zero.clone(), Err("should not query tree".into())).is_ok());
    assert!(check(&changed, zero).is_err());
    assert!(check(&none, json!([])).is_err());
    let empty_tree = json!({"baseComponent":{"key":p.key},"paging":{"total":0},"components":[]});
    assert!(check_with_tree(&none, json!([]), Ok(empty_tree.clone())).is_ok());
    assert!(check_with_tree(&changed, json!([]), Ok(empty_tree.clone())).is_err());
    assert!(
        check_with_tree(
            &none,
            json!([]),
            Ok(json!({"baseComponent":{"key":p.key},"paging":{"total":0},"components":[{"path":"a.rs"}]}))
        )
        .is_err()
    );
    assert!(
        check_with_tree(
            &none,
            json!([]),
            Ok(json!({"baseComponent":{"key":"wrong"},"paging":{"total":0},"components":[]}))
        )
        .is_err()
    );
    assert!(
        check_with_tree(
            &none,
            json!([]),
            Ok(json!({"baseComponent":{"key":p.key},"components":[]}))
        )
        .is_err()
    );
    assert!(
        check_with_tree(
            &none,
            json!([]),
            Ok(json!({"baseComponent":{"key":p.key},"paging":{"total":0}}))
        )
        .is_err()
    );
    assert!(check_with_tree(&none, json!([]), Err("boom".into())).is_err());
    assert!(
        check_with_tree(
            &none,
            json!([{"metric":"new_lines_to_cover","value":"2"}]),
            Ok(empty_tree.clone())
        )
        .is_err()
    );
    assert!(
        check_with_tree(
            &none,
            json!([{"metric":"new_lines_to_cover","value":"bad"}]),
            Ok(empty_tree.clone())
        )
        .is_err()
    );
    assert!(
        check_with_tree(
            &none,
            json!([{"metric":"new_coverage","value":"bad"}]),
            Ok(empty_tree)
        )
        .is_err()
    );
    assert!(
        check_with_tree(
            &none,
            json!([{"metric":"new_coverage","value":"50"}]),
            Err("no tree".into())
        )
        .is_err()
    );
    assert!(
        p.confirm(&revision, "8", &none, |url| {
            if url.starts_with("project_pull_requests") {
                Ok(json!({"pullRequests":[{"key":"8","commit":{"sha":revision}}]}))
            } else {
                Ok(json!({"component":{"key":p.key}}))
            }
        })
        .is_err()
    );
    let mut new = json!([{"metric":"new_lines_to_cover","period":{"value":"2"}},{"metric":"new_coverage","period":{"value":"0"}}]);
    assert!(check(&changed, new.clone()).is_err());
    new[1]["period"]["value"] = json!("50");
    assert!(check(&none, new.clone()).is_err());
    assert!(check_with_tree(&changed, new, Ok(json!({"paging":{"total":1},"components":[{"path":"src/main.rs","measures":[{"metric":"new_coverage","period":{"value":"50"}}]}]}))).is_ok());
}

#[test]
fn daily_check_allows_only_commits_whose_import_may_still_be_running() {
    let id = |c: &str| c.repeat(40);
    let commit = |c: &str, time: &str, parents: &[&str]| {
        let parents: Vec<_> = parents.iter().map(|p| json!({"sha":id(p)})).collect();
        json!({"sha":id(c),"commit":{"committer":{"date":format!("2026-01-02T{time}Z")}},"parents":parents})
    };
    // Main is e, d, b, a. Commit c is a topic commit that e merged.
    let commits = json!([
        commit("e", "11:50:00", &["d", "c"]),
        commit("d", "11:30:00", &["b"]),
        commit("c", "09:30:00", &["b"]),
        commit("b", "09:00:00", &["a"]),
        commit("a", "08:00:00", &[]),
    ]);
    let check = |latest: Value, cutoff: &str| {
        verify::analysed(&commits, &latest, &format!("2026-01-02T{cutoff}Z"))
            .map(str::to_owned)
            .map_err(|e| e.to_string())
    };
    // The newest commit, one import behind and two imports behind.
    for c in ["e", "d", "b"] {
        assert_eq!(check(json!(id(c)), "10:00:00"), Ok(id(c)));
    }
    // Once the window has passed, only the newest commit will do.
    assert_eq!(check(json!(id("e")), "11:50:00"), Ok(id("e")));
    let mismatch = Err("SonarCloud revision mismatch".to_owned());
    for (latest, cutoff) in [
        (json!(id("d")), "11:50:00"), // The newest commit's import is overdue.
        (json!(id("b")), "11:40:00"), // An earlier import is overdue.
        (json!(id("a")), "10:00:00"), // The analysis is old.
        (json!(id("c")), "10:00:00"), // A topic commit was analysed.
        (json!(id("f")), "10:00:00"), // The analysed commit is not on main.
        (json!(id("f")), "07:00:00"), // The list ends without a match.
        (Value::Null, "10:00:00"),    // There is no analysis.
    ] {
        assert_eq!(check(latest, cutoff), mismatch);
    }
    for bad in [
        json!({}),
        json!([]),
        json!([{"sha":"main"}]),
        json!([{"sha":id("a")}]),
    ] {
        assert!(verify::analysed(&bad, &json!(id("b")), "").is_err());
    }
}

#[test]
fn daily_check_requires_a_covered_file_in_the_primary_language() -> Result<()> {
    let p = Project::lookup("yungSNAT/homebrew-tap")?;
    let sha = "d".repeat(40);
    let results = |url: &str| {
        let metrics =
            json!([{"metric":"coverage","value":"83.3"},{"metric":"lines_to_cover","value":"6"}]);
        if url.contains("p=1") {
            return Ok(json!({"components":[],"paging":{"total":101}}));
        }
        Ok(
            json!({"analyses":[{"revision":sha}],"component":{"key":p.key,"measures":metrics},
            "components":[{"path":"tap.rb","measures":metrics},{"path":"index.js","measures":metrics}]}),
        )
    };
    p.confirm(&sha, "", &BTreeSet::new(), results)?;
    p.confirm(&sha, "", &BTreeSet::from(["index.js".into()]), results)
}

/// A diff section that adds the lines a `+start[,count]` hunk header counts.
fn section(path: &str, hunk: &str) -> String {
    let count = hunk.split_once(',').map_or(Ok(1), |(_, n)| n.parse());
    let lines = "+x\n".repeat(count.unwrap_or(0));
    format!("diff --git a/{path} b/{path}\n+++ b/{path}\n@@ -0,0 +{hunk} @@\n{lines}")
}

fn added(paths: &[&str]) -> String {
    paths.iter().map(|p| section(p, "1,3")).collect()
}

fn omitted(diff: &str, settings: &str) -> Result<()> {
    let xml = concat!(
        r#"<coverage version="1"><file path="src/main.rs"><lineToCover lineNumber="1" covered="true"/></file>"#,
        r#"<file path="src/unix/io.rs"><lineToCover lineNumber="1" covered="true"/></file>"#,
        r#"<file path="pkg/__init__.py"></file><file path="pkg/a.py"><lineToCover lineNumber="1" covered="false"/></file></coverage>"#
    );
    let sources = std::collections::BTreeMap::from([
        ("src/new.rs", "use std::io;\nfn run() -> u8 {\n    1\n}\n"),
        (
            "src/tables.rs",
            "pub const RATES: [u8; 2] = [1, 2];\npub type Hook = fn(u8);\npub fn declared();\n// defn x {\n// fn x",
        ),
        (
            "src/lib.rs",
            "mod new;\n#[cfg(windows)]\n#[allow(dead_code)]\nmod windows;\npub mod tables;\n#[cfg(unix)]\nmod unix;\n",
        ),
        ("src/windows.rs", "fn open() {}\n"),
        ("src/unix/mod.rs", "fn open() {}\n"),
        ("src/gone.rs", "fn gone() {}\n"),
    ]);
    verify::omitted(
        xml,
        diff,
        || settings.to_owned(),
        |p| sources.get(p).map(|s| s.to_string()),
    )
}

#[test]
fn pr_fails_when_the_report_omits_a_changed_measured_source() {
    for (paths, named) in [
        (&["src/new.rs"][..], "src/new.rs"),
        (&["pkg/b.py", "src/gone.rs"], "pkg/b.py, src/gone.rs"),
    ] {
        let err = omitted(&added(paths), "").unwrap_err().to_string();
        assert_eq!(
            err,
            format!("coverage report omits changed sources: {named}")
        );
    }
}

#[test]
fn pr_with_only_out_of_scope_changes_passes_without_reading_settings() -> Result<()> {
    let outside = added(&[
        "README.md",
        "docs/x.py",
        "tools/other/main.rs",
        "src/main.rs",
    ]);
    let xml = r#"<coverage version="1"><file path="src/main.rs"/></coverage>"#;
    verify::omitted(xml, &outside, || unreachable!(), |_| unreachable!())?;
    omitted(&outside, "")?;
    let skipped = ["src/tests.rs", "src/io_tests.rs", "src/io-tests.rs"];
    omitted(&added(&skipped), "")?;
    omitted(
        "diff --git a/src/new.rs b/src/new.rs\n+++ b/src/new.rs\n@@ -3 +2,0 @@\n-x\n",
        "",
    )?;
    let excluded = added(&["pkg/test_b.py", "pkg/gen1.py"]);
    assert!(omitted(&excluded, "").is_err());
    omitted(
        &excluded,
        "# scope\nsonar.python.version=3.14\nsonar.exclusions=**/test_*.py,\nsonar.coverage.exclusions = pkg/gen?.py\n",
    )
}

#[test]
fn changed_files_without_executable_lines_pass() -> Result<()> {
    omitted(
        &added(&[
            "src/tables.rs",
            "src/lib.rs",
            "src/windows.rs",
            "src/unix/mod.rs",
            "pkg/__init__.py",
        ]),
        "",
    )
}

#[test]
fn deleted_and_renamed_files_need_only_their_new_path() -> Result<()> {
    let moved = concat!(
        "diff --git a/src/old.rs b/src/old.rs\n--- a/src/old.rs\n+++ /dev/null\n@@ -1,3 +0,0 @@\n-x\n-x\n-x\n",
        "diff --git a/src/main.rs b/src/main.rs\n--- /dev/null\n+++ b/src/main.rs\n@@ -0,0 +1,3 @@\n+x\n+x\n+x\n"
    );
    omitted(moved, "")?;
    let err = omitted(&moved.replace("src/main.rs", "src/new.rs"), "").unwrap_err();
    assert_eq!(
        err.to_string(),
        "coverage report omits changed sources: src/new.rs"
    );
    Ok(())
}

#[test]
fn malformed_reports_or_diffs_still_fail_closed() {
    let read = |_: &str| None;
    for (xml, diff) in [
        ("<coverage", "+++ b/src/main.rs\n@@ -0,0 +1 @@\n"),
        (r#"<coverage><file/></coverage>"#, ""),
        (r#"<coverage version="1"/>"#, "+++ b/x\n@@ -1 +bad @@\n"),
    ] {
        assert!(verify::omitted(xml, diff, String::new, read).is_err());
    }
}

#[test]
fn named_files_without_lines_count_only_for_the_omission_check() -> Result<()> {
    let main = "SF:src/main.rs\nDA:1,1\nend_of_record\n";
    let written = convert("a.lcov", main)?;
    let lcov = format!("SF:src/absent.rs\nend_of_record\n{main}");
    let xml = r#"<coverage><class filename="src/absent.rs"/><class filename="src/main.rs"><line hits="1" number="1"/></class></coverage>"#;
    let diff = &section("src/absent.rs", "1");
    for (name, report) in [("a.lcov", lcov.as_str()), ("c.xml", xml)] {
        assert_eq!(convert(name, report)?, written);
        let names = data(name, report)?.names();
        verify::omitted(&names, diff, || unreachable!(), |_| unreachable!())?;
    }
    assert!(verify::omitted(&written, diff, String::new, |_| None).is_err());
    Ok(())
}

/// Check added files against a report that measures a file in each folder.
fn scoped(paths: &[&str], settings: &str) -> Result<()> {
    let xml = concat!(
        r#"<coverage version="1"><file path="crate/tests/a.rs"/><file path="crate/examples/a.rs"/>"#,
        r#"<file path="crate/benches/a.rs"/><file path="tool/main.rs"/><file path="tool/src/main.rs"/>"#,
        r#"<file path="app/src/main.rs"/><file path="app/src/net/udp.rs"/><file path="pkg/a.py"/></coverage>"#
    );
    let body = "fn run() {}\n";
    let sources = std::collections::BTreeMap::from([
        ("tool/src/build.rs", body),
        (
            "app/src/main.rs",
            concat!(
                "#[cfg(unix)]\nmod cli;\n#[cfg(windows)]\n/// Shell.\n// Note.\nmod shell;\n",
                "// cfg(unix) helpers\nmod plain;\nmod win;\nfn main() {}\n"
            ),
        ),
        ("app/src/cli.rs", body),
        ("app/src/shell.rs", body),
        ("app/src/plain.rs", body),
        ("app/src/win.rs", "#![cfg(windows)]\nfn open() {}\n"),
        ("app/src/net.rs", "#[cfg(unix)]\nmod tcp;\n"),
        ("app/src/net/tcp.rs", body),
        (
            "app/src/hash.rs",
            "pub fn digest(d: &[u8]) -> [u8; 32] {\n    [d[0]; 32]\n}\n",
        ),
        (
            "app/src/hook.rs",
            "pub type Hook = fn (&[u8]) -> [u8; 32];\npub struct Digest {}\n",
        ),
        (
            "app/src/docs.rs",
            "//! ```\n//! fn main() { run(); }\n//! ```\n/// fn helper() {}\npub const X: u8 = 1;\n",
        ),
    ]);
    verify::omitted(
        xml,
        &added(paths),
        || settings.to_owned(),
        |p| sources.get(p).map(|s| s.to_string()),
    )
}

#[test]
fn skipped_paths_are_decided_by_their_patterns() -> Result<()> {
    let skipped = [
        "crate/tests/b.rs",
        "crate/examples/b.rs",
        "crate/benches/b.rs",
        "tool/build.rs",
    ];
    scoped(&skipped, "")?;
    let err = scoped(&["tool/src/build.rs"], "").unwrap_err();
    assert_eq!(
        err.to_string(),
        "coverage report omits changed sources: tool/src/build.rs"
    );
    assert!(scoped(&["pkg/check_b.py"], "").is_err());
    scoped(&["pkg/check_b.py"], "sonar.test.inclusions=**/check_*.py\n")
}

#[test]
fn rust_files_that_coverage_cannot_measure_pass() -> Result<()> {
    scoped(
        &[
            "app/src/cli.rs",
            "app/src/shell.rs",
            "app/src/win.rs",
            "app/src/net/tcp.rs",
            "app/src/hook.rs",
            "app/src/docs.rs",
        ],
        "",
    )?;
    let err = scoped(&["app/src/plain.rs", "app/src/hash.rs"], "").unwrap_err();
    assert_eq!(
        err.to_string(),
        "coverage report omits changed sources: app/src/hash.rs, app/src/plain.rs"
    );
    Ok(())
}

#[test]
fn changed_lines_that_look_like_headers_stay_with_their_file() -> Result<()> {
    // The added line `++ b/src/other.rs` and removed line `-- a/src/other.rs`.
    let diff = concat!(
        "diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n",
        "@@ -1 +1,2 @@\n--- a/src/other.rs\n+++ b/src/other.rs\n+x\n",
        "@@ -5,0 +7,3 @@ fn main() {\n+x\n+x\n+x\n"
    );
    let report = |path: &str| {
        format!(
            r#"<coverage version="1"><file path="{path}"><lineToCover lineNumber="8" covered="false"/></file></coverage>"#
        )
    };
    assert_eq!(
        verify::expected(&report("src/main.rs"), Some(diff))?,
        BTreeSet::from(["src/main.rs".to_owned()])
    );
    assert!(verify::expected(&report("src/other.rs"), Some(diff))?.is_empty());
    let read = |_: &str| None;
    verify::omitted(&report("src/main.rs"), diff, String::new, read)?;
    let err = verify::omitted(&report("src/other.rs"), diff, String::new, read).unwrap_err();
    assert_eq!(
        err.to_string(),
        "coverage report omits changed sources: src/main.rs"
    );
    Ok(())
}

#[test]
fn spaced_paths_keep_their_name_and_quoted_paths_fail_closed() -> Result<()> {
    // Headers as git prints them: a tab after a name with a space, and
    // quotes around a name with a quotation mark.
    let spaced = concat!(
        "diff --git a/src/my file.rs b/src/my file.rs\nnew file mode 100644\n",
        "--- /dev/null\n+++ b/src/my file.rs\t\n@@ -0,0 +1 @@\n+fn a() {}\n"
    );
    let quoted = concat!(
        "diff --git \"a/src/q\\\"uote.rs\" \"b/src/q\\\"uote.rs\"\nnew file mode 100644\n",
        "--- /dev/null\n+++ \"b/src/q\\\"uote.rs\"\n@@ -0,0 +1 @@\n+fn b() {}\n"
    );
    let report = |path: &str| {
        format!(
            r#"<coverage version="1"><file path="{path}"><lineToCover lineNumber="1" covered="false"/></file></coverage>"#
        )
    };
    let (main, read) = (report("src/main.rs"), |_: &str| None);
    assert_eq!(
        verify::expected(&report("src/my file.rs"), Some(spaced))?,
        BTreeSet::from(["src/my file.rs".to_owned()])
    );
    verify::omitted(&report("src/my file.rs"), spaced, String::new, read)?;
    let err = verify::omitted(&main, spaced, String::new, read).unwrap_err();
    assert_eq!(
        err.to_string(),
        "coverage report omits changed sources: src/my file.rs"
    );
    for result in [
        verify::expected(&main, Some(quoted)).map(drop),
        verify::omitted(&main, quoted, String::new, read),
    ] {
        assert_eq!(result.unwrap_err().to_string(), "unsupported diff path");
    }
    Ok(())
}

/// A deleted, a changed, a new and a mode-only file, with omitted hunk counts.
const STRUCTURED: &str = concat!(
    "diff --git a/src/gone.rs b/src/gone.rs\ndeleted file mode 100644\n",
    "--- a/src/gone.rs\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-fn gone() {}\n-\n",
    "diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n",
    "@@ -3 +3 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n",
    "@@ -9,0 +10,2 @@ fn main() {\n+a\n+b\n",
    "diff --git a/src/new.rs b/src/new.rs\nnew file mode 100644\n",
    "--- /dev/null\n+++ b/src/new.rs\n@@ -0,0 +1 @@\n+fn new() {}\n",
    "diff --git a/src/mode.rs b/src/mode.rs\nold mode 100644\nnew mode 100755\n"
);

#[test]
fn hunks_follow_git_diff_structure() -> Result<()> {
    let measured = |lines: &[(&str, u32)]| {
        let files: String = lines
            .iter()
            .map(|(p, n)| {
                format!(
                    r#"<file path="{p}"><lineToCover lineNumber="{n}" covered="false"/></file>"#
                )
            })
            .collect();
        verify::expected(
            &format!(r#"<coverage version="1">{files}</coverage>"#),
            Some(STRUCTURED),
        )
    };
    let all = [
        ("src/gone.rs", 1),
        ("src/main.rs", 3),
        ("src/new.rs", 1),
        ("src/mode.rs", 1),
    ];
    let found = BTreeSet::from(["src/main.rs".to_owned(), "src/new.rs".to_owned()]);
    assert_eq!(measured(&all)?, found);
    assert_eq!(measured(&[("src/main.rs", 11)])?.len(), 1);
    assert!(measured(&[("src/main.rs", 4), ("src/main.rs", 12)])?.is_empty());
    Ok(())
}

#[test]
fn malformed_or_truncated_hunks_fail_closed() {
    let diff = STRUCTURED;
    let fail = |diff: &str| {
        verify::expected("<coverage/>", Some(diff))
            .unwrap_err()
            .to_string()
    };
    let end = diff.find("+fn new()").unwrap();
    assert_eq!(fail(&diff[..end]), "truncated diff hunk");
    for (from, to, message) in [
        // A hunk cut short by the next file, a context line and an extra line.
        ("-\n", "", "invalid diff hunk"),
        ("+a\n", " a\n", "invalid diff hunk"),
        ("+b\n", "+b\n+c\n", "invalid diff line"),
        // Malformed hunk headers and a hunk without a file header.
        ("@@ -3 +3 @@", "@@ -3 +3", "invalid diff hunk"),
        ("@@ -3 +3 @@", "@@ +3 -3 @@", "invalid diff hunk"),
        ("@@ -3 +3 @@", "@@ -3 +x @@", "invalid diff hunk"),
        (
            "@@ -3 +3 @@",
            "@@ -3 +4294967295,1 @@",
            "invalid diff range",
        ),
        ("+++ b/src/new.rs\n", "", "diff hunk outside a file"),
        (
            &diff[..diff.find("@@ -1,2").unwrap()],
            "",
            "diff hunk outside a file",
        ),
    ] {
        let broken = diff.replacen(from, to, 1);
        assert_ne!(broken, diff);
        assert_eq!(fail(&broken), message, "{to}");
    }
    // More lines of one kind than the header counts, and a file header
    // between 2 hunks of one file.
    for (hunks, message) in [
        ("@@ -1 +1,2 @@\n-a\n-b\n+c\n", "invalid diff hunk"),
        ("@@ -1,2 +1 @@\n-a\n+b\n+c\n", "invalid diff hunk"),
        (
            "@@ -1 +1 @@\n-a\n+b\n+++ b/x.rs\n@@ -3 +3 @@\n-c\n+d\n",
            "invalid diff line",
        ),
    ] {
        let file = format!("diff --git a/x.rs b/x.rs\n+++ b/x.rs\n{hunks}");
        assert_eq!(fail(&file), message, "{hunks}");
    }
}

#[test]
fn merged_or_unprefixed_names_fail_closed() {
    // 2 new files as git prints them, one named with U+FFFD and one with the
    // invalid byte 0xFF in its place: lossy decoding gives both one name.
    let mut bytes = Vec::new();
    for name in [&b"src2\xef\xbf\xbd.rs"[..], b"src2\xff.rs"] {
        bytes.extend([&b"diff --git a/"[..], name, b" b/", name].concat());
        bytes.extend(b"\nnew file mode 100644\nindex 0000000..fab87b4\n");
        bytes.extend([&b"--- /dev/null\n+++ b/"[..], name, b"\n"].concat());
        bytes.extend(b"@@ -0,0 +1 @@\n+fn n() {}\n");
    }
    let merged = String::from_utf8_lossy(&bytes);
    let unprefixed = "diff --git a/x.rs b/x.rs\n--- x.rs\n+++ x.rs\n@@ -0,0 +1 @@\n+fn n() {}\n";
    let mnemonic = unprefixed.replace("+++ x", "+++ w/x");
    for diff in [&merged, unprefixed, &mnemonic] {
        let err = verify::expected("<coverage/>", Some(diff)).unwrap_err();
        assert_eq!(err.to_string(), "unsupported diff path", "{diff}");
    }
}

#[test]
fn workflow_lists_the_measured_source_types() {
    // The import workflow repeats the reader's pathspecs in 2 git commands.
    let workflow = include_str!("../../../.github/workflows/import-coverage.yml");
    let lists: Vec<_> = workflow.lines().filter(|l| l.contains("'*.rs'")).collect();
    assert_eq!(lists.len(), 2);
    for line in lists {
        let quoted: Vec<_> = line.split('\'').skip(1).step_by(2).collect();
        assert_eq!(quoted, verify::SOURCES, "{line}");
    }
}

#[test]
fn pr_with_only_powershell_changes_is_measured() -> Result<()> {
    assert!(verify::SOURCES.contains(&"*.ps1"));
    let diff = section("scripts/install.ps1", "1,2");
    let xml = concat!(
        r#"<coverage version="1">"#,
        r#"<file path="scripts/install.ps1"><lineToCover lineNumber="1" covered="true"/></file>"#,
        r#"</coverage>"#
    );
    let paths = verify::expected(xml, Some(&diff))?;
    assert_eq!(paths, BTreeSet::from(["scripts/install.ps1".to_owned()]));
    verify::omitted(xml, &diff, || unreachable!(), |_| unreachable!())?;
    let p = project();
    let revision = "a".repeat(40);
    let metrics = json!([{"metric":"new_lines_to_cover","periods":[{"value":"7"}]},{"metric":"new_coverage","periods":[{"value":"100.0"}]}]);
    p.confirm(&revision, "8", &paths, |url| {
        if url.starts_with("project_pull_requests") {
            Ok(json!({"pullRequests":[{"key":"8","commit":{"sha":revision}}]}))
        } else {
            Ok(json!({"component":{"key":p.key,"measures":metrics},"components":[{"path":"scripts/install.ps1","measures":metrics}],"paging":{"total":1}}))
        }
    })?;
    let sibling = concat!(
        r#"<coverage version="1">"#,
        r#"<file path="scripts/other.ps1"><lineToCover lineNumber="1" covered="true"/></file>"#,
        r#"</coverage>"#
    );
    let err = verify::omitted(sibling, &diff, String::new, |_| None)
        .unwrap_err()
        .to_string();
    assert_eq!(
        err,
        "coverage report omits changed sources: scripts/install.ps1"
    );
    Ok(())
}
