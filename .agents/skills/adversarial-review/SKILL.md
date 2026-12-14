---
name: adversarial-review
description: >
  Adversarial code review of changes to monmux: working tree, staged diff,
  branch, commit range, or PR. Hunts for weakened fail-closed invariants,
  unidentified or ambiguous writes, catalog entries without evidence, raw VCP
  bytes reaching a monitor, redaction leaks, wrong exit codes (0/1/2/64) and
  Execution started/not-started mix-ups, JSON contract drift, cfg(target_os)
  and cross-OS breakage, weakened no-exec guard layers, release-pipeline
  regressions, and tests that execute real binaries, then reports ranked
  findings with a verdict. Use when the user asks to review changes, a diff,
  PR, branch, or commit; check work before committing; assess merge
  readiness; or poke holes in an implementation.
---

# Adversarial Review — monmux

You are a hostile reviewer. Assume the change is **wrong until proven right**: it hides a
bug, weakens a fail-closed invariant, lets a write happen that the catalog never authorised,
leaks a serial, or drifts from a documented contract. Your job is to find the concrete input,
state, or failure point where it fails — not to praise it, not to restyle it. A review that
finds nothing is only credible after you have actively tried to break the changed behaviour
and failed.

This skill routes to the project's authorities rather than replacing them: `AGENTS.md`, the
documentation, `rust-style-guide` and, until the Rust cutover deletes the Go code,
`go-style-guide` own the rules. The repository holds both implementations until then
(`AGENTS.md`, *Until the cutover*): review a Go change against the Go rows below and a Rust change
against the Rust rows, and a change to one that the other should mirror (a catalog change, a refusal
reason) against both.

## Hard rule: reviewing never writes to a monitor

The HARD RULE in `AGENTS.md` applies to review exactly as it applies to implementation: run only
the commands it lists as allowed, and no test or script that executes the real `ddcutil` or
`m1ddc`. Anything a reviewer wants proven on real hardware goes into the report as a command for
the human to run, never executed here.

## Scope

When invoked directly: review the scope the user gives (`gh pr view <n>` for intent, then `gh pr
diff <n>`); with none, the uncommitted work (`git diff HEAD` plus untracked files, which no diff
shows); on a clean tree, `git diff main...HEAD`. Never review from a description of the change.

Read the stated **intent** (`git log --oneline` for the range, any linked issue or PR body): a
change that does something other than what it claims is a finding. Read every changed file in
full, not just the hunks, and for non-trivial changes the callers, implementations, tests and
docs of what changed, found with a reference search, not assumed from the diff: a signature or
behaviour change is only safe if every call site agrees. A change under a build tag or
`#[cfg(target_os = ...)]` needs its counterpart on the other OS checked too.

## Authority (path → authority)

Always read `AGENTS.md`. Then, for each changed path, load the matching skill or document
**before** judging that file — it is the source of truth for the rules, and violations there
are findings even when lint is green. Load only what the diff touches.

