# JSON output

Five monmux commands take `--json` and print their report as a JSON document instead of as prose:
`switch`, `info`, `catalog list`, `catalog show` and `version`. (`doctor` has no `--json`; its
checks are the `checks` array of `info --json`.) This page is the contract, version 1, which
monmux 1.0 introduced: [migration.md](migration.md#json-output) lists what changed from 0.x. It says
what each document contains, which fields a client may rely on, what is redacted, and — for
`switch`, the only command that writes — exactly how far the guarantee reaches.

Every document is pinned byte for byte by a golden file under
[`tests/testdata/json/`](../tests/testdata/json/README.md), which lists the command line and the
exit code of each.

Two rules run through all of it.

**Exit code first, JSON second.** The exit code is the authority for what monmux is willing to
promise; the document explains it. A client reads the code, then reads the document, and treats a
document that contradicts the code as a protocol error rather than choosing between them. The codes
are unchanged by `--json`:

| Code | Meaning |
| --- | --- |
| `0` | The input-switch command was sent, or a read-only command succeeded. |
| `1` | The tool ran and failed, or the request could not be made. Whether a write happened is stated. |
| `2` | monmux refused. No DDC write was performed. |
| `64` | The command line did not parse, or an argument names nothing. Nothing was opened, read or written. |

**Redacted by default.** Serial numbers, serial strings, raw EDID hex and macOS display UUIDs are
withheld in JSON exactly as they are in the text output, unless `--show-serial` is passed. Two
shapes: inside an `identity`, `serialNumber` and `serialString` are omitted and `"redacted": true`
says that the display has serials and they were withheld; a private `handle` and the private
arguments of a rendered `command` carry the literal string `<redacted; --show-serial to print>`
instead. So a document is safe to paste into an issue without reading it first, and
`--show-serial` remains the only way to see those values. On a command line that does not parse,
nothing is unmasked whatever it says: `--show-serial` counts only when the whole command line
parsed with it as the flag.

**Absent is omitted.** An optional value that is absent is left out of the document, never written
as `0` or `""`; an array is always present, empty when there is nothing in it.

Every document starts with `"schemaVersion": 1`.

## What is stable

Stable, and changed only with a deliberate note in the release:

- `schemaVersion`, the field names and the nesting of every document below,
- the closed sets: `outcome`, `writeStatus`, `match`, `status`, `grade`, `mechanism`,
  `error.kind`, and the refusal `reason` values,
- the pairing of `outcome` with `writeStatus`, and of both with the exit code.

Not stable, and not to be parsed:

- prose fields — `explanation`, `detail`, `evidence`, `caveat`, `refused`, a refused identity's
  `reason`, `error.message`, a check's `detail`, and the rendered `command`,
- the order of `displays`, `checks` and `models` beyond what the text output already promises,
- anything printed on stderr.

New fields may be added to any document. A client ignores what it does not know, and treats a
`reason` or a `status` it does not know as unrecognised rather than as an error — a newer monmux may
carry one.

## `switch --json`

One document on stdout for every outcome. The exit code is unchanged, and nothing is printed on
stderr except the `--unsafe-model` warning, which belongs to that flag and stays prose.

```json
{
  "schemaVersion": 1,
  "outcome": "dry-run",
  "writeStatus": "none",
  "backend": "ddcutil",
  "display": { "label": "card1-DP-1", "handle": "card1-DP-1" },
  "model": "LG 38WR85QC-W",
  "input": "dp",
  "inputLabel": "DisplayPort",
  "operation": { "mechanism": "lg-alt-input", "value": 208, "valueHex": "0xD0" },
  "command": "/usr/bin/ddcutil --edid <redacted; --show-serial to print> setvcp 0xF4 0xD0 --i2c-source-addr=0x50 --noverify",
  "assumed": false
}
```

### The pair

`outcome` and `writeStatus` are always present, and the pair is fixed:

| `outcome` | `writeStatus` | Exit | What monmux knows |
| --- | --- | --- | --- |
| `sent` | `sent` | `0` | The command was sent. The switch itself is not independently confirmed. |
| `dry-run` | `none` | `0` | Nothing was executed. This is the same promise the text output's footer makes. |
| `refused` | `none` | `2` | monmux declined before the tool was reached. No DDC write was performed. |
| `invalid-request` | `none` | `64` | The command line did not parse, or an argument names nothing. Nothing was opened, read or written. |
| `failed` | `unknown` | `1` | The configuration could not be used, or the tool ran and failed. A write may have happened. |

`writeStatus` is what monmux knows, not what it hopes. `none` is a promise and is made only where
the text output makes it too; `unknown` withholds one.

The exit code is the authority for `unknown`. The document is the authority for telling `sent` from
`dry-run`, which the exit code cannot: both are `0`. **A client validates the pair against the exit
code and treats any other combination as a protocol error** — that is what stops a dry run ever
being announced as a completed switch.

### Fields

| Field | Present when | Notes |
| --- | --- | --- |
| `schemaVersion` | always | `1`. |
| `outcome` | always | One of `sent`, `dry-run`, `refused`, `invalid-request`, `failed`. |
| `writeStatus` | always | One of `sent`, `none`, `unknown`, paired as above. |
| `assumed` | always | `true` when identification was bypassed with `--unsafe-model`. |
| `backend` | a backend was opened | `ddcutil` or `m1ddc`. |
| `display` | a decision was reached | `label`, and `handle` — masked when the handle is private data. |
| `model` | a decision was reached | The catalog entry's full name, e.g. `LG 38WR85QC-W`. |
| `input` | a decision was reached | The name as typed, e.g. `usb-c`. |
| `inputLabel` | a decision was reached | The human name monmux prints, e.g. `USB-C`. |
| `operation` | a decision was reached | `mechanism`, `value`, `valueHex` — from the compiled-in catalog. |
| `command` | a decision was reached | The invocation, redacted unless `--show-serial`. Prose: do not parse it. |
| `caveat` | a decision was reached, and the catalog records a caveat for the input | A condition under which the monitor may not follow, e.g. a firmware version that needs another value. Prose: do not parse it. |
| `refusal` | `outcome` is `refused` | See below. |
| `error` | `outcome` is `invalid-request` or `failed` | `kind` and `message`; see [Errors](#errors). |

"A decision was reached" means the run got as far as reporting one, which is `sent` and `dry-run`
and nothing else. A refusal never carries `display`, `model`, `input` or `operation`, even the three
raised after a target had been chosen — `target-not-ready`, `invalid-operation` and
`identity-changed` — because monmux discards the outcome on every failing path rather than reporting
half of one. What it saw is in `refusal.detected` and `refusal.detail` instead.

`assumed` reports what happened, not what was asked for. A run that named `--unsafe-model` but
failed before the policy assumed anything reports `false`; a bypassed write whose tool then failed
reports `true`, because that is the one outcome where an unverified value may have reached a
monitor.

### `refusal`

```json
{
  "schemaVersion": 1,
  "outcome": "refused",
  "writeStatus": "none",
  "backend": "ddcutil",
  "assumed": false,
  "refusal": {
    "reason": "input-not-enabled",
    "explanation": "The requested input is not enabled for this model.",
    "detail": "Requested hdmi9 on LG 38WR85QC-W; enabled inputs: dp, hdmi1, hdmi2, usb-c.",
    "detected": [
      {
        "manufacturer": "GSM",
        "productCode": 30676,
        "modelName": "LG ULTRAWIDE",
        "redacted": true
      }
    ]
  }
}
```

`reason` is the machine-readable code, and it is the same closed set
[docs/troubleshooting.md](troubleshooting.md) documents, one section per reason. `explanation` is
the sentence a human would have been shown; `detail` adds the case-specific part, and is omitted
when there is none. `detected` is the identities the decision was made about, redacted unless
`--show-serial`, and is an empty array when the refusal happened before anything was read.

### Errors

`invalid-request` and `failed` carry an `error` object: a `kind` from a closed set, and a
`message`, which is prose.

| `kind` | `outcome` | Exit | When |
| --- | --- | --- | --- |
| `usage` | `invalid-request` | `64` | The command line did not parse: an unknown flag, a missing or extra argument, a flag given twice, a missing value. |
| `argument` | `invalid-request` | `64` | It parsed, and an argument names nothing: an input that is not a connector name, an `--unsafe-model` no entry carries. |
| `config` | `failed` | `1` | The configuration file cannot be used. |
| `execution` | `failed` | `1` | The tool started and did not succeed. Whether the command reached the monitor is unknown. |
| `warning` | `failed` | `1` | The `--unsafe-model` warning could not be printed, so the switch stopped before anything was planned. |

```json
{
  "schemaVersion": 1,
  "outcome": "invalid-request",
  "writeStatus": "none",
  "assumed": false,
  "error": { "kind": "usage", "message": "unexpected argument --nonesuch" }
}
```

A `usage` message never echoes a value from the command line: the value of `--serial`, a token
after `--` and a token taken as a flag's value are never repeated, and an extra positional is not
named, because it may be a serial typed without `--serial`. An `argument` message repeats only a
catalog name you gave (`--unsafe-model`, `catalog show`) that names no entry, so you can see what
was looked up; an input name that does not parse is described, not repeated.

### Scope of the guarantee

**One document on stdout for every outcome of a command line that asked for JSON**, including one
that does not parse. When the parser rejects the command line, nothing it read is trusted, so
`--json` counts only as a standalone token before `--` and outside the value position of a flag that
takes one (`--serial X`, `--serial=X`, `--unsafe-model X`). A rejected command line where `--json`
does not count that way gets prose on stderr instead, still with exit `64`, and so does one where no
command with a JSON mode was recognised (`monmux --json --nonesuch`, an unknown command, or
`doctor`): stdout stays empty. `--help` (or `-h`) is not an outcome either: when the parser reaches
it before any error, it prints the help on stdout as text and exits `0`, with or without `--json`.
An error the parser meets first wins: `switch --json --bogus --help` is the `invalid-request`
document with exit `64`.

A client therefore reads the exit code first: `64` with nothing parsable on stdout is a usage error
whose text is on stderr, and never a refusal; `1` with nothing parsable on stdout is a failure to
write the document itself — except from `info`, where it is also a configuration file that cannot
be used: `info` reads that file before it has a document to print, so the error is prose on stderr
and no document was written ([below](#info---json)).

`info`, `version`, `catalog list` and `catalog show` follow the same rule for a command line that
does not parse, or a `catalog show` name no entry carries, with a smaller document, exit `64`:

```json
{ "schemaVersion": 1, "error": { "kind": "usage", "message": "unexpected argument" } }
```

## `info --json`

The same report `monmux info` prints, and the same one `monmux doctor` prints the `checks` half of.
It writes nothing.

```json
{
  "schemaVersion": 1,
  "backend": "ddcutil",
  "displays": [
    {
      "label": "card1-DP-1",
      "handle": "card1-DP-1",
      "handlePrivate": false,
      "writable": true,
      "status": "ok",
      "identity": {
        "manufacturer": "GSM",
        "productCode": 30675,
        "modelName": "LG ULTRAWIDE",
        "redacted": true
      },
      "match": "exact",
      "model": "LG 38WR85QC-W",
      "enabledInputs": ["dp", "hdmi1", "hdmi2", "usb-c"]
    }
  ],
  "checks": [{ "name": "ddcutil binary", "ok": true, "detail": "/usr/bin/ddcutil" }]
}
```

| Field | Notes |
| --- | --- |
| `displays[].label` | How the display is named in every message. |
| `displays[].handle` | The backend's address. Masked unless `--show-serial` when `handlePrivate` is `true`. |
| `displays[].writable` | Whether the backend could write to it at all — before any catalog question. |
| `displays[].status` | `ok`, `no-ddc-channel`, `edid-unreadable`, `no-uuid`, `built-in`. |
| `displays[].identity` | The parsed EDID identity: `manufacturer`, `productCode`, and `modelName`, `serialNumber` and `serialString` when the display reports them. The two serials are omitted and `redacted` is `true` unless `--show-serial`; an identity with no serial carries neither. |
| `displays[].match` | `exact`, `none` or `ambiguous`. |
| `displays[].model` | The matched entry's full name, omitted when `match` is not `exact`. |
| `displays[].enabledInputs` | Input **names**, and empty for any display monmux will not write to. |
| `displays[].refused` | Present only when the matched entry refuses the identity the display reports — a mode such as picture-by-picture with a product code of its own. The catalog's reason, which a switch is refused with as `unsupported-mode`. Prose: do not parse it. |
| `checks[]` | The backend's diagnostics: `name`, `ok`, `detail`. |
| `problem` | Present only when something kept the report from being complete, such as a tool that was not found: `reason` (a refusal reason), `explanation` and, when there is one, `detail`. |

`enabledInputs` is a list of names, not of labels, and stays that way. A client that wants the human
label joins on the catalog entry named by `model`, where every enabled input is recorded by
construction — see below. `switch --json` carries `inputLabel` for the same reason.

An `info` run that produced a report and then hit a problem still prints the report, with the
problem in `problem`, and exits `2`: the report is the diagnostic for exactly those problems, and
nothing else is printed on stderr. A configuration file that cannot be used, or an operating system
with no backend, stops `info` before there is a report: the error is prose on stderr, exit `1` and
`2` respectively. Read the exit code before trusting the document to be complete.

## `catalog list --json` and `catalog show --json`

The catalog compiled into this binary. No backend, no configuration file, no monitor.

```json
{
  "schemaVersion": 1,
  "models": [
    {
      "vendor": "LG",
      "name": "38WR85QC-W",
      "fullName": "LG 38WR85QC-W",
      "writeEnabled": true,
      "identities": ["GSM/0x77D3", "GSM/0x77D4"],
      "refusedIdentities": [],
      "mechanisms": ["lg-alt-input"],
      "inputs": [
        {
          "name": "dp",
          "label": "DisplayPort",
          "mechanism": "lg-alt-input",
          "value": 208,
          "valueHex": "0xD0",
          "grade": "verified",
          "evidence": "Direct test on the unit, …"
        }
      ],
      "notes": [],
      "sources": []
    }
  ],
  "count": 71,
  "writeEnabled": 1
}
```

`identities` are the fingerprints a switch may write to. `refusedIdentities` are the ones the entry
recognises and refuses, each an object with `identity`, in the same form, and `reason`, the prose a
switch is refused with as `unsupported-mode`; it is an empty array for almost every entry.

`catalog show --json` prints one of those `models` entries as the whole document, with
`schemaVersion` beside its fields. `count` and
`writeEnabled` are the number of entries listed, after any filter, and how many of them monmux may
write to.

`--verbose` changes nothing here: the JSON always carries `value`, `valueHex`, `grade` and
`evidence`, which is what that flag adds to the text listing.

`inputs[]` is what the entry **records**, which is not the same as what monmux will write: only a
`writeEnabled` entry can be switched, and only to an input it records. `label` is the human name
monmux itself prints for that input, so a client can show what monmux shows without inventing a
spelling of its own. `grade` is the evidence grade, and `evidence` is the prose behind it. `caveat`
is present only on an input that has one, and is the same prose `switch` prints after it sends.

## `version --json`

```json
{
  "schemaVersion": 1,
  "version": "1.0.0",
  "commit": "9f1c2d3e4b5a6c7d8e9f0a1b2c3d4e5f60718293",
  "date": "2026-12-14T12:34:56Z",
  "dirty": false,
  "target": "x86_64-linux"
}
```

| Field | Notes |
| --- | --- |
| `version` | The release's version without a leading `v` (`1.0.0`), `git describe` without its `v` and its `-dirty` for a local build (`1.0.0-4-gabc123def456`), or `dev` for a build with no stamps. |
| `commit` | The source commit, or `none`. |
| `date` | The build date in RFC 3339, or `unknown`. |
| `dirty` | `true` when the build came from a tree with uncommitted changes. |
| `target` | The architecture and operating system the binary was built for: `x86_64-linux`, `aarch64-linux`, `aarch64-macos`. |

A client decides in two steps. First `schemaVersion`: a document without it comes from a 0.x
monmux, and `1` is this contract, whatever `version` says. Then, only for a feature added in a
later 1.x release, a minimum version: `version` parses as semantic versioning, and a
`git describe` version (`1.2.0-4-gabc123def456`) is a build made after the tag before its
`-<count>-g<hex>` suffix, so a client compares that tag. A client never rejects a document that
carries `schemaVersion: 1` for its version alone: a source build made before the `v1.0.0` tag
existed describes itself from the last 0.x tag (`0.10.0-4-gabc123def456`) and is a 1.0 build, so
a minimum of `1.0.0` is met by `schemaVersion: 1` itself and is not checked against `version`.
An unparsable version (`dev`) is acceptable too.

A 0.x monmux answers without `schemaVersion`, with a `version` that starts with `v`; an older one
that does not know `--json` answers with an error on stderr and exit `1`. Either is how a client
detects a monmux older than 1.0.

## See also

- [docs/troubleshooting.md](troubleshooting.md) — every refusal reason in prose, one section per
  `refusal.reason`.
- [docs/configuration.md](configuration.md) — the flags, and which wins.
- [README.md](../README.md) — the exit codes, and what a switch claims.
- [docs/migration.md](migration.md) — what changed from the 0.x documents.
