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
# Writes a release's notes: the catalog section relnotes generated from models.yaml, the changelog
# of the commits since the previous release grouped the way the 0.x releases grouped it, and the
# install and verification footer. The release workflow publishes the result as the GitHub release body.
#
# The changelog reads every commit in <previous>..HEAD (all of HEAD's history for a first release),
# oldest first, and drops the subjects that start with docs, chore, ci, test or style and the merge
# commits GitHub and git write ("Merge pull request", "Merge branch"). The rest are grouped:
# Catalog (a feat or fix scoped catalog), Features (any other feat), Bug fixes (any other fix) and
# Other changes, each line "* <full sha> <subject>"; an empty group is left out.
#
# It reads git and files; it never runs monmux, ddcutil or m1ddc.
# scripts/release-notes.test.sh exercises it against scratch repositories.

set -euo pipefail

usage() {
	cat <<'USAGE'
Usage: scripts/release-notes.sh --tag <vX.Y.Z> --previous <tag|""> --header <file> [--repository <owner/name>]

Prints the release notes of <vX.Y.Z>: <file> (the catalog section), the changelog since <tag> (or
of all history when it is empty: the first release) and the footer.
USAGE
}

die() {
	printf 'release-notes: %s\n' "$1" >&2
	exit 1
}

tag="" previous="" header="" repository="leinardi/monmux" have_previous=0
while (($# > 0)); do
	(($# >= 2)) || {
		usage >&2
		exit 2
	}
	case "$1" in
	--tag) tag="$2" ;;
	--previous)
		previous="$2"
		have_previous=1
		;;
	--header) header="$2" ;;
	--repository) repository="$2" ;;
	*)
		usage >&2
		exit 2
		;;
	esac
	shift 2
done

TAG_RE='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
((have_previous == 1)) || die "--previous is required; give \"\" for the first release"
[[ ${tag} =~ ${TAG_RE} ]] || die "--tag must be vX.Y.Z (got \"${tag}\")"
[[ -z ${previous} || ${previous} =~ ${TAG_RE} ]] || die "--previous must be vX.Y.Z or empty (got \"${previous}\")"
[[ -f ${header} ]] || die "--header must name a file (got \"${header}\")"
[[ ${repository} =~ ^[A-Za-z0-9-]+/[A-Za-z0-9._-]+$ ]] || die "--repository must be owner/name"

range=HEAD
if [[ -n ${previous} ]]; then
	git rev-parse --verify --quiet "${previous}^{commit}" >/dev/null || die "${previous} names no commit"
	range="${previous}..HEAD"
fi

# Its own assignment, so a failed git log stops the script instead of reading as "no commits".
log="$(git log --reverse --format='%H %s' "${range}")"

catalog=() features=() fixes=() others=()
while IFS= read -r line; do
	[[ -n ${line} ]] || continue
	subject="${line#* }"
	if [[ ${subject} =~ ^(docs|chore|ci|test|style) || ${subject} =~ ^Merge\ (branch|pull\ request) ]]; then
		continue
	fi
	if [[ ${subject} =~ (feat|fix)\(catalog\)!?:.+ ]]; then
		catalog+=("* ${line}")
	elif [[ ${subject} =~ feat(\([^\)]+\))?!?:.+ ]]; then
		features+=("* ${line}")
	elif [[ ${subject} =~ fix(\([^\)]+\))?!?:.+ ]]; then
		fixes+=("* ${line}")
	else
		others+=("* ${line}")
	fi
done <<<"${log}"

group() {
	local title="$1"
	shift
	(($# > 0)) || return 0
	printf '### %s\n' "${title}"
	printf '%s\n' "$@"
}

version="${tag#v}"

cat -- "${header}"
printf '\n## Changelog\n'
group Catalog "${catalog[@]}"
group Features "${features[@]}"
group "Bug fixes" "${fixes[@]}"
group "Other changes" "${others[@]}"

cat <<FOOTER

## Install

macOS:

\`\`\`sh
brew install --cask leinardi/tap/monmux
\`\`\`

Linux: the apt and rpm repositories are set up in the
[README](https://github.com/leinardi/monmux#install), or download a tarball below.

## Verify a download

\`\`\`sh
sha256sum --check --ignore-missing checksums.txt
cosign verify-blob checksums.txt \\
  --bundle checksums.txt.sigstore.json \\
  --certificate-identity 'https://github.com/${repository}/.github/workflows/release.yaml@refs/heads/main' \\
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
gh attestation verify monmux_${version}_linux_amd64.tar.gz \\
  --repo ${repository} \\
  --signer-workflow ${repository}/.github/workflows/release.yaml \\
  --source-ref refs/heads/main
\`\`\`

\`checksums.txt\` covers every artifact here, the packages included, so a package installed
from Cloudsmith can be checked against this release. \`release-manifest.json\`, signed the same way
(\`release-manifest.json.sigstore.json\`), records the commit and the sha256 of every artifact as
they were built, before the tag existed.
FOOTER