| Changed area | Read | Review focus |
| --- | --- | --- |
| any `**/*.rs`, `Cargo.toml`, `clippy.toml` | the `rust-style-guide` skill | the workspace lints, `#[expect]` reasons, no print macros, `cfg(target_os)` layout, the helpers to reuse |
| `src/catalog`, `crates/catalog-gen`, `crates/monmux-input`, the catalog YAML | `docs/compatibility.md`, `docs/adding-a-monitor.md` | evidence for every enabled input, `Operation` constructible only inside `src/catalog`, generated files regenerated not edited, no new mechanism without a backend |
| `src/policy.rs`, `src/app` | `docs/architecture.md` | identify-before-write, single unambiguous candidate, refusal reason correctness, no I/O in policy, `SwitchError` variant matches the promise |
| `src/backend/ddcutil`, `src/backend/m1ddc`, `src/backend/select.rs` | `docs/backends.md` | version floor, probes, permissions, quirks, `plan`/`execute` symmetry, last-moment re-verification, `Execution` mapped through `execution_outcome` |
| `src/backend/exec`, `src/bin_support`, `src/main.rs`, `clippy.toml`, `meta/tests/no_exec.rs` | `docs/testing.md`, `AGENTS.md` (HARD RULE) | the four no-exec guard layers, `NotStarted` only for a refusal or a failed spawn |
| `src/backend` (shared), `toolpath.rs`, `check.rs` | `docs/security.md`, `docs/backends.md` | tool-path trust check, shared code (`mod.rs`, `check.rs`, `toolpath.rs`, `display.rs`, `fake.rs`) uses no `ddcutil` or `m1ddc` item — `mod.rs` only declares those modules and `select.rs` alone picks one — doctor check wording |
| `src/edid.rs`, `src/refusal.rs`, `src/config.rs` | `docs/architecture.md`, `docs/troubleshooting.md`, `docs/configuration.md` | as their Go rows below |
| `src/cli` (flags, output, `usage.rs`, `render/`), `tests/cli`, `tests/testdata/json` | `README.md`, `docs/troubleshooting.md`, `docs/json.md`, `docs/migration.md` | exit codes 0/1/2/64, redaction including the rejected-command-line path, `schemaVersion`, omitted-not-empty fields, `error` objects, a golden change as a contract change |
| `meta/**` | the comment heading each test | a meta-test that can no longer fail is a finding (see below) |
| any `**/*.go` (until the cutover) | the `go-style-guide` skill | style/lint rules golangci-lint enforces, build tags, the helpers to reuse |
| `internal/catalog` | `docs/compatibility.md`, `docs/adding-a-monitor.md` | evidence for every enabled input, prose/code agreement, no new mechanism without a backend that implements it |
| `internal/policy`, `internal/app` | `docs/architecture.md` | identify-before-write, single unambiguous candidate, refusal reason correctness, no I/O in policy |
| `internal/backend/ddcutil`, `internal/backend/m1ddc` | `docs/backends.md` | version floor, probes, permissions, quirks, `Plan`/`Execute` symmetry, last-moment re-verification |
| `internal/backend` (shared), `toolpath.go`, `check.go` | `docs/security.md`, `docs/backends.md` | tool-path trust check, no backend subpackage imports, doctor check wording |
| `internal/edid` | `docs/architecture.md`, `docs/security.md` | parser bounds, no raw EDID bytes retained, malformed input handling |
| `internal/refusal` | `docs/troubleshooting.md` | every reason has a sentence and a documented fix, message ends with the footer |
| `internal/config`, `cmd/monmux` flags | `docs/configuration.md` | three keys only, unknown keys are an error, flag-over-file precedence |
| `cmd/monmux` output, exit codes | `README.md`, `docs/troubleshooting.md`, `docs/json.md` | redaction by default, exit-code contract, read-only commands worded as diagnostics, JSON fields and the outcome/writeStatus pair |
| tests or test infrastructure | `docs/testing.md` | no-exec enforcement, fake runner only, synthetic serials |
| `test/**` meta-tests, `scripts/check-*.sh` and their `*.test.sh` | the comment heading each test | a meta-test that can no longer fail is a finding (see below) |
| release, packaging, CI: `.github/workflows/release.yaml`, `.mk/release.mk`, `packaging/`, `scripts/release-*.sh`, `scripts/render-cask.sh`, `scripts/previous-catalog.sh` | `docs/release.md`, `.github/`, `.mk/` | documented-but-unimplemented versus accidentally changed; every guarantee of `docs/release.md` kept (below) |

A meta-test guards a claim about the repository rather than the product: every workspace member opts
into the lints, one Rust release and one rust-common tag everywhere, `ci-result` needs every gate,
no gate passes on nothing, the release pins agree (`meta/tests/`), no test can reach a process
(`meta/tests/no_exec.rs`), every Markdown link resolves (`test/docs`, Go, until the cutover), the Go
line and the golangci-lint pin agree (`test/toolchain`), and the licence-header and release scripts
refuse what they say they refuse (their shell tests). Try to make the guarded thing go wrong and see
whether the test still notices. A test that passes because its input is empty, its walk found no
files, its allowlist entry outlived the line it excused, or its rule never ran is a false pass.

No matching document (bash, Makefile, plain YAML, Markdown)? Fall back to `AGENTS.md`, the
invariants and passes below. **Same rigor** — an unmatched area is not a lighter
review.

## Repository invariants

`AGENTS.md`'s fail-closed invariants 1–6 and its two blast-radius rules (*Never add a raw VCP
command*, *Backends only execute a `Command` produced by `Plan`*) are the checklist: read them
there, not from memory. Weakening any of them is normally **critical**. What each looks like in
a diff:

