# Testing

## The rule

**No AI agent — an assistant in an editor, a coding agent, a subagent, a review bot, any tool-driven
automation — may run a command that writes to a monitor.** Only a human runs a writing command, by
hand, deliberately.

**Tests never write to a monitor, and never execute any external binary at all.** Not `ddcutil`, not
`m1ddc`, not a stub script, not `--version`. Every test in this repository runs against a fake.

Both halves of that are enforced in code, not left to discipline.

## How the no-exec rule is enforced

Cargo links an integration test against the library compiled without `cfg(test)`, so a guard that
only switched on in test builds would not cover the tests that matter most. The guard is structural
instead, in four layers:

1. **The real runner is not in the library.** `SystemRunner`, the only code in monmux that starts a
   process, lives in [`src/bin_support/system_runner.rs`](../src/bin_support/system_runner.rs), a
   module declared from `src/main.rs` and compiled into the binary only. An integration test, the
   meta crate and the helper crates cannot name it. `cli::run` takes an explicit `Deps` — the
   configuration source, the backend factory, the build stamps, stdout and stderr — which has no
   `Default` and no production constructor in the library, so a test hands it fakes because there is
   nothing else to hand it.
2. **One spawn site.** `clippy.toml` bans `std::process::Command::new` through
   `disallowed_methods`, which the workspace denies; the single call, in `SystemRunner`, carries
   the one `#[expect(clippy::disallowed_methods, reason = ...)]` that silences it.
