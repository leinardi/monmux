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
# Tests for scripts/render-cask.sh: the rendered cask is byte for byte the reviewed one in
# scripts/testdata/render-cask/monmux.rb, and every bad argument is refused before anything is
# printed.
#
# A shell test rather than a Rust one: monmux's tests never start a process
# (docs/internal/rust-port.md, "The no-exec guard"). It never runs monmux, ddcutil, m1ddc or brew.
#
# Usage: bash scripts/render-cask.test.sh

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRIPT="${HERE}/render-cask.sh"
GOLDEN="${HERE}/testdata/render-cask/monmux.rb"
SHA=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef

# shellcheck source=scripts/lib/scratch-git.sh
source "${HERE}/lib/scratch-git.sh"

check() {
	STATUS=0
	OUTPUT="$(bash "${SCRIPT}" "$@" 2>&1)" || STATUS=$?
}

test_the_cask_is_the_reviewed_one() {
	STATUS=0
	bash "${SCRIPT}" --version 1.0.0 --sha256 "${SHA}" >"${SCRATCH_ROOT}/monmux.rb" || STATUS=$?
	expect_status 0
	if ! OUTPUT="$(diff -u "${GOLDEN}" "${SCRATCH_ROOT}/monmux.rb")"; then
		fail "the cask differs from ${GOLDEN}"
	fi
}

test_the_cask_keeps_what_the_goreleaser_one_promised() {
	check --version 1.2.3 --sha256 "${SHA}"
	expect_status 0
	expect_output 'version "1.2.3"'
	expect_output "sha256 \"${SHA}\""
	expect_output 'url "https://github.com/leinardi/monmux/releases/download/v#{version}/monmux_#{version}_darwin_arm64.tar.gz"'
	expect_output 'depends_on formula: "m1ddc"'
	expect_output 'binary "monmux"'
	expect_output '["-dr", "com.apple.quarantine", "{{staged_path}}/monmux"]'
	expect_output 'must_succeed: false'
	expect_no_output 'linux'
	expect_no_output '@'
}

test_another_repository_moves_only_the_download_url() {
	check --version 1.0.0 --sha256 "${SHA}" --repository someone/monmux-rehearsal
	expect_status 0
	expect_output 'url "https://github.com/someone/monmux-rehearsal/releases/download/'
	expect_output 'homepage "https://github.com/leinardi/monmux"'
}

test_a_v_prefixed_version_is_refused() {
	check --version v1.0.0 --sha256 "${SHA}"
	expect_status 1
	expect_output "--version must be X.Y.Z"
}

test_a_pre_release_is_refused() {
	check --version 1.0.0-rc.1 --sha256 "${SHA}"
	expect_status 1
	expect_output "--version must be X.Y.Z"
}

test_a_bad_sha256_is_refused() {
	check --version 1.0.0 --sha256 "${SHA^^}"
	expect_status 1
	expect_output "--sha256 must be 64 lowercase hex digits"
	check --version 1.0.0 --sha256 "${SHA}0"
	expect_status 1
}

test_a_bad_repository_is_refused() {
	check --version 1.0.0 --sha256 "${SHA}" --repository 'leinardi/monmux"; system "id'
	expect_status 1
	expect_output "--repository must be owner/name"
}

test_missing_arguments_are_refused() {
	check --version 1.0.0
	expect_status 1
	expect_output "--sha256 must be"
	check --version
	expect_status 2
	expect_output "Usage:"
	check --unknown
	expect_status 2
}

run_tests "$@"