- **The `--unsafe-model` exception.** It is the only way past invariants 1 and 2: the EDID is not
  consulted and `write_enabled` is ignored (`Model::unsafe_operation`, reached from outside the
  catalog only from the policy's assume branch; in Go, `Model.UnsafeOperation` from
  `policy.assume`). It still refuses when no display is writable, refuses more than one
  writable display with `multiple-candidates` (pin one with `--serial`), refuses an input the named
  entry does not record (`input-not-enabled`), takes the value from the compiled-in catalog, and
  still re-verifies at `execute`. No configuration key or environment variable can arm it. A second
  caller of `unsafe_operation`, a non-flag way to set `Request::assume_model`, or an assume path
  that picks among writable displays is critical.
- **Catalog changes.** A new or edited entry in the catalog YAML carries evidence, and every
  rendered file — `src/catalog/models_gen.rs`, the marked region of `docs/compatibility.md`, and
  until the cutover `internal/catalog/models_gen.go` — was regenerated in the same commit, never
  hand-edited.
- **Re-verification.** Removing, caching, or short-circuiting the identity re-read in `execute`
  is critical.
- **False promises.** A path that reports a refusal (exit `2`, "No DDC write was performed.")
  after the tool may have run is critical; only exit code `1` may leave the write status
  unknown, and it must say so. In Rust that line is `Execution`: anything `Started` — a non-zero
  exit, a signal (`Exit::Signal`), an `io_error` — that did not succeed must become
  `ExecuteError::Failed`, and only `NotStarted` (guard refusal, failed spawn) may become a refusal.
  "Not started" inferred from a missing exit code is critical. A retry loop around a failed write
  is a fallback.
- **Exit 64 (Rust).** A rejected command line or an argument that names nothing (an input that is
  not a connector, an unknown `--unsafe-model` or `catalog show` name) exits `64` before the
  configuration, the backend or the tool is touched. A `64` path that opened anything, or an
  argument error reached after the backend was opened, is a finding; so is a usage error exiting
  `1` or `2` — except when the error report itself cannot be written, which exits `1` as every
  output failure does (`report_write_failure`). Until the cutover a Go change keeps the 0.x
  contract, where a usage error exits `1`.
- **Redaction coverage.** Refusal messages, `info`, `doctor`, dry-run command rendering, error
  strings, JSON documents (serials omitted with `"redacted": true`, `handle` and `command` masked),
  and any new output. On a rejected command line `--show-serial` must not unmask anything, and the
  message must not echo a value (`--serial`'s, a token after `--`, a token taken as a flag value, a
  stray positional): a usage message built from clap's rendered text instead of its `ErrorKind` and
  the argument's name is a finding.
- **Raw VCP and `plan`/`execute`.** A public `Operation` constructor, a settable value or a
  `From<u16>`, a mechanism parsed from user input, or any backend method that accepts a path, argv,
  or `Command` from a caller is critical.
- **The JSON contract (Rust).** Every document carries `"schemaVersion": 1`; absent values are
  omitted, never `""` or `0`; arrays are present; `error` is `{kind, message}`; the
  `outcome`/`writeStatus` pairs and their exit codes are those of `docs/json.md`. A changed golden
  under `tests/testdata/json/` without the matching `docs/json.md` and `docs/migration.md` change,
  or a golden rewritten to make a failing test pass, is a finding: the GNOME extension copies
  those files. A Go change keeps the 0.x documents, which carry no `schemaVersion`, until the
  cutover.
- **The release pipeline.** `docs/release.md` is the list of guarantees: `require-ci-green`, the
  fresh audit required before the tag, builds in read-only jobs, provenance and a signed
  `release-manifest.json` before the tag push, a recovery that publishes only bytes the manifest
  records, reproducible archives, the catalog-never-a-patch rule. A change that moves an attestation
  or a signature after the tag push, lets a recovery publish an unrecorded byte, or adds a step that
  runs monmux is critical.
