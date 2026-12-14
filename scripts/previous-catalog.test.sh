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
# Tests for scripts/previous-catalog.sh, run against scratch repositories.
#
# A shell test rather than a Rust one: monmux's tests never start a process
# (docs/internal/rust-port.md, "The no-exec guard"), and this script is git and bash. It never runs
# monmux, ddcutil or m1ddc.
#
# Usage: bash scripts/previous-catalog.test.sh

set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/previous-catalog.sh"

# shellcheck source=scripts/lib/scratch-git.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/scratch-git.sh"

# commit_files creates a scratch repository with one commit holding each given path, whose content
# names the path, tags it v0.1.0, and prints the repository's path.
commit_files() {
	local dir path
	dir="$(scratch_repo)"

	printf 'readme\n' >"${dir}/README.md"
	for path in "$@"; do
		mkdir -p "${dir}/$(dirname "${path}")"
		printf 'models: [] # from %s\n' "${path}" >"${dir}/${path}"
	done

	scratch_git "${dir}" add -A
	scratch_git "${dir}" commit -q -m "test(scratch): seed"
	scratch_git "${dir}" tag v0.1.0

	printf '%s\n' "${dir}"
}

# check runs the script inside dir and records its exit status and output (stdout and stderr).
check() {
	local dir="$1"
	shift

	STATUS=0
	OUTPUT="$(cd "${dir}" && bash "${SCRIPT}" "$@" 2>&1)" || STATUS=$?
}

test_new_path() {
	check "$(commit_files catalog/models.yaml)" v0.1.0
	expect_status 0
	expect_output "models: [] # from catalog/models.yaml"
}

test_old_path() {
	check "$(commit_files internal/catalog/models.yaml)" v0.1.0
	expect_status 0
	expect_output "models: [] # from internal/catalog/models.yaml"
}

test_both_paths_the_new_one_wins() {
	check "$(commit_files internal/catalog/models.yaml catalog/models.yaml)" v0.1.0
	expect_status 0
	expect_output "models: [] # from catalog/models.yaml"
	expect_no_output "internal/catalog/models.yaml"
}

test_first_release_without_release_tags_is_the_empty_catalog() {
	local dir
	dir="$(commit_files catalog/models.yaml)"
	scratch_git "${dir}" tag -d v0.1.0 >/dev/null
	scratch_git "${dir}" tag not-a-release

	check "${dir}" --first-release
	expect_status 0
	if [[ -n ${OUTPUT} ]]; then
		fail "printed something for the first release"
	fi
}

test_first_release_with_a_release_tag_fails() {
	check "$(commit_files catalog/models.yaml)" --first-release
	expect_status 1
	expect_output "release tags exist (v0.1.0)"
}

# A tag with a leading zero is not a release tag to the release workflow (RELEASE_TAG_REGEX), so it
# does not stop the first release either.
test_first_release_with_only_a_leading_zero_tag_is_the_empty_catalog() {
	local dir
	dir="$(commit_files catalog/models.yaml)"
	scratch_git "${dir}" tag -d v0.1.0 >/dev/null
	scratch_git "${dir}" tag v01.2.3

	check "${dir}" --first-release
	expect_status 0
	if [[ -n ${OUTPUT} ]]; then
		fail "printed something for the first release"
	fi
}

test_first_release_with_a_strict_tag_beside_a_leading_zero_one_fails() {
	local dir
	dir="$(commit_files catalog/models.yaml)"
	scratch_git "${dir}" tag -d v0.1.0 >/dev/null
	scratch_git "${dir}" tag v01.2.3
	scratch_git "${dir}" tag v1.2.3

	check "${dir}" --first-release
	expect_status 1
	expect_output "release tags exist (v1.2.3)"
}

test_no_tag_is_refused() {
	check "$(commit_files catalog/models.yaml)"
	expect_status 2
	expect_output "Usage:"
}

test_an_empty_tag_is_refused() {
	check "$(commit_files catalog/models.yaml)" ""
	expect_status 2
	expect_output "Usage:"
}

test_runs_from_a_subdirectory() {
	local dir
	dir="$(commit_files catalog/models.yaml)"
	mkdir -p "${dir}/catalog"

	check "${dir}/catalog" v0.1.0
	expect_status 0
	expect_output "models: [] # from catalog/models.yaml"
}

test_a_tag_with_neither_path_fails() {
	check "$(commit_files README.md)" v0.1.0
	expect_status 1
	expect_output "holds neither"
}

test_an_unknown_tag_fails() {
	check "$(commit_files catalog/models.yaml)" v9.9.9
	expect_status 1
	expect_output "names no commit"
}

test_a_file_named_like_the_catalog_elsewhere_does_not_count() {
	check "$(commit_files docs/catalog/models.yaml)" v0.1.0
	expect_status 1
	expect_output "holds neither"
}

run_tests "$@"
