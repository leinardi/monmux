# JSON goldens

Every `--json` document monmux 1.0 prints, byte for byte: what one command line prints against
one fake system, with the exit code it pairs with. They pin the JSON 1.0 contract
(`docs/internal/rust-port.md`, "The JSON 1.0 contract"), and the GNOME extension copies them into
its own tests, so a change to one of these files is a change to the contract.

`tests/cli/goldens.rs` holds the table: the file, the fake system, the command line and the exit
code. It fails when a document differs from its file, when a file is not written by any entry, and
when a refusal reason has no `switch-refused-<reason>.json`.

No test runs a tool to produce them: the fake backend answers, the configuration is a value, and the
build stamps are fixed (`v1.2.3`, commit `0123456789ab`, built `2026-12-01T00:00:00Z`).

## Synthetic values only

The serials and UUIDs are the synthetic ones of `tests/testdata/backend/README.md`. The fixture
allowlist test reads these files as JSON: a `serialNumber` must be `16909060`, a `serialString`
must be `TESTSERIAL01`, no other field may name a serial, and every UUID must be the synthetic one.

## Placeholders

`version.json` carries `"target": "ARCH-OS"`: the real value is the host's architecture and
operating system (`x86_64-linux`, `aarch64-macos`), which the test replaces with the placeholder
before comparing.

## The files

| File | Command line | Exit |
| --- | --- | --- |
| `switch-sent.json` | `switch usb-c --json` | 0 |
| `switch-sent-assumed-caveat.json` | `switch hdmi2 --unsafe-model Samsung/G95NC --json` (unidentified display) | 0 |
| `switch-dry-run.json` | `switch usb-c --dry-run --json` | 0 |
| `switch-dry-run-show-serial.json` | `switch usb-c --dry-run --json --show-serial` | 0 |
| `switch-dry-run-private-handle.json` | `switch usb-c --dry-run --json` (macOS-shaped display) | 0 |
| `switch-dry-run-private-handle-show-serial.json` | the same with `--show-serial` | 0 |
| `switch-refused-<reason>.json` | `switch ... --json`, one file per refusal reason (14) | 2 |
| `switch-refused-multiple-candidates-show-serial.json` | `switch dp --json --show-serial` (two monitors) | 2 |
| `switch-failed-execution.json` | `switch usb-c --json` (the tool exits 1) | 1 |
| `switch-failed-execution-assumed.json` | `switch hdmi --unsafe-model AOC/Q27P1B --json` (the tool exits 1) | 1 |
| `switch-failed-config.json` | `switch usb-c --json` (broken configuration file) | 1 |
| `switch-invalid-input.json` | `switch scart --json` | 64 |
| `switch-invalid-unsafe-model.json` | `switch hdmi --unsafe-model Q27P1B --json` | 64 |
| `switch-usage-missing-input.json` | `switch --json` | 64 |
| `switch-usage-extra-argument.json` | `switch usb-c hdmi --json` | 64 |
| `switch-usage-unknown-flag.json` | `switch usb-c --json --nonesuch` | 64 |
| `switch-usage-carrying-a-serial.json` | `switch usb-c --serial TESTSERIAL01 --json --show-serial --nonesuch` | 64 |
| `switch-usage-serial-twice.json` | `switch usb-c --json --serial TESTSERIAL01 --serial=TESTSERIAL01` | 64 |
| `switch-usage-show-serial-after-double-dash.json` | `switch --serial TESTSERIAL01 --json -- --show-serial extra` | 64 |
| `switch-usage-show-serial-as-a-value.json` | `switch usb-c --unsafe-model --show-serial --json` | 64 |
| `info.json` | `info --json` (three displays) | 0 |
| `info-show-serial.json` | `info --json --show-serial` | 0 |
| `info-problem.json` | `info --json` (ddcutil not found) | 2 |
| `info-usage.json` | `info TESTSERIAL01 --json` | 64 |
| `catalog-list-filtered.json` | `catalog list Q27P1B --json` | 0 |
| `catalog-list-empty.json` | `catalog list nothing-like-a-model --json` | 0 |
| `catalog-show.json` | `catalog show LG/38WR85QC-W --json` | 0 |
| `catalog-show-unknown.json` | `catalog show 38WR85QC-W --json` | 64 |
| `version.json` | `version --json` | 0 |

The fourteen `switch-refused-<reason>.json` files are one per refusal reason. The reasons a fake
system cannot reach through the policy (`ambiguous-catalog`, `unsupported-mode`,
`target-not-ready`, `identity-changed`, `invalid-operation`, `backend-unavailable`) are
scripted on the fake backend at the step that raises them.

## Updating

After a deliberate change to a document:

```bash
MONMUX_UPDATE_GOLDENS=1 cargo test --test cli goldens
```

The test rewrites every file from what the command lines print now. Review the diff, then commit it
together with the change and a note in `docs/internal/rust-port.md`; the GNOME extension's copies
follow in its own repository.
