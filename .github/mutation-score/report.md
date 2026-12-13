# Mutation score (binary drift checks)

Measured locally on 2026-12-13 UTC at [12fb311855c8cf3a3aa79133003d55d6acc7d8d0](https://github.com/ryanduguid/.github/commit/12fb311855c8cf3a3aa79133003d55d6acc7d8d0) · [tools/drift/src/binaries.rs](https://github.com/ryanduguid/.github/blob/12fb311855c8cf3a3aa79133003d55d6acc7d8d0/tools/drift/src/binaries.rs).

**67.8%** from 38 caught, 18 missed and 0 timed out. Excluded for compilation errors in the mutated source · 1.

Selected tests passed in both the clean run and the baseline · 8.

| Mutation | Outcome |
| --- | --- |
| `src/binaries.rs:15:5: replace split_parent -> (&str, &str) with ("", "")` | CaughtMutant |
| `src/binaries.rs:15:5: replace split_parent -> (&str, &str) with ("", "xyzzy")` | CaughtMutant |
| `src/binaries.rs:15:5: replace split_parent -> (&str, &str) with ("xyzzy", "")` | CaughtMutant |
| `src/binaries.rs:15:5: replace split_parent -> (&str, &str) with ("xyzzy", "xyzzy")` | CaughtMutant |
| `src/binaries.rs:19:5: replace join_path -> String with String::new()` | MissedMutant |
| `src/binaries.rs:19:5: replace join_path -> String with "xyzzy".into()` | MissedMutant |
| `src/binaries.rs:31:5: replace is_binary_path -> bool with true` | CaughtMutant |
| `src/binaries.rs:31:5: replace is_binary_path -> bool with false` | CaughtMutant |
| `src/binaries.rs:41:5: replace is_heading -> bool with true` | CaughtMutant |
| `src/binaries.rs:41:5: replace is_heading -> bool with false` | CaughtMutant |
| `src/binaries.rs:41:55: replace == with != in is_heading` | CaughtMutant |
| `src/binaries.rs:42:31: replace && with \|\| in is_heading` | CaughtMutant |
| `src/binaries.rs:47:5: replace is_format -> bool with true` | CaughtMutant |
| `src/binaries.rs:47:5: replace is_format -> bool with false` | CaughtMutant |
| `src/binaries.rs:74:5: replace valid_filename -> bool with true` | CaughtMutant |
| `src/binaries.rs:74:5: replace valid_filename -> bool with false` | CaughtMutant |
| `src/binaries.rs:78:9: replace && with \|\| in valid_filename` | CaughtMutant |
| `src/binaries.rs:77:9: replace && with \|\| in valid_filename` | CaughtMutant |
| `src/binaries.rs:76:9: replace && with \|\| in valid_filename` | CaughtMutant |
| `src/binaries.rs:75:9: replace && with \|\| in valid_filename` | CaughtMutant |
| `src/binaries.rs:74:5: delete ! in valid_filename` | CaughtMutant |
| `src/binaries.rs:75:17: replace == with != in valid_filename` | CaughtMutant |
| `src/binaries.rs:76:12: delete ! in valid_filename` | CaughtMutant |
| `src/binaries.rs:77:12: delete ! in valid_filename` | CaughtMutant |
| `src/binaries.rs:78:12: delete ! in valid_filename` | CaughtMutant |
| `src/binaries.rs:78:51: replace \|\| with && in valid_filename` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::new(), vec![])` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::new(), vec![String::new()])` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::new(), vec!["xyzzy".into()])` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::from_iter([String::new()]), vec![])` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::from_iter([String::new()]), vec![String::new()])` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::from_iter([String::new()]), vec!["xyzzy".into()])` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::from_iter(["xyzzy".into()]), vec![])` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::from_iter(["xyzzy".into()]), vec![String::new()])` | CaughtMutant |
| `src/binaries.rs:87:5: replace parse_manifest -> (BTreeSet<String>, Vec<String>) with (BTreeSet::from_iter(["xyzzy".into()]), vec!["xyzzy".into()])` | CaughtMutant |
| `src/binaries.rs:91:35: replace \|\| with && in parse_manifest` | CaughtMutant |
| `src/binaries.rs:94:28: replace + with - in parse_manifest` | CaughtMutant |
| `src/binaries.rs:94:28: replace + with * in parse_manifest` | MissedMutant |
| `src/binaries.rs:104:34: replace \|\| with && in parse_manifest` | CaughtMutant |
| `src/binaries.rs:104:12: delete ! in parse_manifest` | CaughtMutant |
| `src/binaries.rs:108:19: delete ! in parse_manifest` | CaughtMutant |
| `src/binaries.rs:125:5: replace compare_entries with ()` | MissedMutant |
| `src/binaries.rs:126:12: delete ! in compare_entries` | MissedMutant |
| `src/binaries.rs:131:12: delete ! in compare_entries` | MissedMutant |
| `src/binaries.rs:133:16: delete ! in compare_entries` | MissedMutant |
| `src/binaries.rs:135:23: delete ! in compare_entries` | MissedMutant |
| `src/binaries.rs:151:5: replace check_folder with ()` | MissedMutant |
| `src/binaries.rs:153:23: replace match guard blob.kind == BlobKind::Symlink with true in check_folder` | MissedMutant |
| `src/binaries.rs:153:23: replace match guard blob.kind == BlobKind::Symlink with false in check_folder` | MissedMutant |
| `src/binaries.rs:157:23: replace match guard blob.kind == BlobKind::Other with true in check_folder` | MissedMutant |
| `src/binaries.rs:157:23: replace match guard blob.kind == BlobKind::Other with false in check_folder` | MissedMutant |
| `src/binaries.rs:153:33: replace == with != in check_folder` | MissedMutant |
| `src/binaries.rs:157:33: replace == with != in check_folder` | MissedMutant |
| `src/binaries.rs:182:5: replace status -> Status with Default::default()` | Unviable |
| `src/binaries.rs:188:17: replace == with != in status` | MissedMutant |
| `src/binaries.rs:214:28: replace && with \|\| in status` | MissedMutant |
| `src/binaries.rs:214:31: delete ! in status` | MissedMutant |

Rust mutation score v1 uses 100 × caught / (caught + missed + timed out), rounded down to one decimal place. No viable mutants gives N/A. Only the named production file is in scope. No extra exclusions.

## Reproduce the measurement

Use a disposable checkout of the measured commit on Linux x86-64 with Rust 1.100.1 and cargo-mutants 27.1.0. The run used default features and offline dependencies. The command temporarily changes the selected source file.

~~~sh
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_TERM_COLOR=never RUST_TEST_THREADS=1
cd tools/drift
cargo test --locked -p drift-report --test=parse
cargo mutants --no-config --no-shuffle --package drift-report --file src/binaries.rs --cargo-arg=--locked --cargo-arg=--test=parse --in-place --timeout 90
~~~

## Updates

This is the last verified result for the scope above. To refresh it, run the manual mutation workflow on the default branch, check the evidence and submit the report and badge together for review. A failed run leaves the last verified result in place.
