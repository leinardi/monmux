#!/usr/bin/env bash
#
# Copyright 2026 Roberto Leinardi.
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     https://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#
# Tests for scripts/release-notes.sh, run against scratch repositories: the grouping, the order,
# what is left out, the range, and the footer.
#
# A shell test rather than a Rust one: monmux's tests never start a process
# (docs/internal/rust-port.md, "The no-exec guard"). It never runs monmux, ddcutil or m1ddc.
#
# Usage: bash scripts/release-notes.test.sh

set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release-notes.sh"

# shellcheck source=scripts/lib/scratch-git.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/scratch-git.sh"

# history creates a scratch repository with a v0.1.0 commit and then one empty commit per subject
# given, and prints its path. Its header.md is the catalog section.
history() {
	local dir subject
	dir="$(scratch_repo)"
	scratch_git "${dir}" commit -q --allow-empty -m "feat(cli): before the previous release"
	scratch_git "${dir}" tag v0.1.0
	for subject in "$@"; do
		scratch_git "${dir}" commit -q --allow-empty -m "${subject}"
	done
	printf '## Catalog\n\nNothing changed.\n' >"${SCRATCH_ROOT}/header-${dir##*.}.md"
	printf '%s\n' "${dir}"
}

# notes runs the script inside dir and records its status and output.
notes() {
	local dir="$1"
	shift
	STATUS=0
	OUTPUT="$(cd "${dir}" && bash "${SCRIPT}" --header "${SCRATCH_ROOT}/header-${dir##*.}.md" "$@" 2>&1)" || STATUS=$?
}

sha_of() {
	scratch_git "$1" log --format=%H --grep="^$2\$" -n1
}

test_commits_are_grouped_in_order() {
	local dir
	dir="$(history "fix(ddcutil): first fix" "feat(catalog): enable an input" "feat(cli): a feature" \
		"fix(catalog)!: change a value" "refactor(app): tidy" "fix(ddcutil): second fix" "perf(edid): faster")"
	notes "${dir}" --tag v0.2.0 --previous v0.1.0
	expect_status 0

	local want
	want="### Catalog
* $(sha_of "${dir}" "feat(catalog): enable an input") feat(catalog): enable an input
* $(sha_of "${dir}" "fix(catalog)!: change a value") fix(catalog)!: change a value
### Features
* $(sha_of "${dir}" "feat(cli): a feature") feat(cli): a feature
### Bug fixes
* $(sha_of "${dir}" "fix(ddcutil): first fix") fix(ddcutil): first fix
* $(sha_of "${dir}" "fix(ddcutil): second fix") fix(ddcutil): second fix
### Other changes
* $(sha_of "${dir}" "refactor(app): tidy") refactor(app): tidy
* $(sha_of "${dir}" "perf(edid): faster") perf(edid): faster"
	expect_output "## Changelog
${want}

## Install"
}

test_the_header_comes_first() {
	local dir
	dir="$(history "fix(cli): a fix")"
	notes "${dir}" --tag v0.1.1 --previous v0.1.0
	expect_status 0
	if [[ ${OUTPUT} != "## Catalog"$'\n\n'"Nothing changed."$'\n\n'"## Changelog"* ]]; then
		fail "the notes do not start with the header and then the changelog"
	fi
}

test_excluded_subjects_and_merges_are_left_out() {
	local dir
	dir="$(history "docs(readme): words" "chore(deps): bump" "ci(release): steps" "test(edid): cases" \
		"style(cli): spaces" "Merge pull request #1 from someone/branch" "Merge branch 'main' into rust" \
		"fix(cli): kept")"
	notes "${dir}" --tag v0.1.1 --previous v0.1.0
	expect_status 0
	expect_output "fix(cli): kept"
	local gone
	for gone in docs chore "ci(release)" "test(edid)" style "Merge pull request" "Merge branch" "### Other changes"; do
		expect_no_output "${gone}"
	done
}

test_the_range_starts_after_the_previous_release() {
	local dir
	dir="$(history "fix(cli): after")"
	notes "${dir}" --tag v0.1.1 --previous v0.1.0
	expect_status 0
	expect_no_output "before the previous release"
}

test_the_first_release_lists_all_history() {
	local dir
	dir="$(history "fix(cli): after")"
	notes "${dir}" --tag v0.1.0 --previous ""
	expect_status 0
	expect_output "feat(cli): before the previous release"
	expect_output "fix(cli): after"
}

test_the_footer_names_the_version_and_the_repository() {
	local dir
	dir="$(history "fix(cli): a fix")"
	notes "${dir}" --tag v1.2.3 --previous v0.1.0 --repository someone/monmux-rehearsal
	expect_status 0
	expect_output "gh attestation verify monmux_1.2.3_linux_amd64.tar.gz"
	expect_output "--repo someone/monmux-rehearsal"
	expect_output "https://github.com/someone/monmux-rehearsal/.github/workflows/release.yaml@refs/heads/main"
	expect_output "release-manifest.json.sigstore.json"
}

test_an_unknown_previous_tag_fails() {
	local dir
	dir="$(history "fix(cli): a fix")"
	notes "${dir}" --tag v0.1.1 --previous v0.0.9
	expect_status 1
	expect_output "names no commit"
}

test_bad_arguments_are_refused() {
	local dir
	dir="$(history "fix(cli): a fix")"
	notes "${dir}" --tag 0.1.1 --previous v0.1.0
	expect_status 1
	expect_output "--tag must be vX.Y.Z"
	notes "${dir}" --tag v0.1.1 --previous v0.1.0-rc.1
	expect_status 1
	expect_output "--previous must be vX.Y.Z or empty"
	notes "${dir}" --tag v0.1.1
	expect_status 1
	expect_output "--previous is required"
}

run_tests "$@"
