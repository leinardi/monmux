# The Rust port

monmux 1.0 is a Rust rewrite of the 0.x Go CLI. The Rust code lands beside the Go code on the
long-lived `rust` branch, under commit types that do not release (`build`, `test`, `ci`, `chore`,
`docs`, `refactor`), and replaces it in one breaking cutover commit,
`feat(cli)!: replace the Go implementation with Rust`, which releases v1.0.0. This page is the
living record of the port: the decisions behind it, the layout, the safety rules it keeps, the
phases, and the map from every Go test to the Rust test that replaces it. The user-facing changes go
to `docs/migration.md`, written in phase 9.

The port is idiomatic rather than a line-for-line translation: no Go quirk is reproduced for its own
sake, and every user-facing difference is listed under
[Deliberate differences](#deliberate-differences) and later in the migration guide.

## Shared crates

The port uses the crates shared with the other Rust projects (gotilert, swarm-scheduler-exporter,
bitgauge), from [rust-common](https://github.com/leinardi/rust-common), pinned by release tag.
`make rust-pin-bump TAG=vX.Y.Z` moves the pin and the next line together.

The current pin is v4.0.0. <!-- rust-pin-current -->

| Crate | Used for | Since |
| --- | --- | --- |
| `repo-meta` | The meta-tests, its file-reading checks only | phase 1 |
| `service-kit` | `buildinfo!` version stamping, no features | phase 7 |
| `config-layer` | YAML through serde-saphyr: strict booleans, duplicate keys refused | phase 3 |

Not used, on purpose:

- `clock`: monmux reads no time.
- `docker-client`, `tracing-setup`: no Docker, no logger; output is written to handles the caller
  passes in.
- `testenv-core`: its tool gate helps a test *find* a tool, and monmux's tests must never run one.
  The meta crate finds the repository root from `CARGO_MANIFEST_DIR` instead of its `repo_root!`.
- repo-meta's `scratch` repositories, `Repo::tracked` listings and `boundary` check: each starts
  a process (git or `cargo metadata`). The meta-tests read files and nothing else.

make-common provides `rust.mk` (phase 1) and `rust-release.mk` (phase 8, Linux musl; the macOS
binary is built natively on a macOS runner).

## Decisions

Taken with the maintainer before the port started:

- **Usage and argument errors exit 64** (`EX_USAGE`). 0 sent, 1 failed, 2 refused are unchanged.
- **goreleaser is dropped.** Every channel and guarantee stays (tarballs, the Homebrew cask, deb and
  rpm on Cloudsmith, cosign-signed checksums, provenance attestations, the fresh audit, recovery
  under immutable tags), built with make-common's `rust-release.mk` plus repo-local steps.
- **One long-lived `rust` branch**, merged into `main` once, at the cutover.
- **Clean JSON breaks** where the 0.x contract carried sentinels (below). The GNOME extension is
  not released yet, so it is adapted in the same window (phase 10).
- **macOS work happens at checkpoints.** The port is implemented on a Linux host; anything only a
  Mac can do pauses the work and hands the maintainer commands to run on the Mac
  ([Mac checkpoints](#mac-checkpoints)).

Libraries:

- clap 4 derive with `default-features = false` and the features `std`, `derive`, `help`,
  `usage` and `error-context`, plus clap_complete. `help` and `usage` render the text the CLI
  contract relies on; `error-context` gives the diagnostics, which monmux rewords and redacts
  before printing (see exit 64 below).
- thiserror 2, serde and serde_json, YAML through config-layer.
- No tokio, no tracing: monmux runs one short-lived command at a time.

## Branch and commit rules

- Branch `rust` off `main`; the work of each phase lands through a pull request into `rust`
  (`ci.yaml` runs on every pull request). Rust code lives beside Go until the cutover.
- Pull requests merge as merge commits and svu reads every commit, so every branch commit uses a
  type that does not release. The single releasing commit is the cutover, with a
  `BREAKING CHANGE:` footer, which makes v1.0.0.
- Catalog changes keep landing on `main`, through the Go generator, and `main` is merged into
  `rust` after each; the Rust parity tests (phase 4) catch a divergence.

## Layout

The layout of swarm-scheduler-exporter and gotilert:

| Path | What it holds |
| --- | --- |
| `Cargo.toml` | The workspace and the `monmux` package (lib and bin); the lint set once |
| `rust-toolchain.toml` | 1.98.1, the musl targets and `aarch64-apple-darwin` |
| `src/main.rs` | The binary: production wiring only, then `monmux::cli::run` |
| `src/bin_support/` | Binary-only modules: `SystemRunner` and the wiring; not in the library |
| `src/lib.rs` | Everything else; no real runner and no production dependency factory |
| `src/cli/` | clap derive, the text and JSON renderers, `run(args, Deps) -> Exit` |
| `src/refusal.rs` | The refusal and its reasons; every message ends "No DDC write was performed." |
| `src/edid.rs` | The block-0 parser; keeps no raw bytes |
| `src/catalog/` | The catalog types and the generated `models_gen.rs` |
| `src/policy.rs` | The pure decision, the `--unsafe-model` path included |
| `src/backend/` | The `Backend` trait, the runner and `Execution`, ddcutil and m1ddc |
| `src/app/` | Orchestration: preflight, enumerate, resolve, ready, plan, execute; `info` |
| `src/config.rs` | The three keys, unknown keys refused, the XDG path on both OSes |
| `crates/monmux-input/` | The grammar of an input name, shared by the catalog and the generator |
| `crates/catalog-gen/` | `catalog-gen` (YAML to `models_gen.rs`) and `relnotes`; never uses `monmux` |
| `meta/` | Repository meta-tests, reading files only |
| `tests/` | Integration tests driving `monmux::cli::run` in-process with explicit fakes |

The backends' parsers and decisions are untagged so both are tested on either host; only the code
that needs the OS sits behind `#[cfg(target_os = ...)]`.

## The no-exec guard

AGENTS.md: tests never execute any external binary. Cargo links integration tests against the
library compiled without `cfg(test)`, so in Rust the guard is structural rather than a flag. Four
layers, built in phase 2 before any backend:

1. **The real runner is not in the library.** `SystemRunner` and the production wiring live in
   binary-only modules under `src/bin_support/`. Integration tests and other crates cannot name
   them; `cli::run` takes an explicit `Deps` (runner, backend, configuration source,
   environment, stdout, stderr) with no `Default`.
2. **One spawn site.** `clippy.toml` bans `std::process::Command::new`; the single call in
   `SystemRunner` carries the one `#[expect(clippy::disallowed_methods, reason = ...)]`.
3. **Runtime refusal.** `SystemRunner` refuses under `cfg!(test)` (the binary's own unit tests)
   and when `MONMUX_NO_EXEC` is set. `make verify`, the cargo-test hook and the Rust CI jobs set it
   already, from phase 1. A unit test proves the refusal with `MONMUX_NO_EXEC` unset.
4. **No test launches the binary.** `meta/tests/no_exec.rs`, a pure file scan, fails if any file
   under `tests/`, `meta/`, `crates/` or a `#[cfg(test)]` module names `std::process`,
   `Command::new`, `CARGO_BIN_EXE_`, `assert_cmd`, `escargot`, `trycmd`, `snapbox::cmd` or
   `bin_support`.

## Process-start state

Go's `exec.Started` separates "refused, nothing written" (exit 2) from "write status unknown"
(exit 1). The Rust runner models it explicitly:

```rust
enum Execution {
    NotStarted(NotStarted), // disabled by the guard, or spawn() failed
    Started { status: Option<ExitStatus>, io_error: Option<io::Error>, stdout, stderr },
}
```

Anything after a successful `spawn()` is `Started`, whatever the exit code, signal or I/O
failure; `NotStarted` is recognised positively, never inferred from a missing exit code. A child
killed by a signal is `Started`, so it exits 1 with `failed` and `unknown`, never 2.

## The JSON 1.0 contract

- Every document carries `"schemaVersion": 1`.
- `serialNumber` and `serialString` are omitted when absent or redacted, and a redacted identity
  carries `"redacted": true`; no `0` or `""` sentinels. `handle` and `command` keep the
  literal mask.
- An absent optional value is omitted, never an empty string; arrays are always present.
- `version --json`: `version` is plain semver without `v`, plus `commit`, `date`, `dirty` and
  `target`.
- Closed sets (reasons, statuses, grades, mechanisms, outcomes, write statuses) are serde enums in
  kebab-case.

`switch`:

| `outcome` | `writeStatus` | Exit | When |
| --- | --- | --- | --- |
| `sent` | `sent` | 0 | The command was sent |
| `dry-run` | `none` | 0 | Nothing executed |
| `refused` | `none` | 2 | A refusal |
| `invalid-request` | `none` | 64 | A parse error or an invalid argument, before anything is touched |
| `failed` | `unknown` | 1 | Configuration, preflight or tool failure, after the request was accepted |

When clap rejects the arguments, nothing it parsed is trusted: serials are always masked,
`--show-serial` unmasks only after a successful parse recognised it as the flag, `--json` counts
only as a standalone token before `--` and outside a flag's value, and the message is built from
the error kind and the argument's name, never from the values.

## Catalog ownership during coexistence

- Until the cutover `models.yaml` stays at `internal/catalog/models.yaml`, and the Go generator
  owns the generated region of `docs/compatibility.md` (`make go-generate`).
- The Rust generator writes only `src/catalog/models_gen.rs`. Its document renderer is checked,
  not written: a parity test renders the region from the same YAML and compares it with the
  committed one.
- At the cutover the YAML moves to `catalog/models.yaml` and the Rust generator takes over the
  region, in the same commit as the Go deletion.
- `relnotes` reads the previous release's catalog at either path; with a predecessor tag that has
  neither, it fails rather than diffing against nothing.

## Phases

Each phase ends green on `make verify` on Linux and on the `rust-macos` CI job. `make verify` runs
build, fmt, clippy, tests and docs for both languages, plus the shell tests; cargo-deny (it needs the
network) and cargo-machete run as pre-commit hooks and in CI, not in `make verify`.

| Phase | Content | Mac checkpoint |
| --- | --- | --- |
| 1 | Skeleton: workspace, toolchain, Makefile, pre-commit, meta-tests, CI, this page | Yes |
| 2 | The runner, `Execution` and the four guard layers | No |
| 3 | The leaves: `monmux-input`, `refusal`, `edid`, `config` | No |
| 4 | The catalog, `catalog-gen`, the parity tests, `relnotes` | No |
| 5 | Policy | No |
| 6 | Backends: m1ddc and ddcutil | Yes |
| 7 | App and CLI, the JSON 1.0 contract, exit codes | Yes |
| 8 | Release without goreleaser | Yes |
| 9 | Documentation and skills, `docs/migration.md` | No |
| 10 | The GNOME extension | No |
| 11 | Cutover: Go deleted, v1.0.0 | Yes, human only |

### Mac checkpoints

CI's `rust-macos` job compiles, lints and tests the macOS code on every pull request. A
checkpoint is for what CI cannot do: local debugging on macOS, the real `m1ddc` read path, the
release artifacts and the cask. At one, the work stops and the maintainer gets both the commands to
run on the Mac and a self-contained prompt for Claude Code there; the prompt checks out the branch,
runs the commands, fixes only macOS-specific failures within the stated scope, commits with a
scoped type that does not release, pushes to the same branch and reports back. The AGENTS.md hard
rule holds on the Mac too: no `m1ddc ... set ...`, no `monmux switch` without `--dry-run`.

## Test mapping

Each ported Rust test names the Go test it replaces in a doc comment (`/// Go: \`TestX\``), and
gets a row here. Phase 1 ports no Go test: the meta-tests it adds are new.

| Go test | Rust test | Phase |
| --- | --- | --- |
| `exec.TestTheRealRunnerRefusesToRunInsideATest` | `bin_support::system_runner::tests::the_real_runner_refuses_to_run_in_a_test_build` | 2 |
| `exec.TestExecutionDisabledExplainsItself` | `backend::exec::tests::execution_is_disabled_in_a_test_build_or_by_the_variable` | 2 |
| `exec.TestStartedDistinguishesNeverRanFromExitedNonZero` | `backend::exec::tests::only_a_refusal_or_a_failed_spawn_is_not_started` | 2 |
| `exec.TestFakeRecordsAndAnswers` | `backend::exec::tests::the_recording_runner_records_and_answers`, `an_unscripted_call_panics` | 2 |
| `exec.TestFakeCopiesTheArgumentsItRecords` | `backend::exec::tests::the_recording_runner_keeps_its_own_copy_of_the_arguments` | 2 |
| `exec.TestFakeCanAnswerTheSameCommandTwiceDifferently` | `backend::exec::tests::the_same_command_can_answer_differently_the_second_time` | 2 |
| `exec.TestFakeFuncAnswersEveryCall` | `backend::exec::tests::an_answer_function_answers_every_call` | 2 |
| `exec_test.TestNoTestFileCanStartAProcess` | `meta/tests/no_exec.rs`: `no_test_can_start_a_process`, `each_way_to_a_process_is_caught` | 2 |
| `input.TestParseAcceptsAKindAndAnOptionalNumber` | `monmux_input::tests::a_kind_and_an_optional_number_parse_and_print_back` | 3 |
| `input.TestParseRejectsAnythingElse` | `monmux_input::tests::anything_else_is_refused` | 3 |
| `input.TestLabelsDeriveFromTheParts` | `monmux_input::tests::labels_derive_from_the_parts` | 3 |
| `input.TestEveryKindHasItsOwnLabel` | `monmux_input::tests::every_kind_has_its_own_label` | 3 |
| `input.TestCompareOrdersByKindThenByPort` | `monmux_input::tests::names_sort_by_kind_then_by_port` | 3 |
| `input.TestCheckNumberingRejectsAKindWrittenBothWays` | `monmux_input::tests::a_kind_written_both_bare_and_numbered_is_refused` | 3 |
| `input.TestKindsIsACopy` | None: `Kind::ALL` is a `const` array, copied by value | 3 |
| `edid.TestParseFixture` | `edid::tests::the_fixture_parses_to_its_identity` | 3 |
| `edid.TestParseIgnoresExtensionBlocks` | `edid::tests::extension_blocks_are_ignored` | 3 |
| `edid.TestParseRejectsMalformed` | `edid::tests::malformed_blocks_are_refused` | 3 |
| `edid.TestRedactedZeroesBothSerials` | `edid::tests::redacted_drops_both_serials_and_nothing_else` | 3 |
| `refusal.TestEveryReasonHasItsOwnExplanation` | `refusal::tests::every_reason_has_its_own_explanation` | 3 |
| `refusal.TestEveryRefusalStatesNoWriteHappened` | `refusal::tests::every_refusal_states_no_write_happened` | 3 |
| `refusal.TestErrorRedactsBothSerials` | `refusal::tests::display_redacts_both_serials` | 3 |
| `refusal.TestRenderWithShowSerialPrintsBothSerials` | `refusal::tests::render_with_show_serial_prints_both_serials` | 3 |
| `refusal.TestRenderSaysWhenThereIsNoSerialToShow` | `refusal::tests::a_display_without_serials_says_none` | 3 |
| `refusal.TestRenderTemplateShape` | `refusal::tests::the_template_shape` | 3 |
| `refusal.TestRenderWithoutIdentitiesOmitsTheBlock` | `refusal::tests::no_identity_no_block` | 3 |
| `refusal.TestRenderListsEveryDetectedMonitor` | `refusal::tests::every_detected_monitor_is_listed` | 3 |
| `refusal.TestIsMatchesTheWrappedReason` | None: a refusal is a typed value the caller matches on, never unwrapped from an error chain | 3 |
| `config.TestParseReadsEveryKey` | `config::tests::every_key_is_read` | 3 |
| `config.TestParseRefusesAnUnknownKey` | `config::tests::an_unknown_key_is_refused_by_name_and_place` | 3 |
| `config.TestParseAcceptsAnEmptyDocument` | `config::tests::an_empty_document_is_no_configuration` | 3 |
| `config.TestLoadFromTreatsAMissingFileAsNoConfiguration` | `config::tests::a_missing_file_is_no_configuration` | 3 |
| `config.TestLoadFromNamesTheFileItCouldNotUse` | `config::tests::an_unusable_file_is_named` | 3 |
| `config.TestPathFollowsTheConfigurationHome` | `config::tests::the_path_follows_the_configuration_home` | 3 |
| `config.TestLoadReadsTheFileFromTheConfigurationHome` | `config::tests::the_file_is_read_from_the_configuration_home` | 3 |

## Deliberate differences

The runner (phase 2):

- **A process killed by a signal counts as started.** Go's `exec.Started` ended with
  `result.ExitCode >= 0` (`internal/backend/exec/runner.go`), and the exit code came from
  `ProcessState.ExitCode()`, which Go documents as -1 for a process a signal terminated, so a
  signal-killed tool read as "nothing was written". Rust's `Execution` decides from the variant
  alone: only a refusal to run or a failed spawn is `NotStarted`.
- **A failed read of the tool's output is kept, not raised.** The real runner reads both pipes
  itself (stderr on a scoped thread) instead of `Child::wait_with_output`, which panics on a
  failed pipe read; the error lands in `Started::io_error`, so the outcome is "write status
  unknown" (exit 1), never a crash.
- **`MONMUX_NO_EXEC` disables execution when set to anything**, not only `1`: the belt errs on the
  side of refusing.
- **The real runner refuses a relative program** (`NotStarted::NotAbsolute`) instead of resolving it
  through PATH; every caller already passes an absolute, trust-checked path.
- **An unscripted call to the recording runner panics** instead of returning an error, so a test
  cannot pass on an answer nobody wrote.
- **No cancellation context.** Go threaded a `context.Context` through `Run`; monmux runs one
  short-lived command at a time and an interrupt ends the whole process, so the Rust runner takes
  none.

The leaves (phase 3):

- **Absent EDID fields are `None`**, not `0` or `""`: `Identity::serial_number` is an
  `Option<NonZeroU32>`, `serial_string` and `model_name` are `Option<String>`. A serial line with
  a serial string but no number prints the string alone, where Go printed `(0x00000000)` after it.
- **A configuration value must be text.** Go's yaml.v3 decoded an unquoted number into the string
  field as written; config-layer reads `0123` as the number 123, so an unquoted number is refused
  with a hint to quote it rather than silently losing a leading zero. Every problem names the key,
  its line and column, and all of them are reported at once. A duplicate key is refused.
- **A relative `XDG_CONFIG_HOME` or `HOME` is ignored**, as the XDG specification says; Go joined
  it as given. Neither set is an error naming both.
- **`Refusal` is matched, not unwrapped**: Go's `refusal.Is` searched an error chain; Rust code
  returns the typed `Refusal` and matches on `reason`.

Recorded as each phase lands; the planned ones are those of the
[JSON 1.0 contract](#the-json-10-contract), exit 64, `completion` becoming `completions <shell>`,
clap's error wording, the version string without `v`, and the YAML's new path.

## Test doubles

Every test that would reach a tool uses an explicit fake: the recording runner (phase 2) and the
fake backend (phase 6). None has a default, and none starts a process.

- `backend::exec::RecordingRunner`: records every call and answers from `Rule`s (a substring of
  the call's line, an `Execution`, optionally a number of times), or from a function of the call.
  An unscripted call panics.

## Meta-tests

The `meta` crate runs rust-common's `repo-meta` checks with this repository's parameters, reading
files only:

| Test | What it holds |
| --- | --- |
| `workspace_lints` | Every member opts into `[workspace.lints]`; the members are listed explicitly |
| `toolchain` | One Rust release across `rust-toolchain.toml` and `rust-version`; every release target |
| `rust_common_pins` | Every rust-common dependency names a `vX.Y.Z` tag and its `X.Y`, one tag for all |
| `ci_gates` | `ci-result` needs every gate; `pre-commit-all` skips only hooks a needed job runs |
| `vacuous_flags` | No gate carries a flag that makes it pass on nothing, the Rust flags included |
| `no_exec` | No test, doctest, bench, example or build script reaches a process; no real runner in the library |

Until the cutover the Go meta-tests under `test/` run beside them over the same files.
