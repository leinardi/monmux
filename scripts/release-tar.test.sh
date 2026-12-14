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
# Tests for scripts/release-tar.sh: the same inputs give the same bytes whatever the files' mtimes,
# modes and argument order, and the archive holds what it was given and nothing else.
#
# A shell test rather than a Rust one: monmux's tests never start a process
# (docs/internal/rust-port.md, "The no-exec guard"), and this script is tar and gzip. It never runs
# monmux, ddcutil or m1ddc.
#
# Usage: bash scripts/release-tar.test.sh

set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release-tar.sh"

# shellcheck source=scripts/lib/scratch-git.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/scratch-git.sh"

# inputs creates a directory with an executable "bin" and a plain "doc", and prints its path.
inputs() {
	local dir
	dir="$(mktemp -d "${SCRATCH_ROOT}/in.XXXXXX")"
	printf 'binary\n' >"${dir}/bin"
	printf 'licence\n' >"${dir}/doc"
	chmod 0700 "${dir}/bin"
	chmod 0600 "${dir}/doc"
	printf '%s\n' "${dir}"
}

# check runs the script and records its exit status and output (stdout and stderr).
check() {
	STATUS=0
	OUTPUT="$(bash "${SCRIPT}" "$@" 2>&1)" || STATUS=$?
}

test_same_inputs_give_the_same_bytes() {
	local a b
	a="$(inputs)"
	b="$(inputs)"
	touch -d '2001-02-03 04:05:06' "${b}/bin" "${b}/doc"
	chmod 0755 "${b}/bin"
	chmod 0664 "${b}/doc"

	SOURCE_DATE_EPOCH=1700000000 check "${a}/out.tar.gz" "monmux=${a}/bin" "LICENSE=${a}/doc"
	expect_status 0
	(umask 0002 && SOURCE_DATE_EPOCH=1700000000 bash "${SCRIPT}" "${b}/out.tar.gz" "LICENSE=${b}/doc" "monmux=${b}/bin")

	if ! cmp -s "${a}/out.tar.gz" "${b}/out.tar.gz"; then
		OUTPUT="$(sha256sum "${a}/out.tar.gz" "${b}/out.tar.gz")"
		fail "the two archives differ"
	fi
}

test_another_epoch_gives_other_bytes() {
	local a
	a="$(inputs)"
	SOURCE_DATE_EPOCH=1700000000 bash "${SCRIPT}" "${a}/one.tar.gz" "monmux=${a}/bin"
	SOURCE_DATE_EPOCH=1700000001 bash "${SCRIPT}" "${a}/two.tar.gz" "monmux=${a}/bin"
	if cmp -s "${a}/one.tar.gz" "${a}/two.tar.gz"; then
		fail "the epoch does not reach the archive"
	fi
}

test_the_listing_is_sorted_rooted_and_owned_by_root() {
	local a
	a="$(inputs)"
	SOURCE_DATE_EPOCH=1700000000 check "${a}/out.tar.gz" "monmux=${a}/bin" "LICENSE=${a}/doc" "README.md=${a}/doc"
	expect_status 0

	STATUS=0
	OUTPUT="$(TZ=UTC tar --numeric-owner -tvzf "${a}/out.tar.gz")"
	expect_output "-rw-r--r-- 0/0               8 2023-11-14 22:13 LICENSE"
	expect_output "-rw-r--r-- 0/0               8 2023-11-14 22:13 README.md"
	expect_output "-rwxr-xr-x 0/0               7 2023-11-14 22:13 monmux"

	OUTPUT="$(tar -tzf "${a}/out.tar.gz" | paste -sd ' ' -)"
	if [[ ${OUTPUT} != "LICENSE README.md monmux" ]]; then
		fail "entries are not exactly LICENSE README.md monmux, in that order"
	fi
}

test_gzip_carries_no_name_and_no_timestamp() {
	local a
	a="$(inputs)"
	SOURCE_DATE_EPOCH=1700000000 bash "${SCRIPT}" "${a}/out.tar.gz" "monmux=${a}/bin"
	# Bytes 4 to 7 of a gzip header are the mtime; FNAME is bit 3 of the flags at byte 3.
	OUTPUT="$(od -An -tx1 -j3 -N5 "${a}/out.tar.gz" | tr -d ' \n')"
	if [[ ${OUTPUT} != "0000000000" ]]; then
		fail "the gzip header has a name flag or a timestamp"
	fi
}

test_a_missing_epoch_is_refused() {
	local a
	a="$(inputs)"
	STATUS=0
	OUTPUT="$(env -u SOURCE_DATE_EPOCH bash "${SCRIPT}" "${a}/out.tar.gz" "monmux=${a}/bin" 2>&1)" || STATUS=$?
	expect_status 2
	expect_output "SOURCE_DATE_EPOCH must be Unix seconds"
	if [[ -e "${a}/out.tar.gz" ]]; then
		fail "an archive was written"
	fi
}

test_a_name_with_a_slash_is_refused() {
	local a
	a="$(inputs)"
	SOURCE_DATE_EPOCH=1 check "${a}/out.tar.gz" "bin/monmux=${a}/bin"
	expect_status 2
	expect_output "plain file name"
}

test_a_name_given_twice_is_refused() {
	local a
	a="$(inputs)"
	SOURCE_DATE_EPOCH=1 check "${a}/out.tar.gz" "monmux=${a}/bin" "monmux=${a}/doc"
	expect_status 2
	expect_output "given twice"
}

test_a_missing_file_fails_and_writes_nothing() {
	local a
	a="$(inputs)"
	SOURCE_DATE_EPOCH=1 check "${a}/out.tar.gz" "monmux=${a}/absent"
	expect_status 1
	expect_output "is not a file"
	if [[ -e "${a}/out.tar.gz" ]]; then
		fail "an archive was written"
	fi
}

test_no_file_is_refused() {
	SOURCE_DATE_EPOCH=1 check "${SCRATCH_ROOT}/out.tar.gz"
	expect_status 2
	expect_output "Usage:"
}

run_tests "$@"
