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

# Local snippet (NOT part of make-common): check the crates this repository ships against known
# vulnerabilities with cargo-deny. The release workflow's audit job runs audit-deps beside the
# build, CI's audit job on a pull request that changes one of its inputs (as .github/ci-changes.rules
# decides), and scheduled-scan.yaml every week.
#
# audit-deps-rust is cargo-deny's advisories check, as configured in deny.toml: every crate in the
# graph against the RustSec advisory database, the same database cargo-audit reads, so cargo-audit
# would add nothing. It is not reachability-aware: any advisory against a crate in the graph
# counts, which is why every ignore in deny.toml carries a reason. RUST_DENY_ARGS (make-common's
# rust.mk default, --workspace) checks every member's graph, not only the root package's, and
# --locked fails on a stale Cargo.lock rather than resolving it again, as rust-deny does. The full
# cargo-deny check (licences, bans, sources too) is rust-deny, as the cargo-deny pre-commit hook runs
# it; CI's rust-linux job runs make-common's rust-deny-offline, everything but the advisories.
#
# It needs the network: the advisory database is fetched at run time, so two runs on the same
# Cargo.lock can disagree when an advisory was published in between. That is the point of running
# it again at release time and every week.

.PHONY: audit-deps
audit-deps: audit-deps-rust ## Scan the crates for known vulnerabilities (network required)

.PHONY: audit-deps-rust
audit-deps-rust: ## Check every crate against the RustSec advisories (cargo deny check advisories; network required)
	$(CARGO) deny --locked $(RUST_DENY_ARGS) check advisories

endif  # MK_LOCAL_AUDIT_DEPS_INCLUDED
