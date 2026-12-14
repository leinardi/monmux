# Backends

monmux does not speak DDC. It runs an external tool, one per operating system, chosen at compile
time by `cfg(target_os)` with no override: `ddcutil` on Linux, `m1ddc` on macOS. Anywhere else,
monmux refuses with `backend-unavailable` rather than pretending.

Both backends implement the same interface and share the same rules: the tool path is resolved once
and executed directly, a command is built only by the backend's own planner, the display's identity
is re-verified immediately before a write, and the tool is run exactly once with no retries.

## What both backends check about the tool

The tool path is resolved during preflight, either from `PATH` or from the absolute path in the
configuration (`ddcutil_path`, `m1ddc_path`). The resolved file, with symlinks followed, must be:

- a regular file, and
- not writable by group or other, and
- in a directory that is not writable by group or other.

Anything else is `backend-not-ready`. `monmux doctor` prints the resolved path and its SHA-256. This
is a trust boundary and not a mitigated threat: monmux cannot tell a genuine tool from a
correctly-permissioned replacement — see [security.md](security.md).

## Linux: `ddcutil`

### ddcutil requirements

`ddcutil` **2.2 or newer**. That floor is concrete rather than cautious: 2.2.5 is the version monmux
was verified against. `--i2c-source-addr`, which the LG mechanism needs, arrived in 2.1.0 and does
not exist before it, so 2.1 is where the option starts and 2.2 is where the evidence starts — nobody
has run monmux against a 2.1.x, and "the option exists" is not evidence in this project. Preflight
reads `ddcutil --version` and refuses anything older.

Preflight then reads `ddcutil --help` and requires it to list `--edid`, `--i2c-source-addr` and
`--noverify`. It is a capability probe that costs nothing and touches no monitor: a build without
those options fails here rather than in the middle of a write.

### ddcutil enumeration

Displays come from `/sys/class/drm`, not from `ddcutil`. For every connector whose `status` reads
`connected`, monmux reads the `edid` file. It prefers a single I²C adapter registered directly
under the connector. On AMD DisplayPort, this is the AUX adapter; the `ddc` symlink can point to a
hardware I²C bus that doesn't carry DDC for that monitor. If there is no connector-local adapter,
monmux follows the `ddc` symlink.

| What it finds | Result |
| --- | --- |
| EDID parses, bus identified by sysfs | `writable`, status `ok`, handle is the connector name |
| EDID parses, bus identified by `ddcutil detect` | `writable`, status `ok` |
| EDID missing or unparsable | not writable, status `edid-unreadable` |
| no bus identified | not writable, status `no-ddc-channel` |

The raw EDID bytes and the bus number are kept inside the backend and never exported. The displays
themselves come from sysfs alone, so `info` lists your monitors even when `ddcutil` is missing or
too old — the checks then say why nothing can be switched.

### Connectors without an unambiguous sysfs bus

Some drivers supply neither a connector-local adapter nor a `ddc` link; the NVIDIA proprietary
driver is a common case. Other connectors can expose more than one local adapter. When sysfs does
not identify a single bus, monmux runs the read-only `ddcutil detect --verbose` once and places the
connector on a bus only if every one of these holds:

- block 0 of the connector's sysfs EDID matches, byte for byte, the EDID dump of exactly one bus. An
  EDID on two buses — a mirrored or MST setup — places it on neither;
- ddcutil reports that bus as a display it can talk DDC on, not as an invalid one;
- ddcutil names the same DRM connector for that bus;
- the bus, in `/sys/bus/i2c/devices`, sits under the same PCI device as the connector's card.

Anything else leaves the connector `no-ddc-channel`, exactly as before the fallback existed: a
ddcutil that fails, prints something monmux cannot read, or disagrees with sysfs is never guessed
past. `monmux doctor` says where the bus came from — `ok (bus i2c-9 found by ddcutil detect)` — and
the re-check before a write runs the same lookup again, so a bus that moved or vanished is
`identity-changed`. The write itself is the same `--edid` invocation as on any other connector.

### ddcutil permissions

`Ready` asks whether `/dev/i2c-N` for that display's bus exists and can be opened for reading and
writing by the current user; it uses `access(2)` and opens nothing. When it cannot, the refusal is
`target-not-ready` with the hint: add yourself to the `i2c` group, or install a udev rule granting
access, and log in again. The `i2c-dev` kernel module must be loaded.

This is a per-target check, not a per-tool one: `ddcutil` can be perfectly installed and still be
unable to reach one particular monitor.

### What ddcutil runs

```text
ddcutil --edid <256 hex characters> setvcp 0xF4 0xD1 --i2c-source-addr=0x50 --noverify
ddcutil --edid <256 hex characters> setvcp 0x60 0x0F --noverify
```

The first line is `lg-alt-input`, the second is `vcp-input-source`. They differ only in the VCP code
and in the source address: the standard feature goes to the ordinary DDC/CI address, so it carries
no `--i2c-source-addr`.

`--edid` rather than `--bus` is a safety decision. The display is selected by its full EDID, so if
the monitor on that bus is no longer the one monmux identified, `ddcutil` itself refuses.
`--noverify` is on both lines, and not only because the LG side channel has no meaningful read-back:
monmux never confirms a switch by reading a monitor at all, and a read of `0x60` is particularly
unreliable — the one model recorded for that mechanism answers with values that are not the ones
that select an input. monmux does not treat the absence of a read-back as a problem to work around.

The EDID hex identifies a physical unit, so it is masked in output unless `--show-serial` is given.

### ddcutil quirks

- The same monitor can report a different EDID product code depending on which input it is
  displaying. That is why a catalog model can carry several identities.
- `ddcutil detect` is only used to place a connector when sysfs does not identify a single bus.

