# The Rust port

monmux 1.0 is a Rust rewrite of the 0.x Go CLI. The Rust code landed beside the Go code on the
long-lived `rust` branch, under commit types that do not release (`build`, `test`, `ci`, `chore`,
`docs`, `refactor`), and replaced it in one breaking cutover commit, `feat(cli)!: replace the Go
implementation with Rust`, which releases v1.0.0. **The cutover is done**: the Go implementation,
its tests and its tooling are deleted, and the [cutover checklist](#cutover-checklist) below is
complete. This page is the record of the port: the decisions behind it, the layout, the safety rules
it keeps, the phases, and the map from every Go test to the Rust test that replaces it. The
user-facing changes are in [docs/migration.md](../migration.md), written in phase 9.

The port is idiomatic rather than a line-for-line translation: no Go quirk is reproduced for its own
sake, and every user-facing difference is listed under
[Deliberate differences](#deliberate-differences) and later in the migration guide.

## Shared crates

The port uses the crates shared with the other Rust projects (gotilert, swarm-scheduler-exporter,
bitgauge), from [rust-common](https://github.com/leinardi/rust-common), pinned by release tag.
`make rust-pin-bump TAG=vX.Y.Z` moves the pin and the next line together.

The current pin is v5.0.0. <!-- rust-pin-current -->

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
- sha2 for the SHA-256 doctor reports of the tool binary, and rustix (`fs`, Linux only) for
  access(2) on `/dev/i2c-N`, which std does not expose and `unsafe` may not reach (phase 6).
- No tokio, no tracing: monmux runs one short-lived command at a time.

The catalog generator (phase 4):

- **`catalog-gen` reads `models.yaml` with serde derive and serde-saphyr directly**, at the version
  and with the options config-layer uses (strict booleans, YAML 1.1 octal, duplicate keys refused)
  and with quoted numbers and booleans accepted, rather than through config-layer's untyped tree.
  The catalog is a typed nested document (models holding identities, inputs and evidence), not a
  flat set of keys with layered sources: `#[serde(deny_unknown_fields)]` on every struct gives the
  same strictness, and the generator's own rules then run over typed values. A value the file may
  leave out is an `Option`, so validation can name what is missing; an optional text key (`caveat`,
  `reason`) is read through a visitor that keeps "absent", "written but not text" and "text" apart.
- **Parse, validate, render.** `catalog_gen::validate` turns the document as written into a
  catalog in which every value is present and every mechanism, grade and input name is typed, so
  the renderers have no failure left: an unknown mechanism or a missing byte cannot reach them.
- **The generated table carries `#[rustfmt::skip]`.** Its layout is the renderer's (one field per
  line, one fingerprint per line), so the committed file depends on the catalog alone and not on
  rustfmt's width heuristics; `cargo fmt --check` still runs over it and the rest of the file is
  already formatted. Go's generator ran gofmt instead, which a Rust test cannot do without a
  process.
- **The two binaries return their failure from `main`.** Their logic is
  `catalog_gen::cli::{catalog_gen, relnotes}`, tested as functions; `main` only wires the real
  arguments and handles. No file under `crates/` may name `std::process` (the no-exec scan), so
  a failure ends the process through `main`'s `Result`: exit 1 and the message on stderr.
- **`monmux` dev-depends on `catalog-gen`**, never the reverse: the catalog's tests compare
  the mechanisms and grades with the generator's copies, the counterpart of Go's
  `TestGeneratorKnowsEveryGrade`.

## Branch and commit rules

- Branch `rust` off `main`; the work of each phase lands through a pull request into `rust`
  (`ci.yaml` runs on every pull request). Rust code lived beside Go until the cutover.
- Pull requests merge as merge commits and svu reads every commit, so every branch commit uses a
  type that does not release. The single releasing commit is the cutover, with a
  `BREAKING CHANGE:` footer, which makes v1.0.0.
- Catalog changes kept landing on `main`, through the Go generator, and `main` was merged into
  `rust` after each; the Rust parity tests (phase 4) caught a divergence.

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
| `src/backend/` | The `Backend` trait, `Display`, the runner and `Execution`, `select`, ddcutil and m1ddc |
| `src/app/` | Orchestration: preflight, enumerate, resolve, ready, plan, execute; `info` |
| `src/config.rs` | The three keys, unknown keys refused, the XDG path on both OSes |
| `crates/monmux-input/` | The grammar of an input name, shared by the catalog and the generator |
| `crates/catalog-gen/` | `catalog-gen` (YAML to `models_gen.rs`) and `relnotes`; never uses `monmux` |
| `meta/` | Repository meta-tests, reading files only |
| `tests/` | Integration tests driving `monmux::cli::run` in-process with explicit fakes |
| `tests/testdata/` | The fixtures: the EDID, the ddcutil and m1ddc captures; synthetic serials only |

The backends' parsers and decisions are untagged so both are tested on either host; only the code
that needs the OS sits behind `#[cfg(target_os = ...)]`.

## The no-exec guard

AGENTS.md: tests never execute any external binary. Cargo links integration tests against the
library compiled without `cfg(test)`, so in Rust the guard is structural rather than a flag. Four
layers, built in phase 2 before any backend:

1. **The real runner is not in the library.** `SystemRunner` and the production wiring live in
   binary-only modules under `src/bin_support/`. Integration tests and other crates cannot name
   them; `cli::run` takes an explicit `Deps` (the configuration source, the backend factory,
   the build stamps, stdout and stderr) with no `Default`. The runner and the environment reach the
   CLI only through the two factories, which `src/bin_support/wiring.rs` builds from
   `SystemRunner`, `backend::select`, the configuration path and `PATH`.
2. **One spawn site.** `clippy.toml` bans `std::process::Command::new`; the single call in
   `SystemRunner` carries the one `#[expect(clippy::disallowed_methods, reason = ...)]`.
3. **Runtime refusal.** `SystemRunner` refuses under `cfg!(test)` (the binary's own unit tests)
   and when `MONMUX_NO_EXEC` is set. `make verify`, the cargo-test hook and the Rust CI jobs set it
   already, from phase 1. A unit test proves the refusal with `MONMUX_NO_EXEC` unset.
4. **No test launches the binary.** `meta/tests/no_exec.rs`, a pure file scan, fails if any file
   under `tests/`, `meta/`, `crates/` or a `#[cfg(test)]` module, or a doctest (fenced or
   indented) anywhere, names `std::process`, `Command::new`, `CARGO_BIN_EXE_`, `assert_cmd`,
   `escargot`, `trycmd`, `snapbox::cmd` or `bin_support`, or a meta-test names repo-meta's
   git helpers (`Repo::tracked`, in either call form, `tracked_or_new`, `git_command`), which
   `clippy.toml` also bans by path.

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

An `error`, in any document, is `{"kind": ..., "message": ...}`: `usage` and `argument` (exit
64), `config`, `execution` and `warning` (exit 1). Every document is pinned by a golden under
`tests/testdata/json/` (phase 7), every refusal reason included; its README lists them with their
command lines and exit codes.

## Catalog ownership during coexistence

- Until the cutover `models.yaml` stayed at `internal/catalog/models.yaml`, and the Go generator
  owned the generated region of `docs/compatibility.md` (`make go-generate`).
- The Rust generator wrote only `src/catalog/models_gen.rs`. Its document renderer was checked,
  not written: a parity test rendered the region from the same YAML and compared it with the
  committed one.
- At the cutover the YAML moved to [`catalog/models.yaml`](../../catalog/models.yaml) and the Rust
  generator took over the region (`catalog-gen --doc`; the marker now names
  `make catalog-generate`), in the same commit as the Go deletion. The region was byte-identical
  apart from the marker line, and the parity test became the region's drift test.
- `relnotes` reads the previous release's catalog at either path; with a predecessor tag that has
  neither, it fails rather than diffing against nothing. `scripts/previous-catalog.sh <tag>`
  prints that baseline (the new path first, then the old one, read from the repository root).
  Only `--first-release` prints the empty catalog, and it fails once any `vX.Y.Z` tag exists: an
  empty or missing tag is a usage error, never a quiet empty baseline. Phase 8 wires it into the
  release.
- `make catalog-generate` rewrites `src/catalog/models_gen.rs` and the region of
  `docs/compatibility.md`; `make catalog-check` fails when either is stale. The drift test in
  `crates/catalog-gen/tests/drift.rs` holds both outputs to the YAML.

## Phases

Each phase ends green on `make verify` on Linux and on the `rust-macos` CI job. `make verify` runs
build, fmt, clippy, tests and docs for both languages, plus the shell tests; cargo-deny (it needs
the network) and cargo-machete run as pre-commit hooks and in CI, not in `make verify`.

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

## Release (phase 8)

goreleaser is gone from the release path; `.goreleaser.yaml` and CI's `release-config` job stayed
untouched until the cutover deleted them with the Go code.
[`docs/release.md`](../release.md) is the full description; this records what was decided and what
deliberately changed.

Decisions:

- **make-common's `rust-release.mk` builds the Linux binaries** (`rust-release-binaries`:
  cargo-zigbuild, pinned zig, `--remap-path-prefix` for the checkout, cargo home, target directory
  and `rust-src`), as in gotilert. The Makefile records its pins with `:=`, and
  `meta/tests/release_pins.rs` holds the `setup-zigbuild` copies in `ci.yaml` and `release.yaml` to
  them, by reading files: gotilert's equivalent test runs make, which this repository's no-exec
  rule forbids in `meta/`.
- **The macOS binary** was repo-local (`release-darwin-binary`) until make-common v1.19.0 added
  `rust-release-darwin-binaries` (native, on an Apple-silicon runner, the same RUSTFLAGS and
  stamps, `ZERO_AR_DATE=1`), which the Makefile now opts into with
  `RUST_RELEASE_DARWIN_PLATFORMS := darwin/arm64`.
- **Everything else is repo-local**, in `.mk/release.mk`: `release-archives`, `release-packages`
  (nfpm, pinned by version and digest, `release-nfpm-install`), `release-checksums`,
  `release-dist` (the three in order), `release-cask`. The non-trivial logic is in scripts with
  shell tests run by `make verify-scripts` and CI's `scripts` job: `release-floor.sh` (nothing below
  1.0.0), `release-tar.sh` (deterministic archives), `release-manifest.sh` (write, verify,
  compare), `release-mode.sh` (the recovery decision table), `release-notes.sh` (changelog grouping
  and footer), `render-cask.sh` (the cask, held to a reviewed copy).
- **Builds run in their own read-only jobs** (`build-linux`, `build-macos`), outside the `release`
  environment, with no OIDC token and no secret, as gotilert's `build` job; the `release` job only
  archives, packages, signs and publishes. Every archive, the macOS one included, is made on Linux
  with GNU tar.
- **Version resolution moved into the `guard` job**, as in gotilert, so both builds get the version
  and the commit's stamps before they start. The release notes are written there too and passed on
  as an artifact.
- **Provenance and a signed release manifest exist before the tag.** The release job attests the
  artifacts, writes `release-manifest.json` (version, commit, run, staged artifact, SHA-256 of every
  archive, package and `checksums.txt`), signs it keyless and stores it, with the provenance bundle,
  on a draft release, and uploads everything as the workflow artifact `release-<tag>`, all before
  `git push` of the tag.
- **Recovery publishes only what the manifest records**: the original staged artifact with its
  original provenance (reuse), or a rebuild that matches it artifact for artifact, attested afresh
  by the recovery run (rebuild); without a verified manifest it stops. gotilert's `release-mode`
  action decides from what is already published, signed and attested; monmux decides from the
  manifest, because its artifacts are not images and the manifest exists before anything is
  published.
- **The audit is `make audit-deps`**, `cargo deny check advisories` (plus govulncheck until the
  cutover deleted the Go module, its `govulncheck` CI job and its pre-commit hook). cargo-deny
  reads the RustSec database `cargo audit` reads, so `cargo audit` was not added.
- **Dependabot**: a `cargo` ecosystem with `fix(deps)`, and `ecosystems: cargo` in the release's
  `dependabot` job. The `gomod` entry became `chore(deps)`: a Go bump changes no shipped byte now.
- **CI proves the packaging path**: a `release-dist` job (in `ci-result`'s needs) builds the Linux
  binaries, archives, packages and checksums with the release's targets and writes and compares a
  manifest; `rust-macos` builds `rust-release-darwin-binaries`. macOS runners get GNU make from Homebrew
  (`gmake`), since the system make is 3.81.
- **The publishing targets are variables for rehearsals**: `HOMEBREW_TAP`,
  `CLOUDSMITH_REPOSITORY` and `CLOUDSMITH_NAMESPACE` default to the real tap and repository when
  unset, so a fork can rehearse interrupted publishes against a test tap and a test Cloudsmith
  repository. The signing identity is derived from `github.repository` for the same reason.

Deliberate differences from the goreleaser release:

- **New release assets**: `release-manifest.json`, `release-manifest.json.sigstore.json` and
  `monmux_<version>.provenance.sigstore.json`. The release notes' footer says how to verify the
  manifest.
- **Archive entries are owned by 0/0 with the commit's mtime**, not by the runner's user with the
  checkout's mtime: goreleaser's archives were reproducible for the binary only. Entry names and
  order (`LICENSE`, `README.md`, `monmux`) are unchanged.
- **The rpm's build host is `monmux-release`**, not the runner's hostname, so a rebuild can match.
- **`checksums.txt` covers the archives and packages, sorted by name**, as before; no bare binary is
  published, as before.
- **The cask** names the script that wrote it, puts `postflight_steps` after `binary` (goreleaser's
  `custom_block` could only go first), and writes `depends_on formula: "m1ddc"` as a plain string.
  Its URL, SHA-256, quarantine step and m1ddc dependency are unchanged.
- **The changelog** is written by `scripts/release-notes.sh` with goreleaser's groups, filters and
  order; lines carry the full SHA, as goreleaser's did.
- **A dry run builds, packages and signs `checksums.txt` as before, and still attests, stores and
  tags nothing.**
- **The first release after the cutover is `v1.0.0` with `v0.10.0` as its catalog baseline**, read
  through `scripts/previous-catalog.sh` from the old YAML path.

Not yet done: the macOS binary's reproducibility is shown only by the rehearsal (a rebuild that
differs is refused, never published), and a darwin option for make-common's `rust-release.mk` is to
be proposed upstream after the rehearsals.

Instead of fork rehearsals, `rust` was merged into `main` before the cutover so the release could be
dry-run there. The interrupted-publish recovery paths are therefore first exercised,
if ever, by the real v1.0.0 release.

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
| `catalog.TestWriteEnabledModelsHaveAtLeastOneIdentity` | `catalog::tests::write_enabled_models_have_at_least_one_identity` | 4 |
| `catalog.TestIdentitiesAreUniqueAcrossModels` | `catalog::tests::identities_are_unique_across_models` | 4 |
| `catalog.TestEveryInputOfAWriteEnabledModelHasEvidence` | `catalog::tests::every_input_of_a_write_enabled_model_has_evidence` | 4 |
| `catalog.TestEveryInputOfAWriteEnabledModelIsVerified` | `catalog::tests::every_input_of_a_write_enabled_model_is_verified` | 4 |
| `catalog.TestEveryRecordedInputCarriesAKnownGrade` | None: `Grade` is a closed enum, so the table cannot name another grade | 4 |
| `catalog.TestEveryModelCarriesANote` | `catalog::tests::every_model_carries_a_note` | 4 |
| `catalog.TestEveryRefusedIdentityGivesAReason` | `catalog::tests::every_refused_identity_gives_a_reason` | 4 |
| `catalog.TestDisabledModelsNeverMatch` | `catalog::tests::disabled_models_never_match` | 4 |
| `catalog.TestDisabledModelsEnableNoInput` | `catalog::tests::disabled_models_enable_no_input` | 4 |
| `catalog.TestZeroOperationIsInvalid` | None: `Operation` has no zero value; a lookup that finds nothing writable returns `None` | 4 |
| `catalog.TestEveryRecordedInputParses` | `catalog::tests::every_recorded_input_prints_back_as_itself` | 4 |
| `catalog.TestNoModelMixesBareAndNumberedPorts` | `catalog::tests::no_model_mixes_bare_and_numbered_ports` | 4 |
| `catalog.TestKnownInputsIsTheOrderedUnion` | `catalog::tests::known_inputs_is_the_ordered_union` | 4 |
| `catalog.TestEveryRecordedInputUsesAnImplementedMechanism` | None: `Mechanism` is a closed enum, so the table cannot name another mechanism | 4 |
| `catalog.TestReturnedModelsCannotMutateTheCatalog` | None: the catalog is immutable static data; lookups hand out shared references | 4 |
| `catalog.TestTestedModelIsWriteEnabledForItsVerifiedInputs` | `catalog::tests::the_tested_model_is_write_enabled_for_its_verified_inputs` | 4 |
| `catalog.TestBothIdentitiesOfTheTestedModelMatchIt` | `catalog::tests::both_identities_of_the_tested_model_match_it` | 4 |
| `catalog.TestMatchReportsUnknownMonitors` | `catalog::tests::unknown_monitors_match_nothing` | 4 |
| `catalog.TestMatchIgnoresSerials` | `catalog::tests::matching_ignores_serials` | 4 |
| `catalog.TestMatchIgnoresTheModelNameWhereNoIdentityPinsOne` | `catalog::tests::matching_ignores_the_model_name_where_no_identity_pins_one` | 4 |
| `catalog.TestParseInput` | `catalog::tests::input_names_parse_by_the_grammar` | 4 |
| `catalog.TestLabelsDeriveFromTheParts` | None: the catalog has no input type of its own; `monmux_input::tests::labels_derive_from_the_parts` and `every_kind_has_its_own_label` (phase 3) | 4 |
| `catalog.TestAnUnparseableNameLabelsAsItself` | None: an input is a parsed `Name`; there is no unparseable one to label | 4 |
| `catalog.TestFindAcceptsBothSeparatorsInAnyCase` | `catalog::tests::find_accepts_both_separators_in_any_case` | 4 |
| `catalog.TestFindRefusesWhatIsNotAModelName` | `catalog::tests::find_refuses_what_is_not_a_model_name` | 4 |
| `catalog.TestModelNamesAreUniqueAcrossTheCatalog` | `catalog::tests::model_names_are_unique_across_the_catalog` | 4 |
| `catalog.TestFoundModelsCannotMutateTheCatalog` | None: the catalog is immutable static data; `find` hands out a shared reference | 4 |
| `catalog.TestUnsafeOperationAnswersWhereOperationRefuses` | `catalog::tests::unsafe_operation_answers_where_operation_refuses` | 4 |
| `catalog.TestUnsafeOperationRefusesAnInputTheModelDoesNotRecord` | `catalog::tests::unsafe_operation_refuses_an_input_the_model_does_not_record` | 4 |
| `catalog.TestUnsafeOperationMatchesOperationOnAWriteEnabledModel` | `catalog::tests::unsafe_operation_matches_operation_on_a_write_enabled_model` | 4 |
| `catalog.TestTheG95NCIsEnabledInEveryCapturedLayout` | `catalog::tests::the_g95nc_is_enabled_in_every_captured_layout` | 4 |
| `catalog.TestMatchInRefusesAnAmbiguousCatalog` | `catalog::tests::an_ambiguous_catalog_names_no_model` | 4 |
| `catalog.TestMatchInStillResolvesAUniqueIdentity` | `catalog::tests::a_unique_identity_still_resolves` | 4 |
| `catalog.TestSharedProductCodeIsDisambiguatedByModelName` | `catalog::tests::a_shared_product_code_is_told_apart_by_the_model_name` | 4 |
| `catalog.TestAPinnedNameMatchesTheSameStringFromEitherBackend` | `catalog::tests::a_pinned_name_matches_the_same_string_from_either_backend` | 4 |
| `catalog.TestUnknownMechanismYieldsNoOperation` | None: `Mechanism` is a closed enum; an unknown one is unrepresentable | 4 |
| `catalog.TestRecordedInputsSortByKindThenPort` | `catalog::tests::recorded_inputs_are_in_listing_order` | 4 |
| `catalog.TestCompareInputsIsTotalEvenForNamesThatDoNotParse` | None: inputs are parsed `Name`s with a derived total order | 4 |
| `catalog.TestARefusedIdentityMatchesAndIsRefused` | `catalog::tests::a_refused_identity_matches_and_is_refused` | 4 |
| `catalog.TestARefusedIdentityClaimedTwiceIsAmbiguous` | `catalog::tests::a_refused_identity_claimed_twice_is_ambiguous` | 4 |
| `catalog.TestRefusedIdentitiesAreClonedWithTheModel` | None: the catalog is immutable static data | 4 |
| `catalog.TestGeneratedCatalogMatchesTheYAML` | `crates/catalog-gen/tests/drift.rs`: `the_generated_catalog_matches_the_yaml` | 4 |
| `catalog.TestCompatibilityDocumentMatchesTheGenerator` | `crates/catalog-gen/tests/drift.rs`: `the_compatibility_document_matches_the_renderer` | 4 |
| `catalog.TestGeneratorKnowsEveryGrade` | `catalog::tests::the_generator_knows_every_grade` | 4 |
| `catalog.TestGeneratorKnowsEveryMechanism` | `catalog::tests::the_generator_knows_every_mechanism` | 4 |
| `catalog.TestCompatibilityDocumentMatchesTheCatalog` | `catalog::tests::compatibility::the_compatibility_document_matches_the_catalog` | 4 |
| `catalog.TestCompatibilityDocumentCarriesEveryNoteAndSource` | `catalog::tests::compatibility::the_compatibility_document_carries_every_note_and_source` | 4 |
| `generate.TestModelsInCatalogOrderAreAccepted` | `catalog_gen::tests::generate::models_in_catalog_order_are_accepted` | 4 |
| `generate.TestTheSmallestValidCatalogRenders` | `catalog_gen::tests::generate::the_smallest_valid_catalog_renders` | 4 |
| `generate.TestInvalidCatalogsAreRejected` | `catalog_gen::tests::generate::invalid_catalogs_are_rejected` | 4 |
| `generate.TestAValueWiderThanAByteRendersInFull` | `catalog_gen::tests::generate::a_value_wider_than_a_byte_renders_in_full` | 4 |
| `generate.TestInvalidEvidenceIsRejected` | `catalog_gen::tests::generate::invalid_evidence_is_rejected` | 4 |
| `generate.TestPinnedModelNamesMayShareAProductCode` | `catalog_gen::tests::generate::pinned_model_names_may_share_a_product_code` | 4 |
| `generate.TestAnUnpinnedIdentityRendersNoModelName` | `catalog_gen::tests::generate::an_unpinned_identity_renders_no_model_name` | 4 |
| `generate.TestDocumentMarkersAroundOneDocumentAreFine` | `catalog_gen::tests::generate::document_markers_around_one_document_are_fine` | 4 |
| `generate.TestRenderRefusesADocumentItCannotTrust` | `catalog_gen::tests::generate::validation_refuses_a_document_it_cannot_trust` | 4 |
| `generate.TestInputsRenderInCatalogOrderWhateverTheFileSays` | `catalog_gen::tests::generate::inputs_render_in_catalog_order_whatever_the_file_says` | 4 |
| `generate.TestAnUnmatchableModelRendersNilIdentities` | `catalog_gen::tests::generate::an_unmatchable_model_renders_no_identity` | 4 |
| `generate.TestTheRenderedCatalogIsAlreadyFormatted` | `catalog_gen::tests::generate::the_rendered_table_is_exempt_from_rustfmt` | 4 |
| `generate.TestACaveatIsRenderedOnlyWhereItIsWritten` | `catalog_gen::tests::generate::a_caveat_is_rendered_only_where_it_is_written` | 4 |
| `generate.TestABadCaveatIsRejected` | `catalog_gen::tests::generate::a_bad_caveat_is_rejected` | 4 |
| `generate.TestACaveatAtTheLimitIsAccepted` | `catalog_gen::tests::generate::a_caveat_at_the_limit_is_accepted` | 4 |
| `generate.TestARefusedIdentityRendersWithItsReason` | `catalog_gen::tests::generate::a_refused_identity_renders_with_its_reason` | 4 |
| `generate.TestARefusedIdentityIsRefusedByWhereItIsWritten` | `catalog_gen::tests::generate::a_refused_identity_is_refused_by_where_it_is_written` | 4 |
| `generate.TestABadRefusedIdentityIsRejected` | `catalog_gen::tests::generate::a_bad_refused_identity_is_rejected` | 4 |
| `generate.TestARefusalReasonAtTheLimitIsAccepted` | `catalog_gen::tests::generate::a_refusal_reason_at_the_limit_is_accepted` | 4 |
| `generate.TestRenderEvidenceComposesOneSentencePerGrade` | `catalog_gen::tests::generate::the_evidence_composes_one_sentence_per_grade` | 4 |
| `generate.TestRenderEvidenceRefusesWhatItCannotName` | None: only a validated catalog is rendered, where an unknown mechanism or grade is unrepresentable | 4 |
| `generate.TestGenerateDocumentKeepsEveryByteOutsideTheMarkers` | `catalog_gen::tests::render_doc::every_byte_outside_the_markers_is_kept` | 4 |
| `generate.TestGenerateDocumentIsIdempotent` | `catalog_gen::tests::render_doc::a_second_run_changes_nothing` | 4 |
| `generate.TestGenerateDocumentAutolinksBareURLsOnly` | `catalog_gen::tests::render_doc::bare_urls_only_are_autolinked` | 4 |
| `generate.TestGenerateDocumentAutolinksAURLFollowedByProse` | `catalog_gen::tests::render_doc::a_url_followed_by_prose_is_autolinked` | 4 |
| `generate.TestRenderDocumentOrdersModelsAndInputs` | `catalog_gen::tests::render_doc::models_and_inputs_are_in_catalog_order` | 4 |
| `generate.TestRenderDocumentNamesTheAbsenceOfAnIdentity` | `catalog_gen::tests::render_doc::the_absence_of_an_identity_is_named` | 4 |
| `generate.TestGenerateDocumentRefusesADocumentItCannotSplice` | `catalog_gen::tests::render_doc::a_document_without_one_region_is_left_alone` | 4 |
| `generate.TestRenderDocumentRefusesAMarkerInCatalogText` | `catalog_gen::tests::render_doc::a_marker_in_catalog_text_is_refused` | 4 |
| `generate.TestRenderDocumentValidatesBeforeItRenders` | `catalog_gen::tests::render_doc::the_document_is_validated_before_it_renders` | 4 |
| `generate.TestRenderDocumentListsCaveatsBetweenNotesAndSources` | `catalog_gen::tests::render_doc::caveats_are_listed_between_notes_and_sources` | 4 |
| `generate.TestRenderDocumentMarksAndExplainsARefusedIdentity` | `catalog_gen::tests::render_doc::a_refused_identity_is_marked_and_explained` | 4 |
| `relnotes.TestReleaseNotesNameEveryEnablingChange` | `catalog_gen::tests::relnotes::every_enabling_change_is_named` | 4 |
| `relnotes.TestAnUnchangedCatalogSaysSo` | `catalog_gen::tests::relnotes::an_unchanged_catalog_says_so` | 4 |
| `relnotes.TestTheFirstReleaseComparesAgainstAnEmptyCatalog` | `catalog_gen::tests::relnotes::the_first_release_compares_against_an_empty_catalog` | 4 |
| `relnotes.TestTakingSomethingAwayIsNotAnEnablingChange` | `catalog_gen::tests::relnotes::taking_something_away_is_not_an_enabling_change` | 4 |
| `relnotes.TestARecordedInputIsEnablingBecauseOfTheOverride` | `catalog_gen::tests::relnotes::a_recorded_input_is_enabling_because_of_the_override` | 4 |
| `relnotes.TestAnInputAddedWhileTheModelWasDisabledIsStillReported` | `catalog_gen::tests::relnotes::an_input_added_while_the_model_was_disabled_is_still_reported` | 4 |
| `relnotes.TestAValueChangedOnARecordedInputIsEnabling` | `catalog_gen::tests::relnotes::a_value_changed_on_a_recorded_input_is_enabling` | 4 |
| `relnotes.TestRecordKeepingChangesAreReportedWithoutEnablingAnything` | `catalog_gen::tests::relnotes::record_keeping_changes_are_reported_without_enabling_anything` | 4 |
| `relnotes.TestInputsAreListedInCatalogOrder` | `catalog_gen::tests::relnotes::inputs_are_listed_in_catalog_order` | 4 |
| `relnotes.TestRunNeedsTwoCatalogFiles` | `catalog_gen::tests::relnotes::two_catalog_files_are_needed` | 4 |
| `relnotes.TestRunReportsAMalformedCatalog` | `catalog_gen::tests::relnotes::a_malformed_catalog_is_reported` | 4 |
| `relnotes.TestIdentityTransitionsAreEnablingOnlyWhenTheyAllowAWrite` | `catalog_gen::tests::relnotes::identity_transitions_are_enabling_only_when_they_allow_a_write` | 4 |
| `policy.TestResolveSwitchesASupportedDisplay` | `policy::tests::a_supported_display_is_switched` | 5 |
| `policy.TestResolveIgnoresUnrelatedDisplays` | `policy::tests::unrelated_displays_are_ignored` | 5 |
| `policy.TestResolveRefusals` | `policy::tests::refusals` | 5 |
| `policy.TestSerialPinSelectsTheRequestedUnit` | `policy::tests::a_serial_pin_selects_the_requested_unit` | 5 |
| `policy.TestSerialPinTrimsSurroundingWhitespaceOnBothSides` | `policy::tests::a_serial_pin_trims_surrounding_whitespace_on_both_sides` | 5 |
| `policy.TestSerialPinIsCaseSensitive` | `policy::tests::a_serial_pin_is_case_sensitive` | 5 |
| `policy.TestSerialPinNeverUsesTheNumericSerial` | `policy::tests::a_serial_pin_never_uses_the_numeric_serial` | 5 |
| `policy.TestUnwritableDisplaysAreNeverSelected` | `policy::tests::unwritable_displays_are_never_selected` | 5 |
| `policy.TestRefusalsRedactSerialsByDefault` | `policy::tests::refusals_redact_serials_by_default` | 5 |
| `policy.TestAssumeWritesToAnUnidentifiedDisplay` | `policy::tests::an_assumed_model_writes_to_an_unidentified_display` | 5 |
| `policy.TestAnIdentifiedSwitchIsNotMarkedAssumed` | `policy::tests::an_identified_switch_is_not_marked_assumed` | 5 |
| `policy.TestAssumeRefusesMoreThanOneWritableDisplay` | `policy::tests::an_assumed_model_refuses_more_than_one_writable_display` | 5 |
| `policy.TestAssumeWritesToTheDisplayThePinSelected` | `policy::tests::an_assumed_model_writes_to_the_display_the_pin_selected` | 5 |
| `policy.TestAssumeRefusesAnInputTheModelDoesNotRecord` | `policy::tests::an_assumed_model_refuses_an_input_it_does_not_record` | 5 |
| `policy.TestAssumeStillRefusesAnUnwritableDisplay` | `policy::tests::an_assumed_model_still_refuses_an_unwritable_display` | 5 |
| `policy.TestAssumeRefusesWithNoDisplaysAtAll` | `policy::tests::an_assumed_model_refuses_with_no_displays_at_all` | 5 |
| `policy.TestAssumeRejectsAModelThatIsNotInTheCatalog` | None: `Request::assume_model` is a catalog entry, not a name, so an unknown one cannot reach the policy; the caller resolves it with `catalog::find` (phase 7) | 5 |
| `policy.TestResolveRefusesAnAmbiguousCatalogMatch` | `policy::tests::an_ambiguous_catalog_match_is_refused` | 5 |
| `policy.TestAnAmbiguousMatchStopsTheWholeResolution` | `policy::tests::an_ambiguous_match_stops_the_whole_resolution` | 5 |
| `policy.TestAnAmbiguousMatchOnAnUnwritableDisplayIsStillAmbiguous` | `policy::tests::an_ambiguous_match_on_an_unwritable_display_is_still_ambiguous` | 5 |
| `policy.TestARefusedIdentityIsRefusedForItsMode` | `policy::tests::a_refused_identity_is_refused_for_its_mode` | 5 |
| `policy.TestAnAllowedIdentityOfAModelWithARefusedOneStillDecides` | `policy::tests::an_allowed_identity_of_a_model_with_a_refused_one_still_decides` | 5 |
| `policy.TestARefusedDisplayStillCountsAsACandidate` | `policy::tests::a_refused_display_still_counts_as_a_candidate` | 5 |
| `backend.TestCommandMasksPrivateArgumentsByDefault` | `backend::tests::command::private_arguments_are_masked_by_default` | 6 |
| `backend.TestCommandPrintsEverythingWhenAsked` | `backend::tests::command::everything_is_printed_when_asked` | 6 |
| `backend.TestNoBackendMethodAcceptsACommand` | `backend::tests::command::no_backend_method_accepts_a_command` | 6 |
| `backend.TestReachesFindsAWrappedCommand` | `backend::tests::command::the_scan_finds_a_wrapped_command` | 6 |
| `backend.TestExecuteTakesAnOperation` | `backend::tests::command::execute_takes_an_operation` | 6 |
| `backend.TestValidateOperationRejectsTheZeroValue` | None: there is no zero `Operation`; only a catalog lookup returns one (phase 4) | 6 |
| `backend.TestValidateOperationRejectsAnUnimplementedMechanism` | `backend::tests::command::an_unimplemented_mechanism_is_invalid` | 6 |
| `backend.TestCheckFailedShowsTheReasonAndNoIdentity` | `backend::tests::check::a_failed_check_shows_the_reason_and_no_identity` | 6 |
| `backend.TestCheckFailedUsesAPlainErrorAsItIs` | `backend::tests::check::a_plain_error_is_shown_by_its_first_line` | 6 |
| `backend.TestCheckResultKeepsTheDetailWhenItPasses` | `backend::tests::check::a_result_keeps_the_detail_when_it_passes` | 6 |
| `backend.TestDisplayCountReadsAsEnglish` | `backend::tests::check::the_display_count_reads_as_english` | 6 |
| `backend.TestFirstLine` | `backend::tests::check::the_first_line_of_a_message` | 6 |
| `backend.TestResolveToolAcceptsATrustedBinary` | `backend::tests::toolpath::a_trusted_binary_is_accepted` | 6 |
| `backend.TestResolveToolRequiresAnAbsoluteConfiguredPath` | `backend::tests::toolpath::a_configured_path_must_be_absolute` | 6 |
| `backend.TestResolveToolRefusesAnUntrustedBinary` | `backend::tests::toolpath::an_untrusted_binary_is_refused` | 6 |
| `backend.TestResolveToolFindsTheBinaryOnPath` | `backend::tests::toolpath::the_binary_is_found_on_path` | 6 |
| `backend.TestResolveToolRefusesABinaryThatIsNotOnPath` | `backend::tests::toolpath::a_binary_that_is_not_on_path_is_refused` | 6 |
| `backend.TestFingerprintIdentifiesTheFile` | `backend::tests::toolpath::the_fingerprint_identifies_the_file` | 6 |
| `backend.TestFixturesCarryOnlySyntheticSerials` | `backend::tests::fixtures::fixtures_carry_only_synthetic_serials` | 6 |
| `ddcutil.TestArgumentsAreTheSetvcpInvocation` | `backend::ddcutil::tests::arguments::the_arguments_are_the_setvcp_invocation` | 6 |
| `ddcutil.TestDetectRunsOnlyTheReadOnlyListing` | `backend::ddcutil::tests::detect::detect_runs_only_the_read_only_listing` | 6 |
| `ddcutil.TestParseDetectReadsBothCaptures` | `backend::ddcutil::tests::detect::both_captures_are_read` | 6 |
| `ddcutil.TestParseDetectDropsAnUntrustworthyDump` | `backend::ddcutil::tests::detect::an_untrustworthy_dump_is_dropped` | 6 |
| `ddcutil.TestParseDetectMarksAnInvalidDisplay` | `backend::ddcutil::tests::detect::an_invalid_display_is_marked` | 6 |
| `ddcutil.TestBusByEDIDAcceptsOnlyOneUnambiguousMatch` | `backend::ddcutil::tests::detect::only_one_unambiguous_match_is_accepted` | 6 |
| `ddcutil.TestGoldenCommandForTheG95NC` | `backend::ddcutil::tests::g95nc::the_golden_command_for_the_g95nc` | 6 |
| `ddcutil.TestGoldenCommandForTheTestedModel` | `backend::ddcutil::tests::plan::the_golden_command_for_the_tested_model` | 6 |
| `ddcutil.TestPlanRunsNothing` | `backend::ddcutil::tests::plan::plan_runs_nothing` | 6 |
| `ddcutil.TestPlanRejectsAnOperationTheCatalogDidNotProduce` | None: an `Operation` cannot be forged | 6 |
| `ddcutil.TestPlanRefusesBeforePreflight` | `backend::ddcutil::tests::plan::plan_refuses_before_preflight` | 6 |
| `ddcutil.TestPlanRefusesADisplayItNeverEnumerated` | `backend::ddcutil::tests::plan::plan_refuses_a_display_it_never_enumerated` | 6 |
| `ddcutil.TestExecuteRunsExactlyWhatPlanShowed` | `backend::ddcutil::tests::plan::execute_runs_exactly_what_plan_showed` | 6 |
| `ddcutil.TestExecuteRunsOnceAndNeverRetries` | `backend::ddcutil::tests::plan::execute_runs_once_and_never_retries` | 6 |
| `ddcutil.TestExecuteRefusesWhenTheEDIDChanged` | `backend::ddcutil::tests::plan::execute_refuses_when_the_edid_changed` | 6 |
| `ddcutil.TestDisplayPortPrefersItsConnectorLocalAUXBus` | `backend::ddcutil::tests::plan::display_port_prefers_its_connector_local_aux_bus` | 6 |
| `ddcutil.TestAmbiguousConnectorLocalBusesDoNotUseTheDDCLink` | `backend::ddcutil::tests::plan::ambiguous_connector_local_buses_do_not_use_the_ddc_link` | 6 |
| `ddcutil.TestExecuteRefusesWhenTheDisplayMovedBus` | `backend::ddcutil::tests::plan::execute_refuses_when_the_display_moved_bus` | 6 |
| `ddcutil.TestExecuteRefusesWhenTheDDCChannelDisappeared` | `backend::ddcutil::tests::plan::execute_refuses_when_the_ddc_channel_disappeared` | 6 |
| `ddcutil.TestPreflightAcceptsATrustedRecentDdcutil` | `backend::ddcutil::tests::preflight::preflight_accepts_a_trusted_recent_ddcutil` | 6 |
| `ddcutil.TestPreflightRefusals` | `backend::ddcutil::tests::preflight::preflight_refusals` | 6 |
| `ddcutil.TestEnumerateReportsWhatItCannotWriteTo` | `backend::ddcutil::tests::preflight::enumerate_reports_what_it_cannot_write_to` | 6 |
| `ddcutil.TestEnumerateFailsLoudlyWhenSysfsIsMissing` | `backend::ddcutil::tests::preflight::enumerate_fails_loudly_when_sysfs_is_missing` | 6 |
| `ddcutil.TestReadyRefusesWhenTheBusIsMissing` | `backend::ddcutil::tests::preflight::ready_refuses_when_the_bus_is_missing` | 6 |
| `ddcutil.TestReadyRefusesWhenTheBusCannotBeOpened` | `backend::ddcutil::tests::preflight::ready_refuses_when_the_bus_cannot_be_opened` | 6 |
| `ddcutil.TestReadyAcceptsAnOpenableBus` | `backend::ddcutil::tests::preflight::ready_accepts_an_openable_bus` | 6 |
| `ddcutil.TestDoctorReportsThePathAndFingerprintWithoutWriting` | `backend::ddcutil::tests::preflight::doctor_reports_the_path_and_fingerprint_without_writing` | 6 |
| `ddcutil.TestDoctorNamesWhatFailedAndKeepsGoing` | `backend::ddcutil::tests::preflight::doctor_names_what_failed_and_keeps_going` | 6 |
| `ddcutil.TestDoctorReportsAnUnreachableBus` | `backend::ddcutil::tests::preflight::doctor_reports_an_unreachable_bus` | 6 |
| `ddcutil.TestUnwritableDisplaysAreRefusedAsSuch` | `backend::ddcutil::tests::preflight::unwritable_displays_are_refused_as_such` | 6 |
| `ddcutil.TestAConnectorWithoutADDCLinkIsPlacedByItsEDID` | `backend::ddcutil::tests::unlinked::a_connector_without_a_ddc_link_is_placed_by_its_edid` | 6 |
| `ddcutil.TestAmbiguousConnectorLocalBusesArePlacedByDetect` | `backend::ddcutil::tests::unlinked::ambiguous_connector_local_buses_are_placed_by_detect` | 6 |
| `ddcutil.TestDoctorSaysTheBusCameFromDDCUtil` | `backend::ddcutil::tests::unlinked::doctor_says_the_bus_came_from_ddcutil` | 6 |
| `ddcutil.TestAnUnplacedConnectorStaysUnwritable` | `backend::ddcutil::tests::unlinked::an_unplaced_connector_stays_unwritable` | 6 |
| `ddcutil.TestExecuteRefusesWhenTheLookupChanged` | `backend::ddcutil::tests::unlinked::execute_refuses_when_the_lookup_changed` | 6 |
| `ddcutil.TestALinkedConnectorNeverRunsDetect` | `backend::ddcutil::tests::unlinked::a_linked_connector_never_runs_detect` | 6 |
| `m1ddc.TestArgumentsAreTheSetInvocation` | `backend::m1ddc::tests::arguments::the_arguments_are_the_set_invocation` | 6 |
| `m1ddc.TestTheBuiltInPanelIsReportedAndNotWritable` | `backend::m1ddc::tests::built_in::the_built_in_panel_is_reported_and_not_writable` | 6 |
| `m1ddc.TestOnlyADisp0SegmentIsTheBuiltInPanel` | `backend::m1ddc::tests::built_in::only_a_disp0_segment_is_the_built_in_panel` | 6 |
| `m1ddc.TestABuiltInPanelWithoutAUUIDSaysItIsBuiltIn` | `backend::m1ddc::tests::built_in::a_built_in_panel_without_a_uuid_says_it_is_built_in` | 6 |
| `m1ddc.TestUnsafeModelPicksTheExternalDisplayOverTheBuiltInPanel` | `backend::m1ddc::tests::built_in::unsafe_model_picks_the_external_display_over_the_built_in_panel` | 6 |
| `m1ddc.TestUnsafeModelRefusesTheBuiltInPanelAlone` | `backend::m1ddc::tests::built_in::unsafe_model_refuses_the_built_in_panel_alone` | 6 |
| `m1ddc.TestThePanelIsNeverAPlanTarget` | `backend::m1ddc::tests::built_in::the_panel_is_never_a_plan_target` | 6 |
| `m1ddc.TestGoldenCommandForTheTestedModel` | `backend::m1ddc::tests::decide::the_golden_command_for_the_tested_model` | 6 |
| `m1ddc.TestPlanRejectsAnOperationTheCatalogDidNotProduce` | None: an `Operation` cannot be forged | 6 |
| `m1ddc.TestPlanRejectsAMechanismThisBackendDoesNotImplement` | `backend::tests::command::an_unimplemented_mechanism_is_invalid` | 6 |
| `m1ddc.TestTheNoDisplayAnswerIsAnEmptyList` | `backend::m1ddc::tests::decide::the_no_display_answer_is_an_empty_list` | 6 |
| `m1ddc.TestInterpretListRefusesWithTheCallersReason` | `backend::m1ddc::tests::decide::a_listing_refuses_with_the_callers_reason` | 6 |
| `m1ddc.TestDisplaysKeepTheOrderTheToolPrinted` | `backend::m1ddc::tests::decide::displays_keep_the_order_the_tool_printed` | 6 |
| `m1ddc.TestLookupRefusesDisplaysThatCannotBeWrittenTo` | `backend::m1ddc::tests::decide::lookup_refuses_displays_that_cannot_be_written_to` | 6 |
| `m1ddc.TestVerifyRefusesADisplayThatIsNoLongerTheSameOne` | `backend::m1ddc::tests::decide::verify_refuses_a_display_that_is_no_longer_the_same_one` | 6 |
| `m1ddc.TestVerifyNeverMatchesAnEmptyUUID` | `backend::m1ddc::tests::decide::verify_never_matches_an_empty_uuid` | 6 |
| `m1ddc.TestExecutionOutcomeSeparatesNotStartedFromFailed` | `backend::m1ddc::tests::decide::the_outcome_separates_not_started_from_failed` | 6 |
| `m1ddc.TestInstalledWhereExpected` | `backend::m1ddc::tests::decide::installed_where_expected_is_a_package_managers_location` | 6 |
| `m1ddc.TestGoldenCommandForTheG95NC` | `backend::m1ddc::tests::g95nc::the_golden_command_for_the_g95nc` | 6 |
| `m1ddc.TestEnumerateReportsBothDisplays` | `backend::m1ddc::tests::system::enumerate_reports_both_displays` (macOS only) | 6 |
| `m1ddc.TestNothingWorksBeforePreflight` | `backend::m1ddc::tests::system::nothing_works_before_preflight` (macOS only) | 6 |
| `m1ddc.TestPlanRunsNothing` | `backend::m1ddc::tests::system::plan_runs_nothing` (macOS only) | 6 |
| `m1ddc.TestExecuteReverifiesAndSendsOneSwitch` | `backend::m1ddc::tests::system::execute_reverifies_and_sends_one_switch` (macOS only) | 6 |
| `m1ddc.TestExecuteRefusesWhenTheIdentityChanged` | `backend::m1ddc::tests::system::execute_refuses_when_the_identity_changed` (macOS only) | 6 |
| `m1ddc.TestExecuteRefusesAnUnwritableDisplay` | `backend::m1ddc::tests::system::execute_refuses_an_unwritable_display` (macOS only) | 6 |
| `m1ddc.TestExecuteRejectsAnOperationTheCatalogDidNotProduce` | None: an `Operation` cannot be forged | 6 |
| `m1ddc.TestPreflightAcceptsAMacWithNoDisplays` | `backend::m1ddc::tests::system::preflight_accepts_a_mac_with_no_displays` (macOS only) | 6 |
| `m1ddc.TestPreflightRefusesAToolItCannotTrust` | `backend::m1ddc::tests::system::preflight_refuses_a_tool_it_cannot_trust` (macOS only) | 6 |
| `m1ddc.TestPreflightRefusesOutputItDoesNotUnderstand` | `backend::m1ddc::tests::system::preflight_refuses_output_it_does_not_understand` (macOS only) | 6 |
| `m1ddc.TestDoctorReportsTheBinaryAndTheDisplays` | `backend::m1ddc::tests::system::doctor_reports_the_binary_and_the_displays` (macOS only) | 6 |
| `m1ddc.TestDoctorWritesNothing` | `backend::m1ddc::tests::system::doctor_writes_nothing` (macOS only) | 6 |
| `m1ddc.TestDoctorPassesTheBuiltInPanel` | `backend::m1ddc::tests::system::doctor_passes_the_built_in_panel` (macOS only) | 6 |
| `m1ddc.TestTheCapturedListYieldsTheSupportedDisplay` | `backend::m1ddc::tests::parse::the_captured_list_yields_the_supported_display` | 6 |
| `m1ddc.TestTheCapturedListYieldsTheSameModelNameAsTheEDID` | `backend::m1ddc::tests::parse::the_captured_list_yields_the_same_model_name_as_the_edid` | 6 |
| `m1ddc.TestTheModelNameFallsBackToTheHeaderAndThenToNothing` | `backend::m1ddc::tests::parse::the_model_name_falls_back_to_the_header_and_then_to_nothing` | 6 |
| `m1ddc.TestTheCapturedDisplayMatchesTheCatalog` | `backend::m1ddc::tests::parse::the_captured_display_matches_the_catalog` | 6 |
| `m1ddc.TestADisplayWithoutAUUIDIsReportedAndNotWritable` | `backend::m1ddc::tests::parse::a_display_without_a_uuid_is_reported_and_not_writable` | 6 |
| `m1ddc.TestOnlyAUUIDShapedHandleIsAccepted` | `backend::m1ddc::tests::parse::only_a_uuid_shaped_handle_is_accepted` | 6 |
| `m1ddc.TestAbsentFieldsStayAbsent` | `backend::m1ddc::tests::parse::absent_fields_stay_absent` | 6 |
| `m1ddc.TestManufacturerFallsBackToTheVendorNumber` | `backend::m1ddc::tests::parse::the_manufacturer_falls_back_to_the_vendor_number` | 6 |
| `m1ddc.TestOutputWithNoDisplayBlockIsAnError` | `backend::m1ddc::tests::parse::output_with_no_display_block_is_an_error` | 6 |
| `m1ddc.TestTheNoDisplayMessageMatchesTheCapture` | `backend::m1ddc::tests::parse::the_no_display_message_matches_the_capture` | 6 |
| `selectbackend.TestNewEitherReturnsABackendOrRefuses` | `backend::select::tests::select_returns_the_backend_or_refuses` | 6 |
| `selectbackend.TestUnsupportedPlatformsAreNamed` | `backend::select::tests::unsupported_platforms_are_named` (compiled only on an unsupported OS) and `the_unavailable_refusal_names_the_platform` | 6 |
| `selectbackend.TestTheConcreteBackendIsWiredInOnceItExists` | `backend::select::tests::the_concrete_backend_is_wired_in` | 6 |
| `selectbackend.TestOptionsDoNotChangeWhichPlatformIsSupported` | `backend::select::tests::options_do_not_change_which_platform_is_supported` | 6 |
| `app.TestSwitchRunsEveryStepInOrderAndSendsOnce` | `app::tests::switch::a_switch_runs_every_step_in_order_and_sends_once` | 7 |
| `app.TestDryRunBuildsTheCommandAndWritesNothing` | `app::tests::switch::a_dry_run_builds_the_command_and_writes_nothing` | 7 |
| `app.TestSwitchRefusesWithTheReasonOfTheLayerThatRefused` | `app::tests::switch::a_switch_refuses_with_the_reason_of_the_layer_that_refused` | 7 |
| `app.TestARefusedSwitchNeverWrites` | `app::tests::switch::a_refused_switch_never_writes` | 7 |
| `app.TestAToolThatRanAndFailedIsNotARefusal` | `app::tests::switch::a_tool_that_ran_and_failed_is_not_a_refusal` | 7 |
| `app.TestAToolThatNeverStartedStaysARefusal` | `app::tests::switch::a_tool_that_never_started_stays_a_refusal` | 7 |
| `app.TestASerialPinSelectsTheUnitItNames` | `app::tests::switch::a_serial_pin_selects_the_unit_it_names` | 7 |
| `app.TestSwitchWarnsBeforeItWritesWithoutIdentification` | `app::tests::switch::a_switch_warns_before_it_writes_without_identification` | 7 |
| `app.TestSwitchStopsWhenTheWarningCannotBePrinted` | `app::tests::switch::a_switch_stops_when_the_warning_cannot_be_printed` | 7 |
| `app.TestSwitchDoesNotWarnWhenTheDisplayWasIdentified` | `app::tests::switch::a_switch_does_not_warn_when_the_display_was_identified` | 7 |
| `app.TestTheWarningCallbackCannotRedirectTheWrite` | `app::tests::switch::the_warning_hook_cannot_redirect_the_write` | 7 |
| `app.TestInfoReportsEveryDisplay` | `app::tests::info::info_reports_every_display` | 7 |
| `app.TestInfoReportsUnwritableDisplaysWithTheirStatus` | `app::tests::info::info_reports_unwritable_displays_with_their_status` | 7 |
| `app.TestInfoNeverWrites` | `app::tests::info::info_never_writes` | 7 |
| `app.TestInfoReportsWhatItCanWhenSomethingFailed` | `app::tests::info::info_reports_what_it_can_when_something_failed` | 7 |
| `ddcutil.TestPlannedArgvMatchesTheGolden` (new in phase 7) | `backend::ddcutil::tests::argv::the_planned_argv_matches_the_go_golden` (Linux only) | 7 |
| `m1ddc.TestPlannedArgvMatchesTheGolden` (new in phase 7) | `backend::m1ddc::tests::argv::the_planned_argv_matches_the_go_golden` | 7 |
| `main.TestInfoJSONIsRedactedByDefault` | `tests/cli/info.rs`: `info_json_is_redacted_by_default` | 7 |
| `main.TestInfoJSONPrintsPrivateDataOnlyWhenAsked` | `tests/cli/info.rs`: `info_json_prints_private_data_only_when_asked` | 7 |
| `main.TestInfoTextListsEveryDisplay` | `tests/cli/info.rs`: `info_text_lists_every_display` | 7 |
| `main.TestInfoReportsWhatItCanWhenTheToolIsUnusable` | `tests/cli/info.rs`: `info_reports_what_it_can_when_the_tool_is_unusable` | 7 |
| `main.TestSwitchReportsSentAndNotConfirmed` | `tests/cli/switch.rs`: `a_switch_reports_sent_and_not_confirmed` | 7 |
| `main.TestDryRunRedactsPrivateArgumentsByDefault` | `tests/cli/switch.rs`: `a_dry_run_redacts_private_arguments_by_default` | 7 |
| `main.TestDryRunPrintsTheCommandVerbatimWhenAsked` | `tests/cli/switch.rs`: `a_dry_run_prints_the_command_verbatim_when_asked` | 7 |
| `main.TestARefusalIsPrintedInFullAndExitsTwo` | `tests/cli/switch.rs`: `a_refusal_is_printed_in_full_and_exits_two` | 7 |
| `main.TestARefusalRedactsSerialsUnlessAsked` | `tests/cli/switch.rs`: `a_refusal_redacts_serials_unless_asked` | 7 |
| `main.TestAToolThatRanAndFailedExitsOne` | `tests/cli/switch.rs`: `a_tool_that_ran_and_failed_exits_one` | 7 |
| `main.TestAnUnknownInputStartsNothing` | `tests/cli/usage.rs`: `an_unknown_input_starts_nothing` | 7 |
| `main.TestAParseableInputTheModelDoesNotEnableIsRefused` | `tests/cli/switch.rs`: `a_parseable_input_the_model_does_not_enable_is_refused` | 7 |
| `main.TestCompletionOffersEveryRecordedInput` | `tests/cli/version.rs`: `completion_offers_every_recorded_input_and_every_entry` | 7 |
| `main.TestTheSerialFlagWinsOverTheConfiguredPin` | `tests/cli/switch.rs`: `the_serial_flag_wins_over_the_configured_pin` | 7 |
| `main.TestTheConfiguredPinIsUsedWhenNoFlagIsGiven` | `tests/cli/switch.rs`: `the_configured_pin_is_used_when_no_flag_is_given` | 7 |
| `main.TestABrokenConfigurationStartsNothing` | `tests/cli/switch.rs`: `a_broken_configuration_starts_nothing` | 7 |
| `main.TestDoctorPrintsTheChecksAndWritesNothing` | `tests/cli/info.rs`: `doctor_prints_the_checks_and_writes_nothing` | 7 |
| `main.TestVersionPrintsTheBuildMetadata` | `tests/cli/version.rs`: `version_prints_the_build_metadata` | 7 |
| `main.TestVersionJSONDecodes` | `tests/cli/version.rs`: `version_json_decodes` | 7 |
| `main.TestVersionJSONReplacesTheProseOutput` | `tests/cli/version.rs`: `version_json_replaces_the_prose_output` | 7 |
| `main.TestCompletionIsAvailable` | `tests/cli/version.rs`: `completions_are_available_for_every_shell` | 7 |
| `main.TestCatalogListIsInCatalogOrder` | `tests/cli/catalog.rs`: `catalog_list_is_in_catalog_order` | 7 |
| `main.TestCatalogListFiltersCaseInsensitively` | `tests/cli/catalog.rs`: `catalog_list_filters_case_insensitively` | 7 |
| `main.TestCatalogListVerboseCarriesValueAndGrade` | `tests/cli/catalog.rs`: `catalog_list_verbose_carries_value_and_grade` | 7 |
| `main.TestCatalogListJSONDecodes` | `tests/cli/catalog.rs`: `catalog_list_json_decodes` | 7 |
| `main.TestCatalogJSONCarriesTheInputLabelMonmuxPrints` | `tests/cli/catalog.rs`: `catalog_json_carries_the_input_label_monmux_prints` | 7 |
| `main.TestCatalogShowPrintsAWriteEnabledEntry` | `tests/cli/catalog.rs`: `catalog_show_prints_a_write_enabled_entry` | 7 |
| `main.TestCatalogShowPointsARecordedOnlyEntryAtTheOverride` | `tests/cli/catalog.rs`: `catalog_show_points_a_recorded_only_entry_at_the_override` | 7 |
| `main.TestCatalogShowOfAnUnknownNameIsAnError` | `tests/cli/catalog.rs`: `catalog_show_of_an_unknown_name_is_an_argument_error` | 7 |
| `main.TestCatalogShowOfAModelNameSuggestsTheFullName` | `tests/cli/catalog.rs`: `catalog_show_of_a_model_name_suggests_the_full_name` | 7 |
| `main.TestCatalogShowOfANameLikeNothingExplainsTheForm` | `tests/cli/catalog.rs`: `catalog_show_of_a_name_like_nothing_explains_the_form` | 7 |
| `main.TestSwitchRefusesAnUnidentifiedDisplayWithoutTheOverride` | `tests/cli/unsafe_model.rs`: `a_switch_refuses_an_unidentified_display_without_the_override` | 7 |
| `main.TestSwitchWithUnsafeModelWarnsOnStderrAndDryRuns` | `tests/cli/unsafe_model.rs`: `unsafe_model_warns_on_stderr_and_dry_runs` | 7 |
| `main.TestSwitchWithUnsafeModelSaysSoOnTheSuccessLine` | `tests/cli/unsafe_model.rs`: `unsafe_model_says_so_on_the_success_line` | 7 |
| `main.TestAnIdentifiedSwitchSaysNothingAboutBypassing` | `tests/cli/unsafe_model.rs`: `an_identified_switch_says_nothing_about_bypassing` | 7 |
| `main.TestSwitchWithAnUnknownUnsafeModelIsAnArgumentError` | `tests/cli/unsafe_model.rs`: `an_unknown_unsafe_model_is_an_argument_error` | 7 |
| `main.TestSwitchWithAModelNameSuggestsTheFullName` | `tests/cli/unsafe_model.rs`: `a_model_name_alone_suggests_the_full_name` | 7 |
| `main.TestTheConfigurationFileCannotArmTheOverride` | `tests/cli/switch.rs`: `the_configuration_file_cannot_arm_the_override` | 7 |
| `main.TestSwitchJSONReportsSent` | `tests/cli/switch.rs`: `switch_json_reports_sent` | 7 |
| `main.TestSwitchJSONDryRunIsNeverReportedAsSent` | `tests/cli/switch.rs`: `switch_json_dry_run_is_never_reported_as_sent` | 7 |
| `main.TestSwitchJSONDryRunPrintsTheCommandVerbatimWhenAsked` | `tests/cli/switch.rs`: `switch_json_dry_run_prints_the_command_verbatim_when_asked` | 7 |
| `main.TestSwitchJSONRefusalCarriesTheReasonAndExitsTwo` | `tests/cli/switch.rs`: `switch_json_refusal_carries_the_reason_and_exits_two` | 7 |
| `main.TestSwitchJSONRefusalRedactsSerialsUnlessAsked` | `tests/cli/switch.rs`: `switch_json_refusal_redacts_serials_unless_asked` | 7 |
| `main.TestSwitchJSONToolFailureIsUnknown` | `tests/cli/switch.rs`: `switch_json_tool_failure_is_unknown` | 7 |
| `main.TestSwitchJSONHandlerArgumentErrorsAreFailedDocuments` | `tests/cli/usage.rs`: `switch_json_argument_errors_are_invalid_requests` | 7 |
| `main.TestSwitchJSONDoesNotCoverCobraErrors` | `tests/cli/usage.rs`: `switch_json_covers_command_line_errors` | 7 |
| `main.TestSwitchJSONSaysBypassedWhenTheToolThenFailed` | `tests/cli/unsafe_model.rs`: `switch_json_says_bypassed_when_the_tool_then_failed` | 7 |
| `main.TestSwitchJSONSaysWhenIdentificationWasBypassed` | `tests/cli/unsafe_model.rs`: `switch_json_says_when_identification_was_bypassed` | 7 |
| `main.TestASwitchPrintsTheCaveatAfterTheSentLine` | `tests/cli/caveats.rs`: `a_switch_prints_the_caveat_after_the_sent_line` | 7 |
| `main.TestADryRunPrintsTheCaveat` | `tests/cli/caveats.rs`: `a_dry_run_prints_the_caveat` | 7 |
| `main.TestASwitchWithNoCaveatPrintsNone` | `tests/cli/caveats.rs`: `a_switch_with_no_caveat_prints_none` | 7 |
| `main.TestSwitchJSONCarriesTheCaveat` | `tests/cli/caveats.rs`: `switch_json_carries_the_caveat` | 7 |
| `main.TestCatalogShowListsTheCaveats` | `tests/cli/catalog.rs`: `catalog_show_lists_the_caveats` | 7 |
| `main.TestSwitchIdentifiesTheG95NCInPictureByPictureAndInPicture` | `tests/cli/caveats.rs`: `the_g95nc_is_identified_in_picture_by_picture_and_in_picture` | 7 |
| `main.TestInfoReportsTheG95NCOverHDMIAsSwitchable` | `tests/cli/info.rs`: `info_reports_the_g95nc_over_hdmi_as_switchable` | 7 |
| `main.TestCatalogShowListsEveryG95NCIdentity` | `tests/cli/catalog.rs`: `catalog_show_lists_every_g95nc_identity` | 7 |
| `main.TestAnIdentifiedG95NCSwitchPrintsTheCaveat` | `tests/cli/caveats.rs`: `an_identified_g95nc_switch_prints_the_caveat` | 7 |
| `main.TestTheUnsafeBannerDoesNotCallAVerifiedValueUnverified` | `tests/cli/unsafe_model.rs`: `the_banner_does_not_call_a_verified_value_unverified` | 7 |
| `main.TestTheUnsafeBannerSaysWhatTheDisplayIs` | `tests/cli/unsafe_model.rs`: `the_banner_says_what_the_display_is` | 7 |
| `docs.TestRelativeLinksResolve` | `meta/tests/doc_links.rs`: `every_relative_link_resolves` | 11 |
| `docs.TestCheckerFindsBrokenLinks` | `meta/tests/doc_links.rs`: `broken_links_are_found` | 11 |
| `docs.TestSlug` | `meta/tests/doc_links.rs`: `headings_slug_as_github_does` | 11 |
| `toolchain.TestNoVacuousFlags` | `meta/tests/vacuous_flags.rs`: `no_gate_carries_a_vacuous_flag` (since phase 1, beside the Go test) | 11 |
| `toolchain.TestVacuousFlagsAreRecognized` | `meta/tests/vacuous_flags.rs`: `each_vacuous_flag_is_caught` | 11 |
| `toolchain.TestVacuousHitLinesAreOneBased` | None: the line numbering is rust-common `repo-meta`'s `VacuousFlags`, tested there | 11 |
| `toolchain.TestGoLineIsOneValue` | None: deleted with the Go toolchain it pinned | 11 |
| `toolchain.TestActionStepsArePinned`, `TestActionPinRules` | None: they held `setup-go` to `go.mod` and `golangci-lint-action` to the hook's rev, both gone with Go | 11 |

Tests with no Go counterpart, added where the Rust port closes a gap Go leaves open (each
deliberate difference below) or holds a guard to a case Go never tested:

| Rust test | What it holds |
| --- | --- |
| `catalog_gen::tests::relnotes::entries_whose_joined_names_collide_are_kept_apart` | `relnotes` keys an entry by vendor and name, not the joined `VENDOR/MODEL` |
| `catalog_gen::tests::generate::invalid_catalogs_are_rejected` (two rows) | A duplicate input name, plain or behind a YAML tag (`!foo dp`), is a malformed file |
| `catalog_gen::tests::cli::the_write_goes_through_a_temporary_file_of_its_own`, `a_failed_write_removes_its_temporary_file` | `catalog-gen` writes through a temporary file no other run shares, removed on failure |
| `catalog::tests::find_folds_case_as_go_does`, `equal_fold_is_go_s_simple_folding` | The name lookup folds case as Go's `strings.EqualFold` does |
| `catalog::tests::compatibility::only_an_autolink_with_an_address_is_unwrapped` | The document readback keeps a literal `<https://>`, as Go's pattern does |
| `backend::ddcutil::tests::plan::a_display_from_an_earlier_enumeration_is_refused_after_the_monitor_changed` | A `Display` from an earlier enumeration is refused with identity-changed |
| `backend::ddcutil::tests::unlinked::doctor_without_preflight_looks_the_bus_up_with_its_own_checked_path` | Doctor's bus lookup does not depend on preflight having run |
| `backend::tests::fixtures::the_scan_decodes_the_edids_of_a_text_capture` | The fixture allowlist decodes the EDIDs of a text capture |
| `tests/cli/usage.rs`: `help_that_cannot_be_written_is_a_failure` | Help that cannot be written exits 1, on either stream |
| `meta/tests/no_exec.rs`: the indented-doctest and `Repo::tracked` cases of `each_way_to_a_process_is_caught` | An indented doctest and repo-meta's git listing called as an associated function are caught |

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
  it as given, against the working directory. Neither set is an error naming both. Ignoring it is
  not allowed to be silent where it matters: when the file Go would have read through the relative
  value exists (`<XDG_CONFIG_HOME>/monmux/config.yaml`, or `<HOME>/.config/monmux/config.yaml`
  when `XDG_CONFIG_HOME` is empty or unset, as Go chose) and is not the file 1.0 reads anyway,
  `config::load` fails with `ConfigError::RelativeHome` (exit 1, JSON `error.kind` `config`)
  naming the variable and printing the fix: the variable's value made absolute against the working
  directory, which makes 1.0 read that same file, with the file left where it is. Moving it is not
  offered, since 0.x started by an unchanged launcher, or after a rollback, would then read
  nothing; "any absolute path" would not do either: it reads another, absent file and drops the
  pin all the same.
  Skipping the file silently would drop its serial pin, and a switch 0.x refused could write to
  another monitor. The reverse is refused with `ConfigError::UnappliedFallback`: a non-empty
  relative `XDG_CONFIG_HOME` with no file under it made Go read no configuration, while 1.0 falls
  back to `$HOME/.config/monmux/config.yaml`; when that file exists, Go never applied it, and its
  `ddcutil_path`/`m1ddc_path` would pick the executable preflight and enumeration run. The error
  names both paths, how to keep reading nothing (`XDG_CONFIG_HOME` set to the absolute form of its
  value) and the explicit adoption (set to the absolute `$HOME/.config`, or unset), and never
  suggests moving the fallback, which 0.x started without the relative value reads. The fallback is
  opened once and decided on (present: refused unread; not found: no configuration), never checked
  and then read, so a file appearing in between cannot be adopted; the 0.x location is probed by
  opening it too. With no fallback file, both read nothing and nothing is refused. A relative value
  with nothing under it and no absolute home behind it (`HOME` unset or relative too, or a relative
  `HOME` alone) is no configuration, as Go read none there, rather than `NoHome`; `NoHome` is left
  for neither variable set, and says "neither XDG_CONFIG_HOME nor HOME is set to an absolute path".
  A relative `HOME` cannot adopt anything: Go used it only with `XDG_CONFIG_HOME` empty or unset,
  where 1.0 has no absolute home to fall back to.
  Both the 0.x location and the active one are cleaned lexically by `lexical::clean`, Go's
  `filepath.Clean` on Unix (Go's `filepath.Join` cleaned what it joined): `missing/../cfg` is
  `cfg` even when `missing` does not exist, and `/a/link/../x` is `/a/x` whatever `link` points
  at, never what `canonicalize` would make of it. So 1.0 reads exactly the file 0.x read.
  `resolve_tool` cleans a configured tool path, and each PATH candidate before its executable test
  (so the path tested is the path that wins, and a later entry is still tried), with the same helper
  before `canonicalize`, as Go's `filepath.Abs` (and `exec.LookPath`'s `filepath.Join`) cleaned
  before `filepath.EvalSymlinks`: `/opt/x/link/../bin/ddcutil` runs `/opt/x/bin/ddcutil`, as 0.x did.
  The working directory is a parameter, set by the binary's wiring, so the library still
  reads no environment and the tests need no `chdir`.
- **The link checker's whitespace is Go's.** `meta/tests/doc_links.rs` spells RE2's ASCII `\s`,
  `[\t\n\f\r ]`, in its link patterns, where the regex crate's `\s` is Unicode: a no-break space
  inside an unbracketed destination is part of the target, so a broken one is reported rather than
  passing as its valid prefix. Connector punctuation (`\p{Pc}`) stays in heading slugs, as Go's
  `unicode.Pc` kept it.
- **`Refusal` is matched, not unwrapped**: Go's `refusal.Is` searched an error chain; Rust code
  returns the typed `Refusal` and matches on `reason`.

The catalog (phase 4):

- **A lookup hands out a shared reference into static data, never a copy.** Go's `Match`, `Find`
  and `Models` cloned every entry so a caller could not alter the compiled-in catalog; the Rust
  catalog is a `static` table of private-field types, immutable by construction. `Match::Exact`
  carries the model; `Match::None` and `Match::Ambiguous` carry none, where Go returned a zero
  `Model` the caller had to ignore.
- **There is no invalid `Operation`.** Go's zero `Operation` was invalid and every backend had to
  reject it; `Model::operation` and `Model::unsafe_operation` return `Option<Operation>`, and a
  `Mechanism` outside the closed enum cannot be written down, in the catalog or anywhere else.
- **`write_enabled` takes only `true` or `false`.** yaml.v3 also read YAML 1.1's `yes`, `on`, `no`
  and `off` (and `y`, `n`) into a typed boolean; serde-saphyr's strict booleans refuse them as a
  malformed file, and another case (`tRuE`) too, as yaml.v3 did. The committed catalog writes `true`
  and `false` only.
- **Problems are listed one per line** under "the catalog breaks its rules", each the rule's
  summary and the entry, without Go's `generate:` prefix; a malformed file is reported with
  serde-saphyr's line and column.
- **`relnotes` takes `--previous` and `--status`**, where Go's flag package took `-previous` and
  `-status`; the release workflow moves to the Rust binary in phase 8. Both binaries exit 1 with
  `Error: <message>` on stderr for any failure, a usage error included (Go's flag package exited 2
  for an unknown flag).
- **`relnotes` tells entries apart by vendor and name.** Go's indexed both catalogs by the joined
  `VENDOR/MODEL`, so `A` + `B/C` and `A/B` + `C` (both accepted) collided and the second
  overwrote the first; Rust keys by the two fields and keeps the joined name for display only.
- **`catalog-gen` writes through a temporary file of its own**, created exclusively beside the
  output and removed on failure, so two runs never publish each other's half-written rendering.
- **The name lookup folds case as Go does, by its own code.** `catalog::equal_fold` (used by
  `find` and `catalog show`'s suggestion) folds each character to its uppercase form lowercased,
  the dotless i excepted; compared against Go's `unicode.SimpleFold` orbits over every code point,
  it equates exactly what `strings.EqualFold` does, except for the characters Unicode 16 and 17
  added, which Go's tables do not know yet.
- **`catalog-gen` had no `--doc` flag** until the cutover: the Go generator wrote the region of
  docs/compatibility.md, and the Rust renderer of it was only compared, byte for byte, by the parity
  test. The cutover added `--doc`, which `make catalog-generate` passes.

Policy (phase 5):

- **`--unsafe-model` reaches the policy as a catalog entry, not a name.** Go's
  `Request.AssumeModel` was a string the policy looked up again, returning `ErrUnknownModel`
  (an argument error) behind the CLI's own check; `Request::assume_model` is an
  `Option<&Model>`, so an unknown name is unrepresentable here and is rejected by the caller,
  through `catalog::find`, in phase 7.
- **An empty pin is a blank pin.** Go read `Serial: ""` as no pin at all; `Request::serial` is an
  `Option<String>`, absent only as `None`, and `Some("")` is refused with serial-mismatch like
  any pin that is blank once trimmed, rather than quietly unpinning the request.
- **Only `resolve` makes a `Decision`.** Go's `Decision` was a struct anyone could fill in; the
  Rust one has private fields and accessors, so holding one means the policy produced it.
- **`backend::Display` arrives with the policy**, its status a closed `Status` enum where Go had
  string constants. Only the policy's tests build one until the phase 6 backends produce it.

Backends (phase 6):

- **`execute` says which promise it can keep, by type.** Go's `Execute` returned an `error`, and
  the CLI told a refusal from a tool failure by unwrapping it; `Backend::execute` returns
  `ExecuteError::Refused` (nothing written, exit 2) or `ExecuteError::Failed` (the tool started,
  the write status is unknown, exit 1), and every other method returns a `Refusal`.
- **A write killed by a signal, or whose output could not be read, is `Failed`**, never "did not
  start": Go's `exec.Started` read the -1 exit code of a signal-killed run as "not started" and
  refused with backend-not-ready. For the same reason an m1ddc `display list detailed` run killed by
  a signal is refused with the caller's reason ("... failed: was terminated by signal 9") instead of
  backend-not-ready "m1ddc did not start".
- **The library reads no environment.** `resolve_tool` and both backends' options take the PATH
  value the caller read (`search_path`), where Go's `exec.LookPath` read `$PATH` itself. A PATH
  entry that is relative is still refused, with monmux's own wording rather than Go's `ErrDot`.
- **Failure wording is Rust's.** Refusal details quote `std::io::Error` ("No such file or directory
  (os error 2)") and the run's end ("exited with status 1", "was terminated by signal 9") where Go
  quoted `*PathError` and "running /path: exit status 1"; a tool failure reads "ddcutil exited with
  status 3; the write status is unknown".
- **An m1ddc number wider than its EDID field matches nothing.** A `Model` above 65535 (or a
  `Serial` above 2^32 - 1, or a `Vendor` above 65535) reads as 0, where Go truncated it to 16 or
  32 bits and could land on another model's product code.
- **The fake backend records `FakeCall` values**, not strings, and scripts its failures as
  `Option<Refusal>` and `Option<ExecuteError>`.
- **A `Display` from an earlier enumeration is checked against the record it finds.** The
  ddcutil backend keeps what enumeration learned by connector name, as Go did, and every
  enumeration replaces it; Go handed a stale `Display` the record of whatever monitor was on its
  connector now, and re-verified against that record alone. Rust refuses with identity-changed
  when the record's EDID does not parse to the identity the `Display` carries. The CLI enumerates
  once per run, so only a direct backend caller could reach it.
- **ddcutil's doctor looks a bus up with the path its own checks resolved.** Go's (and the
  earlier Rust's) `ddcutil detect` lookup used the path preflight stored, so doctor on a backend
  preflight never ran reported a connector that needs the lookup as no-ddc-channel. The path is
  used for that read-only lookup only; a write still needs preflight.
- **The fixture allowlist decodes the EDIDs of text captures**, a detect dump's rows and an
  `--edid` argument's hex alike, and holds their serials to the synthetic values; one cut short is
  refused. Go's checked only the labelled serial lines of a text capture.
- **The fixture allowlist scans `tests/testdata/` only.** Go's scanned every `testdata` directory in
  the module; until the cutover the Go test covered `internal/**/testdata`, of which
  `tests/testdata/` holds byte-for-byte copies, and the cutover deleted both.

The orchestration (phase 7):

- **A switch's result says which promise it keeps, by type.** Go's `Switch` returned an `error`
  the CLI unwrapped; `app::switch` returns `SwitchError::Refused` (nothing written, exit 2),
  `SwitchError::Failed` (the tool ran, the write status is unknown, exit 1) or
  `SwitchError::Warning` (the `--unsafe-model` warning could not be printed, nothing planned,
  exit 1). A failure reads "ddcutil failed: ddcutil exited with status 3. Whether the input-switch
  command reached the monitor is unknown.", where Go's added the process error a second time
  ("...: exit status 3").
- **There is an `Outcome` only on success**, and it says `Effect::DryRun` or `Effect::Sent`
  where Go carried two booleans and returned a zero `Outcome` beside every error. Its `model` is
  a reference into the catalog, not a copy.
- **The warning hook is handed shared references.** Go copied the display and the model so the
  callback could not redirect the write; `Options::on_assumed` receives `&Display` and `&Model`,
  so it cannot alter either, and the hook returns an `io::Result`.
- **`info` returns its report, problem included.** Go returned `(Report, error)` and the report
  was meaningful either way; `app::info` returns a `Report` whose `problem` is the preflight
  refusal, else the enumeration's. A `DisplayReport` carries the `Match`, with the model inside
  `Match::Exact`, instead of a model that was zero unless the match was exact, and the refused
  identity's reason as an `Option`.
- **Argv parity is pinned in files.** The Go backends' `TestPlannedArgvMatchesTheGolden`
  (`-update` rewrites them) commits every planned command for every fixture display and enabled
  input to `tests/testdata/argv/`, and the Rust backends' tests plan the same lines; the format is
  in `tests/testdata/argv/README.md`.

The command line (phase 7):

- **Usage and argument errors exit 64**, where Go exited 1: a command line clap rejects, an input
  that is not a connector name, an `--unsafe-model` or `catalog show` name no entry carries.
  Nothing is opened, read or written for one.
- **`switch --json` covers a rejected command line too.** Go's cobra errors came before the
  handler and stayed prose on stderr with exit 1; now a command line whose `--json` stands on its
  own before `--` and outside a flag's value gets the `invalid-request` document
  (`writeStatus: none`, exit 64), and `info`, `version`, `catalog list` and `catalog show` get
  `{"schemaVersion": 1, "error": {...}}`. A `--json` anywhere else leaves the error as prose. The
  argument errors the handler raised were `failed`/`unknown` documents in Go and are
  `invalid-request`/`none` now.
- **The error messages of a rejected command line are monmux's**, built from clap's `ErrorKind` and
  the argument's name as the command defines it (`unexpected argument --nonesuch`, `--serial was
  given more than once`, `a value is required for --unsafe-model`), followed in prose by
  `Run "monmux <command> --help" for usage.` They never echo a value: an unknown flag is named only
  when it was typed as a flag before `--`, and a stray positional (perhaps a serial typed without
  `--serial`) is never named. Cobra's wording (`unknown flag: --nonesuch`, `accepts 1 arg(s)`) is
  gone, and so is clap's.
- **A repeated `--serial` is an error.** pflag kept the last value; two pins in one command line
  are ambiguous, so clap's refusal stands.
- **An input that does not parse is not echoed.** Go printed `unknown connector kind "scart"`; the
  message now says which half is wrong (the kind, or the port number) without repeating the text,
  which may have come from after `--`.
- **`error` is an object in every document**: `{"kind": ..., "message": ...}`, the kind one of
  `usage`, `argument` (exit 64), `config`, `execution`, `warning` (exit 1). Go's `failed`
  document carried a bare string.
- **`info --json` carries the report's `problem`** (`reason`, `explanation`, `detail`) when one
  kept it from being complete, and prints no "Not ready" line on stderr beside it; the exit is still
  2. The text output prints that line, as Go did. A backend that cannot be opened at all
  (`backend-unavailable`) is worded as a diagnostic by `info` and `doctor` too ("Not ready: ..."),
  where Go printed the refusal template, "Refusing to switch input", for a command that writes
  nothing.
- **A redacted identity says so.** `serialNumber`, `serialString` and `modelName` are omitted when
  absent, `serialNumber` and `serialString` also when withheld, and `"redacted": true` marks an
  identity whose serials were withheld (an identity with none has nothing to withhold and carries
  no flag). `model` and `refusal.detail` are omitted rather than `""`.
- **`version`**: the JSON `version` loses a leading `v` before a digit and a `-dirty` suffix, which
  becomes `"dirty": true`; `target` is the architecture and operating system the binary was built
  for (`x86_64-linux`). The text line reads `monmux 1.2.3 (commit ..., built ..., x86_64-linux)`,
  `-dirty` kept after the version. The stamps come from `buildinfo!` in the binary's wiring and
  reach the library through `Deps::build`.
- **`completion <shell>` is `completions <shell>`**, from clap_complete (bash, elvish, fish,
  powershell, zsh): static scripts rather than cobra's `__complete` callback. The inputs and the
  `--unsafe-model` and `catalog show` names are the compiled-in catalog's, offered as candidates by
  a value parser that accepts any text, so an unknown name is still monmux's argument error.
- **`monmux` with no command prints the help on stderr and exits 64**; `--help` prints it on stdout
  and exits 0. Cobra printed the help and exited 0 for both. Help that cannot be written, on either
  stream, exits 1 as any output failure does.
- **The help text is clap's layout** of the same sentences.

Recorded as each phase lands; the one still planned is the YAML's new path.

## Test doubles

Every test that would reach a tool uses an explicit fake: the recording runner (phase 2) and the
fake backend (phase 6). None has a default, and none starts a process.

- `backend::exec::RecordingRunner`: records every call and answers from `Rule`s (a substring of
  the call's line, an `Execution`, optionally a number of times), or from a function of the call.
  An unscripted call panics.
- `backend::Fake`: a `Backend` that records every call (`FakeCall`) and the operations and
  displays `execute` was given, and answers from its public fields. It runs nothing, so it needs no
  runner.
- `tests/cli/world.rs`: `World`, one system for the CLI tests: the fake backend, handed to
  `cli::run` by reference (`Backend` is implemented for `&B`), a configuration that is a value or
  a scripted `ConfigError`, an optional refusal from the backend factory, and fixed build stamps.
  Each run returns stdout, stderr and the `Exit`. The JSON goldens under `tests/testdata/json/`
  are written by `tests/cli/goldens.rs` (`MONMUX_UPDATE_GOLDENS=1`, see its README).

## Meta-tests

The `meta` crate runs rust-common's `repo-meta` checks with this repository's parameters, reading
files only:

| Test | What it holds |
| --- | --- |
| `workspace_lints` | Every member opts into `[workspace.lints]`; the members are listed explicitly |
| `toolchain` | One Rust release across `rust-toolchain.toml` and `rust-version`; every release target |
| `rust_common_pins` | Every rust-common dependency names a `vX.Y.Z` tag and its `X.Y`, one tag for all |
| `ci_gates` | `ci-result` needs every gate and accepts only the agreed skips; `pre-commit-all` skips only hooks a needed job runs; only `audit` reads the advisories; each Rust cache has one writer; one exact Python; `.github/ci-changes.rules` knows every file |
| `vacuous_flags` | No gate carries a flag that makes it pass on nothing, the Rust flags included |
| `no_exec` | No test, doctest, bench, example or build script reaches a process; no real runner in the library |
| `release_pins` | The zig, cargo-zigbuild and `rust-std` pins are one value across the Makefile, both workflows and the toolchain; every `RUST_RELEASE_*` setting is `:=` |
| `doc_links` | Every relative Markdown link and fragment resolves (the `docs-links` hook runs it on every commit) |

Until the cutover the Go meta-tests under `test/` ran beside them over the same files. The cutover
deleted them: `doc_links` replaces `test/docs`, and `test/toolchain`'s Go line and golangci-lint
pin checks went with the Go toolchain they pinned.

## Cutover checklist

Done: the cutover commit (`feat(cli)!: replace the Go implementation with Rust`) worked through this
list. Phase 9 wrote the documentation for what 1.0 does, with every path that only existed after
phase 11 as a code span; the cutover turned them into links where they name a file.

The catalog's new home, `catalog/models.yaml`, and `make catalog-generate` owning the generated
region of `docs/compatibility.md`:

- [x] Move `internal/catalog/models.yaml` to `catalog/models.yaml`; point `CATALOG_YAML` in
  `.mk/catalog.mk`, the `cargo-test` hook's `files:` filter in `.pre-commit-config.yaml`,
  `MODELS_YAML` in `crates/catalog-gen/tests/drift.rs` and the `--input` default in
  `crates/catalog-gen/src/cli.rs` at it.
- [x] Remove the `go-generate-catalog` hook from `.pre-commit-config.yaml`: it runs the Go
  generator, which goes. The `cargo-test` hook, whose drift tests compare both rendered files with
  the YAML, is then the catalog's gate.
- [x] Give `catalog-gen` the document writer, so `make catalog-generate` rewrites the region and
  `make catalog-check` checks it; change the `BEGIN GENERATED` marker text to name
  `catalog/models.yaml` and `make catalog-generate`; turn the parity test into the drift test of
  the region.
- [x] Spots that already describe that state, to re-read and, where a path now exists, turn into a
  link: `docs/architecture.md` ("An operation can only come from the catalog"), `docs/security.md`
  ("Wrong values"), `docs/compatibility.md` (the opening paragraph), `docs/adding-a-monitor.md`
  (steps 3, 5 and 7 and the pull-request checklist), `CONTRIBUTING.md` ("The catalog is evidence,
  not configuration"), `AGENTS.md` (the catalog paragraph under "What this is", "Generated or
  fetched", the validation matrix and "Two rules that keep the blast radius small"),
  `docs/migration.md` ("For contributors: the catalog and the build").
- [x] `docs/release.md`: the release notes' header and the catalog-never-a-patch rule name
  `internal/catalog/models.yaml`; name `catalog/models.yaml`, and keep the old path only where the
  v0.10.0 baseline is read through `scripts/previous-catalog.sh`. The same for
  `.github/workflows/release.yaml`: the current-catalog argument of the release-notes step (and its
  comments) becomes `catalog/models.yaml`; the previous release's file stays found through
  `scripts/previous-catalog.sh`, which already tries both paths.

The Go implementation:

- [x] Delete the `go-style-guide` skill (`.agents/skills/go-style-guide/`), and the Go rows, the
  `go-style-guide` authority row and the Go-specific passes of the `adversarial-review` skill.
- [x] Drop the "Until the cutover" section of `AGENTS.md`, and the sentences that point at it: the
  parenthetical in `docs/adding-a-monitor.md` step 5, the last sentence of the catalog section and
  the Go prerequisite and code-style sentences of `CONTRIBUTING.md`, the Go guard paragraph in
  `AGENTS.md` and in `docs/testing.md` ("How the no-exec rule is enforced"), the "Until the Rust
  cutover" parentheticals of `docs/adding-a-monitor.md` (implementing a mechanism in step 3,
  re-rendering in step 5) and of
  `docs/compatibility.md` (the opening paragraph), the `make go-generate` clause of step 2 of the
  `rust-style-guide` skill's lint loop, and the Go-contract sentences of the `adversarial-review`
  skill's "Exit 64" and "JSON contract" passes.
- [x] Re-point every doc mention of a Go-only make target or command: `make verify-go`,
  `make go-generate`, `make go-tidy`, `make audit-deps-go`, `make go-test`, `*-cross`, `go test`.
  They are in `AGENTS.md` (common commands, validation matrix, "Generated or fetched"),
  `CONTRIBUTING.md` (prerequisites, building and testing), `docs/testing.md` ("Repository
  meta-tests", "Running them"), `docs/release.md` (the audit job, the CI table, "What CI proves for
  a release") and the comments of `.mk/verify.mk` and `.mk/audit-deps.mk`.
- [x] Remove `verify-go` from the `verify` recipe and delete the `verify-go` target in
  `.mk/verify.mk`, so `make verify` runs `verify-rust` and `verify-scripts` only.
- [x] Replace the Markdown link check: `go test ./test/docs/` (the `docs-links` hook, and the
  `**/*.md` row of the validation matrix) goes with `test/`, so the meta crate, or another
  file-reading check, takes over relative links and anchors first.
- [x] `tests/testdata/argv/` stays as a fixture once the Go suite that wrote it is gone; reword
  "written by the Go suite" in `docs/testing.md` and the README there.
- [x] Remove the Go caches and jobs the docs describe: `go-cache-warmup.yaml` in `AGENTS.md`'s
  release paragraph, and the `test`, `cross`, `lint-macos`, `govulncheck` and `release-config`
  rows of `docs/release.md`.
