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
# Tests for scripts/release-mode.sh: every row of its table, and the arguments it refuses.
#
# A shell test rather than a Rust one: monmux's tests never start a process
# (docs/internal/rust-port.md, "The no-exec guard"). It never runs monmux, ddcutil or m1ddc.
#
# Usage: bash scripts/release-mode.test.sh

set -euo pipefail

SCRIPT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/release-mode.sh"

# shellcheck source=scripts/lib/scratch-git.sh
source "$(dirname "${BASH_SOURCE[0]}")/lib/scratch-git.sh"

# decide runs the script with the four facts and records its status, stdout (MODE) and both
# streams (OUTPUT).
decide() {
	STATUS=0
	MODE="$(bash "${SCRIPT}" --tag "$1" --release "$2" --manifest "$3" --staged "$4" 2>/dev/null)" || STATUS=$?
	OUTPUT="$(bash "${SCRIPT}" --tag "$1" --release "$2" --manifest "$3" --staged "$4" 2>&1)" || true
}

expect_mode() {
	expect_status 0
	if [[ ${MODE} != "mode=$1" ]]; then
		fail "stdout is \"${MODE}\", want mode=$1"
	fi
}

expect_stop() {
	expect_status 1
	expect_output "$1"
	expect_output "this needs a human"
	if [[ -n ${MODE} ]]; then
		fail "a stop printed a mode"
	fi
}

test_no_tag_and_nothing_is_fresh() {
	decide absent none absent absent
	expect_mode fresh
}

test_no_tag_and_a_draft_is_fresh_whatever_it_holds() {
	local manifest staged
	for manifest in absent invalid verified; do
		for staged in absent present differs; do
			decide absent draft "${manifest}" "${staged}"
			expect_mode fresh
		done
	done
}

test_no_tag_and_a_published_release_stops() {
	decide absent published verified present
	expect_stop "its tag does not"
}

test_a_tag_without_a_release_stops() {
	decide here none verified present
	expect_stop "no release, draft or published"
}

test_a_tag_without_a_manifest_stops() {
	decide here draft absent present
	expect_stop "carries no signed release manifest"
	decide here published absent absent
	expect_stop "carries no signed release manifest"
}

test_a_manifest_that_does_not_verify_stops() {
	decide here draft invalid present
	expect_stop "does not verify"
}

test_a_verified_manifest_and_the_staged_artifact_reuse_it() {
	decide here draft verified present
	expect_mode reuse
	decide here published verified present
	expect_mode reuse
}

test_a_staged_artifact_that_differs_stops() {
	decide here published verified differs
	expect_stop "does not match the signed manifest"
}

test_a_verified_manifest_without_the_staged_artifact_rebuilds() {
	decide here draft verified absent
	expect_mode rebuild
	decide here published verified absent
	expect_mode rebuild
}

test_an_unknown_value_is_refused() {
	STATUS=0
	OUTPUT="$(bash "${SCRIPT}" --tag elsewhere --release none --manifest absent --staged absent 2>&1)" || STATUS=$?
	expect_status 2
	expect_output "Usage:"
}

test_a_missing_fact_is_refused() {
	STATUS=0
	OUTPUT="$(bash "${SCRIPT}" --tag absent --release none --manifest absent 2>&1)" || STATUS=$?
	expect_status 2
	STATUS=0
	OUTPUT="$(bash "${SCRIPT}" --tag 2>&1)" || STATUS=$?
	expect_status 2
}

run_tests "$@"
