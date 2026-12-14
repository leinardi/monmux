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
# Prints the previous release's catalog, the baseline relnotes compares this release against.
#
# The catalog file moves from internal/catalog/models.yaml to catalog/models.yaml at the Rust
# cutover (docs/internal/rust-port.md, "Catalog ownership during coexistence"), so a predecessor tag
# may hold either. The new path wins when a commit somehow holds both. A predecessor that holds
# neither is an error rather than an empty baseline: diffing against nothing would report every
# entry as new and hide what the release really changes. Only the first release, which has no
# predecessor at all, compares against the empty catalog, and it says so by name with
# --first-release, which is refused as soon as any strict vX.Y.Z release tag exists (the release
# workflow's RELEASE_TAG_REGEX: no leading zeros): an empty or missing tag from a caller is an
# error, never a quiet empty baseline.
#
# It reads git objects and nothing else; it never runs monmux, ddcutil or m1ddc.
# scripts/previous-catalog.test.sh exercises it against scratch repositories.

set -euo pipefail

usage() {
	cat <<'USAGE'
Usage: scripts/previous-catalog.sh <tag>
       scripts/previous-catalog.sh --first-release

Prints the catalog (models.yaml) of the release <tag> names, from catalog/models.yaml or, before the
Rust cutover, internal/catalog/models.yaml. Fails when the tag names no commit, or a commit with
neither file. --first-release prints nothing, the empty catalog the first release compares against,
and fails when any vX.Y.Z release tag exists.
USAGE
}

if (($# != 1)) || [[ -z $1 ]]; then
	usage >&2
	exit 2
fi

case "$1" in
-h | --help)
	usage
	exit 0
	;;
--first-release)
	if ! tags="$(git tag --list)"; then
		printf 'previous-catalog: git tag failed\n' >&2
		exit 1
	fi
	# The release workflow's RELEASE_TAG_REGEX (.github/workflows/release.yaml): strict SemVer core,
	# no leading zeros, so a tag the workflow does not count as a release does not count here either.
	releases="$(awk '/^v(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)[.](0|[1-9][0-9]*)$/' <<<"${tags}" | paste -sd ' ' -)"
	if [[ -n ${releases} ]]; then
		printf 'previous-catalog: --first-release, but release tags exist (%s); name the predecessor\n' \
			"${releases}" >&2
		exit 1
	fi
	exit 0
	;;
esac

tag="$1"

if ! commit="$(git rev-parse --verify --quiet "${tag}^{commit}")"; then
	printf 'previous-catalog: %s names no commit\n' "${tag}" >&2
	exit 1
fi

# The paths in the order they are preferred; ls-tree prints the ones the commit holds. --full-tree:
# the paths are from the repository root, wherever the script runs.
paths=(catalog/models.yaml internal/catalog/models.yaml)

if ! listing="$(git ls-tree --full-tree --name-only "${commit}" -- "${paths[@]}")"; then
	printf 'previous-catalog: git ls-tree failed on %s\n' "${tag}" >&2
	exit 1
fi

for path in "${paths[@]}"; do
	if grep -qxF -- "${path}" <<<"${listing}"; then
		exec git cat-file blob "${commit}:${path}"
	fi
done

printf 'previous-catalog: %s holds neither %s nor %s\n' "${tag}" "${paths[0]}" "${paths[1]}" >&2
exit 1