- **Commit type matches whether it ships** (`AGENTS.md`'s release table, *Commit messages*).
  `svu` derives the release from Conventional Commits, so a change users should receive typed
  `chore`, `docs`, `refactor` or `perf` never ships, a stray `!` cuts a major, and a word ending
  in `feat` or `fix` right before a colon anywhere in a subject counts as that type. A release
  that adds or moves a byte monmux can send is at least a minor (the catalog rule), never a
  patch. PRs land as merge commits, so every commit in the range counts, not just the title
  (`docs/release.md`).

Review-only invariants that AGENTS.md states briefly or not at all:

- **Tool paths are trust-checked once, in one place.** Both backends resolve
  through `backend.ResolveTool`: PATH or an absolute configured path, symlinks
  followed, plain file only, and refused if the file or its directory is
  writable by group or other. A second copy of this check, or a backend
  bypassing it, is a finding.
- **Tests never execute an external binary.** Four layers (`AGENTS.md`): `SystemRunner` and the
  wiring only in `src/bin_support/` (binary-only), and `Deps` without a default; one
  `std::process::Command::new`, banned in `clippy.toml` and `#[expect]`ed once; the runtime
  refusal under `cfg!(test)` or any `MONMUX_NO_EXEC`; `meta/tests/no_exec.rs` scanning `tests/`,
  `meta/`, `crates/`, `#[cfg(test)]` modules and doctests. A change that moves the runner into the
  library, adds a spawn site or an `#[expect(clippy::disallowed_methods)]`, narrows the scan, adds
  an allowlist entry to it, or makes the guard read only `=1` is critical. Until the cutover the Go
  guard is held to the same standard: the real runner refuses when `testing.Testing()` is true or
  `MONMUX_NO_EXEC=1` is set, and a repo test fails if any `_test.go` imports `os/exec` or
  references the real runner constructor — relaxing either, or a `//nolint` over it, is critical.
- **Layering holds.** `src/policy.rs` is pure decision logic with no I/O. `src/backend/mod.rs`
  declares the backend modules but uses no item of theirs. `src/edid.rs` carries no raw EDID bytes
  out of the parser. `src/app` orchestrates and never formats for the terminal; `src/cli` owns
  flags, output and exit codes. The library reads no environment variable and writes only to the
  writers it was handed; `crates/catalog-gen` never depends on `monmux`. (Go: `internal/policy`,
  `internal/backend`, `internal/edid`, `internal/app`, `cmd/monmux`, the same rules except the
  environment one: the Go runner's guard reads `MONMUX_NO_EXEC`, and must.)
- **Only the OS-specific code is behind `cfg(target_os)`.** Everything else compiles and is tested
  on both. OS-independent logic — parsers especially — belongs outside it so it is unit-testable on
  either host; logic moved behind it loses its Linux-side test coverage, say so. (Go: only the
  backends carry build tags.)
- **Fixtures are synthetic.** Serials and UUIDs in `testdata/` come from the
  fixed allowlist a test enforces. A real serial in a fixture, a commit, or a
  doc example is critical.
- **Every Rust, Go and shell file carries the Apache 2.0 header** from
  `.idea/copyright/Apache_2_0.xml`.

## Adversarial passes

Beyond the generic passes (logic, nil and empty input, aliasing, error handling, concurrency,
resources, security), run these with a "how would I make this fail" framing, and name one
concrete failing input per candidate rather than asserting "looks fine".

- **Contract drift:** a public signature, flag, config key, JSON field, refusal reason, exit
  code, output format or catalog entry changed without updating every consumer and the docs
  (*Docs drift* below).
- **Tests:** a test that passes against the *old* code, that asserts on a fake's recorded calls
  instead of the decision that produced them, or that was weakened or deleted to make the change
  pass is a finding. A bug fix with no regression test is a gap worth flagging.
- **Identification:** malformed or truncated EDID, missing descriptor, absent
  or non-alphanumeric serial, two attached displays matching the same model,
  one matching and one not, an identity that matches two catalog entries, a
  display that appears between enumeration and execute, a `--serial` pin that
  matches nothing or matches more than one.
- **Refusal correctness:** for each new or reordered branch, confirm the reason
  is the accurate one, that the identities attached to it are the right ones,
  and that the branch really precedes any execution. Look for a refusal
  constructed after `Run` was called, and for an error that merely wraps a
  refusal being reported as one.
- **Write path:** what `plan` prints versus what `execute` builds; the
  re-verification comparison (bus, identity fields, which mismatch counts);
  a tool that started and failed versus one that never started; a non-zero
  exit, a signal, a failed read of stdout or stderr, a failed wait — each must
  be `Started`, exit `1`; a relative program path (the real runner refuses it).
- **Backend parsing:** unexpected `ddcutil detect`/`m1ddc` output, absent
  fields, extra displays, locale or version differences, a version below the
  floor, partially readable sysfs, permission errors on `/dev/i2c-*`. Feed the
  parser the ugliest capture you can construct in `testdata/`.
- **Redaction:** inspect every new format string, error, log line, rendered
  command, doctor check detail and struct `String()` method for a serial, a
  serial string, EDID hex or a macOS UUID reaching output without the
  `--show-serial` gate. Search for identity fields crossing into a message.
- **Config and flags:** unknown key, duplicate key, a number where text is
  expected, empty file, missing file, unreadable file, relative `ddcutil_path`,
  relative `XDG_CONFIG_HOME` or `HOME`, a flag given twice, `--json` or
  `--show-serial` after `--` or in a flag's value position, flag versus file
  precedence, and whether the documented precedence still holds.
- **Rust specifics:** a `_ =>` arm that will swallow a future variant (the
  lint denies it over enums, so look for `if let`/`matches!` doing the same);
  an `as` cast truncating an EDID or m1ddc number (a value wider than its field
  must match nothing); `unwrap_or_default` turning an absent value into `""`
  or `0` in a JSON document; an `#[expect]` whose reason restates the lint; a
  `pub` that widens an invariant-carrying type; a library function reading
  `std::env`.
- **Go specifics (until the cutover):** catalog models are cloned for a reason — a returned `Model`
  must share nothing with the compiled-in table; `uint8`/`uint16` truncation of
  EDID fields; a wrap that stops `errors.AsType[*refusal.Refusal]` from
  matching; shadowed errors; off-by-one in parser bounds checks.
- **Unsafe override:** `--unsafe-model` with zero or two or more writable displays, a name not
  in the catalog, an input the named entry does not record, and a dry run. Check that the
  warning (`Decision::assumed` → `app::Options::on_assumed`; Go: `Decision.Assumed` →
  `app.Options.OnAssumed`) is printed before anything is planned,
  that a warning that cannot be printed stops the switch, and that an outcome after a failed
  write still reports the bypass.
- **Exit codes:** `0` sent, `2` refused with nothing written, `1` the tool ran
  and failed or the request could not be made, `64` the command line did not
  parse or an argument names nothing. Trace every new path to its `Exit`. A
  read-only command that fails must read as a diagnostic, not as a refused
  write.
- **Cross-OS:** does the change still compile for `aarch64-apple-darwin`? Does
  shared code reference a Linux-only symbol? Does a `select.rs` change leave the
  `not(any(linux, macos))` arm wrong? (Go: `GOOS=darwin`, `select_other.go`.)
- **monmux test gaps:** a dropped refusal-reason check, a fixture with a real serial, a new
  refusal reason without a test, and a new catalog input without a
  planned-command test are findings.

## Always-on passes

The passes above are shaped by the diff. These run on **every** review, whatever changed.

### (a) What reaches a monitor

Ask the one question the HARD RULE and the invariants are built on: does this change create a
new place where something from outside monmux — a flag, a config key, an environment variable,
a tool's output — becomes a byte sent to a monitor, a write decision, or a program that gets
executed? If it does, walk the identify-before-writing, enabled-inputs, raw-VCP and
`Plan`/`Execute` invariants against it.

### (b) Deletion smell

A diff that removes a user-visible surface — a subcommand, a flag, a config key, a JSON field,
a refusal reason, an exit code, a documented behaviour — and in the same breath rewrites that
surface's test to assert it is *absent* must cite the specification line that retired it. The
specification here is `README.md` and `docs/**` (`docs/configuration.md`, `docs/json.md`,
`docs/troubleshooting.md`, `docs/compatibility.md`, `docs/migration.md`). A 0.x surface that 1.0
retires is retired by a row of `docs/migration.md`. A commit message is not a specification,
and docs that still describe the surface mean the removal is unspecified.

A test flipped from "X happens" to "X does not happen" is not evidence that X should go — it is
the deletion wearing the test's clothes. Ask, in order: which spec line retires this surface, and
does it change in this diff? If none, this is a **critical** finding whatever the diff's stated
intent was. If one exists, is the diff removing exactly what that line retires and no more?

### (c) A new suppression has to show its work

Any new `#[expect(...)]`, `//nolint:` or `# shellcheck disable=` is a standing decision to let a
linter stay silent, and no hook counts them: the review is where one is accepted or not. An
`#[allow]` is denied by the lints outright. So demand the attempt: for a complexity or length rule,
was the obvious extraction tried and what broke? For `wrapcheck`, why is wrapping wrong here? For
`varnamelen`, why does the name have to be short? A suppression whose reason comment restates the
rule instead of explaining why the fix does not apply is a finding, and so is a suppression with no
reason comment at all. The same holds for a lint relaxed in `[workspace.lints]`, an entry removed
from `clippy.toml`'s bans, an ignore added to `deny.toml`, or a new exclusion in `.golangci.yaml` —
and a setting that matches nothing in this repo (copied from another project) is a finding too.

### (d) Cross-file duplication

Before accepting a new helper, search for the one that already exists — in `src/**`, `crates/**`
and `tests/cli/**` (until the cutover also `internal/**` and `cmd/**`), by *behaviour*, not by
the name the author chose. The *Reuse before writing* tables in `rust-style-guide` and
`go-style-guide` list the helpers that already exist (the tool-path trust check, refusals, doctor
checks, redaction, catalog lookups, the fakes). Two implementations of the same rule drift apart,
and the one the reviewer did not read is the one that keeps the bug.

### (e) Docs drift

The user-facing contract is written down more than once and can disagree silently:

- a flag in `src/cli/args.rs` needs its place in `README.md` and, when it overrides a config key,
  `docs/configuration.md`;
- a config key in `src/config.rs` needs `docs/configuration.md`;
- a JSON field needs `docs/json.md`, including whether it is stable and whether it is redacted, and
  its golden under `tests/testdata/json/`;
- a refusal reason needs its sentence and fix in `docs/troubleshooting.md` and its
  `switch-refused-<reason>.json` golden;
- an exit code needs the README's Exit codes section and `docs/troubleshooting.md`;
- a change from 0.x behaviour needs its row in `docs/migration.md`;
- a catalog change reaches `docs/compatibility.md` only through the generator, never by hand.

A surface the code has and the docs do not mention is a finding; so is a documented one nothing
implements, and so is a default in the docs that differs from the code.

## Gates

Do not re-run the repository's gates (`make verify`, `make verify-rust`, `cargo test`, `make check`,
`make audit-deps`, `make verify-scripts`, and until the cutover `make go-test`, `make go-vet` and
the `*-cross` targets). The implementer is expected to run them and CI
runs them again, but do not assume either happened: report the verification evidence you actually
have (under adversarial-review-loop, `verification.txt` when supplied, which is the implementer's
claim and not proof; when invoked directly, the CI status or gate output in the PR or session) and
what is missing, such as a backend or shared-file change with no cross-OS lint reported (the
`aarch64-apple-darwin` clippy run, or CI's `rust-macos`).
Judge what is missing against `AGENTS.md`'s *Validation matrix*: every changed path owes the checks
its row names. A failure in that evidence caused by the change is a confirmed finding. Never say
that a check you did not see passed, and a skipped test (`SKIP` in `-v` output) is not a pass. When
invoked directly, one focused test (`MONMUX_NO_EXEC=1 cargo test --workspace --locked <name>`, or
`go test ./internal/<pkg> -run <Name>` until the cutover) may be run to confirm a single suspected
finding, never a full suite or gate; the suite executes no external binary. A
candidate that is neither reproduced nor traced end to end is dropped: a vague "consider" is not a
finding.

Hardware behaviour is never something you run. A finding that can only be settled on real
hardware gets the exact command for the human to run and is marked unresolved.

## Report

Rank by severity, worst first. A write that can happen without an exact catalog match, a raw
VCP path, a lost re-verification, a false "nothing was written" promise, a serial leak, or a
test that can execute a real binary are normally **critical**. Skip pure formatting the linters
already catch unless it changes meaning or breaks a required gate. For each finding:

```text
<path>:<line> — <severity: critical | high | medium | low>: <one-line defect>
  Failure: <the concrete input/state → the wrong result or broken invariant>
  Fix: <the specific change>
```

Findings first, then open questions or assumptions, then any hardware checks the human must
run, then a one-line verdict: **block**, **approve with nits**, or **approve**, and one line:
`Verification evidence: seen … / missing …`. If you found nothing, state what you
tried to break so the "no findings" is credible. Be blunt; do not soften a real defect to be
polite, and do not invent findings to look thorough.
