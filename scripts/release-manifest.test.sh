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
# Tests for scripts/release-manifest.sh: a manifest written over a staged directory verifies and
# compares clean against it, and every way a directory or a manifest can differ is refused.
#
# A shell test rather than a Rust one: monmux's tests never start a process
# (docs/internal/rust-port.md, "The no-exec guard"), and this script is jq and sha256sum. It never
# runs monmux, ddcutil or m1ddc.
#
# Usage: bash scripts/release-manifest.test.sh

set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release-manifest.sh"

# shellcheck source=scripts/lib/scratch-git.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/scratch-git.sh"

COMMIT=0123456789abcdef0123456789abcdef01234567

# staged creates a directory shaped like the release's dist/ (two archives, a deb, an rpm and
# checksums.txt over them) and prints its path.
staged() {
	local dir name
	dir="$(mktemp -d "${SCRATCH_ROOT}/dist.XXXXXX")"
	for name in monmux_1.0.0_linux_amd64.tar.gz monmux_1.0.0_darwin_arm64.tar.gz \
		monmux_1.0.0_amd64.deb monmux-1.0.0-1.x86_64.rpm; do
		printf 'bytes of %s\n' "${name}" >"${dir}/${name}"
	done
	(cd "${dir}" && sha256sum -- *.tar.gz *.deb *.rpm | LC_ALL=C sort -k2 >checksums.txt)
	printf '%s\n' "${dir}"
}

# manifest writes the manifest of dir to dir/release-manifest.json.
manifest() {
	bash "${SCRIPT}" write --version 1.0.0 --commit "${COMMIT}" --run-id 42 --artifact release-v1.0.0 "$1" \
		>"$1/release-manifest.json"
}

check() {
	STATUS=0
	OUTPUT="$(bash "${SCRIPT}" "$@" 2>&1)" || STATUS=$?
}

test_written_manifest_records_every_artifact() {
	local dir
	dir="$(staged)"
	manifest "${dir}"

	OUTPUT="$(jq -c '[.schemaVersion, .project, .version, .tag, .commit, .run, [.artifacts[].name]]' "${dir}/release-manifest.json")"
	local want='[1,"monmux","1.0.0","v1.0.0","'"${COMMIT}"'",{"id":"42","artifact":"release-v1.0.0"},'
	want+='["checksums.txt","monmux-1.0.0-1.x86_64.rpm","monmux_1.0.0_amd64.deb","monmux_1.0.0_darwin_arm64.tar.gz","monmux_1.0.0_linux_amd64.tar.gz"]]'
	if [[ ${OUTPUT} != "${want}" ]]; then
		fail "unexpected manifest"
	fi
	OUTPUT="$(jq -r '.artifacts[] | select(.name == "checksums.txt") | .sha256' "${dir}/release-manifest.json")"
	if [[ ${OUTPUT} != "$(sha256sum <"${dir}/checksums.txt" | cut -d' ' -f1)" ]]; then
		fail "checksums.txt's hash is not recorded"
	fi
}

test_the_same_directory_writes_the_same_manifest() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	bash "${SCRIPT}" write --version 1.0.0 --commit "${COMMIT}" --run-id 42 --artifact release-v1.0.0 "${dir}" >"${SCRATCH_ROOT}/again.json"
	if ! cmp -s "${dir}/release-manifest.json" "${SCRATCH_ROOT}/again.json"; then
		fail "two writes differ"
	fi
}

test_verify_accepts_its_version_and_commit() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	check verify --version 1.0.0 --commit "${COMMIT}" "${dir}/release-manifest.json"
	expect_status 0
	expect_output "is 1.0.0 at ${COMMIT}"
}

test_verify_refuses_another_version() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	check verify --version 1.0.1 --commit "${COMMIT}" "${dir}/release-manifest.json"
	expect_status 1
	expect_output "is for 1.0.0, not 1.0.1"
}

test_verify_refuses_another_commit() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	check verify --version 1.0.0 --commit "${COMMIT//0/f}" "${dir}/release-manifest.json"
	expect_status 1
	expect_output "is for commit ${COMMIT}"
}

