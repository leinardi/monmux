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

# The supported-monitor catalog is written in catalog/models.yaml and rendered by catalog-gen into
# two committed files: src/catalog/models_gen.rs, and the region between the BEGIN GENERATED and
# END GENERATED markers of docs/compatibility.md. Run catalog-generate after editing the YAML and
# commit everything it rewrites; the drift tests (crates/catalog-gen/tests/drift.rs) fail the build
# when either file disagrees with the YAML. It reads the YAML, rewrites those two files and touches
# no monitor.
CATALOG_YAML ?= catalog/models.yaml
CATALOG_RS   ?= src/catalog/models_gen.rs
CATALOG_DOC  ?= docs/compatibility.md

CATALOG_GEN := cargo run --locked --quiet -p catalog-gen --bin catalog-gen --

.PHONY: catalog-generate
catalog-generate: ## Re-render src/catalog/models_gen.rs and the docs/compatibility.md region from the catalog YAML
	$(CATALOG_GEN) --input $(CATALOG_YAML) --output $(CATALOG_RS) --doc $(CATALOG_DOC)

.PHONY: catalog-check
catalog-check: ## Fail when models_gen.rs or the docs/compatibility.md region differs from a fresh rendering
	$(CATALOG_GEN) --input $(CATALOG_YAML) --output $(CATALOG_RS) --doc $(CATALOG_DOC) --check

endif  # MK_LOCAL_CATALOG_INCLUDED
