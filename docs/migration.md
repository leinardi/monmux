# Migrating from 0.x to 1.0

monmux 1.0 is a rewrite of the 0.x Go CLI in Rust, released as a breaking major. What a switch
does is unchanged: the catalog, the identification rules, the refusal reasons, the exit codes
`0`, `1` and `2`, the configuration file and its three keys, the install channels and the
package names are the same. What changes is how a malformed command line ends (exit `64`), the
shell-completion command, the `--json` documents, the version string, and the wording of a few
errors.

To upgrade:

1. Install 1.0 through the channel you already use (see [Packages and
   install](#packages-and-install)): `brew upgrade --cask monmux`, or your distribution's package
   upgrade.
2. Regenerate your shell completion with `monmux completions <shell>` (see
   [Completions](#completions)).
3. Update any script that checks exit codes: a command line monmux rejects now exits `64`, not `1`
   (see [Exit codes](#exit-codes)).
4. Update anything that parses `--json` output (see [JSON output](#json-output)); every document now
   carries `"schemaVersion": 1`.
5. Quote a configuration value that YAML would read as a number, such as `serial: "0123"` (see
   [Configuration](#configuration)).

A switch that was refused under 0.x is refused under 1.0, and for the same reason: nothing about
which bytes may reach which monitor moved.

## Commands

| 0.x | 1.0 |
| --- | --- |
| `monmux completion <shell>` (bash, zsh, fish, powershell) | `monmux completions <shell>` (bash, elvish, fish, powershell, zsh) |
| `monmux` with no command: help on stdout, exit `0` | help on stderr, exit `64` |
| `monmux --help`, `monmux <command> --help` | unchanged: help on stdout, exit `0`, in clap's layout |
| `info`, `switch`, `doctor`, `catalog list`, `catalog show`, `version` | unchanged |

## Flags

Every flag keeps its name and meaning: `--serial`, `--dry-run`, `--unsafe-model`, `--json`,
`--verbose` and `--show-serial`. What changed is the edge cases:

| Case | 0.x | 1.0 |
| --- | --- | --- |
| `--serial` given twice | the last value wins | `--serial was given more than once`, exit `64` |
| An unknown flag, a missing or extra argument, a bad value | cobra's error on stderr, exit `1` | monmux's error on stderr, exit `64` |
| `switch --json` on a command line that does not parse | prose on stderr, exit `1` | an `invalid-request` document, exit `64`, when `--json` stands on its own before `--` and outside a flag's value |
| `info`, `version`, `catalog list`, `catalog show` with `--json` on a command line that does not parse | prose on stderr, exit `1` | `{"schemaVersion": 1, "error": {...}}`, exit `64`, under the same `--json` rule ([json.md](json.md)); prose on stderr otherwise |

## Exit codes

| Situation | 0.x | 1.0 |
| --- | --- | --- |
| Command sent, dry run, or a read-only command succeeded | `0` | `0` |
| Refused, nothing written | `2` | `2` |
| The tool ran and failed, the configuration cannot be used | `1` | `1` |
| A command line that does not parse | `1` | `64` |
| An input that is not a connector name (`switch scart`) | `1` | `64` |
| An `--unsafe-model` or `catalog show` name no entry carries | `1` | `64` |
| `monmux` with no command | `0` | `64` |
| A process killed by a signal during the write | `2`, as if nothing had started | `1`, the write status is unknown |

`64` is `EX_USAGE`. Nothing is opened, read or written for one: not the configuration file, not
the backend, not the tool.

The last row is a fix: 0.x read the exit code of a tool a signal had killed as "the tool never
started", and so promised that nothing was written. 1.0 treats any process that was started as
having possibly written.

## Error messages

The messages are monmux's own, built from the kind of error and the name of the argument. A rejected
command line never has a value echoed back, because a stray positional may be a serial typed
without `--serial`; the one value repeated is a catalog name that names no entry
(`--unsafe-model`, `catalog show`).

| 0.x | 1.0 |
| --- | --- |
| `Error: unknown flag: --nonesuch` | `Error: unexpected argument --nonesuch` and `Run "monmux switch --help" for usage.` |
| `Error: accepts 1 arg(s), received 2` | `Error: unexpected argument`, without naming it |
| `Error: catalog: unknown input: "scart": input: unknown connector kind: "scart" (...)` | `Error: the input is not an input name: its connector kind is not one monmux knows (...)` |
| `ddcutil failed: exit status 1. Whether the input-switch command reached the monitor is unknown.` | `ddcutil failed: ddcutil exited with status 1. Whether the input-switch command reached the monitor is unknown.` |
| `Error: ~/.config/monmux/config.yaml: config: ... field colour not found in type config.Config` | `Error: the configuration file ... cannot be used: colour (line 1, column 9): unknown key; the keys are serial, ddcutil_path and m1ddc_path` |
| `info` and `doctor` with no backend for the OS: the refusal template, `Refusing to switch input` | a diagnostic line, `Not ready: ...`, as for every other problem those two commands report |

The prose of a refusal, the dry-run block and the success sentence are unchanged.

## JSON output

The whole 1.0 contract is in [json.md](json.md). Against 0.x:

| Where | 0.x | 1.0 |
| --- | --- | --- |
| Every document | no version field | `"schemaVersion": 1` |
| `identity.serialNumber` | `0` when absent or redacted | omitted when absent or withheld |
| `identity.serialString` | `""` when absent or redacted | omitted when absent or withheld |
| `identity.modelName` | `""` when absent | omitted when absent |
| `identity.redacted` | not present | `true` when the display's serials were withheld; omitted otherwise |
| `info`: `displays[].model` | `""` unless `match` is `exact` | omitted unless `match` is `exact` |
| `info`: `problem` | not present; the failure was prose on stderr | `{reason, explanation, detail}` when something kept the report from being complete, exit `2`; nothing on stderr |
| `switch`: `refusal.detail` | `""` when there was none | omitted when there is none |
| `switch`: `error` | a string | an object, `{"kind": ..., "message": ...}` |
| `switch`: `outcome` | `sent`, `dry-run`, `refused`, `failed` | the same, plus `invalid-request` |
| `switch`: an input that is not a connector, an unknown `--unsafe-model` | `failed` / `unknown`, exit `1` | `invalid-request` / `none`, exit `64`, `error.kind` `argument` |
| `switch`: a command line that does not parse | no document | `invalid-request` / `none`, exit `64`, `error.kind` `usage` |
| `catalog show` | the model object | the same object, with `schemaVersion` beside its fields |
| `version`: `version` | the tag verbatim, `v0.10.0`, or `git describe` with `-dirty` | plain, `1.0.0`: no leading `v`, no `-dirty` |
| `version`: `dirty` | not present | `true` for a build from a tree with uncommitted changes |
| `version`: `target` | not present | the architecture and operating system, `x86_64-linux` or `aarch64-macos` |

An `error.kind` is one of `usage` and `argument` (exit `64`), or `config`, `execution` and
`warning` (exit `1`). A client written for 0.x that read `serialNumber` as `0` for "no serial"
now finds the key absent, and tells a withheld serial from an absent one by `redacted`.

The [GNOME Shell extension](https://github.com/leinardi/gnome-shell-extension-monmux) reads these
documents. Use a release of it that supports monmux 1.0.

## Version string

| Where | 0.x | 1.0 |
| --- | --- | --- |
| `monmux version` | `monmux v0.10.0 (commit ..., built ...)` | `monmux 1.0.0 (commit ..., built ..., x86_64-linux)` |
| A build from a tree with uncommitted changes | `v0.10.0-4-gabc123def456-dirty` | `0.10.0-4-gabc123def456-dirty` in the text, `"dirty": true` in the JSON |
| A build with no stamps | `dev`, `none`, `unknown` | the same |

A script that compares versions drops its `v` handling: the JSON `version` of a release is plain
semantic versioning.

## Completions

`completions <shell>` prints a static script generated by clap_complete, where 0.x's
`completion <shell>` printed a cobra script that called back into monmux (`__complete`) at every
key press. The candidates are the same: the inputs, and the `--unsafe-model` and `catalog show`
names, all from the catalog compiled into the binary that printed the script. Regenerate the script
after every upgrade, so its catalog matches the binary's.

```sh
monmux completions bash > ~/.local/share/bash-completion/completions/monmux
monmux completions fish > ~/.config/fish/completions/monmux.fish
```

Elvish is new.

## Configuration

The file and its keys are unchanged: `$XDG_CONFIG_HOME/monmux/config.yaml`, else
`~/.config/monmux/config.yaml`, with `serial`, `ddcutil_path` and `m1ddc_path`. Three
things changed in how it is read:

- **A value must be text.** 0.x read an unquoted number as the text it was written as; 1.0 refuses
  it with a hint to quote it, because YAML reads `0123` as the number 123 and the leading zero of a
  serial would be lost. Write `serial: "0123"`.
- **Every problem names its key, line and column**, all of them in one message.
- **A relative `XDG_CONFIG_HOME` or `HOME` is ignored**, as the XDG specification says, where 0.x
  joined it as given, from the working directory. A configuration file left where 0.x read it
  through a relative value is refused (exit 1, `error.kind` `config`), not skipped: its serial
  pin would otherwise be dropped without a word. Set the variable to the absolute form of its value,
  resolved from the directory monmux runs in, which the message prints, and leave the file where
  it is: 0.x and 1.0 then both read it, so a launcher still on 0.x, or a rollback, keeps the pin.
  Do not move the file. An unrelated absolute path is not a fix: monmux would read another file,
  and the pin would still be dropped. Paths are cleaned lexically, as 0.x cleaned them, so
  `..` after a symbolic link cancels the name rather than following the link. The other way round
  is refused too: with a relative `XDG_CONFIG_HOME` and nothing under it, 0.x read no
  configuration, so a `~/.config/monmux/config.yaml` that 1.0 would fall back to is one 0.x never
  applied, and its tool paths would choose which executable runs. Set `XDG_CONFIG_HOME` to the
  absolute form of its value, which the message prints, to keep reading none, as 0.x did; set it to
  the absolute `~/.config` the message prints, or unset it, to adopt the file. Leave the file where
  it is: 0.x started without the relative value reads it. With nothing under a relative value and
  no absolute home to fall back to, 1.0 reads no configuration, as 0.x did; only with neither
  variable set does it stop, saying that neither is set to an absolute path.
- **A configured `ddcutil_path` or `m1ddc_path`, and each PATH candidate, are cleaned lexically**
  before they are tested and their symbolic links followed, as 0.x's `filepath.Abs` and
  `exec.LookPath` cleaned them, so `/opt/x/link/../bin/ddcutil` runs `/opt/x/bin/ddcutil`, the
  same executable 0.x ran, and a PATH entry whose cleaned path holds no tool is passed over for the
  next one, as 0.x passed it over.

## Packages and install

| What | 0.x | 1.0 |
| --- | --- | --- |
| Homebrew | `brew install --cask leinardi/tap/monmux` | unchanged; the cask still depends on `m1ddc` and still strips the quarantine |
| apt and dnf, from Cloudsmith | package `monmux`, `/usr/bin/monmux` | unchanged: the same package name, path and unversioned `ddcutil` dependency |
| Tarballs | `monmux_<version>_<os>_<arch>.tar.gz` for linux/amd64, linux/arm64, darwin/arm64 | unchanged names and platforms |
| Verification | `checksums.txt` signed with cosign, provenance attestations | unchanged, plus a signed `release-manifest.json` ([release.md](release.md)) |
| From source | `go install github.com/leinardi/monmux/cmd/monmux@latest` | a checkout, `make rust-dist` (`gmake` on macOS), then installing `dist/monmux` on your `PATH`: [README](../README.md#from-source). Before installing, remove the 0.x binary wherever `go install` put it: `command -v monmux` names it (it honoured `GOBIN`, else the first `GOPATH` entry's `bin`); afterwards run `hash -r` (bash and zsh remember the old path) and check that `command -v monmux` names the new one |

## For contributors: the catalog and the build

| What | 0.x | 1.0 |
| --- | --- | --- |
| The catalog file | `internal/catalog/models.yaml` | [`catalog/models.yaml`](../catalog/models.yaml) |
| Regenerating it | `make go-generate` | `make catalog-generate` |
| What the binary compiles | `internal/catalog/models_gen.go` | [`src/catalog/models_gen.rs`](../src/catalog/models_gen.rs) |
| The generated region of [compatibility.md](compatibility.md) | rendered by `make go-generate` | rendered by `make catalog-generate` |
| Every check before a push | `make verify` | `make verify` |
| The style rules | `.agents/skills/go-style-guide/SKILL.md` | [`.agents/skills/rust-style-guide/SKILL.md`](../.agents/skills/rust-style-guide/SKILL.md) |

The YAML's schema, the evidence rules and the generator's refusals are unchanged;
[AGENTS.md](../AGENTS.md) and [adding-a-monitor.md](adding-a-monitor.md) describe them.
