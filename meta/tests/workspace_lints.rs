/*
 * Copyright 2026 Roberto Leinardi.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     https://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

//! Every workspace member obeys the lint set: the root manifest declares `[workspace.lints]`, and a
//! package only obeys it when its own manifest opts in, since `[lints]` is not inherited. A member
//! that forgets `[lints] workspace = true` builds and passes clippy with the default lints,
//! silently. The negative controls run the same check on altered copies of the real manifests in a
//! temporary directory.

use meta::edited;
use repo_meta::workspace::lint_opt_in;
use repo_meta::{Repo, report, strings};

/// The members, in order: a new crate is added to this list by the change that brings it in.
const MEMBERS: &[&str] = &[".", "crates/catalog-gen", "crates/monmux-input", "meta"];

#[test]
fn every_workspace_member_opts_into_the_workspace_lints() {
    let problems = lint_opt_in(&meta::repo(), Some(MEMBERS));
    assert!(problems.is_empty(), "{}", report(&problems));
}

/// The lint opt-in of a copy of the workspace whose root manifest is `root` and whose `meta`
/// member's is `member`.
fn copy_problems(root: &str, member: &str) -> Vec<String> {
    let directory =
        tempfile::tempdir().unwrap_or_else(|error| panic!("create a temporary directory: {error}"));
    let write = |relative: &str, content: &str| {
        let path = directory.path().join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|error| panic!("create {}: {error}", parent.display()));
        }
        std::fs::write(&path, content)
            .unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
    };
    write("Cargo.toml", root);
    write("meta/Cargo.toml", member);
    for crate_manifest in [
        "crates/catalog-gen/Cargo.toml",
        "crates/monmux-input/Cargo.toml",
    ] {
        write(crate_manifest, &meta::repo().read(crate_manifest));
    }
    strings(&lint_opt_in(&Repo::new(directory.path()), Some(MEMBERS)))
}

#[test]
fn lint_opt_in_rejects_each_escape() {
    let repo = meta::repo();
    let (root, member) = (repo.read("Cargo.toml"), repo.read("meta/Cargo.toml"));
    assert_eq!(copy_problems(&root, &member), Vec::<String>::new());
    let opt_in = "[lints]\nworkspace = true\n";
    for (name, root, member, want) in [
        (
            "a member without the opt-in",
            root.clone(),
            edited(&member, opt_in, ""),
            "meta/Cargo.toml",
        ),
        (
            "the root package without the opt-in",
            edited(&root, opt_in, ""),
            member.clone(),
            "Cargo.toml",
        ),
        (
            "a glob member",
            edited(
                &root,
                "members = [\".\", \"crates/catalog-gen\", \"crates/monmux-input\", \"meta\"]",
                "members = [\".\", \"crates/*\", \"meta\"]",
            ),
            member.clone(),
            "is a glob",
        ),
        (
            "no clippy lints",
            edited(&root, "[workspace.lints.clippy]", "[workspace.lints.other]"),
            member.clone(),
            "[workspace.lints.clippy] is missing",
        ),
    ] {
        let problems = copy_problems(&root, &member);
        assert!(
            problems.iter().any(|problem| problem.contains(want)),
            "{name}: want a problem containing {want:?}, got {problems:?}"
        );
    }
}
