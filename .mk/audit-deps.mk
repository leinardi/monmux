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

ifndef MK_LOCAL_AUDIT_DEPS_INCLUDED
MK_LOCAL_AUDIT_DEPS_INCLUDED := 1

# Local snippet (NOT part of make-common): check the dependencies this repository ships against
# known vulnerabilities: the crates with cargo-deny (audit-deps-rust), and, until the Go module is
# deleted at the Rust cutover, the Go modules with the tool the Go ecosystem publishes
# (audit-deps-go). The release workflow's audit job runs audit-deps, both, beside the build.
#
# audit-deps-rust is cargo-deny's advisories check, as configured in deny.toml: every crate in the
# graph against the RustSec advisory database, the same database cargo-audit reads, so cargo-audit
# would add nothing. It is not reachability-aware: any advisory against a crate in the graph
# counts, which is why every ignore in deny.toml carries a reason. RUST_DENY_ARGS (--workspace
# --locked, set in the Makefile over make-common's rust.mk default) checks every member's graph,
# not only the root package's, and fails on a stale Cargo.lock rather than resolving it again. The full
# cargo-deny check (licences, bans, sources too) is rust-deny, which CI's rust-linux job and the
# cargo-deny pre-commit hook run.
#
# What this is and is not. govulncheck is source-aware: it reports a vulnerable module only when
# the build actually reaches the affected symbol, so it answers "is this repository exposed", not
# "does a vulnerable version appear in the graph".
#
# It needs the network, and govulncheck over every package is too slow to run on every Go change.
# The pre-commit hook runs audit-deps-go, but only when go.mod or go.sum change; CI runs it on every
# pull request (the govulncheck job in .github/workflows/ci.yaml), and the release workflow runs
# audit-deps, both halves, beside the build.
#
# -test scans the test files as well. The tests ship in no binary, but they run on every developer
# machine and in CI, so a vulnerable path reached only from a test is still a path this repository
# executes.
#
# The version is pinned so two runs mean the same thing. Bump it deliberately.

GOVULNCHECK_VERSION ?= v1.8.0
GOVULNCHECK        ?= golang.org/x/vuln/cmd/govulncheck@$(GOVULNCHECK_VERSION)

.PHONY: audit-deps
audit-deps: audit-deps-rust audit-deps-go ## Scan the Rust and Go dependencies for known vulnerabilities (network required)

.PHONY: audit-deps-rust
audit-deps-rust: ## Check every crate against the RustSec advisories (cargo deny check advisories; network required)
	$(CARGO) deny $(RUST_DENY_ARGS) check advisories

.PHONY: audit-deps-go
audit-deps-go: ## Run the pinned govulncheck over every Go package, test files included
	$(GO) run $(GOVULNCHECK) -test ./...

endif  # MK_LOCAL_AUDIT_DEPS_INCLUDED
