# Troubleshooting

Start with:

```sh
monmux doctor
monmux info
```

Both are read-only, and both redact serials by default, so their output is safe to paste into an
issue.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | The input-switch command was sent, or a read-only command succeeded. |
| `1` | The tool ran and failed, or the request could not be made. Whether a write happened is stated. |
| `2` | monmux refused. No DDC write was performed. |
| `64` | The command line did not parse, or an argument names nothing. Nothing was opened, read or written. |

Only exit `2` and exit `64` promise that nothing was written, and they are different promises: `2`
means monmux looked and declined, `64` that it never got as far as looking. A refusal always ends
with `No DDC write was performed.`, and that sentence is load-bearing: monmux never prints it about
a run that reached the tool.

## Refusals

Every refusal names a reason. They are listed here in roughly the order the steps of a switch happen
in.

With `--json`, the same reason is the `refusal.reason` field of the document `monmux switch --json`
prints, spelled exactly as the section headings below are — so a script can look a refusal up here
without parsing any prose. See [json.md](json.md).

### `backend-unavailable`

monmux has no backend for this operating system. It supports Linux (`ddcutil`) and macOS (`m1ddc`);
anywhere else it refuses rather than guessing.

### `backend-not-ready`

The external tool is missing, too old, missing an option monmux needs, untrusted, or it failed to
start. The detail says which.

- **Not found on `PATH`** — install `ddcutil` (Linux) or `m1ddc` (macOS), or set `ddcutil_path` /
  `m1ddc_path` in the configuration to an absolute path. See [configuration.md](configuration.md).
- **Older than 2.2** — `ddcutil` needs to be at least 2.2. `--i2c-source-addr` arrived in 2.1.0, but
  2.2.5 is what monmux was verified against and no 2.1.x has ever been tested with it. Upgrade.
- **Does not support `--edid`, `--i2c-source-addr`, `--noverify`** — an unusual build. Install a
  stock `ddcutil` 2.2+.
- **Group- or world-writable, or in a writable directory** — monmux will not run a binary that
  somebody else can rewrite. Fix the permissions, or point at a different copy.
- **Must be an absolute path** — a configured tool path has to be absolute.
- **Did not start** — the file exists but could not be executed. Check that it is executable and
  built for this machine.

Nothing was written in any of these cases; monmux never got as far as trying.

### `enumeration-failed`

The displays could not be listed at all. On Linux that means `/sys/class/drm` could not be read,
which is unusual and points at a container or a very restricted sandbox. On macOS it means
`m1ddc display list detailed` failed or printed something monmux does not recognise — if you
upgraded `m1ddc` recently, its output format may have changed; please open an issue.

### `no-displays`

Nothing is attached, as far as the backend can tell. On macOS this is exactly what `m1ddc` reports
on a Mac with no external display. On Linux, check that the monitor is on and that `monmux doctor`
lists a connected connector.

### `display-not-writable`

The display monmux would have written to cannot be written to. `monmux info` gives the reason in its
status:

