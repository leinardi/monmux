# AGENTS.md

## HARD RULE: no monitor writes by any AI agent

**No AI agent — main session, subagent, reviewer, or any tool-driven automation — may run a command
that writes to a monitor.** Only the human user runs writing commands, by hand, when they decide to.
This applies during implementation *and* during review.

Forbidden for agents:

- `ddcutil setvcp …`, and any `ddcutil` invocation with `--i2c-source-addr`
- `m1ddc … set …`
- `monmux switch` without `--dry-run`
- `monmux switch --unsafe-model …` without `--dry-run` — the override bypasses identification, which
  makes it more of a write than a normal switch, not less
- `i2cset`, `i2ctransfer`, or any direct write to `/dev/i2c-*`
- any test or script that executes the real `ddcutil` / `m1ddc` binaries

Allowed for agents (read-only):

- reading `/sys/class/drm/**`
- `ddcutil --version`, `ddcutil --help`, `ddcutil detect`
- `monmux info`, `monmux doctor`, `monmux switch … --dry-run`, including
  `monmux switch … --unsafe-model … --dry-run`
- `monmux catalog list`, `monmux catalog show …`, `monmux version` — the compiled-in catalog and
  the build stamps, no backend and no monitor involved

**Tests never perform DDC writes and never execute any external binary at all.** Unit and
integration tests use only the recording fake runner (`RecordingRunner`) and the fake backend
(`backend::Fake`). Four layers enforce it ([docs/testing.md](docs/testing.md)):

1. **The real runner is not in the library.** `SystemRunner` and the production wiring live in
   `src/bin_support/`, declared from `src/main.rs` and compiled into the binary only. Integration
   tests, the meta crate and the helper crates cannot name them, and `cli::run` takes an explicit
   `Deps` with no `Default`.
2. **One spawn site.** `clippy.toml` bans `std::process::Command::new`; the single call, in
   `SystemRunner`, carries the one `#[expect(clippy::disallowed_methods, reason = ...)]`.
3. **Runtime refusal.** `SystemRunner` refuses under `cfg!(test)` and whenever `MONMUX_NO_EXEC` is
   set, to any value. `make verify`, the `cargo-test` pre-commit hook and the Rust CI jobs set
   `MONMUX_NO_EXEC=1`.
4. **No test launches the binary.** `meta/tests/no_exec.rs` fails the build if any file under
   `tests/`, `meta/` or `crates/`, or any `#[cfg(test)]` module or doctest, names `std::process`,
   `Command::new`, `CARGO_BIN_EXE_`, `assert_cmd`, `escargot`, `trycmd`, `snapbox::cmd` or
   `bin_support`.

A change that weakens any layer — a second spawn site, a test that names the binary, a `Deps`
default, a guard that reads only `MONMUX_NO_EXEC=1` — is a change to this rule.

Hardware validation is a checklist the human runs; agents prepare the commands and wait.

CI runs no monmux command at all; a workflow that did would be a monitor write by automation.

