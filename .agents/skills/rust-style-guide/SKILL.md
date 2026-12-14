---
name: rust-style-guide
description: >
  Rust coding rules for monmux: the workspace lints (clippy pedantic plus the
  deny list) and how to satisfy them, #[expect] with a reason instead of allow,
  output through the writers in Deps and never the print macros, the
  cfg(target_os) layout and linting the macOS code from Linux, refusal and
  Execution error handling, the no-exec guard, and the helpers to reuse
  (tool-path trust check, doctor checks, refusals, redaction, catalog lookups,
  RecordingRunner and the fake backend, golden files). Use when writing,
  editing or reviewing any .rs file in monmux — new code, bug fixes, refactors
  or tests — before generating Rust code, not after clippy fails.
---

# Rust Style Guide — monmux

Rules derived from `[workspace.lints]` in `Cargo.toml`, `clippy.toml` and `rustfmt.toml`, and
verified against the code in `src/`, `crates/`, `meta/` and `tests/`. §1–§8 follow from the
lints and the build, §9–§12 are review rules the lints cannot check.

Every lint runs workspace-wide with warnings as errors (`cargo clippy --workspace --all-targets
--all-features --locked -- -D warnings`, which `make verify`, the `cargo-clippy` hook and both
Rust CI jobs run). Every member opts in with `[lints] workspace = true`, and
`meta/tests/workspace_lints.rs` fails if one does not. Never commit with `--no-verify` — fix the
underlying issue instead.

---

## 1. The lint set

| Lint | Level | What to do |
| --- | --- | --- |
| `unsafe_code` | forbid | No `unsafe`, anywhere. A system call std lacks goes through a safe crate (`rustix` for `access(2)`). |
| `clippy::pedantic` | warn (an error under `-D warnings`) | Satisfy it: `#[must_use]` on pure functions, `# Errors` sections, no needless pass-by-value. |
| `allow_attributes`, `allow_attributes_without_reason` | deny | Never `#[allow]`. See §2. |
| `unwrap_used`, `expect_used` | deny | No panics outside tests; `clippy.toml` allows both in tests. Return the error, or use `map_or`, `let else`, `ok_or_else`. |
| `print_stdout`, `print_stderr` | deny | No `println!`, `eprintln!`, `print!`, `dbg!`-style output. See §4. |
| `wildcard_enum_match_arm` | deny | Name every variant in a `match`. A new refusal reason, mechanism, outcome or exit is then a compile error at every place that must decide about it. |
| `min_ident_chars` | deny | No one-letter names, closure parameters included: name a closure's parameter `model`, not `m`. |
| `disallowed_methods` | deny | Enforces the bans in `clippy.toml`: `std::process::Command::new` (§5). |

`clippy.toml` also lists `doc-valid-idents` (`macOS`, `EDID`, `ddcutil`, `m1ddc`, `GitHub`,
`DisplayPort`, `IORegistry`, `CoreGraphics`): write those in doc comments without backticks.
`rustfmt.toml` sets edition 2024 and `max_width = 100`; `cargo fmt --all --check` runs in
`make verify` and the `cargo-fmt` hook. `src/catalog/models_gen.rs` carries `#[rustfmt::skip]` on
its table because the generator owns that layout; never format or edit it by hand.

---

## 2. Silencing a lint: `#[expect]` with a reason

Only `#[expect(lint, reason = "...")]` may silence a lint. It fails the build once the lint stops
firing, so a stale suppression cannot outlive its cause, and the reason is mandatory. The reason
says why the fix does not apply here, not which rule fired:

```rust
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes the field by reference"
)]
const fn is_false(flag: &bool) -> bool {
    !*flag
}
```

Code compiled on one OS only gets the same treatment, scoped with `cfg_attr`, rather than a
blanket allow:

```rust
#[cfg_attr(
    all(not(target_os = "linux"), not(test)),
    expect(dead_code, reason = "only the Linux backend builds a command")
)]
mod arguments;
```

Prefer the fix. A new `#[expect]` is a standing decision reviewed like code (the
`adversarial-review` skill asks for the attempt that failed).

---

## 3. Errors

