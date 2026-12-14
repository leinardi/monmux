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

ifndef MK_LOCAL_CATALOG_INCLUDED
MK_LOCAL_CATALOG_INCLUDED := 1

# The Rust catalog (docs/internal/rust-port.md, "Catalog ownership during coexistence").
# catalog-gen renders the catalog file into src/catalog/models_gen.rs and writes nothing else: until
# the cutover the Go generator (make go-generate) owns the generated region of
# docs/compatibility.md, which the Rust parity test only reads. Commit what it rewrites; the drift
# test fails the build when the two disagree. It reads one file and writes one, and touches no
# monitor.
CATALOG_YAML ?= internal/catalog/models.yaml
CATALOG_RS   ?= src/catalog/models_gen.rs

CATALOG_GEN := cargo run --locked --quiet -p catalog-gen --bin catalog-gen --

.PHONY: catalog-generate
catalog-generate: ## Re-render src/catalog/models_gen.rs from the catalog YAML (Rust)
	$(CATALOG_GEN) --input $(CATALOG_YAML) --output $(CATALOG_RS)

.PHONY: catalog-check
catalog-check: ## Fail when src/catalog/models_gen.rs differs from a fresh rendering (Rust)
	$(CATALOG_GEN) --input $(CATALOG_YAML) --output $(CATALOG_RS) --check

endif  # MK_LOCAL_CATALOG_INCLUDED
