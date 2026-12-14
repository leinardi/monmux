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

ifndef MK_LOCAL_RELEASE_INCLUDED
MK_LOCAL_RELEASE_INCLUDED := 1

ifndef MK_COMMON_RUST_RELEASE_INCLUDED
$(error release.mk needs make-common's rust-release.mk: list it in MK_COMMON_FILES)
endif

# Local snippet (NOT part of make-common): everything the release ships beyond make-common's static
# Linux binaries (rust-release-binaries): the native macOS binary, the tar.gz archives, the deb and
# rpm packages, checksums.txt and the Homebrew cask. .github/workflows/release.yaml runs these
# targets and nothing else builds a shipped byte; docs/release.md is the prose version.
#
# Every byte comes from the commit, never from the clock or the machine, so a recovery that has to
# rebuild a release produces the artifacts its signed manifest records: the binaries are built with
# the pinned toolchain and their paths remapped (rust-release.mk's RUST_RELEASE_RUSTFLAGS), every
# archive and package entry carries SOURCE_DATE_EPOCH as its mtime, root as its owner and a fixed
# mode, archive entries are sorted by name, and gzip writes no name and no timestamp.
#
# Nothing here runs monmux, ddcutil or m1ddc.

# The version the artifacts are named after, without the v: the release passes it explicitly. The
# default, from git describe, is for a local build only.
RELEASE_VERSION ?= $(patsubst v%,%,$(GIT_VERSION))

# The commit time, the one timestamp any artifact carries. Exported, so nfpm reads it too (its
# default package mtime).
SOURCE_DATE_EPOCH ?= $(shell git log -1 --format=%ct 2>/dev/null)
export SOURCE_DATE_EPOCH

# The platforms an archive is made for, as os/arch: the two static Linux binaries and the native
# Apple-silicon one. darwin/amd64 is deliberately absent: m1ddc requires Apple silicon.
RELEASE_ARCHIVE_PLATFORMS ?= linux/amd64 linux/arm64 darwin/arm64
# The platforms a deb and an rpm are made for.
RELEASE_PACKAGE_PLATFORMS ?= linux/amd64 linux/arm64
# The files every archive and package carries beside the binary.
RELEASE_DOC_FILES := LICENSE README.md

# The binary an archive takes: rust-release-binaries' asset, or release-darwin-binary's.
release_binary = $(call rust_release_asset,$(1))
# $(call release_archive,<os/arch>): monmux_<version>_<os>_<arch>.tar.gz, the names goreleaser gave.
release_archive = $(RUST_RELEASE_DIR)/$(BIN_NAME)_$(RELEASE_VERSION)_$(subst /,_,$(1)).tar.gz

# The macOS binary is built natively, on an Apple-silicon host: cargo-zigbuild cross-links Linux
# only, and Apple's linker is the one the platform supports. The same remaps and stamps as the
# Linux builds; RUSTFLAGS is set, not inherited, for the same reason as there.
RELEASE_DARWIN_TRIPLE := aarch64-apple-darwin

.PHONY: release-darwin-binary
release-darwin-binary: ## Build the macOS arm64 release binary natively (Apple silicon only) into dist/
	@if [ "$$(uname -s)/$$(uname -m)" != "Darwin/arm64" ]; then \
	  echo "release-darwin-binary builds natively and needs an Apple-silicon Mac (this is $$(uname -s)/$$(uname -m))" >&2; \
	  exit 1; \
	fi
	mkdir -p "$(RUST_RELEASE_DIR)"
	RUSTFLAGS="$(RUST_RELEASE_RUSTFLAGS)" $(RUST_VERSION_ENV) \
	  $(CARGO) build --release --locked --target $(RELEASE_DARWIN_TRIPLE) --bin "$(BIN_NAME)"
	cp "$(rust_release_target_dir)/$(RELEASE_DARWIN_TRIPLE)/release/$(BIN_NAME)" "$(call release_binary,darwin/arm64)"

# One platform's archive: the binary as `monmux`, LICENSE and README.md, at the archive root
# (scripts/release-tar.sh). The binary is made executable first: a workflow artifact does not keep
# the mode, and release-tar.sh takes an entry's mode from its source. $(call _RELEASE_ARCHIVE,<os/arch>). The blank line ends the recipe line.
define _RELEASE_ARCHIVE
	chmod 0755 "$(call release_binary,$(1))"
	"$(REPO_ROOT)/scripts/release-tar.sh" "$(call release_archive,$(1))" \
	  "$(BIN_NAME)=$(call release_binary,$(1))" $(foreach doc,$(RELEASE_DOC_FILES),"$(doc)=$(REPO_ROOT)/$(doc)")

endef

.PHONY: release-archives
release-archives: ## Pack each RELEASE_ARCHIVE_PLATFORMS binary in dist/ with LICENSE and README.md into a reproducible tar.gz
	@test -n "$(SOURCE_DATE_EPOCH)" || { echo "SOURCE_DATE_EPOCH is empty: not in a git checkout?" >&2; exit 1; }
	$(foreach platform,$(RELEASE_ARCHIVE_PLATFORMS),$(call _RELEASE_ARCHIVE,$(platform)))

# nfpm, pinned: another release packs other bytes. The archive digests are the ones the release
# publishes in its checksums.txt.
NFPM_VERSION := 2.49.0
NFPM_SHA256_x86_64 := 2afaa5ffb5e3493402e31e7c67a5a1fb42133e3f66fc315ca0051934125561c7
NFPM_SHA256_arm64 := d4eee71839e92c68cbd3b101640bad32d2856fc551acae0635be9118e48c9d9c
NFPM ?= nfpm
RELEASE_NFPM_CONFIG := $(REPO_ROOT)/packaging/nfpm.yaml
RELEASE_TOOLS_DIR ?= $(REPO_ROOT)/target/release-tools

.PHONY: release-nfpm-check
release-nfpm-check: ## Fail unless the nfpm on PATH is the pinned release
	@set -eu; \
	if ! command -v "$(NFPM)" >/dev/null 2>&1; then \
	  echo "$(NFPM) is not on PATH; install the pinned release (make release-nfpm-install)" >&2; \
	  exit 1; \
	fi; \
	version="$$("$(NFPM)" --version | sed -n 's/^GitVersion:[[:space:]]*//p')"; \
	if [ "$$version" != "$(NFPM_VERSION)" ]; then \
	  echo "nfpm $$version is on PATH; the packages need nfpm $(NFPM_VERSION)" >&2; \
	  exit 1; \
	fi

.PHONY: release-nfpm-install
release-nfpm-install: ## Install the pinned nfpm into RELEASE_TOOLS_DIR/bin, its archive checked against its sha256 (network)
	@set -eu; \
	case "$$(uname -m)" in \
	  x86_64) asset=x86_64; sha256=$(NFPM_SHA256_x86_64) ;; \
	  aarch64 | arm64) asset=arm64; sha256=$(NFPM_SHA256_arm64) ;; \
	  *) echo "no pinned nfpm for $$(uname -m)" >&2; exit 1 ;; \
	esac; \
	dir="$(RELEASE_TOOLS_DIR)"; \
	if [ -e "$$dir/bin/nfpm" ]; then echo "$$dir/bin/nfpm already exists; install into a new directory" >&2; exit 1; fi; \
	mkdir -p "$$dir/bin" "$$dir/downloads"; \
	curl -fsSL --proto '=https' --tlsv1.2 -o "$$dir/downloads/nfpm.tar.gz" \
	  "https://github.com/goreleaser/nfpm/releases/download/v$(NFPM_VERSION)/nfpm_$(NFPM_VERSION)_Linux_$$asset.tar.gz"; \
	echo "$$sha256  $$dir/downloads/nfpm.tar.gz" | sha256sum -c -; \
	tar -xzf "$$dir/downloads/nfpm.tar.gz" -C "$$dir/bin" nfpm; \
	"$$dir/bin/nfpm" --version | sed -n 's/^GitVersion:/nfpm/p'