- **Typed errors with `thiserror`**, one enum per failure domain (`EdidError`, `ConfigError`,
  `ExecuteError`, `NotStarted`). Messages are lowercase phrases without a trailing period, except
  where the text is the user-facing sentence itself (a refusal's explanation).
- **A refusal is a value, never text.** Build it with
  `Refusal::new(Reason::X).with_detail(...).with_detected(...)` and return it; the caller matches on
  `refusal.reason`. Never turn a refusal into a string and back, never wrap it in a generic error:
  its message must keep ending with `No DDC write was performed.`, and the exit code (2) depends on
  the type.
- **Which promise an error keeps is in its type.** `Backend::execute` returns
  `ExecuteError::Refused` (nothing written, exit 2) or `ExecuteError::Failed` (the tool started,
  the write status is unknown, exit 1); `app::switch` returns `SwitchError::{Refused, Failed,
  Warning}`; `cli::Exit` is `Success`, `Failed`, `Refused` or `Usage` (0, 1, 2, 64). A new path
  picks its variant by what it can promise, and is never decided by reading a message.
- **`Execution` decides "did it start".** A `Runner` answers `Execution::NotStarted(..)` only when
  the guard refused or the spawn failed, and `Execution::Started(..)` for anything after a
  successful spawn — a non-zero exit, `Exit::Signal`, an `io_error` while reading the output.
  Never infer "not started" from a missing exit code. Map a write's `Execution` through the shared
  `backend::execution_outcome`, and describe a failed read-only probe with `backend::run_failure`,
  rather than matching `Execution` by hand in a backend.
- **Report everything at once where the user fixes it at once**: the configuration reports every
  bad key, with its line and column, in one error.
- An output write that fails after the run is over has nowhere left to be reported:
  `let _ = writeln!(stderr, ...)` is the accepted form there, and only there.

---

## 4. Output goes through the writers you were given

The library never touches the process's streams or environment. `cli::run` receives `Deps`
(`config`, `backend`, `build`, `stdout`, `stderr`), and everything is written with
`write!`/`writeln!` to `deps.stdout` or `deps.stderr` and passed down as `&mut dyn Write`. Reports,
JSON documents and completion scripts go to stdout; errors, refusals and the `--unsafe-model`
warning to stderr. A failed write to stdout is `report_write_failure` (exit 1).

Environment values (`PATH`, `XDG_CONFIG_HOME`, `HOME`) are read by the binary's wiring
(`src/bin_support/wiring.rs`) and handed in: `resolve_tool` and the backends' `Options` take the
`PATH` value, the configuration path takes the variables. A library function that calls
`std::env::var` is a finding.

---

## 5. The no-exec guard

Tests never execute an external binary (AGENTS.md, HARD RULE), and four layers make that structural
(`docs/testing.md`). For code that means:

- **The library holds no way to start a process.** `SystemRunner` and the production wiring live in
  `src/bin_support/`, declared only from `src/main.rs`. Never move them into the library, never give
  `Deps` a `Default` or a production constructor, and never name `bin_support` from tests.
- **One spawn site.** `std::process::Command::new` is banned in `clippy.toml`; the single call in
  `SystemRunner` carries the only `#[expect(clippy::disallowed_methods, reason = ...)]`. A second
  one is a change to the HARD RULE, not a style choice.
- **The runtime refusal** (`execution_disabled(cfg!(test), MONMUX_NO_EXEC)`) refuses on any value
  of the variable; keep it that way.
- **`meta/tests/no_exec.rs`** fails on `std::process`, `Command::new`, `CARGO_BIN_EXE_`,
  `assert_cmd`, `escargot`, `trycmd`, `snapbox::cmd` or `bin_support` in `tests/`, `meta/`,
  `crates/`, a `#[cfg(test)]` module or a doctest. That includes `crates/catalog-gen`: its binaries
  return their failure from `main` rather than calling `std::process::exit`. The meta crate uses
  only `repo-meta`'s file-reading checks, none of its helpers that run git or cargo.

---

## 6. `cfg(target_os)` layout

Only the code that needs an operating system is behind `#[cfg(target_os = "linux")]` or
`#[cfg(target_os = "macos")]`:

- `src/backend/ddcutil/system.rs` (and `system/`) — Linux only; `arguments.rs` and `detect.rs`
  are untagged.
- `src/backend/m1ddc/system.rs` — macOS only; `parse.rs` and `decide.rs` are untagged.
- `src/backend/select.rs` — one `select` per OS, plus `#[cfg(not(any(target_os = "linux",
  target_os = "macos")))]`, which refuses with `backend-unavailable`.
- `rustix` is a Linux-only dependency (`[target.'cfg(target_os = "linux")'.dependencies]`).

Keep parsing and decisions untagged so they are unit-tested on either host; a tagged module that is
only used on its OS carries the `cfg_attr(..., expect(dead_code, reason = ...))` of §2 rather than
moving logic into the tagged file. Test modules mirror the tags of what they test
(`src/backend/ddcutil/tests/mod.rs`).

`make verify` on Linux never compiles the macOS-only code. After touching a backend, `select.rs` or
anything they use, lint it from Linux too — it compiles and lints, it runs nothing:

```sh
cargo clippy --target aarch64-apple-darwin --workspace --all-targets --all-features --locked -- -D warnings
```

CI's `rust-macos` job runs clippy and the tests natively on Apple silicon.

---

## 7. Types that carry the invariants

- `catalog::Operation` has private fields and is built only inside `src/catalog/`. Never add a
  public constructor, a setter or a `From<u16>`. `Model::operation` and `Model::unsafe_operation`
  return `Option<Operation>`; outside the catalog, `unsafe_operation` is called only from the
  policy's assume branch.
- `Mechanism`, `Grade`, `Reason`, `Status`, the JSON outcomes and write statuses are closed enums;
  the JSON ones are serde enums with `rename_all = "kebab-case"`.
- `policy::Decision` has private fields; only `policy::resolve` makes one.
- No `Backend` method takes a `Command` (`no_backend_method_accepts_a_command` reads the trait's
  signatures). `execute` takes the `Operation` and rebuilds the command through the backend's own
  private planner.
- The JSON documents in `src/cli/render/json.rs` are their own types, apart from the internal ones,
  so renaming an internal field cannot rename a contract field. Absent values are `Option` with
  `skip_serializing_if`, never `""` or `0`; arrays are always present.
- EDID fields that may be absent are `Option` (`Option<NonZeroU32>` for the serial number).

---

## 8. Documentation

`cargo doc` runs with `-D warnings` (`make verify`, the `cargo-doc` hook): a broken or private
intra-doc link fails the build. Every public item has a doc comment; a function that returns
`Result` has a `# Errors` section (pedantic). Modules open with `//!` saying what the module is for
and what it deliberately does not do. A ported test names the Go test it replaces
(`/// Go: \`TestX\``) and gets a row in`docs/internal/rust-port.md`.

---

## 9. Reuse before writing

Every helper below exists so the hand-written version of it is written once. Before adding a path
check, a refusal, a doctor check or a fake, check whether one of these already answers the question
— and if it nearly does, extend it rather than forking it.

| Need | Use | Not |
| --- | --- | --- |
| Deciding a tool binary is trusted enough to run | `backend::resolve_tool` (`src/backend/toolpath.rs`), shared by both backends | a per-backend PATH search and permission check: two copies of a security check drift |
| The SHA-256 `doctor` prints for the tool | `backend::fingerprint`, or `Check::fingerprint` | hashing the file in a backend |
| A line of `doctor` output | `Check::passed`, `Check::failed`, `Check::result`, `Check::fingerprint`, `display_count`, `first_line` (`src/backend/check.rs`) | a `Check { .. }` literal or wording of its own in one backend |
| Refusing a write | `Refusal::new(reason).with_detail(..).with_detected(..)`; `refusal.render(show_serial)` to print it | a plain error on a path that promises nothing was written |
| Turning a run into a write's result | `backend::execution_outcome`; `run_failure` for a probe's refusal detail | matching `Execution` by hand in a backend |
| Rejecting an unimplemented mechanism | `backend::validate_operation(operation, &IMPLEMENTED)` | trying another mechanism |
| Printing an identity | `edid::Identity::redacted()` unless `--show-serial`; `has_serial()` for the JSON `redacted` flag; `refusal::REDACTION_MASK` for a private handle | clearing the serial fields by hand |
| Printing a planned command | `Command::render(show_serial)` | formatting the arguments again |
| Looking a model up | `catalog::match_identity` (by EDID identity), `catalog::find` (by `VENDOR/MODEL`, `--unsafe-model` and `catalog show` only), `catalog::models()`, `catalog::known_inputs()` | a loop over the entries at the call site |
| Parsing or printing an input name | `monmux_input` (`Name`, `Kind::ALL`, labels, ordering) | a second grammar |
| Running a tool in a test | `backend::exec::RecordingRunner::new(vec![Rule::new("substring", Execution::exited(0, out, err)).times(n)])`, or `RecordingRunner::answering(fn)`; `calls()` and `lines()` to assert | `std::process`, or the real runner — `meta/tests/no_exec.rs` fails the build |
| Driving the app or the CLI in a test | `backend::Fake` (public fields script the answers; `calls()`, `executed()`, `targets()` record), and `World` in `tests/cli/world.rs` for the whole CLI | a second fake backend |
| Pinning a `--json` document | a row in `tests/cli/goldens.rs`; `MONMUX_UPDATE_GOLDENS=1 cargo test --test cli goldens` rewrites `tests/testdata/json/` | an inline JSON string in a test |
| Regenerating the catalog | `make catalog-generate`; `make catalog-check` to see whether it is stale | editing `models_gen.rs` |
| Test fixtures | the captures under `tests/testdata/`, with the synthetic serials of `tests/testdata/backend/README.md` | a real serial or UUID: `fixtures_carry_only_synthetic_serials` fails |

---

## 10. Comments carry rationale; history goes in the commit

A comment says **why the code is the way it is** — the constraint, the failure it avoids, the
alternative that was rejected and what broke. It does not narrate what changed, when, or at whose
request. That belongs in the commit body. The same rule makes an `#[expect]` reason useful: say why
the fix does not apply here, not that the lint complained. Do not add doc comments or comment
scaffolding to code you did not otherwise change.

---

## 11. Tests

- Unit tests live in a `tests` module beside the code, as `#[cfg(test)] mod tests;` with the body
  in `tests.rs` or `tests/*.rs`; integration tests drive `monmux::cli::run` in-process from
  `tests/cli/`. None of them starts a process (§5).
- Run them with the belt on: `MONMUX_NO_EXEC=1 cargo test --workspace --locked`.
- `unwrap` and `expect` are allowed in tests (`clippy.toml`); everything else in §1 still applies.
- A `RecordingRunner` call nobody scripted panics on purpose: script every call the code under test
  makes, so a test cannot pass on an answer nobody wrote.
- Tests are synchronous: no threads, no sleeps, nothing to wait for. If a test seems to need a
  sleep, the design is wrong.
- Assert on the decision, not only on the fake's recorded calls: a refusal's `reason`, the exit
  code, the document.

---

## 12. What to avoid

- `unsafe`, `#[allow]`, `unwrap`/`expect` outside tests, print macros (§1, §2, §4).
- A second spawn site, or anything in the library that could run `ddcutil` or `m1ddc` (§5).
- OS-independent logic behind `cfg(target_os)` (§6).
- A `_ =>` arm over one of monmux's enums (§1).
- A value from a flag, a configuration key or the environment reaching an `Operation` (§7).
- Designing for hypothetical requirements: no configurability, abstractions or helpers for features
  that do not exist yet.
- Skipping or suppressing pre-commit hooks (`--no-verify`).

---

## Quick checklist before submitting Rust code

- [ ] `cargo fmt` clean; lines within 100 columns
- [ ] No `unsafe`, no `#[allow]`; every `#[expect]` has a reason saying why the fix does not apply
- [ ] No `unwrap`/`expect` outside tests; no print macros — output through the writers in `Deps`
- [ ] Every `match` on a monmux enum names every variant
- [ ] Refusals returned as `Refusal`, never stringified; the right
      `ExecuteError`/`SwitchError`/`Exit`
  variant for what the path can promise
- [ ] Nothing new can start a process; no `std::process` outside `SystemRunner`
- [ ] OS-specific code behind `cfg(target_os)`, logic outside it; the `aarch64-apple-darwin` clippy
  run after touching a backend
- [ ] Checked §9 for an existing helper before writing a new one
- [ ] A changed `--json` document updates its golden, `docs/json.md` and `docs/migration.md`
- [ ] Comments say why, not what changed (§10)

## Lint, test and cross-OS loop

1. `cargo fmt --all`, then `cargo clippy --workspace --all-targets --all-features --locked -- -D
   warnings`.
2. `MONMUX_NO_EXEC=1 cargo test --workspace --locked`. After editing the catalog YAML, run
   `make catalog-generate` first and commit what it renders; until the cutover run
   `make go-generate` too and commit all four files (`AGENTS.md`, *Until the cutover*).
3. After touching a backend, `src/backend/select.rs` or anything they use, the
   `aarch64-apple-darwin` clippy run of §6.
4. `make verify` runs build, fmt, clippy, tests and docs (plus the shell tests, and the Go checks
   until the cutover) in one command; `make check-stage` runs the hooks over what you staged.
5. Check `git status`: `make catalog-generate` and `MONMUX_UPDATE_GOLDENS` rewrite files in place,
   so review what they changed.
