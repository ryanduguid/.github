use drift_report::api::{Response, parse_included};
use drift_report::binaries::{is_binary_path, parse_manifest};
use drift_report::{configured_ecosystems, ecosystem, form_labels, uses};

#[test]
fn included_output_splits_into_status_next_page_and_body() {
    let crlf = "HTTP/2.0 200 OK\nContent-Type: application/json\r\nLink: <https://api.github.com/user/repos?page=2>; rel=\"next\", <https://api.github.com/user/repos?page=3>; rel=\"last\"\r\n\r\n[1]\n\n[2]";
    assert_eq!(
        parse_included(crlf),
        Some(Response {
            status: 200,
            next: Some("user/repos?page=2".to_owned()),
            body: "[1]\n\n[2]".to_owned()
        })
    );
    let lf = "HTTP/2.0 404 Not Found\nlink: <https://example.test/x?page=1>; rel=\"prev\"\n\n{}";
    assert_eq!(
        parse_included(lf),
        Some(Response {
            status: 404,
            next: None,
            body: "{}".to_owned()
        })
    );
    let elsewhere =
        "HTTP/2.0 200 OK\nLink: <https://example.test/api/v3/x?page=2>; rel=\"next\"\n\n";
    assert_eq!(
        parse_included(elsewhere)
            .and_then(|response| response.next)
            .as_deref(),
        Some("https://example.test/api/v3/x?page=2")
    );
    assert_eq!(parse_included("HTTP/2.0 200 OK\nno blank line"), None);
    assert_eq!(parse_included("not a status line\n\n{}"), None);
    assert_eq!(parse_included(""), None);
}

#[test]
fn forms_name_their_labels_inline_or_as_a_list() {
    assert_eq!(
        form_labels("name: x\nlabels: [\"bug\", 'help wanted', ]\n"),
        ["bug", "help wanted"]
    );
    assert_eq!(
        form_labels("labels:\n  - \"a\"\n  - b\nbody: []\n"),
        ["a", "b"]
    );
    assert!(form_labels("name: x\nbody: []\n").is_empty());
    assert_eq!(
        form_labels("labels: [bug, question] # applied on open\n"),
        ["bug", "question"]
    );
    assert_eq!(form_labels("labels:\n  - bug # first\n"), ["bug"]);
    assert_eq!(
        form_labels("labels: [\"bug #urgent\", 'it''s #2']\t# quoted hashes stay\n"),
        ["bug #urgent", "it''s #2"]
    );
    assert_eq!(form_labels("labels: # none inline\n  - a\n"), ["a"]);
}

#[test]
fn an_escaped_double_quote_does_not_end_the_scalar() {
    assert_eq!(
        form_labels("labels: [\"a \\\" #b\", \"c\\\\\"] # d\n"),
        ["a \\\" #b", "c\\\\"]
    );
    assert_eq!(form_labels("labels:\n  - \"a \\\" #b\"\n"), ["a \\\" #b"]);
    assert_eq!(form_labels("labels:\n  - 'a \\' # b\n"), ["a \\"]);
}

#[test]
fn the_caller_line_is_found_in_a_job_or_a_step() {
    let target = "o/release-policy/.github/workflows/attribution-policy.yml@abc";
    assert_eq!(
        uses(&format!("jobs:\n  a:\n    uses: {target} # v1\n")).as_deref(),
        Some(target)
    );
    assert_eq!(
        uses(&format!("steps:\n  - uses: {target}\n")).as_deref(),
        Some(target)
    );
    assert_eq!(
        uses(&format!("    uses: \"{target}\" # quoted\n")).as_deref(),
        Some(target)
    );
    assert_eq!(
        uses(&format!(
            "# uses: {target}\n  uses: actions/checkout@v7\n  uses:\n"
        )),
        None
    );
    let local = "./.github/workflows/attribution-policy.yml";
    assert_eq!(
        uses(&format!("    uses: {local}\n")).as_deref(),
        Some(local)
    );
    assert_eq!(
        uses("    uses: o/r/.github/workflows/attribution-policy.yml.old@abc\n"),
        None
    );
}

