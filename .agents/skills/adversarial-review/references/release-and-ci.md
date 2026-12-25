# Release and CI changes

Read this when a change touches a workflow, `.github/ci-changes.rules`, the Makefile or `.mk/`,
`packaging/`, a script, the toolchain, `relnotes` or `docs/release.md`. The authority is
`docs/release.md`; `AGENTS.md` (*CI and release*) has the short form.

- **The release pipeline.** `docs/release.md` is the list of guarantees: `require-ci-green`, the
  fresh audit required before the tag, builds in read-only jobs, provenance and a signed
  `release-manifest.json` before the tag push, a recovery that publishes only bytes the manifest
  records, reproducible archives, the catalog-never-a-patch rule. A change that moves an attestation
  or a signature after the tag push, lets a recovery publish an unrecorded byte, or adds a step that
  runs monmux is critical.
- **What the release trusts CI for.** The release runs none of CI's suites again, so a check it relies
  on that leaves `ci-result`'s `needs` or `jobs` is a check nobody makes any more.
- **CI skips only the audit.** gh-composite-actions' `ci-changes` decides it from the base's
  `.github/ci-changes.rules` and fails closed; `ci-result` accepts the skip only on an explicit,
  lowercase `deps=false`. A skip of any other gating job for what a change touches, a condition that
  skips on a missing decision, an input of `make audit-deps` under a `none` rule, or an advisories
  check in another job of `ci.yaml` is a finding.
- **Only `main` writes a cache.** A `save-if` for another ref, or a second writer of the pre-commit
  cache beside `pre-commit-warmup.yaml`, is a finding; so is a release that restores one.
- **The cask commit** pushed to `leinardi/homebrew-tap` (`chore(cask): monmux <tag>`) stays
  conventional and scoped: the tap's history is checked the same way.
