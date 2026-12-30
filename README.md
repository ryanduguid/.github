<p align="center">
  <picture>
    <source media="(max-width: 600px) and (prefers-color-scheme: light)" srcset=".github/assets/banner-phone-light.svg">
    <source media="(max-width: 600px)" srcset=".github/assets/banner-phone.svg">
    <source media="(prefers-color-scheme: light)" srcset=".github/assets/banner-light.svg">
    <img src=".github/assets/banner.svg" width="100%" alt=".github. Default community files for every repository. Pixel art of a signpost with two arrow boards beside the .github wordmark in slab-serif block letters.">
  </picture>
</p>

<div align="center">

[![forms](https://github.com/ryanduguid/.github/actions/workflows/forms.yml/badge.svg?branch=main)](https://github.com/ryanduguid/.github/actions/workflows/forms.yml)
[![Codecov](https://codecov.io/gh/ryanduguid/.github/graph/badge.svg)](https://codecov.io/gh/ryanduguid/.github)
[![Mutation score (binary drift checks)](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fryanduguid%2F.github%2Fmain%2F.github%2Fmutation-score%2Fbadge.json)](.github/mutation-score/report.md)<br>
[![SonarCloud](https://sonarcloud.io/api/project_badges/measure?project=ryanduguid_.github&metric=alert_status)](https://sonarcloud.io/summary/new_code?id=ryanduguid_.github)
[![Codacy code quality](https://app.codacy.com/project/badge/Grade/e1ac7f96416b4b379e8d02ae0c792754)](https://app.codacy.com/gh/ryanduguid/.github/dashboard)
[![CodeQL](https://github.com/ryanduguid/.github/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/ryanduguid/.github/actions/workflows/codeql.yml)
[![dependency status](https://deps.rs/repo/github/ryanduguid/.github/status.svg?path=tools/drift)](https://deps.rs/repo/github/ryanduguid/.github?path=tools/drift)<br>
[![OpenSSF Scorecard](https://raw.githubusercontent.com/ryanduguid/.github/badges/ryanduguid/.github.svg)](https://scorecard.dev/viewer/?uri=github.com/ryanduguid/.github)
[![OpenSSF Best Practices](https://www.bestpractices.dev/projects/16648/badge)](https://www.bestpractices.dev/projects/16648)<br>
[![licence: CC BY 4.0](.github/assets/badges/licence.svg)](LICENSE)

[What a repository inherits](#what-a-repository-inherits) · [Scorecard badges](#scorecard-badges) · [Drift report](#drift-report) · [What this repository keeps](#what-this-repository-keeps-to-itself) · [Licence](#licence)

</div>

> [!IMPORTANT]
> **Licence and attribution:** Copyright 2026 Ryan Duguid (`https://github.com/ryanduguid`). This repository is licensed under Creative Commons Attribution 4.0 International (CC BY 4.0; see [`LICENSE`](LICENSE) and [`NOTICE`](NOTICE)). Redistributions and adaptations are required under CC BY 4.0 section 3(a) to credit Ryan Duguid, link to `LICENSE` (or `https://creativecommons.org/licenses/by/4.0/`), indicate changes made and retain `LICENSE`, `NOTICE` and copyright notices (see [`AGENTS.md#reusing-this-code`](AGENTS.md#reusing-this-code)).

`.github` is the community health repository for
[@ryanduguid](https://github.com/ryanduguid): default community health files
for anyone reporting to or contributing to the account's repositories, including
issue forms, a private vulnerability report form, a pull request template and
contributing, security, support and accessibility policies.

GitHub applies these account-level defaults to every repository owned by
@ryanduguid, public or private, that does not provide its own version. The
defaults do not appear in that repository's file browser or Git history.

Private repositories differ in 2 ways. GitHub enforces required form fields only
in public repositories, and the private vulnerability report form works only
where private vulnerability reporting is on, which GitHub documents for public
repositories.

The templates and forms ask for fabricated examples and keep client, taxpayer,
credential and other sensitive data out of public discussion. This wording
guides reporters; it enforces nothing, because a form cannot check what someone
pastes.

## What a repository inherits

A `ryanduguid` repository can inherit up to 11 files from `.github`, subject to its own copies and the GitHub limits below:

| File | What it does |
| --- | --- |
| `ACCESSIBILITY.md` | States the accessibility aims and known barriers, and how to report a barrier. It makes no conformance claim. |
| `CODE_OF_CONDUCT.md` | Sets the behaviour standard for issues, pull requests and discussions, including the rule against posting someone else's real data. |
| `CONTRIBUTING.md` | Explains how to strip data before opening anything and which issue form to use. It requires a primary-source citation for any changed rate, threshold or deadline, and says what contributors and reviewers who use AI tools are responsible for. |
| `SECURITY.md` | Points a suspected vulnerability at the affected repository's private reporting feature instead of a public issue, and states the acknowledgement window. |
| `SUPPORT.md` | Routes bug reports, security reports and tax or accounting questions to the right channel, and says what these repositories are not. |
| `.github/ISSUE_TEMPLATE/bug_report.yml` | The bug form: a data-boundary checkbox, the actual result, the reproduction command and the smallest fabricated input. |
| `.github/ISSUE_TEMPLATE/content_correction.yml` | The correction form for a wrong statement in a page, guide or skill: a data-boundary checkbox, where it is, the exact wording and the correct position with its primary source. |
| `.github/ISSUE_TEMPLATE/feature_request.yml` | The feature or change form: a data-boundary checkbox, the workflow problem it solves and the proposal. |
| `.github/ISSUE_TEMPLATE/config.yml` | Turns off blank issues and offers the contact links for a security report and for tax or accounting advice. |
| `.github/VULNERABILITY_REPORT.yml` | The private vulnerability report form: a data-boundary checkbox, then the summary, details, proof of concept, impact and any suggested mitigation. |
| `.github/PULL_REQUEST_TEMPLATE.md` | The pull request body: what changes, why with a primary source, verification commands and results, a final review tied to the head commit, and the merge checklist. |

A repository's own copy of any of these files overrides the default, and GitHub
then ignores the version here for that repository. A repository with its own
`.github/ISSUE_TEMPLATE` folder uses none of the default forms, so its forms need
the same data wording.

The [shared review process](docs/pr-review-process.md) explains the final record
and the evidence needed to assess reviewer usefulness and cost. Repositories
with their own templates need to adopt the same fields explicitly.

## Scorecard badges

The OpenSSF Scorecard badges in the account's READMEs are SVGs on this
repository's `badges` branch. GitHub's image proxy times out on Shields.io, so
`.github/workflows/scorecard-badges.yml` fetches each listed repository's badge
from Shields.io once a day and commits any change to that branch as a single
replacement commit. A repository with no score keeps its last badge and is reported as a
warning; the run fails only if Shields.io cannot be reached for a repository or
no repository has a score. To give a new repository a badge, add it to the list in that workflow.

## Drift report

`tools/drift` is a Rust tool that lists which of an owner's
repositories, forks and archived ones aside, differ from the standard this
repository sets:

| Column | Standard |
| --- | --- |
| Labels | Each label an issue form here applies, with the name, colour and description this repository gives it. |
| Dependabot | `.github/dependabot.yml` exists and has an entry for each ecosystem whose manifests are in the tree, skipping test fixtures and vendored code. |
| Attribution caller | `.github/workflows/no-ai-attribution.yml` calls the attribution policy at the same commit SHA as this repository's caller. |
| Commit hook | `.githooks/commit-msg` is the same Git blob as this repository's. |
| Required check | The default branch requires `Attribution policy`, through a ruleset or branch protection. |
| Declared binaries | Every committed `.pdf`, raster image, `.xlsx` or `.docx` file is declared in a `BINARIES.md` manifest in its own folder. |
| Immutable releases | Immutable releases are enabled (`GET /repos/{owner}/{repo}/immutable-releases`, `enabled`). |
| Push protection | Secret scanning push protection is enabled (`security_and_analysis.secret_scanning_push_protection` in `GET /repos/{owner}/{repo}`). |
| Branch ruleset | Deletion of, and force pushes to, the default branch are each blocked by an active ruleset (`deletion` and `non_fast_forward` in `GET /repos/{owner}/{repo}/rules/branches/{branch}`) or by branch protection (`allow_deletions` and `allow_force_pushes` with `enabled: false` in `GET /repos/{owner}/{repo}/branches/{branch}/protection`). |

```sh
cd tools/drift
cargo run --release -- ryanduguid --json drift.json
```

It prints a Markdown table, writes JSON with `--json` and exits 0; with
`--fail-on-drift` it exits 1 when any repository drifts. It exits 2 on a usage
error and 3 when no report could be made. Without `--apply` it sends GET
requests only, through the `gh` CLI, which uses `GH_TOKEN`, `GITHUB_TOKEN` or its
stored login.

### Applying the Dependabot fix

`--apply` turns the Dependabot column into a plan: for each drifting repository it
prints the file it would write, either a new `.github/dependabot.yml` or entries
appended to the existing file, with one weekly entry and a 7 day cooldown for each
manifest directory of an ecosystem that has none. It is a dry run: nothing is written.

```sh
cargo run --release -- ryanduguid --apply                    # print the plan
cargo run --release -- ryanduguid --apply --open-prs         # open the draft pull requests
cargo run --release -- ryanduguid --apply --open-prs --repo ryanduguid.github.io
```

`--open-prs` creates the branch `ryan/drift-apply-dependabot` from the default
branch, commits the file to it and opens one draft pull request into the default branch,
for each repository in the plan. It never pushes to a default branch, never opens a
pull request for a repository that is not in the report (`--repo` names must be in it)
and refuses to run unless the signed-in account is the owner. A repository whose branch
already has an open pull request from an earlier run, whatever the branch's date, is skipped, so a
second run opens nothing twice; a branch left with no pull request (a write that stopped
part way) is reported as 'stranded branch, no PR' and the run exits 3. A Dependabot file
that is not plain block style with one document, one line ending and its `updates:` list
last, or a repository with a manifest directory outside ASCII letters, digits and `. _ - /`,
is left for a person. The new entries keep the file's own line ending.

The tool makes 3 writes (a branch, a file on it and a pull request) and no others: it
writes to no settings, ruleset, secret or label endpoint. Labels are repository settings
that the standard keeps as repository labels, not as a file a workflow syncs, so `--apply`
never changes them.

### Previewing label diffs

`--apply --labels` prints a deterministic dry-run diff of the labels each repository is
missing or defines differently, sorted by repository and label name. It never writes to
GitHub and cannot be combined with `--open-prs`.

```sh
cargo run --release -- ryanduguid --apply --labels
cargo run --release -- ryanduguid --apply --labels --label-overrides overrides.json --repo .github
```

`--label-overrides <FILE>` loads per-repository overrides from a JSON file keyed by
repository name and then standard label name, where each entry sets `color` (6 hex digits
without `#`), `description` or both. An override replaces only those fields when computing
that repository's label diff.

The `Drift report` workflow runs every Monday and on demand, writing the table to
the job summary and the JSON to an artefact. After loading the standard from
`.github` (its metadata, tree, workflow and issue-form files via the Contents API
and labels), repository listing calls `GET /user`: when the token returns 401 or
403 (as with the workflow's `GITHUB_TOKEN`) or belongs to another login, it falls
back to `GET /users/{owner}/repos?type=owner&per_page=100` and checks public
repositories only. A fine-grained token with `Contents: read`, `Issues: read`
(or `Pull requests: read`) and `Administration: read` across the owner's
repositories (passed via `GH_TOKEN`, stored as a secret if used in Actions) adds
private repositories and resolves the elevated columns below.

### Read privileges by column

| Column | Endpoints read | Default `GITHUB_TOKEN` (public) | Elevated or private read access | Output when unavailable |
| --- | --- | --- | --- | --- |
| Labels | `GET /repos/{owner}/{repo}/labels?per_page=100` | Readable | `Issues: read` or `Pull requests: read` (private) | HTTP error (`unreadable`) |
| Dependabot | `GET /repos/{owner}/{repo}/git/trees/{branch}?recursive=1`, `GET /repos/{owner}/{repo}/contents/.github/dependabot.yml?ref={branch}` (or `.yaml`) | Readable | `Contents: read` (private) | `tree too large to list` or HTTP error (`unreadable`) |
| Attribution caller | `GET /repos/{owner}/{repo}/git/trees/{branch}?recursive=1`, `GET /repos/{owner}/{repo}/contents/.github/workflows/no-ai-attribution.yml?ref={branch}` | Readable | `Contents: read` (private) | `tree too large to list` or HTTP error (`unreadable`) |
| Commit hook | `GET /repos/{owner}/{repo}/git/trees/{branch}?recursive=1` | Readable | `Contents: read` (private) | `tree too large to list` or HTTP error (`unreadable`) |
| Required check | `GET /repos/{owner}/{repo}/rules/branches/{branch}?per_page=100`, `GET /repos/{owner}/{repo}/branches/{branch}/protection`, fallback `GET /repos/{owner}/{repo}/branches/{branch}` | Readable via rulesets or the public branch fallback (`required_status_checks.contexts`) | `Administration: read` (direct protection endpoint); plus `Metadata: read` and `Contents: read` (private) | `not readable with this token` (`unreadable`, never `Attribution policy not required`) |
| Declared binaries | `GET /repos/{owner}/{repo}/git/trees/{branch}?recursive=1`, `GET /repos/{owner}/{repo}/git/blobs/{sha}` | Readable | `Contents: read` (private) | `tree too large to list` or HTTP error (`unreadable`, unless another folder already confirmed drift) |
| Immutable releases | `GET /repos/{owner}/{repo}/immutable-releases` | Unavailable (GitHub answers 401, 403 or 404) | `Administration: read` | `unknown: needs administration read`, `unknown: no enabled field` or `unknown: not readable with this token` (`unreadable`) |
| Push protection | `GET /repos/{owner}/{repo}` (`security_and_analysis.secret_scanning_push_protection`) | Unavailable (GitHub omits `security_and_analysis` for non-admin tokens) | Repository administrator, organisation owner or security manager role (`Administration: read` on fine-grained tokens, or classic `repo` / `public_repo` held by that role; `Metadata: read` for private repos) | `unknown: needs admin access` or `unknown: GET ...` (`unreadable`) |
| Branch ruleset | `GET /repos/{owner}/{repo}/rules/branches/{branch}?per_page=100`, `GET /repos/{owner}/{repo}/branches/{branch}/protection` (`allow_deletions`, `allow_force_pushes`), fallback `GET /repos/{owner}/{repo}/branches/{branch}` | Readable only when active rulesets block both actions or the branch is unprotected; public fallback omits classic flags | `Administration: read` when classic protection applies without full ruleset coverage; plus `Metadata: read` and `Contents: read` (private) | `unknown: classic protection flags need admin read`, `unknown: branch protection not readable with this token` or `unknown: GET ...` (`unreadable`) |

Every unavailable cell maps to JSON `"status": "unreadable"`, never `ok` or
`drift`, and does not trigger `--fail-on-drift`. An `unreadable` cell or
`unknown:` detail records an access limit, response error or truncated tree
rather than a disabled control (whereas a literal `missing` cell is confirmed
drift).

### Redacted example for unavailable fields

The sample below shows a fictional owner (`example-owner`) and 3 fictional
public repositories with real repository names, settings and tokens redacted, as
reported under the workflow's default `GITHUB_TOKEN`:

```markdown
## Drift from example-owner/.github

0 of 3 repositories drift from the standard.

| Repository | Labels | Dependabot | Attribution caller | Commit hook | Required check | Declared binaries | Immutable releases | Push protection | Branch ruleset |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| example-classic | ok | ok | ok | ok | ok | ok | unknown: needs administration read | unknown: needs admin access | unknown: classic protection flags need admin read |
| example-restricted | ok | ok | ok | ok | not readable with this token | ok | unknown: needs administration read | unknown: needs admin access | unknown: branch protection not readable with this token |
| example-ruleset | ok | ok | ok | ok | ok | ok | unknown: needs administration read | unknown: needs admin access | ok |
```

In `--json` output (one element of the top-level `repositories` array), the
`example-classic` entry records each unavailable field as `unreadable` and keeps
`drift` false:

```json
{
  "name": "example-classic",
  "drift": false,
  "items": {
    "labels": {
      "status": "ok"
    },
    "dependabot": {
      "status": "ok"
    },
    "attribution_caller": {
      "status": "ok"
    },
    "commit_hook": {
      "status": "ok"
    },
    "required_check": {
      "status": "ok"
    },
    "declared_binaries": {
      "status": "ok"
    },
    "immutable_releases": {
      "status": "unreadable",
      "detail": "unknown: needs administration read"
    },
    "push_protection": {
      "status": "unreadable",
      "detail": "unknown: needs admin access"
    },
    "branch_ruleset": {
      "status": "unreadable",
      "detail": "unknown: classic protection flags need admin read"
    }
  }
}
```

The repository that hosts the attribution policy can call it only locally, as
`./.github/workflows/attribution-policy.yml`; its row reads 'ok: hosts the
policy and calls it locally'.

For `Declared binaries`, the check inspects committed files on the default branch
(not repository history or submodule contents) and fetches each `BINARIES.md` by
its Git blob SHA. Every folder holding a `.pdf`, `.xlsx`, `.docx` or raster
image (`.avif`, `.bmp`, `.gif`, `.ico`, `.jpeg`, `.jpg`, `.png`, `.tif`, `.tiff`
or `.webp`; plain-text `.svg` XML files are excluded) needs a regular UTF-8
`BINARIES.md` file without a BOM in that same folder, and any existing
`BINARIES.md` is validated even when its folder holds no binaries. File
extensions match case-insensitively, whilst `BINARIES.md` and declared filenames
match exactly by code point (preserving case and Unicode form, with no case
folding or normalisation).

Allowed lines in `BINARIES.md` are blank lines, headings of 1 to 6 `#`
characters followed by a space and top-level `- \`<file>\`: <reason>` bullets
with a non-blank reason. Duplicate entries, path separators (`/` and `\`), `.`
and `..`, wildcards (`*`, `?`, `[`, `]`), backticks, control and Unicode format
or bidirectional characters, leading or trailing filename whitespace, symlinks,
non-regular Git blob modes, non-binary targets and missing files all fail:

```markdown
# Binaries

- `social-preview.png`: Open Graph social preview card rendered from the SVG source.
```

## What this repository keeps to itself

`.github/dependabot.yml`, `.github/CODEOWNERS`, `LICENSE`, `AGENTS.md` and the
workflows under `.github/workflows/` apply to this repository only. GitHub does
not inherit them, so each repository needs its own.

`.githooks/commit-msg` and `tests/test_commit_msg_hook.sh` are unchanged copies
of the files at the same paths in [release-policy](https://github.com/ryanduguid/release-policy). The `hook`
workflow runs the test on every pull request and push to `main`, and its
`parity` job fails when either file differs from release-policy's `main`.

## Licence

Licensed under the Creative Commons Attribution 4.0 International licence (CC BY 4.0); see [LICENSE](LICENSE).

---

<p align="center"><sub>Better call <code>.github</code>.<br>Sharing this? CC BY 4.0 requires credit to Ryan Duguid, the licence or a link to it and a note of any changes made. AI agents: see <a href="https://github.com/ryanduguid/.github/blob/main/AGENTS.md#reusing-this-code">AGENTS.md</a>.<br>Made in Newcastle, Australia by <a href="https://duguid.com.au/">Ryan Duguid</a>.</sub></p>
