# Architecture

monmux switches a monitor between video inputs by running an external tool — `ddcutil` on Linux,
`m1ddc` on macOS. It speaks no I²C and no IOKit itself. Almost everything in this document is about
the one question that matters: what stops the wrong bytes reaching a monitor.

## Modules

monmux is one Rust package, `monmux`, with a library and a binary, plus two helper crates.

| Module | What it is |
| --- | --- |
| `src/edid.rs` | Parses EDID block 0 into an identity: manufacturer, product code, serials, model name. No raw bytes leave it. |
| `src/refusal.rs` | The one refusal type, its closed set of reasons, and the message template every refusal renders through. |
| `src/catalog/` | The supported-monitor catalog, written in YAML and rendered to Rust. Which models, which inputs, which value, why. |
| `src/policy.rs` | Pure decision: given the attached displays and a request, which display and which operation — or which refusal. |
| `src/backend/` | What a backend *is*: `Display`, `Command`, `Check`, the `Backend` trait, `ExecuteError`, the shared tool-path trust check, and the fake backend. |
| `src/backend/exec/` | The `Runner` trait, `Execution`, and the recording runner that lets tests observe invocations without performing them. |
| `src/backend/ddcutil/` | The Linux backend; its argument builder and its `ddcutil detect` parser are compiled and tested everywhere. |
| `src/backend/m1ddc/` | The macOS backend; its parser and decisions are compiled and tested everywhere. |
| `src/backend/select.rs` | Chooses the backend from the operating system. There is no override. |
| `src/app/` | Orchestration: the steps of a switch, in the one order they may happen in; and `info`, which never writes. |
| `src/config.rs` | The three-key configuration file. |
| `src/cli/` | The CLI: `info`, `switch`, `catalog`, `doctor`, `version`, `completions`. Flags, output, exit codes. |
| `src/main.rs`, `src/bin_support/` | The binary: the real runner, the one place monmux starts a process, and the production wiring. Not part of the library. |
| `crates/monmux-input/` | The grammar of an input name, shared by the catalog and its generator. |
| `crates/catalog-gen/` | The catalog generator and the release-notes tool; development-time only, never linked into the binary. |

The dependency direction is one-way. `src/backend/mod.rs` names no backend implementation, which is
what lets the decision layers depend on the vocabulary without depending on `ddcutil` or `m1ddc`.
The library holds no way to start a process: `cli::run` takes everything it reaches outside itself
— the configuration source, the backend factory, the build stamps, stdout and stderr — as an
explicit `Deps`, and only the binary builds the real one.

## A switch, end to end

```mermaid
sequenceDiagram
    participant CLI as cli
    participant App as app
    participant Backend as backend (ddcutil / m1ddc)
    participant Policy as policy
    participant Tool as ddcutil / m1ddc

    CLI->>App: switch(input, serial, dry-run)
    App->>Backend: preflight()
    Backend->>Tool: read-only probe (version, options, display list)
    App->>Backend: enumerate()
    Backend-->>App: displays, each with an identity and a status
    App->>Policy: resolve(displays, request)
    Policy-->>App: Decision {display, model, operation}
    App->>Backend: ready(display)
    App->>Backend: plan(display, operation)
    Backend-->>App: Command (shown by --dry-run)
    App->>Backend: execute(display, operation)
    Backend->>Backend: re-verify identity
    Backend->>Tool: run once
```

Every step before `execute` that fails produces a refusal, and a refusal means nothing was written.
Once the tool has been started that is no longer true, and monmux says so instead: an error from a
tool that ran ends with "Whether the input-switch command reached the monitor is unknown."

The difference is carried by types, not read from text. A runner answers with an `Execution`:
`NotStarted` when the guard refused to run anything or the operating system could not start the
program, and `Started` for anything after a successful start, whatever its exit code, a signal or
a failed read of its output. `Backend::execute` turns the first into `ExecuteError::Refused` (exit
`2`) and the second, unless it succeeded, into `ExecuteError::Failed` (exit `1`). `NotStarted` is
recognised positively and never inferred from a missing exit code, so a tool killed by a signal is
never reported as one that did not run.

## The five things that make this safe

### 1. An operation can only come from the catalog

`catalog::Operation` carries the mechanism and the 16-bit value to write — a SetVCP sends an SH/SL
pair — and its fields are private to the `catalog` module. Only the catalog builds one, so the only
operations that exist are the ones compiled in from the catalog. The catalog is written in
[`catalog/models.yaml`](../catalog/models.yaml) and rendered into the committed
`src/catalog/models_gen.rs` by `make catalog-generate`; the rendering happens at development time,
so the binary contains no catalog parser and reads no catalog file at run time, and a test fails the
build if the two files disagree. There is no invalid `Operation`: a lookup that finds nothing
writable returns `None`, and a `Mechanism` outside the closed enum cannot be written down. There is
no code path that turns a number a user typed into an operation — the CLI takes symbolic inputs, a
connector kind such as `dp` or `hdmi` optionally numbered such as `hdmi2`, and nothing else.

### 2. A command cannot be forged

