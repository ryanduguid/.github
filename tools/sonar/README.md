# SonarCloud coverage

The [shared workflow](../../.github/workflows/import-coverage.yml) checks coverage
from successful GitHub Actions builds. The build runs the tests and publishes
LCOV or Cobertura. The reader merges measured lines and branches, checks their
paths against the Git revision and writes SonarCloud generic coverage XML.
Existing Codecov uploads and quality gates still run.

## Use a public project

Each row in [projects.tsv](projects.tsv) binds a public repository and its numeric
ID to its SonarCloud organisation, project, default branch, workflow file and
coverage artefact names. The reader finds the row by ID, so it still works after
a repository is renamed. A trailing asterisk matches a non-empty suffix.
The build's run name records the PR number, target branch, base and tested
merge. GitHub sometimes omits the PR link on forks. The reader checks both
parents of that merge and requires the same run name on companion builds.
The caller names the build workflow and pins this reusable workflow to a full
commit. Keep the event filter and the project row in sync if the build moves.
When the reader changes, commit it first. Then update the 3 reader references
in the workflow to that reviewed commit. The reader test checks that all 3
references resolve to the same source tree as the tested change.

1. Keep automatic analysis enabled. Leave the repository variable
   `SONAR_CI_MODE` unset for verification. Check a successful default branch
   build and a pull request build, including a fork where available. Use the
   coverage workflow's manual input to replay a successful run by ID. Older
   pull request runs without the tested merge need a new build.
2. Confirm the revision, report sources and the project returned by GitHub
   authentication in the workflow summary. Verification never publishes.
3. After those checks pass, disable automatic analysis for this project,
   set `SONAR_CI_MODE` to `live` and replay the current default branch run.
   Confirm a passing quality gate, the same revision and positive coverage on
   a measured source file. Repeat for open pull requests. If activation fails,
   restore verification mode and automatic analysis for that project.

The default branch workflow reads reports as data. It never runs a contributor's
build scripts. A separate job checks the sealed inputs and current build again
before requesting short-lived project authentication. The scanner uses the
default branch analysis scope and the reviewed project key.

A live scan fails on missing or zero coverage. A pull request may have no
coverable changes when both the report and the service show none. It fails
when its report leaves out a changed source that has added lines and sits
beside a reported file of the same type. The check reads only measured source
types from the diff: `.rs`, `.py`, `.js`, `.mjs`, `.cjs`, `.ts`, `.tsx`, `.rb`
and `.ps1` files. A file the report names without line records counts as present.
Tests, examples, benchmarks, test modules and build scripts outside a `src`
directory are exempt, as are Rust files without a
function body, files with a `#![cfg(...)]` attribute and modules declared
under a single-line `cfg` attribute in `lib.rs`, `main.rs`, `mod.rs` or the
parent `{dir}.rs`. The check also applies `sonar.exclusions`,
`sonar.test.inclusions` and `sonar.coverage.exclusions` when they are
single-line `key=value` comma lists in `.sonarcloud.properties` on the default
branch. It does not see exclusions set only in SonarCloud's web settings or
modules gated through `cfg_if!`, `cfg_attr(..., path = ...)`, attributes that
span several lines or inline parent modules. Exclude such files in the default
branch's `.sonarcloud.properties`.

A daily check compares the published revision with the default branch and requires
positive coverage on a primary-language file even if the producer stops running.
A commit has 2 hours to finish its build and import. Until then the check accepts
the analysis of an earlier commit, provided no other commit after that one is
more than 2 hours old.

## Check a change

Run these commands here. The command tests provide offline responses for
GitHub, SonarCloud, Git and the archive checksum tool.

```sh
cargo build --locked
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo audit --deny unsound --deny yanked
cargo llvm-cov --locked --lcov --output-path sonar-reader.lcov
```