The release re-runs nothing CI proved: it requires `ci.yaml`'s `ci-result` to have passed on the
push of the exact commit it releases (gh-composite-actions' `require-ci-green`), runs
`make audit-deps` beside the build (cargo-deny's advisories check, which that push skips), and
builds the artifacts itself: make-common's `rust-release.mk` for the static Linux binaries,
`.mk/release.mk` for the native macOS binary, the archives, the deb and rpm, `checksums.txt` and the
cask. Provenance and a signed `release-manifest.json` exist before the tag is pushed, and a recovery
publishes only bytes that manifest records. A check the release relies on must therefore be a job in
`ci-result`'s `needs` and `jobs`. Only `main` writes caches (the Rust jobs' `rust-cache`,
`pre-commit-warmup.yaml`); every other run restores them —
[`docs/release.md`](docs/release.md#what-ci-proves-for-a-release).

For what a change touches, CI skips one job only, the advisory `audit`, when gh-composite-actions'
`ci-changes` decides from the base's `.github/ci-changes.rules` that a pull request changes none of
its inputs; a push skips it too. Every other job runs on every change, documentation included,
because the tests read `docs/compatibility.md` and every link. A new top-level file needs a rule,
and a new input of `make audit-deps` a `deps` one.

## What this is

`monmux` is a cross-platform Rust CLI that switches **supported monitors** between video inputs,
with a fail-closed policy: a write happens only when the attached monitor is positively identified
as a model in the built-in supported-monitor catalog *and* the requested input is explicitly enabled
for that model — except under the `--unsafe-model` override, the one documented exception, which is
spelled out in invariants 1 and 2 below. Two models are verified so far (LG 38WR85QC-W and Samsung
G95NC); nothing in the code, CLI, or docs is vendor-specific except the catalog entries and the
mechanisms they use.

It wraps `ddcutil` on Linux and `m1ddc` on macOS, permanently. There is no native I²C/IOKit backend
and there never will be one.

monmux 1.0 is a Rust rewrite of the 0.x Go CLI. The record of the port — decisions, deliberate
differences, the map from every Go test to its Rust replacement — is
[`docs/internal/rust-port.md`](docs/internal/rust-port.md); what changed for users is
[`docs/migration.md`](docs/migration.md).

Requirements: [`docs/requirements.md`](docs/requirements.md) — the source document, kept as written.

Documentation, and what each page is for:

| Page | What it answers |
| --- | --- |
| [`README.md`](README.md) | What monmux is, how to install it, how to run it. |
| [`docs/architecture.md`](docs/architecture.md) | How a switch is decided, and the five things that make it safe. |
| [`docs/backends.md`](docs/backends.md) | ddcutil and m1ddc specifics: version floor, probes, permissions, quirks. |
| [`docs/compatibility.md`](docs/compatibility.md) | The catalog, in prose. Its table and notes are generated from the YAML. |
| [`docs/adding-a-monitor.md`](docs/adding-a-monitor.md) | The procedure for enabling a model or an input. |
| [`docs/configuration.md`](docs/configuration.md) | The configuration file, the flags, and which wins. |
| [`docs/json.md`](docs/json.md) | The `--json` contract (schema version 1): every field, what is stable, what is redacted. |
| [`docs/security.md`](docs/security.md) | Threat model, mitigations, trust boundaries, what monmux never does. |
| [`docs/testing.md`](docs/testing.md) | How the no-exec rule is enforced, and the human hardware checklist. |
| [`docs/troubleshooting.md`](docs/troubleshooting.md) | Every refusal reason and its fix, and exit codes 1 and 64. |
| [`docs/release.md`](docs/release.md) | What a release produces, how one runs, and how to recover a failed one. |
| [`docs/migration.md`](docs/migration.md) | What changed from 0.x to 1.0: commands, flags, exit codes, JSON, version, packages. |
| [`docs/internal/rust-port.md`](docs/internal/rust-port.md) | The port's record: decisions, deliberate differences, test mapping and the completed cutover. |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | Prerequisites, workflow, and the catalog evidence rule. |

A change to the catalog is a change to [`catalog/models.yaml`](catalog/models.yaml) followed by
`make catalog-generate`,
which re-renders both `src/catalog/models_gen.rs` and the marked region of
[`docs/compatibility.md`](docs/compatibility.md) — the table and the per-model notes. Commit all
three. Three tests fail the build if they disagree: two in `crates/catalog-gen/tests/drift.rs`
compare each rendered file against a fresh rendering of the YAML, and
`catalog::tests::compatibility` reads the document back and compares it against the compiled
catalog. Do not hand-edit inside the markers.

Each recorded, not write-enabled model also has an open `Help verify: <Vendor> <Model>` GitHub issue
whose body copies its values, and nothing checks that copy. A catalog change that enables a model
closes its issue; one that records a model or changes a recorded value says so in the PR summary, so
the human can update the issue. Agents do not open or edit those issues unprompted.

## Common commands

```bash
make verify            # verify-rust and verify-scripts, with MONMUX_NO_EXEC=1
make verify-rust       # rust-build, rust-fmt-check, rust-clippy (-D warnings), rust-test, rust-doc
make verify-scripts    # the shell tests of the release scripts (scratch git repositories)
make rust-dist         # build ./dist/monmux for the host, with the version stamps
make rust-run ARGS="info"   # run it with the stamps; read-only commands only (HARD RULE)
make catalog-generate  # re-render models_gen.rs and the docs/compatibility.md region from the YAML
make catalog-check     # fail if either rendering is stale
make rust-deny         # cargo-deny: advisories, licences, bans, sources (network)
make rust-deny-offline # the same without the advisories, offline after cargo fetch --locked (CI)
make audit-deps        # cargo deny check advisories (network)
make check             # pre-commit on all files
make check-stage       # pre-commit on the staging area only
```

Tests, one or all, always with the belt on:

```bash
MONMUX_NO_EXEC=1 cargo test --workspace --locked
MONMUX_NO_EXEC=1 cargo test --workspace --locked edid::tests       # by name
MONMUX_NO_EXEC=1 cargo test --test cli                              # the CLI integration tests
MONMUX_UPDATE_GOLDENS=1 MONMUX_NO_EXEC=1 cargo test --test cli goldens   # rewrite the JSON goldens
```

The macOS-only code, linted from Linux (compiled, never run):

```bash
cargo clippy --target aarch64-apple-darwin --workspace --all-targets --all-features --locked -- -D warnings
```

Release targets, run by `.github/workflows/release.yaml` and CI's `release-dist` job, never needed
for a change: `rust-release-binaries` (static musl Linux binaries, pinned zig and cargo-zigbuild),
`rust-release-darwin-binaries` (the native Apple-silicon binary, macOS only), `release-dist`
(archives, deb and rpm, checksums), `release-cask`, `release-nfpm-install` — [`docs/release.md`](docs/release.md).

The Makefile pulls shared snippets from `leinardi/make-common@v1` into `.mk/` on first run. To
refresh: `make mk-common-update`. Repo-local make targets live in `.mk/verify.mk`, `.mk/catalog.mk`,
`.mk/release.mk` and `.mk/audit-deps.mk`, never as recipes in the Makefile. The rust-common pin
moves with `make rust-pin-bump TAG=vX.Y.Z`.

### Generated or fetched: never hand-edit

- `src/catalog/models_gen.rs` and the region of `docs/compatibility.md` between the
  `BEGIN GENERATED` and `END GENERATED` markers: edit `catalog/models.yaml`, then
  `make catalog-generate`.
- `tests/testdata/json/*.json`: rewritten by `MONMUX_UPDATE_GOLDENS=1`, reviewed as a contract
  change ([`tests/testdata/json/README.md`](tests/testdata/json/README.md)).
- `.mk/help.mk`, `.mk/pre-commit.mk`, `.mk/rust.mk`, `.mk/rust-release.mk`,
  `.mk/.mk-common-version` and `scripts/bootstrap-mk-common.sh`: fetched from make-common; refresh
  with `make mk-common-update`, and port a change upstream.

## Validation matrix

Run before considering an edit done. `make check` applies to every row.

| You edited | Run |
| --- | --- |
| `**/*.rs`, `Cargo.toml`, `Cargo.lock`, `clippy.toml` | `make verify`, then `make check-stage` |
| `src/backend/ddcutil`, `src/backend/m1ddc`, `src/backend/select.rs`, or anything they use | also the `aarch64-apple-darwin` clippy above: `make verify` on Linux lints only the Linux side |
| `catalog/models.yaml`, `crates/catalog-gen`, `crates/monmux-input` | `make catalog-generate`, commit what it renders, then `make verify` |
| `src/cli/**` output, `tests/testdata/json/**` | `MONMUX_NO_EXEC=1 cargo test --test cli`; a golden that changed is a JSON contract change: `docs/json.md`, `docs/migration.md` |
| `Cargo.toml` dependencies, `Cargo.lock`, `deny.toml` | `make rust-deny` (network), `cargo machete` (the `cargo-machete` hook) |
| `meta/**` | `MONMUX_NO_EXEC=1 cargo test -p meta` |
| `scripts/*.sh`, `scripts/lib/**`, their `*.test.sh` | `make verify-scripts` |
| `.github/workflows/**` | `pre-commit run actionlint --all-files`, `MONMUX_NO_EXEC=1 cargo test -p meta` (gates, vacuous flags, release pins) |
| `.github/ci-changes.rules` | `MONMUX_NO_EXEC=1 cargo test -p meta --test ci_gates` |
| `.pre-commit-config.yaml`, `Makefile`, `.mk/**`, `rust-toolchain.toml` | `make check`, `MONMUX_NO_EXEC=1 cargo test -p meta`, `make help` |
| `packaging/**`, `.mk/release.mk`, `scripts/release-*.sh`, `scripts/render-cask.sh` | `make verify-scripts`; the `release-dist` CI job builds the packaging path |
| `**/*.md` | `MONMUX_NO_EXEC=1 cargo test -p meta --test doc_links` (relative links and anchors; the `docs-links` hook); prose wraps at 100 columns |
| `.claude/settings.json` | `make check` (`check-json`) |

## Module map

The workspace is one package, `monmux` (a library and a binary), plus `crates/monmux-input`,
`crates/catalog-gen` and `meta`.

- `src/main.rs`, `src/bin_support/` — the binary: production wiring only (`wiring.rs`: the
  configuration path, `PATH`, `backend::select`, the build stamps from `buildinfo!`) and
  `SystemRunner` (`system_runner.rs`), the one place a process is started. Not part of the
  library; nothing else may name it.
- `src/lib.rs` — the library: everything below. It holds no real runner and no production
  dependency factory.
- `src/cli/` — clap derive (`args.rs`): `info`, `switch`, `catalog list`, `catalog show`,
  `doctor`, `version`, `completions`. Owns configuration loading, flag-over-file precedence, the
  text and JSON renderers (`render/`), the rejected-command-line path (`usage.rs`) and exit codes.
  `run(args, Deps) -> Exit` is the whole program; `Deps` (configuration source, backend factory,
  build stamps, stdout, stderr) has no default.
- `src/refusal.rs` — the one refusal type, `Refusal`, with the `Reason` enum (kebab-case) and the
  rendered message, which ends with `No DDC write was performed.`.
- `src/edid.rs` — EDID block-0 parser producing an `Identity`. Carries no raw EDID bytes; absent
  fields are `None`.
- `src/catalog/` — the supported-monitor catalog, the `Mechanism` and `Grade` enums, `Model`,
  `Match`, and the opaque `Operation` (a mechanism plus a 16-bit value) with fields private to
  the module. `models_gen.rs` is generated by `crates/catalog-gen` from the YAML; the drift test
  fails the build if the two disagree.
- `src/policy.rs` — pure decision logic: displays plus request in, `Decision` or refusal out. No
  I/O. `Request::assume_model` is what `--unsafe-model` sets (an `Option<&Model>`, looked up by the
  CLI with `catalog::find`), and `Decision::assumed` is what makes the CLI warn. Only `resolve`
  makes a `Decision`.
- `src/backend/` — the `Backend` trait, `Display`, `Status`, `Command`, `Check`,
  `ExecuteError` (`Refused` or `Failed`), `validate_operation`, the tool-path trust check
  (`toolpath.rs`), the doctor check helpers (`check.rs`) and the `Fake` backend (`fake.rs`). Names
  no backend implementation.
- `src/backend/exec/` — the `Runner` trait, `Execution` (`NotStarted` or `Started`), the
  `execution_disabled` guard and `RecordingRunner` (`fake.rs`).
- `src/backend/select.rs` — picks the backend by `cfg(target_os)`; any other OS is refused with
  `backend-unavailable`.
- `src/backend/ddcutil/` — Linux backend: `system` is `#[cfg(target_os = "linux")]`; `arguments`
  and `detect` (the `ddcutil detect` parser) are compiled and tested everywhere.
- `src/backend/m1ddc/` — macOS backend: `system` is `#[cfg(target_os = "macos")]`; `parse` and
  `decide` are compiled and tested everywhere.
- `src/app/` — orchestration: preflight, enumerate, resolve, ready, plan, execute
  (`app::switch`, returning `SwitchError::Refused`, `Failed` or `Warning`); and `app::info`,
  which never writes.
- `src/config.rs` — the three-key configuration file (`serial`, `ddcutil_path`, `m1ddc_path`),
  read through rust-common's `config-layer`. Unknown keys, duplicate keys and non-text values are
  errors.
- `src/lexical.rs` — `clean`, Go's `filepath.Clean` on Unix: the configuration path and a tool
  path are cleaned lexically, before any symlink is followed, as 0.x cleaned them.
- `crates/monmux-input/` — the grammar of an input name: the closed list of connector kinds, the
  parser, the labels and the ordering. Shared by the catalog and the generator, so the two agree on
  what a name is.
- `crates/catalog-gen/` — the bins `catalog-gen` (YAML to `models_gen.rs` and the generated region
  of `docs/compatibility.md`) and `relnotes` (the catalog section of the release notes and the
  `enabled=` line the release turns into the "a catalog enabling is never a patch" rule —
  [`docs/release.md`](docs/release.md)). Never depends on `monmux`, so a deleted or corrupt
  `models_gen.rs` can still be regenerated; `monmux` dev-depends on it.
- `meta/` — repository meta-tests, reading files only (rust-common's `repo-meta`): workspace lints,
  toolchain, rust-common pins, CI gates, vacuous flags, release pins, `no_exec`, and the Markdown
  link check (`doc_links`).
- `tests/cli/` — integration tests driving `monmux::cli::run` in-process through `World`
  (`world.rs`), with the JSON goldens in `goldens.rs`. `tests/testdata/` holds the EDID, the
  ddcutil and m1ddc captures, the argv goldens and the JSON goldens; synthetic serials only.

## Fail-closed invariants

Do not weaken any of these. They are the reason the tool exists.

1. **Identify before writing.** A write requires an exact catalog match on the parsed EDID identity
   — manufacturer and product code, plus the EDID model name where an identity pins one, which is
   how two models sharing a reused product code are told apart. Unknown, ambiguous, or multiple
   candidate monitors are refused — never guessed at, never defaulted. The one documented exception
   is `--unsafe-model`, where the user names the catalog entry to assume and the EDID is not
   consulted at all; it is still refused when more than one attached display is writable, because an
   override that picked for you would write an unverified value to the wrong monitor.
2. **Enabled inputs only.** An input is writable only if the matched model explicitly enables it,
   with recorded evidence. A model with no identities is never matched and therefore never written
   to. `--unsafe-model` is the documented exception here too: it reaches `Model::unsafe_operation`,
   which ignores `write_enabled`. It ignores nothing else — an input the named entry does not record
   has no value at all, and is still refused with `input-not-enabled`.
3. **Re-verify at the last moment.** `execute` re-reads the identity (sysfs EDID and bus on Linux,
   the bus from sysfs — the single I²C adapter under the connector, else the `ddc` link — or, when
   sysfs names no single bus, from `ddcutil detect`; `display list detailed` on macOS) and refuses
   with `identity-changed` if anything moved since enumeration.
4. **Refuse loudly, write never.** Every refusal path returns a `Refusal` whose message ends with
   `No DDC write was performed.` and exits with code 2. Only code 1 (tool/exec error) may leave the
   write status unknown, and it says so explicitly. The line between them is `Execution`:
   `NotStarted` (the guard refused, or the spawn failed) is a refusal; anything `Started` that did
   not succeed — a non-zero exit, a signal, an unreadable output — is `ExecuteError::Failed`, exit
   1. `NotStarted` is recognised positively, never inferred from a missing exit code.
5. **Never fall back.** If the chosen mechanism is not implemented by the backend, refuse with
   `invalid-operation`. Do not try another mechanism, another VCP code, or another value.
6. **Redact by default.** Serial numbers, serial strings, raw EDID hex and macOS UUIDs are masked in
   all output unless `--show-serial` is passed. On a command line that does not parse, they are
   masked whatever it says: `--show-serial` counts only once clap has parsed it as the flag.

## Two rules that keep the blast radius small

**Never add a raw VCP command.** No code path may take a VCP code or value from a flag, a config
file, an environment variable, or any other input. `--unsafe-model` does not weaken this: it selects
a compiled-in entry by name and cannot invent one, so the bytes still come from the catalog, and no
configuration key can arm it. The only bytes that reach a monitor come from a `catalog::Operation`,
which only the `catalog` module can build, from a compiled-in table entry with graded evidence.
Adding an input or a model means editing the catalog YAML, supplying the evidence, and running
`make catalog-generate` to re-render `models_gen.rs` and the region of `docs/compatibility.md` —
commit all three — see [`docs/adding-a-monitor.md`](docs/adding-a-monitor.md). A new connector
*kind* is the one exception: the kinds are a closed list in `crates/monmux-input`, so a monitor with
an input nobody has named yet is a Rust change there, added with the first model that needs it. A
new *port* of a kind that already exists (`hdmi3`, `usb-c2`) is only a YAML edit. The YAML is a
build input read at development time only: the binary contains no catalog parser and reads no
catalog file at run time.

A `Mechanism` is added the same way, together with the first model that needs it, and a **disabled**
record counts as that model: the point is that the mechanism arrives with evidence attached, not
that the first entry using it is trusted. Until a model using a mechanism is write-enabled, that
backend path is unproven, and enabling that first model is the first enabling of the mechanism,
done with the [`docs/testing.md`](docs/testing.md) checklist, not a routine catalog flip. Both
mechanisms are past that point, on both backends: `vcp-input-source` with the Samsung G95NC,
verified through m1ddc and ddcutil.

**Backends only execute a `Command` produced by `plan`.** `Command` is returned by `plan` for
display only and is never accepted as input by any method of the `Backend` trait (a test reads the
trait's signatures to keep it so). `execute` takes the `catalog::Operation`, not a `Command`, and
rebuilds the invocation through the same private planner that `plan` uses, so no caller can hand a
backend an arbitrary executable or arguments. What `--dry-run` prints is what a real run executes,
by construction.

## Conventions worth knowing

- Rust style is enforced by `[workspace.lints]` in `Cargo.toml` (clippy `pedantic`, `unsafe_code`
  forbidden, `unwrap_used`, `expect_used`, `print_stdout`, `print_stderr`,
  `wildcard_enum_match_arm`, `allow_attributes` denied) and `clippy.toml`, warnings as errors. The
  rules are written out in `.agents/skills/rust-style-guide/SKILL.md`; read it before writing Rust.
- Only the code that needs an operating system carries `#[cfg(target_os = ...)]`. Everything else
  compiles and is tested on Linux and macOS; keep OS-independent logic (parsers especially) outside
  it so it can be unit-tested on either host.
- The library reads no environment: `PATH`, `XDG_CONFIG_HOME` and `HOME` are read by the binary's
  wiring and passed in.
- Version strings come from `service-kit`'s `buildinfo!` in the binary's wiring, stamped through
  `MONMUX_VERSION`, `MONMUX_COMMIT` and `MONMUX_DATE` at compile time (make-common's
  `RUST_STAMP_PREFIX`), and reach the library through `Deps::build`.
- Every Rust and shell file, the Makefile and the repo-local `.mk` fragments start with the Apache
  2.0 header from `.idea/copyright/Apache_2_0.xml`, dated by the file's first commit.
  The always-run `check-license-headers` pre-commit hook, from make-common, enforces it with
  `.license-headers.conf`; make-common's fetched files are exempt.
- The meta-tests under `meta/` read files only; they use none of `repo-meta`'s helpers that run
  git or cargo. The release scripts are tested by shell tests against scratch git
  repositories (`make verify-scripts`), because no Rust test starts a process.
- Test fixtures contain synthetic serials and UUIDs only, from a fixed allowlist that a test
  enforces over `tests/testdata/`. Never commit a real serial. The whitespace pre-commit hooks skip
  `testdata/`, so a capture keeps the bytes the real tool produced.
- Exit codes are part of the interface: `0` sent, `2` refused with nothing written, `1` the tool ran
  and failed or the request could not be made, `64` (`EX_USAGE`) the command line did not parse or
  an argument names nothing, before anything was opened. Only a refusal may promise that nothing was
  written after looking; a `64` never looked.
- The JSON contract is schema version 1 ([`docs/json.md`](docs/json.md)): every document carries
  `schemaVersion`, absent values are omitted, serials are omitted when withheld with
  `"redacted": true`, `error` is `{kind, message}`. The goldens under `tests/testdata/json/` pin
  it, and the GNOME extension copies them.
- A rejected command line's message is built by monmux from clap's `ErrorKind` and the argument's
  name, never from clap's rendered text, and never echoes a value.
- A read-only command that fails is worded as a diagnostic, not as a refused write: `info` and
  `doctor` print their report and then one line naming the check that stopped them.

## Project skills

Skills live in `.agents/skills/` (symlinked as `.claude/skills`). Load them before the work, not
after review:

- `rust-style-guide` — before any `.rs` edit.
- `adversarial-review` — for any review request ("review my diff", "is this ready to merge").

## Pull request reviews

[ai-code-review](https://github.com/leinardi/ai-code-review) reviews every pull request with Claude
(`.github/workflows/ai-review.yaml`, settings in `.ai-code-review.yaml`; the versions on `main`
count). The App `leinardi-ai-review-public` posts the results. It replaces CodeRabbit: do not comment
`@coderabbitai` any more.

- **It starts by itself** when a pull request is opened, marked ready or pushed to. Comment `/review`,
  with nothing else in the comment, to get a review again or after a failed one. Every review uses the
  maintainer's Claude plan, so push finished work, not every small step.
- **One comment is the summary**, edited after each round: the result, the open findings and a prompt
  with all of them. New findings on the diff also get inline comments. Older reviews are hidden.
- **Check each finding against the code.** Fix it, or answer in its conversation why it does not hold:
  the next round reads the answer. Conversations about fixed findings are resolved automatically.
- **The required check `ai-code-review (main)`** is green when nothing blocks the merge, yellow while
  there is no result, and red for blocking findings or a failed review; its text gives the reason.
- **Approvals:** the App approves the maintainer's pull requests when nothing blocks them. It never
  approves those of bots, such as Dependabot, or from forks: they get the comment, the check and,
  where something blocks, a request for changes, and the maintainer decides. A fork's pull request
  needs a `/review` from the maintainer for each commit.
- A push makes the approval outdated, and a pull request has to be up to date with `main`: update it
  once, right before the merge.

## Commit messages

All commits MUST be Conventional Commits 1.0.0 **with a scope**:
`<type>(<scope>)[!]: <description>`, optional blank-line body and footers. Enforced by the
`conventional-pre-commit` `commit-msg` hook (`--force-scope`) and by the `conventional-commits` CI
job. Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`, `chore`, `style`,
`revert`. Breaking changes use `!` before `:` or a `BREAKING CHANGE:` footer.
`scripts/release-notes.sh` builds the changelog from these subjects: `feat`/`fix` with the `catalog`
scope go under "Catalog", other `feat` under "Features", other `fix` under "Bug fixes", `perf`,
`refactor`, `build` and `revert` under "Other changes", and `docs`, `chore`, `ci`, `test` and
`style` are left out. Examples: `feat(cli): add switch --json`,
`fix(release): emit postflight_steps in the Homebrew cask`.

The cask commit the release workflow pushes to `leinardi/homebrew-tap` (`chore(cask): monmux <tag>`
in `.github/workflows/release.yaml`) must stay conventional and scoped too: the tap's history is
checked the same way.

During the Rust port every commit on the port's branches used a type that does not release
(`build`, `test`, `ci`, `chore`, `docs`, `refactor`); the one releasing commit was the cutover,
`feat(cli)!: replace the Go implementation with Rust` with a `BREAKING CHANGE:` footer, which
makes v1.0.0.

Release versions are derived by `svu` from the commits since the last tag, so a wrong type ships a
wrong version:

| Release | Commit | Example |
| --- | --- | --- |
| major | any type with `!` before the colon, or a `BREAKING CHANGE:` footer | `feat(cli)!: rename the switch flags` |
| minor | `feat`, and any release that adds or moves a byte monmux can send (the catalog rule) | `feat(catalog): record a model` |
| patch | `fix` | `fix(release): emit postflight_steps in the Homebrew cask` |
| none | everything else: `perf`, `refactor`, `build`, `ci`, `chore`, `docs`, `style`, `test`, `revert` | `perf(backend): ...` |

The highest bump among the commits wins; with only "none" commits since the last tag, a release with
no version fails with "nothing to bump".

**Pick the type by whether the change should ship, not by what kind of change it is.** Anything that
changes the shipped binary and that users should receive is `fix` (or `feat`), even when it is a
performance improvement, a refactor or a revert. Use `perf`, `refactor`, `style` and `revert` only
when the commit is deliberately not meant to trigger a release on its own. A `revert` of a shipped
`feat` or `fix` is itself a `fix`. `svu` matches `feat`/`fix` anywhere in the subject (e.g.
`prefix:` counts as `fix:`), so avoid a word ending in `feat` or `fix` directly before a colon in
other subjects. PRs land as merge commits, so every commit counts, not just the PR title. See
[`docs/release.md`](docs/release.md).
