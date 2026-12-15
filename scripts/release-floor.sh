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
## The release floor: monmux 1.0.0 is the first release of the Rust tree, and nothing below it may be
# released from it. 0.x is the Go CLI's line; a 0.x tag cut from this tree would publish the Rust
# binary under a Go version, mark it latest and push its cask. The release workflow runs this on the
# version it resolved, explicit or derived by svu, before anything is built, tagged or published.
# docs/release.md, "The release floor", is the prose version.
#
# It takes the version as vX.Y.Z or X.Y.Z, strict SemVer core as RELEASE_TAG_REGEX, and exits 0 when
# it is 1.0.0 or higher, 1 when it is below, and 2 when it is not a version at all.
# scripts/release-floor.test.sh exercises it.

set -euo pipefail

usage() {
	cat <<'USAGE'
Usage: scripts/release-floor.sh <version>

<version> is vMAJOR.MINOR.PATCH or MAJOR.MINOR.PATCH. Exits 1 when it is below 1.0.0.
USAGE
}

if (($# != 1)); then
	usage >&2
	exit 2
fi

version="$1"
if [[ ! ${version#v} =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
	printf '%s is not a release version (vMAJOR.MINOR.PATCH).\n' "${version}" >&2
	usage >&2
	exit 2
fi

# With no leading zeros, a major other than 0 is 1 or higher, compared as text: no arithmetic, so
# no overflow on a long number.
if [[ ${BASH_REMATCH[1]} == 0 ]]; then
	printf '%s is below 1.0.0. monmux 1.0.0 is the first Rust release, and nothing below it may be released from this tree. Nothing was built, tagged or published.\n' "${version}" >&2
	exit 1
fi

printf '%s is at or above the release floor, 1.0.0.\n' "${version}" >&2
