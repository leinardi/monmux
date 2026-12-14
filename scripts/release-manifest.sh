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
# The release manifest: the record, written and signed before a release's tag is pushed, of exactly
# which bytes that release is (docs/release.md, "Recovering a failed publish"). It names the
# version, the commit, the run that built and staged the artifacts and the workflow artifact they
# were staged in, and the sha256 of every archive, every package and checksums.txt. A recovery
# publishes only bytes that match it: the staged artifact itself, or a rebuild whose every artifact
# hashes the same.
#
#   write    prints the manifest of the artifacts in a directory, which must hold a checksums.txt
#            that covers exactly those artifacts and checks out against them
#   verify   checks a manifest's shape and that it names the given version and commit
#   compare  checks a directory's artifacts against a manifest, both ways: every recorded artifact
#            is there with its recorded sha256, and there is no artifact the manifest does not name
#   field    prints the run id or the artifact name a manifest records
#
# The signature is cosign's, made and checked in the release workflow; this script never signs. It
# reads files and runs jq and sha256sum; it never runs monmux, ddcutil or m1ddc.
# scripts/release-manifest.test.sh exercises it.

set -euo pipefail

usage() {
	cat <<'USAGE'
Usage: scripts/release-manifest.sh write --version <X.Y.Z> --commit <sha> --run-id <id> --artifact <name> <dir>
       scripts/release-manifest.sh verify --version <X.Y.Z> --commit <sha> <manifest>
       scripts/release-manifest.sh compare <manifest> <dir>
       scripts/release-manifest.sh field <manifest> run-id|artifact

write prints the manifest of the archives (*.tar.gz), packages (*.deb, *.rpm) and checksums.txt in
<dir>. verify fails unless <manifest> is well formed and names <X.Y.Z> and <sha>. compare fails
unless <dir> holds exactly the manifest's artifacts, each with its recorded sha256.
USAGE
}

die() {
	printf 'release-manifest: %s\n' "$1" >&2
	exit 1
}

usage_error() {
	usage >&2
	exit 2
}

VERSION_RE='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
COMMIT_RE='^[0-9a-f]{40}$'

# artifacts prints the artifact file names in dir, sorted bytewise, one per line.
artifacts() {
	local dir="$1"
	(
		cd "${dir}"
		shopt -s nullglob
		printf '%s\n' *.tar.gz *.deb *.rpm
	) | sed '/^$/d' | LC_ALL=C sort
}

sha256_of() {
	sha256sum <"$1" | cut -d' ' -f1
}

cmd_write() {
	local version="" commit="" run_id="" artifact=""
	while (($# > 1)); do
		case "$1" in
		--version) version="$2" ;;
		--commit) commit="$2" ;;
		--run-id) run_id="$2" ;;
		--artifact) artifact="$2" ;;
		*) usage_error ;;
		esac
		shift 2
	done
	(($# == 1)) || usage_error
	local dir="$1"

	[[ ${version} =~ ${VERSION_RE} ]] || die "--version must be X.Y.Z (got \"${version}\")"
	[[ ${commit} =~ ${COMMIT_RE} ]] || die "--commit must be a full commit SHA (got \"${commit}\")"
	[[ ${run_id} =~ ^[0-9]+$ ]] || die "--run-id must be a number (got \"${run_id}\")"
	[[ -n ${artifact} ]] || die "--artifact must name the staged workflow artifact"
	[[ -d ${dir} ]] || die "${dir} is not a directory"
	[[ -f "${dir}/checksums.txt" ]] || die "${dir} has no checksums.txt"

	local files listed
	files="$(artifacts "${dir}")"
	[[ -n ${files} ]] || die "${dir} holds no archive or package"

	# checksums.txt must cover exactly these artifacts and agree with them: the manifest and the
	# signed checksum file then describe the same release.
	listed="$(awk '{print $2}' "${dir}/checksums.txt" | LC_ALL=C sort)"
	if [[ ${listed} != "${files}" ]]; then
		die "checksums.txt does not cover exactly the artifacts in ${dir}"
	fi
	(cd "${dir}" && sha256sum --check --quiet --strict checksums.txt >/dev/null 2>&1) ||
		die "checksums.txt does not match the artifacts in ${dir}"

	local entries="" name
	while IFS= read -r name; do
		entries+="$(printf '%s\t%s' "${name}" "$(sha256_of "${dir}/${name}")")"$'\n'
	done < <(printf '%s\nchecksums.txt\n' "${files}" | LC_ALL=C sort)

	jq -n --arg version "${version}" --arg commit "${commit}" --arg run "${run_id}" \
		--arg artifact "${artifact}" --arg entries "${entries}" '{
			schemaVersion: 1,
			project: "monmux",
			version: $version,
			tag: ("v" + $version),
			commit: $commit,
			run: {id: $run, artifact: $artifact},
			artifacts: [$entries | split("\n")[] | select(. != "") | split("\t") | {name: .[0], sha256: .[1]}]
		}'
}

