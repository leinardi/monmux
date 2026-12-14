# Planned argv goldens

Every command monmux would run to switch an input, for every fixture display and every input the
catalog enables for the model that display is identified as. The Go backends write these files and
the Rust backends' tests read them back, so both implementations are pinned to the same bytes
before the Rust port replaces the Go one.

| File | Written by | Read by |
| --- | --- | --- |
| `ddcutil.txt` | `internal/backend/ddcutil/argv_test.go` (Linux) | `src/backend/ddcutil/tests/argv.rs` (Linux) |
| `m1ddc.txt` | `internal/backend/m1ddc/argv_test.go` (any host) | `src/backend/m1ddc/tests/argv.rs` (any host) |

Neither side runs a tool: the ddcutil commands are planned through the backend over a synthetic
sysfs tree and the recording runner, the m1ddc commands from the parsed `display list detailed`
captures.

## Format

A line that starts with `#` is a comment. Every other line is one planned command, its fields
separated by a single tab:

```text
<fixture>	<display label>	<input>	<argument 1>	<argument 2>	...
```

- `fixture`: the capture the display came from, by file name, such as
  `display-list-detailed.txt` or `lg-38wr85qc-w.edid`; `g95nc-0xNNNN` is the LG EDID rewritten to
  identify as a Samsung G95NC with that product code, as the G95NC golden tests build it.
- `display label`: the display's public label, such as `card1-DP-1` or `display 1`.
- `input`: the requested input, such as `usb-c`.
- the arguments: the planned command's arguments in order, unmasked (the EDID hex on Linux, the
  display UUID on macOS). The program path is left out: it is the absolute path preflight resolved,
  which depends on the machine.

The lines follow the fixtures in a fixed order and, within a display, the catalog's input order. A
display that is not writable, not identified, or whose identity the model refuses plans nothing.

The serials and UUIDs are the synthetic ones of the fixtures (`tests/testdata/backend/README.md`).

## Regenerating

After a deliberate change to a planner or to the catalog, on Linux, which writes both files:

```bash
go test ./internal/backend/ddcutil ./internal/backend/m1ddc -run TestPlannedArgvMatchesTheGolden -update
```

On macOS, `-update` is defined only for the m1ddc package (the ddcutil package's flag is
registered by its Linux-only test file, and `go test` rejects an undefined flag), so only
`m1ddc.txt` can be written there:

```bash
go test ./internal/backend/m1ddc -run TestPlannedArgvMatchesTheGolden -update
```

Commit the result. The Rust tests then fail until the Rust planners agree.