3. **Runtime refusal.** `SystemRunner` refuses to start anything when `cfg!(test)` is true (the
   binary's own unit tests) or when `MONMUX_NO_EXEC` is set to anything at all. `make verify`, the
   `cargo-test` pre-commit hook and the Rust CI jobs set `MONMUX_NO_EXEC=1`, and a unit test of the
   binary proves the refusal with the variable unset. The refusal is an `Execution::NotStarted`,
   never a process. `MONMUX_NO_EXEC=1` is also useful for looking at monmux's behaviour on a
   machine you would rather it did not touch: every tool it would run reports that it did not start.
4. **No test launches the binary.** [`meta/tests/no_exec.rs`](../meta/tests/no_exec.rs), a scan that
   reads files and starts nothing, fails the build if any file under `tests/`, `meta/` or
   `crates/`, or any `#[cfg(test)]` module or doctest, names `std::process`, `Command::new`,
   `CARGO_BIN_EXE_`, `assert_cmd`, `escargot`, `trycmd`, `snapbox::cmd` or `bin_support`, and if the
   library names the real runner. It also proves, on planted examples, that each of those is caught.

Until the Go implementation is deleted, its own guard runs beside this one: the Go runner refuses
under `testing.Testing()` or `MONMUX_NO_EXEC=1`, and a Go repository test fails if any `_test.go`
imports `os/exec`.

## What the tests are

**Unit tests, everywhere.** The pure layers — `edid`, `catalog`, `policy`, `refusal`, `config`,
`monmux-input` — are tested directly. The backends are tested through `RecordingRunner`
(`src/backend/exec/fake.rs`), which answers from captured output, records what it was asked to run,
and panics on a call nobody scripted, so a test cannot pass on an answer nobody wrote. The app and
the CLI are tested through `backend::Fake`, which runs nothing at all.

**Process-start cases.** Each backend is tested with a tool that could not be started (a refusal,
nothing written), one that exited non-zero, one a signal killed and one whose output could not be
read (all three `failed`, write status unknown, exit `1`). That pins the difference between
`Execution::NotStarted` and `Execution::Started` — see [architecture.md](architecture.md).

**Golden command tests.** Each backend has a test pinning the exact arguments it produces for each
write-enabled model, byte for byte — the LG on `lg-alt-input`, and the Samsung G95NC on
`vcp-input-source`, the latter end to end from the enumerated display through the policy decision:

```text
ddcutil --edid <256 hex> setvcp 0xF4 0xD1 --i2c-source-addr=0x50 --noverify
m1ddc display <UUID> set input-alt 209
ddcutil --edid <256 hex> setvcp 0x60 0x11 --noverify
m1ddc display <UUID> set input 17
```

These exist so that a refactor cannot quietly change what reaches a monitor. If the bytes change,
the test fails and somebody has to say why in a commit message. The planned command for every
fixture display and every enabled input is also committed under
[`tests/testdata/argv/`](../tests/testdata/argv/README.md), written by the Go suite and asserted by
the Rust one, so the two implementations are held to the same bytes.

Each backend also has a table pinning the argv its private argument builder produces for a mechanism
and a value — the `vcp-input-source` invocation, and the one catalog value that does not fit in a
byte. That table can render argv the catalog does not enable, which is deliberately less power than
it sounds: an `Operation` can still only come from the catalog, so a test can print an invocation
and still not make a backend run one. A mechanism with no write-enabled model has no end-to-end
`plan` test, and cannot: the first pull request that enables such a model adds it, as the G95NC's
did for `vcp-input-source`. The ddcutil one runs against a synthetic G95NC EDID, the LG fixture with
its manufacturer, product code and model name rewritten, because no G95NC EDID has been captured.

**Golden CLI output.** `info`, `doctor`, both dry-run renderings and the success sentence are
compared exactly, including the redaction. Every `--json` document is a golden file under
[`tests/testdata/json/`](../tests/testdata/json/README.md): one per refusal reason, the redacted and
`--show-serial` variants, and every exit-`64` case, including malformed command lines that carry a
serial. `MONMUX_UPDATE_GOLDENS=1 cargo test --test cli goldens` rewrites them after a deliberate
change. Output is an interface too.

**Invariant tests.** The catalog's rules are tested rather than trusted:

- a write-enabled model has at least one identity, and a disabled model never matches;
- every recorded input has evidence, and every input of a **write-enabled** model is graded
  `verified` — a value nobody ran on that unit never becomes writable;
- an identity matches one model: two identities collide when the manufacturer and the product code
  are equal and either pins no model name, or both pin the same one, so only two pinned identities
  with different names may share a reused product code;
- every model carries at least one note, since the notes are the only place a negative report, a
  conflict or an alias is written down.

[`crates/catalog-gen/tests/drift.rs`](../crates/catalog-gen/tests/drift.rs) compares the rendered
files — `src/catalog/models_gen.rs` and the marked region of [compatibility.md](compatibility.md) —
against a fresh rendering of the catalog YAML, so a hand-edit of either fails the build instead of
shipping. `catalog::tests::compatibility` reads the document back and compares its table, and each
model's notes and sources, against the compiled catalog rather than against the generator, so a
generator that renders something the binary does not carry is caught too. The `cargo-test`
pre-commit hook runs on a change to the catalog YAML or to the document, not only on Rust files, so
an edit without a regeneration cannot be committed. The generator has its own tests for every rule
it enforces, and `the_generator_knows_every_mechanism` and `the_generator_knows_every_grade` keep
its copies of those two enums in step with the catalog's. Input names are not mirrored: the
generator and the catalog use the one grammar in `crates/monmux-input`, which has its own tests for
what parses, how names sort and which numbering a model may not mix.

**Cross-platform identity.** The model name is the one identity field the two backends read from
different places — EDID descriptor `0xFC` on Linux, m1ddc's `Product name` on macOS — and a pinned
catalog identity compares against whatever they produce. The EDID parser and the m1ddc parser each
assert `LG ULTRAWIDE` for the same unit, and the macOS parser is tested with the field missing (the
header name is used) and with both absent (the identity carries no model name, which matches no
pinned entry — fail-closed, not a crash).

**Structural tests.** `no_backend_method_accepts_a_command` reads the `Backend` trait's method
signatures and fails if any parameter names a `Command`, however deeply wrapped — that is what makes
a command unforgeable.

**Repository meta-tests.** The `meta` crate checks the repository rather than the product, and reads
files only: every workspace member opts into the shared lints, one Rust release across
`rust-toolchain.toml` and `rust-version`, one rust-common tag for every pin, `ci-result` needs every
gate, no gate carries a flag that makes it pass on nothing, the release toolchain pins agree across
the Makefile and both workflows, and `no_exec` above. Until the cutover the Go meta-tests under
`test/` run beside them; `go test ./test/docs/` resolves every relative Markdown link and anchor.

**Script tests.** The pre-commit script that holds the repository to a rule,
`scripts/check-license-headers.sh`, and the release scripts are tested by shell scripts beside them
rather than by Rust tests, because a test that ran them would have to start a process. The shell
tests drive git in scratch repositories, with every variable that could point git at the repository
being committed removed first (`scripts/lib/scratch-git.sh`), and run nothing else: never monmux,
`ddcutil` or `m1ddc`. `make verify-scripts` runs them, and so does CI's `scripts` job.

**Cross-compilation.** Only the code that needs an operating system sits behind
`#[cfg(target_os = "linux")]` or `#[cfg(target_os = "macos")]`; the parsers and decisions of both
backends are compiled and tested on either host. The macOS-only code is checked from Linux with
clippy against the Apple-silicon target, which `rust-toolchain.toml` installs:

```sh
cargo clippy --target aarch64-apple-darwin --workspace --all-targets --all-features --locked -- -D warnings
```

That compiles and lints it without running it. CI's `rust-macos` job runs clippy and the tests
natively on an Apple-silicon runner, which is the only place the macOS backend's own tests run.

## Fixtures

Fixtures are captures of real hardware, so they arrive carrying somebody's serial number. Every
identifier is replaced before the fixture is committed, with the synthetic values documented in
[`tests/testdata/backend/README.md`](../tests/testdata/backend/README.md):

| Identifier | Value |
| --- | --- |
| EDID numeric serial | `0x01020304` |
| EDID serial string (0xFF) | `TESTSERIAL01` |
| m1ddc alphanumeric serial | `TESTSERIAL01` |
| m1ddc binary serial | `16909060 (0x01020304)` |
| macOS display UUID | `00000000-0000-4000-8000-00000000000N` |

`fixtures_carry_only_synthetic_serials` reads every file under `tests/testdata/`, at any depth, the
JSON goldens included, and fails if any other serial or UUID appears where it looks: anywhere for a
UUID; for a serial, in a `.edid` file's EDID, in a JSON field whose name says "serial", and in a
text file's lines that report a serial and the EDIDs it dumps as hex. It skips the `README.md`
files, reads a binary EDID without the `.edid` extension as text, and does not look inside other
JSON string values, a `message` for instance. It is a backstop, not the sanitizing: a fixture is
sanitized by hand before it is committed. The values are format-valid
rather than obviously fake, because a parser must accept them exactly as it accepts the real thing.

For an EDID, recompute the block-0 checksum after editing: the 128 bytes must sum to zero modulo 256
or the parser rejects the fixture. The whitespace hooks skip `testdata/`, so a capture keeps the
trailing spaces and missing final newline the real tool produced.

## Running them

```sh
make verify                          # the rows below except make check, with MONMUX_NO_EXEC=1
make verify-rust                     # build, fmt, clippy, tests and docs of the Rust workspace
MONMUX_NO_EXEC=1 cargo test --workspace --locked
MONMUX_NO_EXEC=1 cargo test --workspace --locked catalog::tests   # one module, by name
make verify-scripts                  # the shell tests of the hook and release scripts
make check                           # everything pre-commit runs
```

`make verify` also runs `verify-go` until the Go implementation is deleted. cargo-deny needs the
network and runs as a pre-commit hook and in CI rather than in `make verify`.

## Hardware validation — for a human, by hand

Automated tests prove that monmux builds the command it means to. They cannot prove a monitor
accepts it. That is done once per model, by a person, and the result becomes the evidence in the
catalog.

Run these yourself. Do not delegate them.

### Linux, on DisplayPort

1. `monmux doctor` — every check passes; the `ddcutil` version is at least 2.2 and the options are
   present.
2. `monmux info --json` — one display with:
   - `identity.manufacturer` `GSM`, `identity.productCode` `30675` (`0x77D3`)
   - `model` `LG 38WR85QC-W`
   - `enabledInputs` `["dp", "hdmi1", "hdmi2", "usb-c"]`
   - `writable` `true`, `status` `ok`
3. `monmux switch usb-c --dry-run` — nothing is sent, and the `Command:` line reads exactly:

   ```text
   /usr/bin/ddcutil --edid <redacted; --show-serial to print> setvcp 0xF4 0xD1 --i2c-source-addr=0x50 --noverify
   ```

4. `monmux switch usb-c` — the monitor switches to USB-C. Exit code `0`, and the message says the
   switch was not independently confirmed.

### macOS, from USB-C

Run this later, from the machine on the other input.

1. `monmux doctor` — `m1ddc` is found and the display list parses.
2. `monmux info --json` — one display with `identity.manufacturer` `GSM`, `identity.productCode`
   `30676` (`0x77D4`, the code the unit reports while on USB-C), and a `handle` that is masked by
   default and is a UUID under `--show-serial`.
3. Capture `m1ddc display list detailed`, sanitize it as above, and commit it as a fixture if it
   differs from the ones in `tests/testdata/m1ddc/`.
4. `monmux switch dp --dry-run` — nothing is sent, and the `Command:` line reads
   `/opt/homebrew/bin/m1ddc display <redacted; --show-serial to print> set input-alt 208`.
5. `monmux switch dp` — the monitor switches back to DisplayPort.

### Negative cases, on either platform

1. `monmux switch hdmi3` — refused with `input-not-enabled`, exit code `2`, and nothing was written.
   The model has no third HDMI input, so the catalog records none and it must stay refused.
2. `monmux switch usb-c --serial NOTMYSERIAL` — refused with `serial-mismatch`, exit code `2`.
3. `monmux switch usb-c --unsafe-model AOC/Q27P1B --dry-run` — refused with `input-not-enabled`,
   exit code `2`, listing that entry's **recorded** inputs, because it does not record `usb-c`. No
   warning banner is printed: the banner names the display and the value, so it appears only once
   those have been chosen, and this is refused before that.
4. `monmux switch hdmi --unsafe-model Acme/Nothing` — a name that is not a catalog entry is an
   argument error, exit code `64`, and nothing is started for it.

Record what you ran, on what date, on which OS, and what the monitor did. Those are the `date`,
`tool` and `note` fields of a `grade: verified` evidence record, which is the only grade a
write-enabled model may carry — see [adding-a-monitor.md](adding-a-monitor.md).

### The first model of a mechanism

A mechanism enters the catalog with a **disabled** record, so its backend path has never reached a
monitor. Both existing mechanisms are past their first enabling — `vcp-input-source` with the
Samsung G95NC, verified through m1ddc and ddcutil — so this applies to the next mechanism added.
Enabling the first model that uses one is two firsts at once, and needs more than the checklist
above:

1. Work through the whole checklist for the model, substituting that mechanism's command line — the
   two are in [backends.md](backends.md). The model is not write-enabled yet, so `monmux switch`
   refuses it: the run goes through `--unsafe-model`, which assumes the entry you name and skips the
   write-enabled gate while still sending only the value that entry records.

   ```sh
   monmux catalog show VENDOR/MODEL                            # the values, and the evidence behind them
   monmux switch <input> --unsafe-model VENDOR/MODEL --dry-run # the recommended first step, every time
   monmux switch <input> --unsafe-model VENDOR/MODEL           # a human runs this one, never an agent
   ```

   `--dry-run` is not optional politeness: it is how you check that the value and the mechanism in
   the printed command are the ones you meant before anything is sent. The warning banner on stderr
   names the display, the assumed model and the value, and is worth reading rather than scrolling
   past.
2. Do it on **both** operating systems if you can reach them, because the two backends build the
   invocation separately and only the catalog is shared.
3. Have a second input already connected and displaying before you switch. At least one recorded
   model wedges its DDC engine when switched to an input with no signal, and the OSD is then the
   only way back.
4. Say in the pull request that it is the first hardware run of that mechanism, say that it went
   through `--unsafe-model`, and add the end-to-end `plan` golden test that was impossible to write
   until a model using it was enabled.