# check_shape fails unless the manifest is well formed.
check_shape() {
	local manifest="$1"
	[[ -f ${manifest} ]] || die "${manifest} is not a file"
	jq -e '
		type == "object"
		and .schemaVersion == 1
		and .project == "monmux"
		and (.version | type == "string")
		and .tag == ("v" + .version)
		and (.commit | type == "string" and test("^[0-9a-f]{40}$"))
		and (.run.id | type == "string" and test("^[0-9]+$"))
		and (.run.artifact | type == "string" and length > 0)
		and (.artifacts | type == "array" and length > 1)
		and all(.artifacts[]; (.name | type == "string" and test("^[A-Za-z0-9._+-]+$") and (startswith(".") | not))
			and (.sha256 | type == "string" and test("^[0-9a-f]{64}$")))
		and ([.artifacts[].name] | length == (unique | length))
		and any(.artifacts[]; .name == "checksums.txt")
	' "${manifest}" >/dev/null 2>&1 || die "${manifest} is not a well-formed release manifest"
}

cmd_verify() {
	local version="" commit=""
	while (($# > 1)); do
		case "$1" in
		--version) version="$2" ;;
		--commit) commit="$2" ;;
		*) usage_error ;;
		esac
		shift 2
	done
	(($# == 1)) || usage_error
	local manifest="$1"

	[[ ${version} =~ ${VERSION_RE} ]] || die "--version must be X.Y.Z (got \"${version}\")"
	[[ ${commit} =~ ${COMMIT_RE} ]] || die "--commit must be a full commit SHA (got \"${commit}\")"
	check_shape "${manifest}"

	local recorded
	recorded="$(jq -r '.version' "${manifest}")"
	[[ ${recorded} == "${version}" ]] || die "the manifest is for ${recorded}, not ${version}"
	recorded="$(jq -r '.commit' "${manifest}")"
	[[ ${recorded} == "${commit}" ]] || die "the manifest is for commit ${recorded}, not ${commit}"
	printf 'release-manifest: %s is %s at %s\n' "${manifest}" "${version}" "${commit}"
}

cmd_compare() {
	(($# == 2)) || usage_error
	local manifest="$1" dir="$2" failed=0 name sha actual
	check_shape "${manifest}"
	[[ -d ${dir} ]] || die "${dir} is not a directory"

	while IFS=$'\t' read -r name sha; do
		if [[ ! -f "${dir}/${name}" ]]; then
			printf 'missing   %s\n' "${name}"
			failed=1
			continue
		fi
		actual="$(sha256_of "${dir}/${name}")"
		if [[ ${actual} == "${sha}" ]]; then
			printf 'match     %s\n' "${name}"
		else
			printf 'differs   %s (manifest %s, here %s)\n' "${name}" "${sha}" "${actual}"
			failed=1
		fi
	done < <(jq -r '.artifacts[] | [.name, .sha256] | @tsv' "${manifest}")

	while IFS= read -r name; do
		[[ -n ${name} ]] || continue
		if ! jq -e --arg name "${name}" 'any(.artifacts[]; .name == $name)' "${manifest}" >/dev/null; then
			printf 'unrecorded %s\n' "${name}"
			failed=1
		fi
	done < <(artifacts "${dir}")

	((failed == 0)) || die "${dir} does not hold exactly the artifacts the manifest records"
}

cmd_field() {
	(($# == 2)) || usage_error
	check_shape "$1"
	case "$2" in
	run-id) jq -r '.run.id' "$1" ;;
	artifact) jq -r '.run.artifact' "$1" ;;
	*) usage_error ;;
	esac
}

(($# >= 1)) || usage_error
command="$1"
shift
case "${command}" in
write) cmd_write "$@" ;;
verify) cmd_verify "$@" ;;
compare) cmd_compare "$@" ;;
field) cmd_field "$@" ;;
-h | --help) usage ;;
*) usage_error ;;
esac
