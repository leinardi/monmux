# Release

How a monmux release is built, what it produces, and what to do when one fails halfway. The pipeline
is [`.github/workflows/release.yaml`](../.github/workflows/release.yaml), the make targets of
make-common's `rust-release.mk` and the repository's own [`.mk/release.mk`](../.mk/release.mk), and
the scripts they call; this page is why it is shaped that way.

One rule frames all of it: **no job runs monmux against hardware.** There is no monitor in CI, and
the rule that no automation writes to a monitor is not suspended because the automation is called a
workflow. Nothing in either workflow executes `ddcutil`, `m1ddc` or `monmux` at all; the test suite
refuses to start a process by construction, so a runner needs neither tool installed. Hardware
validation is a human checklist — [testing.md](testing.md).

## What a release produces

- Static binaries for `linux/amd64` and `linux/arm64` (musl, cross-linked by
  [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild) with a pinned zig) and a native
  `darwin/arm64` one built on an Apple-silicon runner, each in the release profile with the build
  paths remapped and the version, commit and commit date compiled in, so `monmux version` reports
  the release rather than `dev`.
  - `darwin/amd64` is deliberately absent: the macOS backend wraps `m1ddc`, which requires Apple
    Silicon. Building an Intel binary that can never work would be a promise monmux cannot keep.
- A `tar.gz` per target, `monmux_<version>_<os>_<arch>.tar.gz`, carrying the binary, `LICENSE` and
  `README.md` at the archive root.
