# Planned argv goldens

Every command monmux would run to switch an input, for every fixture display and every input the
catalog enables for the model that display is identified as. The files are frozen from the 0.x Go
implementation: its backends' tests wrote them before monmux 1.0 replaced it with the Rust one, and
the Rust backends' tests read them back, so 1.0 is pinned to the bytes 0.x sent.

| File | Written by (0.x, deleted) | Read by |
| --- | --- | --- |
| `ddcutil.txt` | `internal/backend/ddcutil/argv_test.go` (Linux) | `src/backend/ddcutil/tests/argv.rs` (Linux) |
| `m1ddc.txt` | `internal/backend/m1ddc/argv_test.go` (any host) | `src/backend/m1ddc/tests/argv.rs` (any host) |

The Rust tests run no tool: the ddcutil commands are planned through the backend over a synthetic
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

## Changing them

Nothing regenerates these files any more: the Go test that wrote them went with the Go code, and
the Rust tests only read them. Each file's second line still names the Go command that wrote it, as
a record. After a deliberate change to a planner or to the catalog that moves a planned command,
edit the affected lines by hand in the same change, and say in the pull request which bytes moved
and why: a golden that changes silently would pin nothing.
