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
# Writes a reproducible tar.gz: the same inputs and SOURCE_DATE_EPOCH give the same bytes, whatever
# the files' own mtimes, owners and modes, the umask or the order the entries are named in. A
# recovery that has to rebuild a release relies on it: its archives must match the hashes the
# signed release manifest recorded (docs/release.md, "Recovering a failed publish").
#
# Every entry sits at the archive root under the name it is given, with SOURCE_DATE_EPOCH as its
# mtime, uid and gid 0 with no user or group name, and mode 0755 when its source is executable,
# else 0644. Entries are sorted bytewise by name, the format is GNU tar, and gzip writes no file name and no
# timestamp. GNU tar is required: bsdtar has no --sort.
#
# It packs files and nothing else; it never runs monmux, ddcutil or m1ddc.
# scripts/release-tar.test.sh exercises it.

set -euo pipefail

usage() {
	cat <<'USAGE'
Usage: scripts/release-tar.sh <archive.tar.gz> <name>=<file>...

Writes <archive.tar.gz> holding each <file> at the archive root as <name>, reproducibly from
SOURCE_DATE_EPOCH (required, Unix seconds). A name must be a plain file name, given once.
USAGE
}

if (($# < 2)); then
	usage >&2
	exit 2
fi

archive="$1"
shift

if [[ ! ${SOURCE_DATE_EPOCH-} =~ ^[0-9]+$ ]]; then
	printf 'release-tar: SOURCE_DATE_EPOCH must be Unix seconds (got "%s")\n' "${SOURCE_DATE_EPOCH-}" >&2
	exit 2
fi

if ! grep -q 'GNU tar' <<<"$(tar --version 2>/dev/null)"; then
	printf 'release-tar: GNU tar is required (bsdtar cannot sort entries)\n' >&2
	exit 1
fi

stage="$(mktemp -d)"
trap 'rm -rf "${stage}"' EXIT

names=()
for spec in "$@"; do
	name="${spec%%=*}"
	file="${spec#*=}"
	if [[ ${spec} != *=* || -z ${name} || -z ${file} || ${name} == */* || ${name} == . || ${name} == .. ]]; then
		printf 'release-tar: "%s" is not <name>=<file> with a plain file name\n' "${spec}" >&2
		exit 2
	fi
	if [[ -e "${stage}/${name}" ]]; then
		printf 'release-tar: %s is given twice\n' "${name}" >&2
		exit 2
	fi
	if [[ ! -f ${file} ]]; then
		printf 'release-tar: %s is not a file\n' "${file}" >&2
		exit 1
	fi
	cp -- "${file}" "${stage}/${name}"
	if [[ -x ${file} ]]; then
		chmod 0755 "${stage}/${name}"
	else
		chmod 0644 "${stage}/${name}"
	fi
	names+=("${name}")
done

# --sort=name orders what tar reads from a directory, not the names it is given, so they are sorted
# here, bytewise.
mapfile -t names < <(printf '%s\n' "${names[@]}" | LC_ALL=C sort)

# Written beside the target and renamed, so a failure leaves no half-written archive behind.
tmp="${archive}.tmp.$$"
if ! (
	set -o pipefail
	tar --create --file=- --directory="${stage}" --format=gnu --sort=name \
		--mtime="@${SOURCE_DATE_EPOCH}" --owner=0 --group=0 --numeric-owner -- "${names[@]}" |
		gzip -9 -n >"${tmp}"
); then
	rm -f "${tmp}"
	printf 'release-tar: packing %s failed\n' "${archive}" >&2
	exit 1
fi
mv -f "${tmp}" "${archive}"