## macOS: `m1ddc`

### m1ddc requirements

[`m1ddc`](https://github.com/waydabber/m1ddc), which requires Apple Silicon:

```sh
brew install m1ddc
```

`m1ddc` has no `--version` and no options worth probing, so preflight uses the display list itself
as the probe. It is read-only, and it is the command every other code path depends on parsing — so a
tool whose output has changed is caught before a switch rather than during one.

A Mac with no external display attached passes preflight. `m1ddc` answers
`No external display found, aborting` with a non-zero exit status, which is not a broken tool:
enumeration then reports no displays and monmux refuses with `no-displays`, which is the accurate
reason.

`doctor` warns when the binary is not under `/opt/homebrew` or `/usr/local`. It is a note, not a
verdict — a local build is a legitimate reason — but an unexpected location is the first thing worth
knowing when the tool behaves strangely.

### m1ddc enumeration

From `m1ddc display list detailed`. The fields it prints map onto the same identity the Linux
backend reads out of an EDID: `Vendor`, `Model` and `Serial` are `CGDisplayVendorNumber`,
`CGDisplayModelNumber` and `CGDisplaySerialNumber`, which are the EDID manufacturer ID, product code
and serial number. That is what lets one catalog serve both platforms.

The manufacturer string comes from the IORegistry and is sometimes missing; monmux uses it only when
it is a plain three-letter PNP identifier and decodes the packed vendor number otherwise.

The **system UUID is the only selector**. `m1ddc` also accepts a list index in the same argument
position, and that index changes when a monitor is plugged in or wakes up, so monmux checks that the
handle it holds is actually UUID-shaped before using it. A display with no usable UUID is reported
with status `no-uuid` and is never written to.

`m1ddc` 1.2.0 lists a MacBook's **built-in panel** too, with a system UUID, next to the external
displays. monmux recognises it by its `IO Location`: the panel's IORegistry path has a `disp0@`
segment, and an external display's has `dispext0@`, `dispext1@` and so on. It is reported with
status `built-in` and is never written to — the panel has no inputs to switch. The segment was the
same on the two layouts captured so far, `…/AppleT600xIO/disp0@8A000000/AppleCLCD2` and
`…/AppleH16GFamilyIO/disp0@0/IOMobileFramebufferShim` (an M4 Max), while the vendor number is
Apple's, which Apple's external displays share, and the model number differs from Mac to Mac.

Because the UUID identifies a physical unit, it is masked in output unless `--show-serial` is given.

### m1ddc permissions

There is nothing to check. macOS has no per-target permission model here, so `Ready` succeeds for
every display; whether a display can be written to at all was already decided during enumeration.

### What m1ddc runs

```text
m1ddc display <system UUID> set input-alt 209
m1ddc display <system UUID> set input 15
```

`input-alt` is `lg-alt-input`: the same LG side channel `ddcutil` reaches with
`--i2c-source-addr=0x50`. `input` is `vcp-input-source`, the standard `VCP 0x60` feature. Neither
reads the monitor back. The value is decimal on both: the catalog records `0xD1` and `m1ddc` is
handed `209`.

`m1ddc` takes a 16-bit value and splits the SH/SL pair itself, so the one catalog value that does
not fit in a byte needs no special handling — `0x1D1` is handed over as `465`.

Before that runs, the display list is re-read and the UUID must still carry the same identity, or
the switch is refused as `identity-changed`.

### m1ddc quirks

- `get input` and `get input-alt` are never used. Current-input reads on the tested hardware were
  stale while switching still worked, and there is an upstream report of the same pattern. No
  decision monmux makes depends on what a monitor says it is displaying.
- `m1ddc`'s help lists USB-C as `210` among its common values. The unit in the catalog switches to
  USB-C on `0xD1` (209), which is what was tested on it. The catalog is the evidence; the help text
  is a general hint.
- `m1ddc` 1.2.0 lists a MacBook's built-in panel with a system UUID. monmux reports it as
  `built-in` and never counts it as a target, so `--unsafe-model` on a laptop with one external
  monitor has one writable display, not two. `monmux doctor` passes it rather than failing it.
- Both the no-display message and the field labels are pinned in constants and covered by fixtures,
  so an upstream change to either fails a test rather than silently changing behaviour.

## How a run ends

Both backends run their tool through a `Runner` and get an `Execution` back. A write whose tool
never started — refused by the no-exec guard, or not startable by the operating system — is
`backend-not-ready`, exit `2`: a program that never ran cannot have written. Anything that started
and did not succeed is a failure with the write status unknown, exit `1`, whatever ended it: a
non-zero exit (`ddcutil exited with status 3`), a signal (`was terminated by signal 9`), or output
that could not be read. A read-only probe that fails is a refusal either way, since it writes
nothing.

The real runner is only ever handed an absolute path, the one preflight resolved and checked, and
refuses a relative one rather than searching `PATH` itself.

## Adding a backend

A third backend would implement the `Backend` trait (`src/backend/mod.rs`) in its own module under
`src/backend/`, with the code that needs its platform behind `#[cfg(target_os = ...)]`, and be
constructed in `src/backend/select.rs`. The rules it inherits are not optional: it must reject any
mechanism it does not implement (`validate_operation`), it must re-verify identity immediately
before writing, its `plan` must be the only place a command is built, it must run its tool exactly
once, and it must map `Execution` to `ExecuteError` as both backends do.

Keep the parsing and the decisions in modules that are **not** behind `cfg(target_os)`, as both
backends do.
Parsing another program's output is where a backend is most likely to be quietly wrong, and it is
the part that has nothing to do with the operating system — so it should be unit-tested everywhere,
including on a machine that cannot run the tool at all.
