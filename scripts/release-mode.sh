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
# Decides what a release run does, from what already exists for its version: the release
# workflow gathers the facts (is the tag on the remote, is there a draft or published release, does
# its signed manifest verify, does the staged workflow artifact still exist and match it) and this
# turns them into one mode, or stops the run. docs/release.md, "Recovering a failed publish", is the
# prose version.
#
#   tag      release     manifest   staged     mode
#   absent   published   -          -          stop: a published release without its tag
#   absent   none/draft  -          -          fresh: build, sign, stage, store the manifest, tag
#   here     none        -          -          stop: nothing records what the tag released
#   here     draft/pub.  absent     -          stop: no signed manifest, needs a human
#   here     draft/pub.  invalid    -          stop: the manifest does not verify
#   here     draft/pub.  verified   present    reuse: publish the original staged artifact
#   here     draft/pub.  verified   differs    stop: the staged artifact is not what was signed
#   here     draft/pub.  verified   absent     rebuild: publish only if every artifact matches
#
# "here" is the tag on this run's commit; a tag on any other commit has already failed the run. A
# fresh run replaces a draft left by an earlier run whose tag push never happened: nothing was
# published under that version, and the draft's manifest describes bytes no tag points at.
#
# It prints mode=<mode> on stdout, for $GITHUB_OUTPUT, and why on stderr; a stop exits 1. It reads
# its arguments and nothing else. scripts/release-mode.test.sh exercises every row.

set -euo pipefail

usage() {
	cat <<'USAGE'
Usage: scripts/release-mode.sh --tag absent|here --release none|draft|published
                               --manifest absent|invalid|verified --staged absent|present|differs

Prints mode=fresh, mode=reuse or mode=rebuild, or exits 1 when the run must stop for a human.
USAGE
}

tag="" release="" manifest="" staged=""
while (($# > 0)); do
	if (($# < 2)); then
		usage >&2
		exit 2
	fi
	case "$1" in
	--tag) tag="$2" ;;
	--release) release="$2" ;;
	--manifest) manifest="$2" ;;
	--staged) staged="$2" ;;
	*)
		usage >&2
		exit 2
		;;
	esac
	shift 2
done

valid() {
	local value="$1"
	shift
	local allowed
	for allowed in "$@"; do
		[[ ${value} == "${allowed}" ]] && return 0
	done
	return 1
}

if ! valid "${tag}" absent here || ! valid "${release}" none draft published ||
	! valid "${manifest}" absent invalid verified || ! valid "${staged}" absent present differs; then
	usage >&2
	exit 2
fi

stop() {
	printf 'release-mode: %s Nothing was published; this needs a human (docs/release.md, "Recovering a failed publish").\n' "$1" >&2
	exit 1
}

mode() {
	printf 'release-mode: %s\n' "$2" >&2
	printf 'mode=%s\n' "$1"
	exit 0
}

if [[ ${tag} == absent ]]; then
	if [[ ${release} == published ]]; then
		stop "A published release exists for this version, but its tag does not."
	fi
	mode fresh "No tag yet: a fresh release."
fi

if [[ ${release} == none ]]; then
	stop "The tag exists, but no release, draft or published, holds the signed manifest of what it released."
fi

case "${manifest}" in
absent) stop "The tag exists, but its release carries no signed release manifest." ;;
invalid) stop "The tag exists, but its release manifest does not verify (signature, version or commit)." ;;
esac

case "${staged}" in
present) mode reuse "Recovering: publishing the original staged artifact, which matches the signed manifest." ;;
differs) stop "The staged artifact the manifest names does not match the signed manifest." ;;
absent) mode rebuild "Recovering: the staged artifact is gone; rebuilding, and publishing only if every artifact matches the signed manifest." ;;
esac