- `no-ddc-channel` — neither sysfs nor `ddcutil detect` identified a single bus. Common on ports
  wired through some docks and adapters, and on DisplayPort MST hubs. Try connecting the monitor
  directly. On the NVIDIA proprietary driver, which creates no `ddc` links, check that
  `ddcutil detect --verbose` lists the monitor as a `Display` with its `DRM_connector`; the
  conditions monmux requires are in
  [the backend notes](backends.md#connectors-without-an-unambiguous-sysfs-bus).
- `edid-unreadable` — the EDID could not be read or did not parse. Often a cable or an adapter; try
  another one.
- `no-uuid` — macOS gave the display no system UUID, which is the only way monmux can address it
  there.
- `built-in` — the Mac's own panel. It has no inputs to switch, so it is never a target.

With `--unsafe-model` this is also what an unidentified display is refused with, naming each display
and its status: the catalog is not consulted on that path, so the answer that is actually true of
the display is that monmux cannot reach it.

### `unknown-monitor`

The display was identified, and it is not in the catalog. This is monmux working as designed: it
will not send a manufacturer-specific value to a monitor nobody has tested it on.

`monmux info` shows the identity it read. If you own the monitor and want to add it, see
[adding-a-monitor.md](adding-a-monitor.md) — and note that "it is the same brand as one that works"
is not evidence.

If the monitor is in the catalog and was switched before, check whether a picture-by-picture or
picture-in-picture layout is on. Some monitors report a different product code in that mode, which
the catalog does not know unless somebody recorded it; turn the layout off in the monitor's OSD and
run `monmux info` again.

### `unsupported-mode`

The monitor is recognised, and the identity it reports is one the catalog records as a mode monmux
does not switch: a picture-by-picture layout that changes the product code the monitor reports, for
example. Nobody has tested a switch in that mode, so monmux refuses it rather than guess. The detail
is the catalog's reason, which says what the mode is and how to leave it, and `monmux info` prints
the same reason under the display as `Refused:`.

Leave the mode in the monitor's OSD and switch again. If you mean to switch in that mode anyway,
`--unsafe-model VENDOR/MODEL` skips identification and with it this refusal — run it with
`--dry-run` first, and if it works, a report on the model's issue is what turns that mode into
evidence.

### `ambiguous-catalog`

Two catalog entries claim the same EDID identity. That is a bug in the catalog rather than anything
about your setup; an invariant test is supposed to make it impossible. Please open an issue with the
`monmux info` output.

### `multiple-candidates`

More than one attached display could be the one you meant, and monmux will not pick for you. Pin the
one you mean:

```sh
monmux info --show-serial          # read the alphanumeric serial
monmux switch usb-c --serial ABC123456789
```

Or set `serial:` in the configuration file if it is always the same monitor.

With `--unsafe-model`, this refusal counts the displays monmux could **write** to, matched or not,
because identification is exactly what you bypassed — so it can appear where a normal switch would
have been unambiguous. The detail names them:

```text
Writable: card1-DP-1, card1-HDMI-A-1. An assumed model identifies nothing, so monmux will not choose between them; pin one with --serial.
```

Pinning is the answer there too. An override that picked the first display would send an unverified
value to whichever monitor happened to be listed first.

**On a MacBook, older releases counted the built-in panel.** `m1ddc` lists the laptop's own panel
with a system UUID, and older releases treated it as writable, so under `--unsafe-model` a laptop
with one external monitor had two writable displays and was refused. monmux now reports the panel as
`built-in` and never counts it. If `monmux info` still shows an `APP` display with
`"writable": true` next to your monitor, upgrade — or pin the external monitor with `--serial`.

### `input-not-enabled`

The monitor is supported, but that input is not enabled for it — nobody has tested that value on
that model. `monmux info` lists the inputs that are enabled.

This refusal is not a limitation to work around. Enabling an input means testing it on a real unit
and recording the evidence.

With `--unsafe-model` the write-enabled gate is already bypassed, so this refusal means something
narrower: the entry you named does not **record** that input at all, and there is therefore no value
to send. The detail lists what it does record, rather than what it enables, which for an entry that
is not write-enabled would be nothing:

```text
Requested usb-c on AOC Q27P1B; recorded inputs: dp, hdmi, dvi, vga.
```

`monmux catalog show AOC/Q27P1B` prints the same list with the evidence behind every value.

### `serial-mismatch`

A serial pin was requested and no attached display matches it.

- **Check the value** with `monmux info --show-serial`. The comparison is exact and case-sensitive,
  after trimming whitespace.
- **It matches the alphanumeric serial only** — the string in EDID descriptor `0xFF`, or macOS's
  `AN Serial`. The numeric serial is never used for pinning.
- **The detail `display exposes no alphanumeric serial`** means that unit reports no such serial at
  all, so it cannot be pinned. That is a property of the monitor, not a typo on your part; use a
  different way to disambiguate, or nothing at all if it is the only supported display.

### `target-not-ready`

The tool is fine and the display is recognised, but this particular monitor cannot be reached right
now.

On Linux this is almost always permissions on `/dev/i2c-N`:

```sh
sudo modprobe i2c-dev
sudo usermod -aG i2c "$USER"      # then log out and back in
```

`ddcutil` also ships a udev rule that grants access; installing it is the alternative.
`monmux doctor` says which display is affected.

### `identity-changed`

Between listing the displays and writing, the display stopped being the one monmux identified: the
EDID changed, its bus changed (the `ddc` link, or what `ddcutil detect` reports for a connector
without one), or on macOS the UUID no longer carries the same identity. Nothing was written.

Usually something was replugged, or a monitor woke up, mid-command. Run it again. If it happens
repeatedly, a dock or an MST hub is probably rebinding buses underneath you, and `monmux info` run
twice in a row will show it.

### `invalid-operation`

The backend was handed an operation it will not perform: one that did not come from the catalog, or
one whose mechanism this backend does not implement. Seeing this from a normal command line is a bug
— please open an issue.

## Exit code 1

### The tool ran and failed

```text
ddcutil failed: ddcutil exited with status 1. Whether the input-switch command reached the monitor is unknown.
```

This is the one outcome monmux cannot characterise. The tool started, so a write may have gone out;
monmux will not claim otherwise. A tool killed by a signal, or whose output could not be read, ends
the same way ("was terminated by signal 9"): it started, so it may have written. Run
`monmux doctor`, check what the monitor is displaying, and try again if appropriate. monmux never
retries on its own.

### The configuration file could not be used

```text
Error: the configuration file /home/me/.config/monmux/config.yaml cannot be used: colour (line 1, column 9): unknown key; the keys are serial, ddcutil_path and m1ddc_path
```

An unknown key is an error on purpose: a silently ignored typo would leave you believing a pin is in
effect when it is not. Fix the key — the valid ones are `serial`, `ddcutil_path` and `m1ddc_path`.
Every unknown key and every value that is not text is listed in the one message, each with its line
and column; an entry with both problems shows only its value problem until the value is quoted. A
duplicate key, or a file that is not YAML, is reported on its own first: fix it and run again to
see the rest.

A value must be text. YAML reads an unquoted `0123` as the number 123, so monmux refuses it rather
than lose the leading zero of a serial:

```text
serial (line 2, column 9): a number, not text; quote it, as in serial: "…"
```

A configuration monmux 0.x read through a relative `XDG_CONFIG_HOME` or `HOME` is refused too:

```text
Error: XDG_CONFIG_HOME is the relative path xdg, which monmux 1.0 ignores, but monmux 0.x read the configuration file /home/me/xdg/monmux/config.yaml through it; a serial pin in that file would no longer be applied. Set XDG_CONFIG_HOME to /home/me/xdg, the absolute form of its value from the directory monmux runs in, and leave the file where it is, so that 0.x, started either way, reads it too
```

1.0 ignores a relative value, as the XDG specification says, so the file would be skipped and its
pin dropped without a word. Set the variable to the path the message prints and leave the file
where it is: moving it would leave 0.x, started with the variable unchanged, reading nothing, and
setting the variable to any other absolute path reads a different file and drops the pin all the
same. See
[configuration.md](configuration.md).

With nothing under the relative value, the file 1.0 would fall back to is refused instead, because
0.x never read it:

```text
Error: XDG_CONFIG_HOME is the relative path xdg, which monmux 1.0 ignores; monmux 0.x read no configuration through it, because /home/me/xdg/monmux/config.yaml does not exist, but 1.0 would read /home/me/.config/monmux/config.yaml instead, a file 0.x never applied. To keep reading no configuration, as 0.x did, set XDG_CONFIG_HOME to /home/me/xdg, the absolute form of its value from the directory monmux runs in; to use that file, set XDG_CONFIG_HOME to /home/me/.config or unset it
```

Its `ddcutil_path` or `m1ddc_path` would choose which tool monmux runs, so adopting it is your
call: set or unset `XDG_CONFIG_HOME` as the message says. Leave the file where it is: 0.x started
without the relative value reads it.

With neither variable set at all, there is no configuration home:

```text
Error: cannot locate the configuration file: neither XDG_CONFIG_HOME nor HOME is set to an absolute path
```

Set one of them to an absolute path. A relative value with nothing under it is not this error: it
reads no configuration, as 0.x did. See [configuration.md](configuration.md).

## Exit code 64

The command line was rejected before monmux opened anything: no configuration file, no backend, no
tool. Nothing was written, and nothing was read either. When the command line does not parse, the
message never repeats a value you typed, because a stray argument may be a serial. The one value
repeated is a catalog name that names no entry, shown below.

### A command line that does not parse

```text
Error: unexpected argument --nonesuch
Run "monmux switch --help" for usage.
```

An unknown flag, a missing or extra argument, a flag given twice (`--serial was given more than
once`) or a flag without its value (`a value is required for --unsafe-model`). `monmux` with no
command at all prints the help on stderr and exits `64` too. With `--json`, the same error is a
document ([json.md](json.md#errors)), with `error.kind` `usage`: for `switch`, the `invalid-request`
document; for `info`, `catalog list`, `catalog show` and `version`, the bare
`{schemaVersion, error}` document. `doctor` has no `--json`, so its error is always prose, and so
is one where no command was recognised (`monmux --json` alone, or an unknown command): a document
needs a command that has one.

### An unknown input

```text
Error: the input is not an input name: its connector kind is not one monmux knows (a connector kind - dp, hdmi, usb-c,
dvi, vga, thunderbolt - optionally followed by a port number, e.g. hdmi2; run "monmux info" to see the inputs of the
attached monitor)
```

An input name is a connector kind and, optionally, a port number: a positive decimal integer with no
leading zero and no separator. `dp`, `hdmi2` and `usb-c` are names; `HDMI`, `hdmi0`, `hdmi01`,
`hdmi-1` and `scart` are not. The message says which half is wrong, the kind or the port number,
without repeating what you typed. This is an argument error, exit code 64, and nothing is started
for it.

### An unknown `--unsafe-model` name

```text
Error: no catalog entry is named "AOC/Q27P1C" (a name is VENDOR/MODEL, as printed by "monmux catalog list",
e.g. LG/38WR85QC-W; the model name alone is not a name)
```

The override names a catalog entry, so a name that is not one is an argument error, exit code 64,
and nothing is started for it.

A name is the `VENDOR` and `MODEL` columns of `monmux catalog list` joined with a slash —
`AOC/Q27P1B`. A space works in place of the slash (`"AOC Q27P1B"`), and case does not matter. **The
model name on its own is not a name**, because two vendors may use the same one; when it matches an
entry, the error says which name to type instead:

```text
Error: no catalog entry is named "Q27P1B"; did you mean "AOC/Q27P1B"? (a name is VENDOR/MODEL, the first two columns of
"monmux catalog list" joined with a slash)
```

`monmux catalog show` takes the same names and gives the same error, and shell completion offers
them for both.

A name that is well formed but not enabled for the monitor you have is a different thing: it is
refused with `input-not-enabled` and exit code 2, and `monmux info` lists the inputs the attached
monitor is enabled for. Symbolic inputs are the only thing `switch` accepts either way. There is no
way to pass a raw VCP code or value, by design.

## Reporting an issue

Include:

- `monmux doctor` and `monmux info --json`, without `--show-serial` (the default output is already
  redacted).
- The exact command you ran and its exit code.
- The output of `ddcutil --version` or `brew info m1ddc`.
- Your OS and desktop environment, and whether the monitor is connected directly or through a dock
  or hub.

For security issues, use GitHub's security advisories rather than a public issue — see
[security.md](security.md).