- `.deb` and `.rpm` packages for both Linux targets, built by [nfpm](https://nfpm.goreleaser.com/)
  from [`packaging/nfpm.yaml`](../packaging/nfpm.yaml), published to
  [Cloudsmith](https://cloudsmith.io/~leinardi/repos/monmux/) as well as attached to the GitHub
  release.
- `checksums.txt` covering every archive and package, and `checksums.txt.sigstore.json`: a keyless
  [cosign](https://docs.sigstore.dev/) signature made with the release workflow's own OIDC
  identity. There is no private key anywhere. `monmux doctor` already prints the SHA-256 of the tool
  it runs; the same idea applies to monmux itself.
- A [build provenance
  attestation](https://docs.github.com/actions/security-guides/using-artifact-attestations) over the
  archives, the packages and the checksum file, verifiable with `gh attestation verify`, and its
  bundle as a release asset, `monmux_<version>.provenance.sigstore.json`.
- `release-manifest.json` and its keyless signature `release-manifest.json.sigstore.json`: the
  version, the commit, the run that built the release, and the SHA-256 of every archive, every
  package and `checksums.txt`, written and signed **before the tag existed**. It is what a recovery
  checks everything against ([Recovering a failed publish](#recovering-a-failed-publish)).
- A [Homebrew **cask**](https://docs.brew.sh/Cask-Cookbook) in `leinardi/homebrew-tap`, depending on
  the `m1ddc` formula.
- Release notes: a header generated from `internal/catalog/models.yaml` itself, which names every
  catalog change the release makes, then the grouped changelog, then how to install and verify.

### A cask, not a formula

A cask is macOS-only by nature, which is the only platform the tap needs to serve, and it takes
`depends_on formula: "m1ddc"` with no OS guard. It is rendered by
[`scripts/render-cask.sh`](../scripts/render-cask.sh) from
[`packaging/homebrew/monmux.rb.in`](../packaging/homebrew/monmux.rb.in): the version, the SHA-256 of
the macOS archive from the signed `checksums.txt`, and the repository the URL downloads from.

It has one consequence worth stating plainly, because it is a security decision rather than a
packaging detail: Homebrew quarantines everything a cask downloads, and monmux's binaries carry no
Apple Developer ID signature, so without intervention Gatekeeper refuses to run them at all. The
cask therefore strips `com.apple.quarantine` in a declarative `postflight_steps` block, with
`must_succeed: false` because `xattr -d` exits 1 when the attribute is not there. What the strip
bypasses, and how to install without it, is in [security.md](security.md#the-install-path).

The cask is the one goreleaser used to push, with three deliberate differences: the header names
the script that wrote it, `postflight_steps` sits after the `binary` stanza where `brew style`
expects it (goreleaser could only put a custom block first), and `depends_on formula:` names
`m1ddc` as a plain string. `scripts/render-cask.test.sh` holds the rendering to a reviewed copy in
`scripts/testdata/render-cask/monmux.rb`.

### The package dependency is unversioned

The packages declare `Depends: ddcutil` and `Requires: ddcutil` with **no version**, and the package
description names the 2.2 floor. This is deliberate, and it is a trade, so both sides are written
down.

monmux needs `ddcutil` 2.2. Distributions today ship (as of September 2026): Debian 12 `1.4.1`,
Debian 13 `2.2.0`, Ubuntu 24.04 `1.4.1`, Ubuntu 26.04 `2.2.5`, Fedora 42 `2.1.4`, Fedora 43 `2.2.1`,
Arch and Tumbleweed `2.2.7`, openSUSE Leap 15.6 `1.4.1`.

- A hard floor would be honest at install time, but `apt` would refuse the package outright on
  Debian 12 and Ubuntu 24.04 — the two most common targets — including for somebody who built
  `ddcutil` 2.2 into `/usr/local`, which `dpkg` cannot see. There is no way past that short of
  `--force-depends`.
- The unversioned dependency installs everywhere. `monmux info` still works, because enumeration
  reads sysfs and needs no tool at all, and anything that needs the tool refuses with
  `backend-not-ready` naming the version it found and the version it needs. `monmux doctor` says the
  same thing before you try. A user is never left with a mystery, only with a version to upgrade,
  and the README says up front that Debian 12 and Ubuntu 24.04 ship one that is too old.

The floor is enforced where it can be checked properly — in preflight, against the binary that is
actually installed — rather than by a package manager guessing from a version string.

### Every byte comes from the commit

A recovery may have to rebuild a release and publish the rebuild, so the same commit must build the
same bytes, on another runner, days later. Nothing in an artifact comes from the clock or the
machine:

- **The toolchain is pinned**: `rust-toolchain.toml` names the exact Rust release, the Makefile pins
  zig and cargo-zigbuild by version and archive digest (CI's and the release's `setup-zigbuild`
  steps copy them, and `meta/tests/release_pins.rs` holds the copies equal), and `.mk/release.mk`
  pins nfpm the same way. Builds are `--locked`.
- **Paths are remapped**: make-common's `RUST_RELEASE_RUSTFLAGS` passes `--remap-path-prefix` for
  the checkout, the cargo home, the target directory and the toolchain's `rust-src`, so a binary
  carries no path of the machine that built it.
- **The stamps are the commit's**: the version, the full commit SHA and the commit date in UTC.
- **Archives are deterministic** ([`scripts/release-tar.sh`](../scripts/release-tar.sh)): entries
  sorted bytewise by name, `SOURCE_DATE_EPOCH` (the commit time) as every mtime, owner and group 0
  with no names, mode 0755 or 0644, GNU tar format, and `gzip -n`, which writes no name and no
  timestamp.
- **Packages are deterministic**: nfpm takes `SOURCE_DATE_EPOCH` as the package mtime, every
  packaged file is staged with that mtime and a fixed mode first, and the rpm's build host is a
  fixed name instead of the runner's hostname.

Verified by building the Linux artifacts twice from the same commit into fresh target directories
and comparing SHA-256: binaries, archives, debs, rpms and `checksums.txt` all identical. The macOS
binary is built the same way, natively, by Apple's linker; its reproducibility has not yet been
shown by a second build, and a rebuild on a runner image with another Xcode could differ. Either
way a differing rebuild is refused, never published.

## How a release runs

One `workflow_dispatch` on `main`, with two inputs: `version` (optional, `X.Y.Z` or `vX.Y.Z`) and
`dry_run` (boolean).

**One release runs at a time.** The workflow takes a `release` concurrency group with
`cancel-in-progress: false`, so a second dispatch queues behind the first rather than racing it. Two
runs in flight together would each check their version against the same latest tag, both pass, and
then publish in whatever order they finished — a lower version landing last would take `latest` with
it. Nothing is ever cancelled either: a run killed after the tag push is the one state this pipeline
has to recover from, and it can ([Recovering a failed publish](#recovering-a-failed-publish)).

### Dependabot releases

A merge of a Dependabot pull request releases the next patch on its own, with no dispatch, when
everything since the last release is Dependabot's and at least one of its commits is a `fix(deps)`
(a crate update). The workflow also runs on every push to `main`: its `dependabot` job calls
gh-reusable-workflows' `dependabot-release` with `ecosystems: cargo`, which checks from the API
alone that every unreleased commit is Dependabot's own (committed by GitHub) or the merge of its
pull request, that the change only moves action pins and the versions of those ecosystems' files,
and that CI passed on the push. Then the release runs as a dispatch would, with that patch as an
explicit version. Anything else is a green no-op with a notice: a `chore(deps)` merge (actions,
pre-commit, and the Go modules, which no longer ship) ships nothing, and a human commit waiting to
be released leaves the release to a dispatch.

A push that merges a Dependabot pull request takes the same `release` group as a dispatch, so the
two never publish at once and a lower version never moves `latest` after a higher one. Every other
push runs in a group of its own and only skips the `dependabot` job. GitHub keeps one pending run
per group: a Dependabot merge that arrives while a release runs and a dispatch waits replaces that
dispatch, which shows as cancelled; dispatch it again.

### The jobs

The job order exists because **tags in this repository are immutable**. The "Immutable tags" ruleset
covers `~ALL` tags except `v[0-9]` and `v[1-9][0-9]`, blocks update, deletion and non-fast-forward,
and has no bypass actors, so the familiar "delete the tag on failure" cleanup step cannot work here
— it would fail every time. Everything that can fail without a tag therefore happens before the tag
exists, and everything after it is idempotent and publishes only what the signed manifest records.

| Job | Runner | Permissions | What it does |
| --- | --- | --- | --- |
| `dependabot` | ubuntu | read | On a push only: decides whether a Dependabot merge releases a patch. |
| `guard` | ubuntu | read | Refuses anything but `main`; resolves the version; writes the notes; checks the tag. |
| `ci-green` | ubuntu | `actions: read` | Requires `ci.yaml`'s `ci-result` green on the push of this commit. |
| `audit` | ubuntu | read | `make audit-deps`: cargo-deny's advisories check and govulncheck, now. |
| `build-linux` | ubuntu | read | `make rust-release-binaries`: both static Linux binaries. |
| `build-macos` | macOS (arm64) | read | `make release-darwin-binary`: the native macOS binary. |
| `release` | ubuntu, `release` environment | `contents: write`, OIDC, attestations | Everything else, in the order below. |

The builds run the dependencies' build scripts and procedural macros, so they run in jobs of their
own with the workflow's read-only token, outside the `release` environment, with no OIDC token and
no secret. The `release` job builds no Rust; it archives, packages, signs and publishes what they
built.

1. **Refuse anything but `main`.** `workflow_dispatch` lets the caller pick any branch, and the
   release job holds `contents: write`, an OIDC identity and the tap token — dispatched from a side
   branch it would tag that branch's tree and publish it. The `guard` job fails, rather than skips,
   when `github.ref` is not `refs/heads/main`, and every job but the read-only `audit` waits on it,
   so such a run is red and nothing is built or published. The ruleset cannot express this: tag
   protection stops a tag from *moving*, not from being created on the wrong commit. The second line
   of defence is the `release` environment — add a deployment branch rule limiting it to `main`, and
   required reviewers if a release should need a second pair of eyes.
2. **Require CI green, and audit again.** The release does not repeat what CI already proved. The
   `ci-green` job runs `require-ci-green` from
   [`leinardi/gh-composite-actions`](https://github.com/leinardi/gh-composite-actions): `ci.yaml`'s
   `ci-result` must have passed on the push of this exact commit to `main`, in that run's newest
   attempt, or the release fails without building anything. Only the time-sensitive check runs
   again: the `audit` job runs `make audit-deps` — `cargo deny check advisories` over every crate
   (the RustSec database `cargo audit` reads too, so it would add nothing) and, while the Go module
   remains, govulncheck — because advisories are published every day and the dependencies CI scanned
   may have one now. It needs nothing and nothing needs it, so it runs beside the builds; step 9
   waits for it. [What CI proves for a release](#what-ci-proves-for-a-release) lists what moved
   where.
3. **Resolve the version**, with gh-composite-actions' `release-version`. Only strict
   `vMAJOR.MINOR.PATCH` tags are releases, `^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$`
   (`RELEASE_TAG_REGEX` in the workflow is the same regex), with no leading zeros, no pre-release
   and no build metadata. An explicit input must match it. Otherwise the highest strict tag
   reachable from `HEAD` is the current version, and `svu next` is given that exact tag as
   `--tag.pattern`, never a glob (a glob such as `v[0-9]*.[0-9]*.[0-9]*` also matches
   `v1.2.3-rc.1`). svu is installed (`setup-svu`) only when the version is derived, so a version
   typed by hand releases even while GitHub's release downloads fail. With no strict tag reachable,
   a run with no version fails and asks for one. `svu` prints the current version unchanged, and
   exits 0, when nothing since that tag is a `feat`, a `fix` or a breaking change, so equality is
   the "nothing to bump" case and it fails with *"No feat/fix or breaking-change commit since
   `<tag>`, so there is nothing to bump. Re-run with an explicit version to force one."* — unless
   that tag is on `HEAD` itself, which is a re-run of a run that derived its version.

   The version must then be **higher than every version already released**, whether it was derived
   or typed. Tags here are immutable and the release is marked latest, so publishing a `v1.1.1`
   after `v1.2.0` would create a permanent lower tag and hand everyone following the "latest" link
   an older binary. The only version a run may reuse is the one it is recovering, and only while it
   is still the highest release: every release is published as latest and pushes its cask to the
   tap, so re-running an older version would hand both an older binary. `release-version` allows
   such a recovery, as the sibling repositories do; here a step right after it refuses one. A
   branch whose history does not contain the highest release — for example one tagged on a merge
   commit that was later rewritten — derives from an older base and so fails that check; the
   failure names the out-of-history tag, and an explicit version higher than it is the way out.

   **A recovery is exactly this version already sitting on `HEAD`** — not "`HEAD` carries some tag".
   The wider test would misread a release cut from a commit that is already tagged with the
   *previous* version, and would then read the catalog baseline from one release further back. Every
   tag lookup filters the full tag list through `RELEASE_TAG_REGEX` rather than taking the nearest
   tag, because `latest` is a separate pointer that the ruleset deliberately leaves mutable.

   The baseline for the notes is the previous release tag (`release-version`'s `previous`), read
   from `HEAD^` on a recovery, since the tag being released is on `HEAD` already and describing from
   there would compare the catalog against itself.
4. **Write the notes**, and apply the catalog version rule below. The previous release's catalog
   comes from [`scripts/previous-catalog.sh`](../scripts/previous-catalog.sh), which reads either
   path `models.yaml` has lived at and fails on a predecessor holding neither; only a first release,
   with no release tag at all, compares against the empty catalog. `relnotes` (`crates/catalog-gen`)
   writes the header, and [`scripts/release-notes.sh`](../scripts/release-notes.sh) adds the
   changelog and the footer.
5. **Check the tag.** If `refs/tags/<version>` already exists on the remote, the run continues only
   when it points at `HEAD` — a recovery. Pointing anywhere else is a hard failure, and so is a
   `git ls-remote` that fails: only an answer that names no such ref reads as absent. The stamps are
   read here too, from the commit: the full SHA, its date in UTC and its time in Unix seconds.
6. **Build**, in `build-linux` and `build-macos` at once, each uploading its binaries as a workflow
   artifact.
7. **Decide the mode.** The `release` job looks at what already exists for the version — the tag,
   a draft or published release, the signed manifest on it, the staged workflow artifact the
   manifest names — and [`scripts/release-mode.sh`](../scripts/release-mode.sh) turns that into
   *fresh*, *reuse* or *rebuild*, or stops the run. Only "not found" counts as absent; any other
   lookup error stops the run. Without a tag the mode is always *fresh*; the other two are recovery
   and described below.
8. **Assemble, sign and verify, with nothing published.** The tag is created locally (`git tag -a`).
   `make release-dist` writes the three archives, the four packages and `checksums.txt`; cosign
   signs `checksums.txt` keyless; then the run checks what it made as a user would — the signature
   against the pinned identity, every checksum, the listing of every archive and package. A build,
   packaging or signing error stops the run here, with no tag on the remote and nothing to clean up.
9. **Require the audit, then gate the tag.** `require-job-success` waits for this run's `audit` job
   and fails unless it passed in the current attempt. Then the highest released version is read
   again, from the **remote** this time: concurrency serializes this workflow, but a tag can arrive
   from outside it, and the check in step 3 ran several minutes of building ago. A version that is
   no longer the highest fails here, with nothing pushed. The `git ls-remote` is its own assignment
   under `set -e`, so a failed lookup stops the step instead of reading as "no tags". A dry run
   makes both checks, so it fails wherever a real run would.
10. **A dry run stops here**, having written the release notes and `checksums.txt` to the job
    summary and uploaded `dist/` and the notes as a workflow artifact. This is the review step: the
    version is resolved, the notes are rendered and everything is built and signed, without an
    attestation, a draft release, a tag, a cask commit or a Cloudsmith upload.
11. **Attest the provenance**, in the run that built the bytes and before the tag exists, over the
    archives, the packages and `checksums.txt`, and keep the attestation's bundle as
    `monmux_<version>.provenance.sigstore.json`. Attestations are keyed by digest, not by tag, so
    one over bytes whose tag push later fails is harmless.
12. **Write and sign the release manifest**
    ([`scripts/release-manifest.sh`](../scripts/release-manifest.sh)): the version, the commit, this
    run's ID and the name of the staged artifact, and the SHA-256 of every archive, every package
    and `checksums.txt` — refused unless `checksums.txt` covers exactly those artifacts and checks
    out. cosign signs it keyless, and the signature is verified at once.
13. **Stage, and store the manifest durably.** Everything — archives, packages, `checksums.txt` and
    its signature, the provenance bundle, the signed manifest — is uploaded as one workflow
    artifact, `release-<version>`, kept for 90 days. The manifest, its signature and the provenance
    bundle are then stored as assets of a **draft** GitHub release for the version: a draft creates
    no tag and does not expire. The manifest is read back and compared before the next step.
14. **`git push origin <version>`** — the point of no return. The checkout keeps no credentials
    (`persist-credentials: false`); the token reaches this one `git` command as a header.
15. **Publish the GitHub release**: the provenance bundle verified against every archive, package
    and `checksums.txt` (`gh attestation verify --bundle`); each artifact uploaded only when the
    release lacks it or holds other bytes, `checksums.txt` last; the bundle uploaded only when the
    release has none, and one already there kept if it verifies every artifact; then each published
    asset, the stored manifest and its signature included, compared with the staged file by SHA-256,
    and the release taken out of draft and marked latest, with the notes as its body. An asset that
    is already right is never replaced: `--clobber` deletes before it uploads, and a run killed
    between the two would leave the release without that file. The manifest and its signature are
    never uploaded after the tag push at all, since without them no recovery can proceed.

16. **Push the cask** to the tap, rendered with the macOS archive's SHA-256 from `checksums.txt`, in
    a `chore(cask): monmux <version>` commit — only when the cask changed.
17. **`cloudsmith push deb|rpm ... --republish`** for each package.

### Recovering a failed publish

Dispatch the workflow again with the **same version, given explicitly**, or re-run the failed run
with **"Re-run all jobs"** — never "Re-run failed jobs". Only the current attempt's `audit` counts:
"Re-run failed jobs" does not re-run a job that passed, and `require-job-success` never trusts an
earlier attempt's pass, so the release job would wait for an audit that is not coming and fail.

A failure **before the tag push** needs no recovery at all: nothing was published under the version,
and the next run is a fresh one. It replaces the draft release an earlier attempt may have left, and
its manifest: that manifest describes bytes no tag ever pointed at. An attestation the earlier
attempt made is harmless, for the same reason.

A failure **after the tag push** — the tag is on the remote, on this commit — is a recovery, and a
recovery publishes nothing that does not match the signed manifest:

1. It **requires the signed manifest** from the draft (or published) release, verifies its cosign
   signature against the release workflow's identity on `main`, and checks that it names this
   version and this commit. No manifest, or one that does not verify: the run stops and asks for a
   human, with nothing published.
2. If the **staged artifact** the manifest names still exists (in the original run, for 90 days) and
   every file in it matches the manifest, the run is a **reuse**: it publishes those original bytes
   with their original `checksums.txt` signature and the original run's provenance bundle, and
   attests nothing. `gh attestation verify` then names the original run as the builder. A staged
   artifact that does not match the manifest stops the run.
3. If the staged artifact is gone, the run is a **rebuild**: it archives and packages this run's
   binaries and publishes them **only if every artifact, and `checksums.txt`, has the hash the
   manifest records**. It signs that identical `checksums.txt` again and attests the rebuild with
   fresh provenance, because this run is the build invocation that made those bytes; signatures are
   not compared. A single differing byte stops the run.

Everything after the tag push is idempotent by construction, so whichever mode applies, the steps
that already succeeded succeed again:

- the tag check passes, because the tag points at `HEAD`, and the push step is skipped;
- an artifact the release already holds with the staged bytes is left alone, so a re-run deletes
  nothing that is already right (never the manifest, its signature or a valid provenance bundle);
  every published asset is compared with the staged one before the release leaves draft, and
  editing a published release into a published release changes nothing;
- the tap is pushed only when the rendered cask differs from the one there;
- `--republish` overwrites the same package version on Cloudsmith.

There is no cleanup step, and the tag is never deleted. That is the stronger promise, not the weaker
one: a version that was ever published never points anywhere else.

When the run stops and asks for a human — no manifest, a manifest that does not verify, a staged
artifact or a rebuild that does not match it, a published release without its tag, two releases
with one name — look at what exists before changing anything. If the release is wrong rather than
incomplete — the wrong commit, a bad build — the answer is a new version, not a moved tag.

### Rehearsing a release

Before the first release of a new pipeline, and after a change to it, rehearse it:

- **A stable dry run**: dispatch on `main` with `dry_run: true` and an explicit `version` (`1.0.0`).
  It resolves, builds, packages, signs and audits exactly as a real run, then stops before anything
  is attested, stored or tagged; the summary and the `dry-run-<version>` artifact are the review.
- **Interrupted publishes, in a throwaway fork** with a test tap and a test Cloudsmith repository.
  The fork sets the repository variables `HOMEBREW_TAP` (`owner/name` of its test tap),
  `CLOUDSMITH_REPOSITORY` (`namespace/repository`), `CLOUDSMITH_NAMESPACE` and
  `CLOUDSMITH_SERVICE_SLUG`, and the `HOMEBREW_TAP_TOKEN` secret; left unset, as in this repository,
  the first three default to the real tap and repository. Then: kill a run right after the tag push
  and re-run it (a *reuse*: identical bytes, and the provenance names the original run); kill one
  after the tag push and before `checksums.txt` is uploaded, delete its staged artifact and re-run
  (a *rebuild* that matches the manifest, its provenance naming the recovery run); and the same with
  the manifest assets deleted too (the recovery refuses).

## Versioning

Semantic versioning, derived from Conventional Commits by [`svu`](https://github.com/caarlos0/svu):
`feat` is a minor, `fix` is a patch, `!` or `BREAKING CHANGE:` is a major, and everything else
(`build`, `chore`, `ci`, `docs`, `perf`, `refactor`, `revert`, `style`, `test`) bumps nothing — so a
performance improvement, refactor or revert that users should receive is committed as a `fix` (or
`feat`). `svu` is a single binary that reads tags and commit messages and does nothing else.
gh-composite-actions' `setup-svu` installs it from its release archive, checked against a SHA-256
pinned in the action, so its version moves with the action's pin, which dependabot updates.

One project-specific rule sits on top: **any change to `internal/catalog/models.yaml` that adds or
moves a byte this binary can send to a monitor is at least a minor release, and is called out at the
top of the notes.** Somebody deciding whether to upgrade needs to know that the new version can send
something the old one could not.

"Can send" is wider than "is write-enabled", and deliberately so. An entry with
`write_enabled: false` is never matched and never written to by `monmux switch` — but the catalog's
unsafe operation ignores the flag, and that is exactly what `--unsafe-model` reaches, so recording a
model or an input puts a value in the binary that the previous one had no way to send at all.
Recording one is therefore a minor too. The practical consequence: a release that adds entries to
the catalog is never a patch, even when every one of them arrives disabled.

What does *not* count: losing something (a model removed, an input dropped, a model or identity no
longer write-enabled) and record-keeping (evidence, per-model notes, sources). None of those adds a
byte.

Generated commit notes cannot know any of this, so a small tool does: `relnotes`, a binary of
[`crates/catalog-gen`](../crates/catalog-gen). It takes the previous release's `models.yaml` (from
`scripts/previous-catalog.sh <previous-tag>`) and the current one, and prints the section that goes
at the top of the release notes. The sections that count as enabling come first — models newly
write-enabled, inputs newly enabled, values changed on an enabled input, identities added, models
and inputs newly recorded, values changed on a recorded input — then the ones that do not:
identities removed, models no longer write-enabled, inputs no longer recorded, models removed, and a
last section naming any entry whose evidence, notes or sources moved. That last one exists so that
"no catalog change" can only mean the file is identical, rather than meaning the bytes happen to
match. It also prints `enabled=true|false`, which is what the workflow acts on:

- derived version, patch bump, `enabled=true` → the workflow raises it to the next minor after the
  previous release (what `svu minor` prints) and prints a notice;
- explicit version, patch bump, `enabled=true` → the workflow fails and names the minor to pass. An
  explicit input is a choice; the rule outranks it.

When nothing changed, the header still says so — *"No catalog change: this release writes exactly
what `<previous>` wrote."* — because silence would be indistinguishable from a step that did not
run.

The commit-message changelog is grouped underneath by `scripts/release-notes.sh`, as goreleaser
grouped it: `feat(catalog)` and `fix(catalog)` first under **Catalog**, then **Features**, then
**Bug fixes**, then everything else, oldest first, each line the full SHA and the subject; `docs`,
`chore`, `ci`, `test`, `style` and merge commits are left out.

## What the workflows trust

**Every tool that touches a shipped byte is pinned to an exact version and archive digest**: the
Rust toolchain in `rust-toolchain.toml`, zig, cargo-zigbuild and the musl `rust-std` in the
Makefile, nfpm in `.mk/release.mk`. A recovery that rebuilds a tagged commit has to produce the
bytes its manifest records; a tool released in between could change them. A recovery runs the
workflow and the Makefile of the very commit it releases, so it gets the same pins. They are a
human's job to bump.

**Every action is pinned to a full commit SHA**, with the version in a trailing comment, in every
workflow. A tag is a mutable pointer: `@v7` resolves to whatever that tag points at on the day the
job runs, and an action that moves — or whose repository is compromised — would execute inside the
release job, which holds `contents: write`, an OIDC identity good for Cloudsmith, and the tap token.
A SHA cannot be moved. Dependabot updates the pins and rewrites the comment, so this costs nothing
to maintain. `govulncheck` is pinned as a version, `GOVULNCHECK_VERSION` in `.mk/audit-deps.mk`,
because dependabot cannot see a `go run` argument; cargo-deny comes from gh-composite-actions'
`setup-cargo-deny`, pinned with the action. Pinning a scanner does not pin what it knows about: both
fetch their advisory database at run time.

**The Go vulnerability scan runs on the toolchain `go.mod` names.** Both workflows call `setup-go`
with `go-version-file: go.mod` and then `govulncheck` directly, rather than using
`golang/govulncheck-action`. That action always forwards its own `go-version-input`, which defaults
to `stable`, and `setup-go` prefers it over `go-version-file` — so go.mod was ignored and the
standard-library half of the report described a binary nobody builds.

**Verification pins the signing identity, not just the repository.** The keyless cosign certificate
carries the workflow that produced it, so the documented command checks
`--certificate-identity
'https://github.com/leinardi/monmux/.github/workflows/release.yaml@refs/heads/main'` rather than a
regexp over the repository. An identity regexp matching any workflow in the repository would accept
a signature produced by any other workflow, which is a lower bar than it looks. The release itself
verifies the manifest, and its own `checksums.txt` signature, against that same identity. `gh
attestation verify` gets the same treatment through `--signer-workflow` plus `--source-ref
refs/heads/main`: the workflow path alone would still accept a run of that file from any branch,
which is the very thing the `guard` job exists to prevent.

**A recovery trusts the manifest, and the manifest only.** What it may publish is decided by a file
the original run signed before the tag existed, verified against the identity above, naming the
version and the commit. A staged artifact, a rebuild or anything already on the release counts only
when it matches that file byte for byte.

## CI

[`.github/workflows/ci.yaml`](../.github/workflows/ci.yaml) runs on every pull request, on pushes to
`main` and on dispatch. A pull request's runs share one concurrency group, so a newer push cancels
the older run; every other run gets a group of its own and is never cancelled or replaced, because
the release requires CI to have passed on the push of the exact commit it releases.

| Job | Runner | What it does |
| --- | --- | --- |
| `pre-commit-all` | ubuntu | Every pre-commit hook on every file, minus `go-test-repo-mod`, `audit-deps-go` and the cargo hooks, which `test`, `govulncheck` and `rust-linux` run; fails if a hook changed or created a file. |
| `scripts` | ubuntu | The shell tests of the licence-header script and of the release scripts (`previous-catalog.sh`, `release-tar.sh`, `release-manifest.sh`, `release-mode.sh`, `release-notes.sh`, `render-cask.sh`), in scratch repositories and directories. |
| `test` | ubuntu + macos | `make go-test` (`go test -race ./...`) on both, so each backend's build-tagged tests run. Defined in [`go-test.yaml`](../.github/workflows/go-test.yaml), which the Go cache warm-up runs too. |
| `cross` | ubuntu | `make go-build-cross`, `make go-vet-cross`, `make go-lint-cross`. |
| `lint-macos` | macos | `golangci-lint run ./...` natively, the only look at `internal/backend/m1ddc` under its tag. |
| `govulncheck` | ubuntu | `make audit-deps-go`: vulnerability scan of the Go module, test files included. |
| `release-config` | ubuntu | `goreleaser check`, until `.goreleaser.yaml` goes at the Rust cutover; the release no longer runs goreleaser. |
| `rust-linux` | ubuntu | The Rust workspace: fmt, clippy, the tests (the meta-tests included), the docs and `make rust-deny`. |
| `rust-macos` | macos | Clippy and the tests on Apple silicon, then `gmake release-darwin-binary`, the release's macOS build. |
| `release-dist` | ubuntu | The release's packaging path: `make rust-release-binaries` and `make release-dist` with the pinned zig, cargo-zigbuild and nfpm, then a release manifest written over the result and compared back. |
| `actionlint` | ubuntu, pull requests | Workflow linting, as inline review comments. |
| `pre-commit-hooks` | ubuntu, pull requests | The hook suite `make check` runs, minus the hooks with their own job and minus `go-test-repo-mod`. |
| `markdownlint` | ubuntu, pull requests | Markdown linting. |
| `shellcheck` | ubuntu, pull requests | Shell linting. |
| `yamllint` | ubuntu, pull requests | YAML linting. |
| `conventional-commits` | ubuntu, pull requests | Every commit message in the range, because the release version is derived from them. |
| `ci-result` | ubuntu | Needs every job above except the reviewdog annotation jobs, and fails unless each succeeded; `conventional-commits` may be skipped off pull requests. The one required check, and the job the release's `require-ci-green` reads. |

Four things there are deliberate:

- **`test` runs on both a Linux and a macOS runner.** Each backend sits behind a build tag, so a
  linter or a compiler running on one OS does not analyse the other's files at all, and three real
  findings in `internal/backend/m1ddc` sat unreported until the first `make check` was run on a Mac.
  The macOS runner needs no `m1ddc` installed, because the suite executes no external binary —
  [testing.md](testing.md).
- **The linter also runs natively on macOS**, rather than only through `make go-lint-cross`. The
  cross target narrows the gap but does not close it: it depends on `golangci-lint` being built with
  a Go no older than the toolchain, and aborts in `GOROOT` — reporting nothing about this repository
  — when it is not, which is a bad thing to have as the only line of defence. Both jobs read the
  linter version out of `.pre-commit-config.yaml`, so there is one source of truth and dependabot
  keeps it moving.
- **The pre-commit cache is warmed.**
  [`pre-commit-warmup.yaml`](../.github/workflows/pre-commit-warmup.yaml) refills
  `~/.cache/pre-commit` on every push to `main` that touches `.pre-commit-config.yaml`, under the
  key the reviewdog composite actions read. It matters more here than in the sibling repositories:
  the `golangci-lint` hook builds the linter from source on a cold cache.
- **Only `main` writes a cache.** A pull request can read the caches saved on `main`, and nothing a
  pull request saves is readable by `main` or by another pull request, so a save anywhere else
  would only spend the repository's cache quota. The Go module and build cache is saved by
  [`go-cache-warmup.yaml`](../.github/workflows/go-cache-warmup.yaml) alone: it runs
  `go-test.yaml` on both OSes on every push to `main` that touches Go code, `go.mod`, `go.sum`,
  `models.yaml`, test data or the build files (and weekly, so GitHub does not evict the entry), and
  saves one entry per OS keyed by commit, then prunes all but the newest two of each with
  gh-composite-actions' `prune-caches`. Every CI Go job sets `setup-go` up with `cache: false` and
  restores that entry, never saving; the keys fall back from the exact `go.sum` to the Go version to
  the OS, so a dependency bump still starts warm. The native macOS lint's own `golangci-lint`
  cache is saved on `main` only. The release restores and saves nothing: it builds from a clean
  cache.

The `pre-commit-hooks` job sets Go up before the composite action, because `go-generate-catalog` and
the `golangci-lint` hooks need a toolchain matching `go.mod` and the action installs only
`pre-commit`. `go-generate-catalog` is in that job on purpose: a pull request that edits
`models.yaml` without regenerating what is built from it gets the diff posted as a review comment.

## What CI proves for a release

The release does not repeat CI's suites. It requires CI green on the exact commit instead
(`require-ci-green`: the newest run of `ci.yaml` for the push of that SHA to `main`, its newest
attempt, exactly one `ci-result` job concluded success), and keeps only the check whose answer
changes with the calendar.

| Check | CI (`ci-result` needs it) | Release |
| --- | --- | --- |
| Rust fmt, clippy, tests, docs, cargo-deny | `rust-linux` | never runs here; covered by `ci-green` |
| Rust clippy and tests on macOS | `rust-macos` | never runs here; covered by `ci-green` |
| The macOS release build (`release-darwin-binary`) | `rust-macos` | runs: `build-macos`, the only build of the shipped binary |
| The Linux release build, archives, packages, checksums, manifest | `release-dist` | runs: `build-linux` and `release`, the only build of the shipped artifacts |
| The release scripts' tests | `scripts` | never runs here; covered by `ci-green` |
| `make go-test` with `-race`, Linux and macOS | `test` | never runs here; covered by `ci-green` |
| `make go-build-cross`, `go-vet-cross`, `go-lint-cross` | `cross` | never runs here; covered by `ci-green` |
| Native macOS Go lint | `lint-macos` | never runs here; covered by `ci-green` |
| Every pre-commit hook on every file | `pre-commit-all` | never runs here; covered by `ci-green` |
| `goreleaser check` | `release-config` | no longer relevant: the release runs no goreleaser |
| Advisories: cargo-deny's and govulncheck (`make audit-deps`) | `rust-linux` (`rust-deny`), `govulncheck` | still runs: `audit`, in parallel with the build, required before anything is attested or tagged |
| Sign, attest, manifest, publish | not run | runs: the only signing and publishing |

What that relies on: the commit is the same (the gate compares the run's `head_sha` with the
release's), the toolchain is the same (`rust-toolchain.toml` and the Makefile's pins are read from
that commit by both), and the make targets are the same (`release-dist` runs the targets the release
runs, with a fixed version and without signing). CI builds no artifact the release ships: the
shipped binaries, archives, packages and signatures are produced only by the release, and
`release-dist` is CI's proof that the path producing them works.

## Before the first release

Setup that is done by hand, once, in this order.

1. **Cloudsmith.** Create the repository `monmux` under `leinardi` and mark it Open-Source (no
   pre-approval; 50 GB storage and 200 GB of monthly traffic; attribution in the README is the
   condition). Note the repository's GPG key fingerprint for the README's apt and rpm instructions.
   Create a service account with write access to `monmux` and note its slug. Under Settings →
   Authentication → OpenID Connect, add a provider with URL
   `https://token.actions.githubusercontent.com`, bound to that service account. "Required OpenID
   Token Claims" is a flat JSON object, and every claim in it must match for a token to be accepted:

   ```json
   {
     "repository": "leinardi/monmux",
     "repository_owner": "leinardi",
     "job_workflow_ref": "leinardi/monmux/.github/workflows/release.yaml@refs/heads/main"
   }
   ```

   At least one claim is effectively mandatory: the keys that verify GitHub's tokens are shared
   across every GitHub organization, so a provider with no claim would trust any workflow anywhere
   that knows the service slug. `job_workflow_ref` pins it to this one workflow file on `main`,
   which is why renaming the file, or dispatching a release from another branch, breaks
   authentication — deliberately. Store the slug as the repository **variable**
   `CLOUDSMITH_SERVICE_SLUG`. No API key is stored in GitHub.

   The workspace slug has to be `leinardi`: it is the default namespace of the workflow's
   `CLOUDSMITH_REPOSITORY` and `oidc-namespace`, and the one in every
   `dl.cloudsmith.io/public/leinardi/monmux/...` URL the README prints. A rehearsal fork overrides
   both with repository variables ([Rehearsing a release](#rehearsing-a-release)).
2. **The tap.** Create the public repository `leinardi/homebrew-tap` with a `Casks/` directory and a
   README; the release pushes into it but will not create it. Users tap it as `leinardi/tap`.
3. **The one long-lived secret.** A fine-grained PAT, resource owner `leinardi`, repository access
   limited to `homebrew-tap`, permission Contents: read and write. Store it as the repository secret
   `HOMEBREW_TAP_TOKEN`. GitHub caps fine-grained PATs at one year, so set a reminder for its
   expiry. If rotating it becomes a nuisance, the alternative is a GitHub App installed on the tap
   and minted per run with `actions/create-github-app-token`.
4. **The `release` environment.** It is created on the first release run with no protection rules,
   which by itself changes nothing. Add a deployment branch rule limiting it to `main`, as a
   server-side second line of defence behind the `guard` job, and required reviewers if a release
   should wait for a human.
5. **Rulesets.** Leave "Immutable tags" exactly as it is; the release job is written for it. The
   rulesets are managed as code in
   [`leinardi/gh-leinardi-iac`](https://github.com/leinardi/gh-leinardi-iac), in the `repo_monmux`
   module of `stacks/github-repos/repos.tf`, never by hand: a change is a pull request there. The
   one required check is to be `ci-result`, set there as
   `default_branch_required_checks = ["ci-result"]`; it is not set yet. Until it is, nothing stops a
   merge on a red CI, though the release still refuses a commit whose CI did not pass. It needs
   every gating job of `ci.yaml`, so a new job becomes required by joining its `needs`, not the
   ruleset; GitHub counts a skipped required job as passing, which is why the jobs themselves are
   not listed. Once the ruleset is applied, open one pull request and confirm the check reports
   under exactly the name `ci-result`: a required check that never reports blocks every merge.
6. **Labels.** `catalog`, for monitor reports and catalog pull requests; confirm `dependencies` and
   `ci` exist for dependabot.
7. **The release itself.** Record the hardware checklist in [testing.md](testing.md) for every model
   the release enables, then dispatch with `dry_run: true` and the version given explicitly, and
   read the summary. Then dispatch for real with the same explicit version.