test_verify_refuses_a_malformed_manifest() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	local edit
	for edit in '.schemaVersion = 2' '.tag = "v9.9.9"' '.artifacts[0].sha256 = "x"' \
		'.artifacts[0].name = "../escape"' '.artifacts += [.artifacts[0]]' \
		'.artifacts |= map(select(.name != "checksums.txt"))' 'del(.run.artifact)'; do
		jq "${edit}" "${dir}/release-manifest.json" >"${dir}/broken.json"
		check verify --version 1.0.0 --commit "${COMMIT}" "${dir}/broken.json"
		if [[ ${STATUS} != 1 || ${OUTPUT} != *"not a well-formed release manifest"* ]]; then
			fail "accepted a manifest edited with ${edit}"
		fi
	done
	printf 'not json\n' >"${dir}/broken.json"
	check verify --version 1.0.0 --commit "${COMMIT}" "${dir}/broken.json"
	expect_status 1
}

test_compare_accepts_the_same_bytes_elsewhere() {
	local dir copy
	dir="$(staged)"
	manifest "${dir}"
	copy="$(mktemp -d "${SCRATCH_ROOT}/copy.XXXXXX")"
	cp "${dir}"/*.tar.gz "${dir}"/*.deb "${dir}"/*.rpm "${dir}/checksums.txt" "${copy}/"
	# Files that are not artifacts do not count: the signatures and bundles live beside them.
	printf 'sig\n' >"${copy}/checksums.txt.sigstore.json"
	check compare "${dir}/release-manifest.json" "${copy}"
	expect_status 0
	expect_output "match     monmux_1.0.0_darwin_arm64.tar.gz"
	expect_output "match     checksums.txt"
}

test_compare_refuses_a_differing_artifact() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	printf 'rebuilt differently\n' >"${dir}/monmux_1.0.0_amd64.deb"
	check compare "${dir}/release-manifest.json" "${dir}"
	expect_status 1
	expect_output "differs   monmux_1.0.0_amd64.deb"
	expect_output "does not hold exactly the artifacts"
}

test_compare_refuses_a_missing_artifact() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	rm "${dir}/checksums.txt"
	check compare "${dir}/release-manifest.json" "${dir}"
	expect_status 1
	expect_output "missing   checksums.txt"
}

test_compare_refuses_an_unrecorded_artifact() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	printf 'extra\n' >"${dir}/monmux_1.0.0_linux_riscv64.tar.gz"
	check compare "${dir}/release-manifest.json" "${dir}"
	expect_status 1
	expect_output "unrecorded monmux_1.0.0_linux_riscv64.tar.gz"
}

test_write_refuses_checksums_that_miss_an_artifact() {
	local dir
	dir="$(staged)"
	printf 'late\n' >"${dir}/monmux_1.0.0_arm64.deb"
	check write --version 1.0.0 --commit "${COMMIT}" --run-id 42 --artifact a "${dir}"
	expect_status 1
	expect_output "does not cover exactly"
}

test_write_refuses_checksums_that_disagree() {
	local dir
	dir="$(staged)"
	printf 'changed after checksumming\n' >"${dir}/monmux_1.0.0_amd64.deb"
	check write --version 1.0.0 --commit "${COMMIT}" --run-id 42 --artifact a "${dir}"
	expect_status 1
	expect_output "does not match the artifacts"
}

test_write_refuses_a_bad_version_or_commit() {
	local dir
	dir="$(staged)"
	check write --version v1.0.0 --commit "${COMMIT}" --run-id 42 --artifact a "${dir}"
	expect_status 1
	expect_output "--version must be X.Y.Z"
	check write --version 1.0.0 --commit abc123 --run-id 42 --artifact a "${dir}"
	expect_status 1
	expect_output "--commit must be a full commit SHA"
}

test_field_prints_the_run_and_the_artifact() {
	local dir
	dir="$(staged)"
	manifest "${dir}"
	check field "${dir}/release-manifest.json" run-id
	expect_status 0
	[[ ${OUTPUT} == 42 ]] || fail "run-id is not 42"
	check field "${dir}/release-manifest.json" artifact
	[[ ${OUTPUT} == release-v1.0.0 ]] || fail "artifact is not release-v1.0.0"
}

test_no_command_is_refused() {
	check
	expect_status 2
	expect_output "Usage:"
}

run_tests "$@"
