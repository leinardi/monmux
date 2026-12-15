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
## Tests for scripts/release-floor.sh: versions below 1.0.0 are refused, 1.0.0 and above pass, and
# anything that is not a version is a usage error.
#
# A shell test rather than a Rust one: monmux's tests never start a process
# (docs/internal/rust-port.md, "The no-exec guard"). It never runs monmux, ddcutil or m1ddc.
#
# Usage: bash scripts/release-floor.test.sh

set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release-floor.sh"

# shellcheck source=scripts/lib/scratch-git.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/scratch-git.sh"

check() {
	STATUS=0
	OUTPUT="$(bash "${SCRIPT}" "$@" 2>&1)" || STATUS=$?
}

test_a_version_below_1_0_0_is_refused() {
	local version
	for version in 0.11.0 v0.11.0 v0.10.0 0.0.1 v0.0.0 0.999.999; do
		check "${version}"
		expect_status 1
		expect_output "${version} is below 1.0.0"
		expect_output "1.0.0 is the first Rust release"
		expect_output "nothing below it may be released from this tree"
	done
}

test_1_0_0_and_above_pass() {
	local version
	for version in 1.0.0 v1.0.0 v1.0.1 1.2.0 v2.0.0 10.0.0 v123456789012345678901234567890.0.0; do
		check "${version}"
		expect_status 0
		expect_output "at or above the release floor"
	done
}

test_what_is_not_a_version_is_refused() {
	local version
	for version in "" 1.0 v01.0.0 1.0.0-rc.1 1.0.0+meta vv1.0.0 V1.0.0 " 1.0.0" 0.11; do
		check "${version}"
		expect_status 2
		expect_output "Usage:"
	done
}

test_a_missing_or_extra_argument_is_refused() {
	check
	expect_status 2
	expect_output "Usage:"
	check 1.0.0 1.0.1
	expect_status 2
	expect_output "Usage:"
}

run_tests "$@"