#[test]
fn manifests_map_to_their_ecosystems() {
    let cases = [
        (".github/workflows/ci.yml", Some("github-actions")),
        ("crates/a/Cargo.toml", Some("cargo")),
        ("rust-toolchain.toml", Some("rust-toolchain")),
        ("tools/x/rust-toolchain", Some("rust-toolchain")),
        ("package.json", Some("npm")),
        ("pyproject.toml", Some("pip")),
        ("setup.py", Some("pip")),
        ("Pipfile", Some("pip")),
        ("requirements-dev.txt", Some("pip")),
        ("go.mod", Some("gomod")),
        ("Gemfile", Some("bundler")),
        ("composer.json", Some("composer")),
        ("pom.xml", Some("maven")),
        ("build.gradle.kts", Some("gradle")),
        ("Dockerfile", Some("docker")),
        ("src/App.csproj", Some("nuget")),
        ("infra/main.tf", Some("terraform")),
        ("README.md", None),
        ("requirements.md", None),
        ("web/node_modules/x/package.json", None),
        ("tests/data/Cargo.toml", None),
    ];
    for (path, want) in cases {
        assert_eq!(ecosystem(path), want, "{path}");
    }
}

#[test]
fn dependabot_ecosystems_are_read_from_each_entry() {
    let tabbed: Vec<String> = configured_ecosystems("  - package-ecosystem: cargo\t# note\n")
        .into_iter()
        .collect();
    assert_eq!(tabbed, ["cargo"]);
    let config = "updates:\n  - package-ecosystem: \"npm\" # web\n    directory: /\n  -   package-ecosystem: 'cargo'\n";
    let found: Vec<String> = configured_ecosystems(config).into_iter().collect();
    assert_eq!(found, ["cargo", "npm"]);
}

#[test]
fn binary_paths_match_opaque_formats_and_skip_svg() {
    for path in [
        "report.pdf",
        "docs/scan.PDF",
        "img.png",
        "a/b/CARD.PNG",
        "foo.tar.png",
        ".png",
        "a.jpg",
        "a.jpeg",
        "a.webp",
        "a.gif",
        "a.ico",
        "a.bmp",
        "a.tif",
        "a.tiff",
        "a.avif",
        "sheet.xlsx",
        "memo.DOCX",
    ] {
        assert!(is_binary_path(path), "{path}");
    }
    for path in [
        "banner.svg",
        ".github/assets/badge.SVG",
        "README.md",
        "Makefile",
        "dir.png/notes.txt",
        "foo.png.txt",
        "report.",
    ] {
        assert!(!is_binary_path(path), "{path}");
    }
}

#[test]
fn manifest_parses_declarations_and_rejects_malformed_or_traversal_lines() {
    let ok = "# Binaries\r\n\r\n## Assets\n- `card.png`: Social card\n- `a.pdf`: Has `: colon\n";
    let (declared, errors) = parse_manifest("assets/BINARIES.md", ok);
    let names: Vec<&str> = declared.iter().map(String::as_str).collect();
    assert_eq!(names, ["a.pdf", "card.png"]);
    assert!(errors.is_empty(), "{errors:?}");

    let bad = "\u{feff}# Bom\n\u{feff}\n####### Too deep\n#nospace\nplain prose\n- card.png: no ticks\n\
               - `../card.png`: up\n- `sub/card.png`: slash\n- `a\\b.png`: backslash\n\
               - `..`: dotdot\n- `.`: dot\n- `*.png`: glob\n- ` card.png`: space\n\
               - `a.png`:   \n- `dup.png`: one\n- `dup.png`: two\n- `bad\x07.png`: ctrl\n\
               - `bidi\u{202e}.png`: bidi\n- `zw\u{200b}.png`: zw\n- `alm\u{061c}.png`: alm\n\
               - `tag\u{e0020}.png`: tag\n";
    let (declared, errors) = parse_manifest("BINARIES.md", bad);
    assert_eq!(
        declared.iter().map(String::as_str).collect::<Vec<_>>(),
        ["dup.png"]
    );
    assert_eq!(errors.len(), 20, "{errors:?}");
}