# One platform's deb and rpm, from a staging directory holding the binary and the docs with the
# commit's mtime and fixed modes: nfpm keeps a file's own mtime and mode, and a checkout's are the
# clock's and the umask's. nfpm runs inside it, so the config's src paths are the staged files.
# $(call _RELEASE_PACKAGE,<os/arch>). The blank line ends the recipe line.
define _RELEASE_PACKAGE
	rm -rf "$(RUST_RELEASE_DIR)/.package"
	mkdir -p "$(RUST_RELEASE_DIR)/.package"
	cp "$(call release_binary,$(1))" "$(RUST_RELEASE_DIR)/.package/$(BIN_NAME)"
	cp $(foreach doc,$(RELEASE_DOC_FILES),"$(REPO_ROOT)/$(doc)") "$(RUST_RELEASE_DIR)/.package/"
	chmod 0755 "$(RUST_RELEASE_DIR)/.package/$(BIN_NAME)"
	cd "$(RUST_RELEASE_DIR)/.package" && chmod 0644 $(RELEASE_DOC_FILES)
	touch -h -d "@$(SOURCE_DATE_EPOCH)" "$(RUST_RELEASE_DIR)/.package"/*
	cd "$(RUST_RELEASE_DIR)/.package" && for packager in deb rpm; do \
	  RELEASE_PACKAGE_VERSION="$(RELEASE_VERSION)" RELEASE_PACKAGE_ARCH="$(lastword $(subst /, ,$(1)))" \
	    "$(NFPM)" package --config "$(RELEASE_NFPM_CONFIG)" --packager "$$packager" --target "$(RUST_RELEASE_DIR)/" || exit 1; \
	done
	rm -rf "$(RUST_RELEASE_DIR)/.package"

endef

.PHONY: release-packages
release-packages: release-nfpm-check ## Build the deb and rpm of each RELEASE_PACKAGE_PLATFORMS binary in dist/ with the pinned nfpm
	@test -n "$(SOURCE_DATE_EPOCH)" || { echo "SOURCE_DATE_EPOCH is empty: not in a git checkout?" >&2; exit 1; }
	$(foreach platform,$(RELEASE_PACKAGE_PLATFORMS),$(call _RELEASE_PACKAGE,$(platform)))

# checksums.txt covers every archive and package in dist/, sorted by name, the format goreleaser
# wrote: one cosign signature over it covers every artifact. Run on its own after the two above.
.PHONY: release-checksums
release-checksums: ## Write dist/checksums.txt over every archive and package in dist/
	cd "$(RUST_RELEASE_DIR)" && { \
	  files="$$(LC_ALL=C ls -1 -- *.tar.gz *.deb *.rpm)" && \
	  test -n "$$files" && \
	  printf '%s\n' "$$files" | while IFS= read -r file; do sha256sum -- "$$file"; done > checksums.txt; \
	}
	cat "$(RUST_RELEASE_DIR)/checksums.txt"

# The three above in order, each its own make run, so make -j cannot checksum an archive not
# written yet. The binaries must already be in dist/: rust-release-binaries and
# release-darwin-binary build them, on their own hosts.
.PHONY: release-dist
release-dist: ## Archive, package and checksum the release binaries already in dist/ (ordered, safe under make -j)
	$(MAKE) --no-print-directory release-archives
	$(MAKE) --no-print-directory release-packages
	$(MAKE) --no-print-directory release-checksums

# The Homebrew cask for the macOS archive in dist/, as the release pushes it to the tap.
.PHONY: release-cask
release-cask: ## Render the Homebrew cask for dist/'s darwin/arm64 archive into dist/monmux.rb
	"$(REPO_ROOT)/scripts/render-cask.sh" --version "$(RELEASE_VERSION)" \
	  --sha256 "$$(sha256sum < "$(call release_archive,darwin/arm64)" | cut -d' ' -f1)" > "$(RUST_RELEASE_DIR)/$(BIN_NAME).rb"

endif  # MK_LOCAL_RELEASE_INCLUDED
