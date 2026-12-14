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
# Renders the Homebrew cask the release pushes to the tap, from packaging/homebrew/monmux.rb.in: the
# version, the sha256 of the darwin/arm64 archive, and the repository its URL downloads from.
#
# macOS only, which a cask is by nature and which is what monmux supports: m1ddc requires Apple
# silicon, so the cask depends on the m1ddc formula and names the one arm64 archive. The binaries
# carry no Apple Developer ID signature and Homebrew quarantines everything it downloads, so the
# template's postflight_steps strips com.apple.quarantine from the binary; docs/security.md says
# what that bypasses and how to install without it. must_succeed: false, because xattr -d exits 1
# when the attribute is not there.
#
# It renders text and nothing else; it never runs monmux, ddcutil or m1ddc.
# scripts/render-cask.test.sh holds its output to scripts/testdata/render-cask/monmux.rb.

set -euo pipefail

usage() {
	cat <<'USAGE'
Usage: scripts/render-cask.sh --version <X.Y.Z> --sha256 <hex> [--repository <owner/name>]

Prints the monmux cask for release <X.Y.Z>, whose darwin/arm64 archive has sha256 <hex>, downloaded
from the GitHub releases of <owner/name> (leinardi/monmux by default).
USAGE
}

die() {
	printf 'render-cask: %s\n' "$1" >&2
	exit 1
}

TEMPLATE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/packaging/homebrew/monmux.rb.in"

version="" sha256="" repository="leinardi/monmux"
while (($# > 0)); do
	case "$1" in
	--version | --sha256 | --repository)
		(($# >= 2)) || {
			usage >&2
			exit 2
		}
		case "$1" in
		--version) version="$2" ;;
		--sha256) sha256="$2" ;;
		--repository) repository="$2" ;;
		esac
		shift 2
		;;
	-h | --help)
		usage
		exit 0
		;;
	*)
		usage >&2
		exit 2
		;;
	esac
done

[[ ${version} =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
	die "--version must be X.Y.Z, without a v (got \"${version}\")"
[[ ${sha256} =~ ^[0-9a-f]{64}$ ]] || die "--sha256 must be 64 lowercase hex digits (got \"${sha256}\")"
[[ ${repository} =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || die "--repository must be owner/name (got \"${repository}\")"

cask="$(<"${TEMPLATE}")"
cask="${cask//@VERSION@/${version}}"
cask="${cask//@SHA256_DARWIN_ARM64@/${sha256}}"
cask="${cask//@REPOSITORY@/${repository}}"

# A placeholder the template gained and this script does not fill would ship as text.
if [[ ${cask} =~ @[A-Z0-9_]+@ ]]; then
	die "the template has a placeholder this script does not fill: ${BASH_REMATCH[0]}"
fi

printf '%s\n' "${cask}"