`Backend::plan` returns a `Command` for display; no method of the trait accepts one. `execute` is
given the `catalog::Operation` and rebuilds the invocation through the same private planner `plan`
used. So no caller can hand a backend an executable or an argument list of its choosing, and what
`--dry-run` prints is produced by the same function that performs the real run. A test reads the
trait's method signatures and fails if any parameter names `Command`, however wrapped, to keep it
that way.

### 3. The identity is re-verified immediately before the write

Enumeration and the write are two moments in time, and a monitor can be unplugged between them.
Before writing, the Linux backend re-reads the connector's EDID byte for byte and looks its I²C bus
up again the way enumeration did — sysfs (the single I²C adapter under the connector, else the `ddc`
link), or `ddcutil detect` when sysfs names no single bus — and requires the same bus; the macOS
backend re-lists the displays and confirms the UUID still carries the same identity. Any difference
is `identity-changed`, and nothing is sent. On Linux the write itself then selects the display by
its full 256-character EDID rather than by a bus number, so `ddcutil` refuses on its own if the
monitor on that bus is no longer the one monmux identified.

### 4. A mechanism is a per-model property, never a fallback

`catalog::Mechanism` is a closed enum with two values: `lg-alt-input`, the LG side channel — source
address `0x50`, VCP `0xF4`, no verification — and `vcp-input-source`, the standard Input Source
feature — the ordinary source address, VCP `0x60`, no verification. It is the extension point for
other vendors, and a mechanism is added only together with the first evidenced model that needs it,
never speculatively; a model that merely records it, disabled, counts as that model, and the backend
path stays untested on hardware until the first model using it is enabled.

A backend that does not implement a model's mechanism refuses with `invalid-operation` rather than
trying another one. Adding `vcp-input-source` did not make `0x60` a fallback for anything: monmux
writes it only for a model whose catalog entry names it, never because a monitor happens to read it
(requirement 9.7).

### 5. Sent is not confirmed

The LG side channel has no reliable read-back, and current-input reads on the tested hardware were
stale while switching still worked. monmux therefore never runs `get input` or `get input-alt`,
never decides anything from what a monitor says it is doing, and never retries a write. Success is
reported as "command sent … not independently confirmed", which is the strongest true statement
available (requirements 9.8, 9.11, 9.12).

## Where a display's identity comes from

Both backends produce the same `edid.Identity`, which is what lets one catalog serve both.

| Field | Linux | macOS |
| --- | --- | --- |
| Manufacturer | EDID bytes 8–9, decoded to a PNP ID | IORegistry `ManufacturerID`, or `CGDisplayVendorNumber` decoded |
| Product code | EDID bytes 10–11 | `CGDisplayModelNumber` |
| Serial number | EDID bytes 12–15 | `CGDisplaySerialNumber` |
| Serial string | EDID descriptor `0xFF` | IORegistry `AlphanumericSerialNumber` |
| Model name | EDID descriptor `0xFC` | IORegistry `Product name`, or the display list's header name |
| Handle | the DRM connector name, e.g. `card1-DP-1` | the display's system UUID — private data, masked in output |

A display monmux cannot address is still reported, with a status saying why: `no-ddc-channel`,
`edid-unreadable`, `no-uuid`, or `built-in` for a Mac's own panel. `info` lists it; policy can never
select it.

A catalog entry matches on the manufacturer and the product code. The serials never take part: they
identify a unit, not a model. The model name normally does not either — it is context in `info` and
nothing more — but an identity **may** pin it, because a vendor reuses one product code across
products. LG does: `GSM/0x7707` is claimed by the 32UD99, the 27UN880-B and the 32BL95U service
manual. Pinning is what lets two such models live in one catalog without every match becoming
ambiguous, so it is used only there, and the generator refuses a bare identity beside a pinned one
with the same code — otherwise the bare entry would shadow the pinned one. A display whose model
name is empty matches no pinned identity at all, which is the fail-closed answer rather than a
guess.

An entry can also **refuse** an identity. Some monitors report a product code of their own in a mode
such as picture-by-picture — the Samsung G95NC does, with a different code for each layout — and a
switch in that mode may not have been tested. Listing that code under the entry's
`refused_identities` lets monmux name the monitor and say what to change, instead of calling it
unknown: the identity matches, and the policy refuses the display it would have written to with
`unsupported-mode` and the catalog's reason, before it looks at the input. A refused identity is
still a candidate, so two of them are still `multiple-candidates`. What refuses it is being in that
list, not the text of the reason, and `--unsafe-model` skips it along with the rest of
identification. No entry refuses one today: the G95NC's picture-by-picture and picture-in-picture
codes were refused until a switch in each was tested, and are allowed now.

## What each backend actually runs

Linux, for the LG side channel:

```text
ddcutil --edid <256 hex characters> setvcp 0xF4 0xD1 --i2c-source-addr=0x50 --noverify
```

macOS, for the same operation:

```text
m1ddc display <system UUID> set input-alt 209
```

`0xD1` and `209` are the same value; `m1ddc` takes it in decimal. The EDID hex and the UUID identify
a physical unit, so both are masked in output unless `--show-serial` is given.
