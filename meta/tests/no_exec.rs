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

//! No test can start a process: the fourth layer of the no-exec guard (docs/internal/rust-port.md,
//! "The no-exec guard"). AGENTS.md: tests never execute any external binary. The real runner lives
//! in the binary target only, and this scan, which reads files and starts nothing, fails if any
//! test code reaches for a process another way: the process API, a binary under test
//! (`CARGO_BIN_EXE_*`), a crate that runs one, or the binary's own modules. It also holds the
//! library free of the real runner, and the meta-tests free of repo-meta's helpers that run git or
//! cargo.
//!
//! Plain comment lines are not code, so they are skipped: the docs may name what the code may not.
//! Doc comments are prose too, except the code in their fenced (backtick or tilde) and indented blocks: a
//! doctest is compiled and run by `cargo test`, and clippy does not lint it, so that code is held to
//! the test-code list.

/// This file: it holds the lists below, so it names everything it forbids.
const SELF: &str = "meta/tests/no_exec.rs";

/// The real runner's file, whose test module is the guard's own test surface: it may name
/// `SystemRunner`, and must then still assert the test-build refusal.
const SYSTEM_RUNNER: &str = "src/bin_support/system_runner.rs";

/// What no test code may name: the process API, the binary under test, the crates that run a
/// binary, the binary's own modules and the real runner.
const TEST_CODE_FORBIDDEN: &[&str] = &[
    "process::",
    "Command::new",
    "CARGO_BIN_EXE_",
    "assert_cmd",
    "escargot",
    "trycmd",
    "snapbox::cmd",
    "bin_support",
    "SystemRunner",
];

/// What the library may not name: it holds no real runner and no process API at all.
const LIBRARY_FORBIDDEN: &[&str] = &["bin_support", "SystemRunner", "process::", "Command::new"];

/// A grouped import that reaches the process module without naming `process::`, such as
/// `use std::{fs, process};`, possibly over several lines.
const GROUPED_PROCESS_IMPORT: &str = r"(?s)\bstd\s*::\s*\{[^}]*\bprocess\b";

/// repo-meta's helpers that start git or cargo; the meta-tests use only its file-reading checks.
const META_FORBIDDEN: &[&str] = &[
    "ScratchRepo",
    "scratch::",
    ".tracked(",
    "::tracked",
    "tracked_or_new",
    "boundary::",
    "git_command",
    "testenv_core",
];

/// Crates that run a binary, refused as a dependency of any member.
/// Both the key form (`assert_cmd = "2"`) and the table form (`[dev-dependencies.assert_cmd]`).
const CRATES_FORBIDDEN: &str = r"(?m)(^\s*|^\s*\[[^\]]*dependencies\.)(assert_cmd|assert-cmd|escargot|trycmd|snapbox|rexpect|duct)\s*(=|\.|\])";

/// The lines of `text` that are code, not comments.
fn code_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines()
        .enumerate()
        .map(|(index, line)| (index + 1, line))
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
}

/// The code lines of `text`'s doc comments (`///` and `//!`): the doctests. A fenced block is one,
/// and so is an indented block, which rustdoc compiles and runs as well: a line indented four
/// columns or more after the comment marker, opened by a blank doc line (an indented line cannot
/// interrupt a paragraph) and running on over indented and blank lines. Indentation is counted
/// from the marker, before rustdoc removes the common indentation of the comment, so the scan
/// reads more as code than rustdoc does, never less.
fn doctest_lines(text: &str) -> Vec<(usize, String)> {
    let mut fence: Option<(char, usize)> = None;
    let mut indented = false;
    let mut after_blank = false;
    let mut lines = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        let Some(doc) = trimmed
            .strip_prefix("///")
            .or_else(|| trimmed.strip_prefix("//!"))
        else {
            fence = None;
            indented = false;
            after_blank = false;
            continue;
        };
        let blank = doc.trim().is_empty();
        // Rustdoc follows CommonMark: either fence style opens a block, and only a run of the same
        // character, at least as long as the opener and followed by nothing but whitespace, closes it.
        let run = fence_run(doc);
        if let (None, Some((character, length, _))) = (fence, run) {
            fence = Some((character, length));
            indented = false;
        } else if let Some((character, length)) = fence {
            let closes = run.is_some_and(|(close, close_length, rest)| {
                close == character && close_length >= length && rest.trim().is_empty()
            });
            if closes {
                fence = None;
            } else {
                lines.push((index + 1, doc.to_owned()));
            }
        } else if !blank && indentation(doc) >= 4 && (indented || after_blank) {
            indented = true;
            lines.push((index + 1, doc.to_owned()));
        } else if !blank {
            indented = false;
        }
        after_blank = blank;
    }
    lines
}

/// A code fence on a doc line: its character, the length of its run, and what follows the run.
fn fence_run(doc: &str) -> Option<(char, usize, &str)> {
    let line = doc.trim_start();
    let character = line
        .chars()
        .next()
        .filter(|first| matches!(first, '`' | '~'))?;
    let length = line.chars().take_while(|next| *next == character).count();
    (length >= 3).then(|| (character, length, &line[length..]))
}

/// The columns of leading whitespace of a doc line, a tab counting to the next multiple of four.
fn indentation(doc: &str) -> usize {
    let mut columns = 0;
    for character in doc.chars() {
        match character {
            ' ' => columns += 1,
            '\t' => columns += 4 - columns % 4,
            _ => break,
        }
    }
    columns
}

/// Every line of `text` (lines numbered from `first`) that names one of `forbidden`.
fn hits(path: &str, text: &str, first: usize, forbidden: &[&str], why: &str) -> Vec<String> {
    code_lines(text)
        .flat_map(|(number, line)| {
            forbidden
                .iter()
                .filter(move |token| line.contains(**token))
                .map(move |token| format!("{path}:{}: names {token}; {why}", number + first - 1))
        })
        .collect()
}

/// Whether `path` is a source file held to the test-code list from top to bottom: an integration
/// test, a bench, an example, a build script, the meta crate, a separate crate's sources, or a
/// `tests.rs` module file under `src/`.
fn all_test_code(path: &str) -> bool {
    ["tests/", "benches/", "examples/", "meta/", "crates/"]
        .iter()
        .any(|prefix| path.starts_with(prefix))
        || path == "build.rs"
        || (path.starts_with("src/") && (path.ends_with("/tests.rs") || path.contains("/tests/")))
}

/// The problems of one manifest: a dependency on a crate that runs a binary.
fn manifest_problems(path: &str, text: &str) -> Vec<String> {
    repo_meta::pattern(CRATES_FORBIDDEN)
        .captures(text)
        .map(|found| {
            format!(
                "{path}: depends on {}, which runs a binary; tests never execute one",
                &found[2]
            )
        })
        .into_iter()
        .collect()
}

/// The problems of a doctest, a grouped process import and the meta-tests' git helpers: the checks
/// that apply to a Rust file wherever it is.
fn anywhere_problems(path: &str, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let in_bin = path == "src/main.rs" || path.starts_with("src/bin_support/");
    if !in_bin && repo_meta::pattern(GROUPED_PROCESS_IMPORT).is_match(text) {
        problems.push(format!(
            "{path}: imports std's process module in a group; only the binary's runner may"
        ));
    }
    for (number, line) in doctest_lines(text) {
        for token in TEST_CODE_FORBIDDEN
            .iter()
            .filter(|token| line.contains(**token))
        {
            problems.push(format!(
                "{path}:{number}: a doctest names {token}; tests never execute an external binary"
            ));
        }
    }
    if path.starts_with("meta/") {
        problems.extend(hits(
            path,
            text,
            1,
            META_FORBIDDEN,
            "the meta-tests start no git or cargo process",
        ));
    }
    problems
}

/// The problems of the inline test module of `path` (`module`, starting on line `first`).
fn test_module_problems(path: &str, module: &str, first: usize, library: bool) -> Vec<String> {
    let why = "tests never execute an external binary";
    if path == SYSTEM_RUNNER {
        let allowed: Vec<&str> = TEST_CODE_FORBIDDEN
            .iter()
            .copied()
            .filter(|token| *token != "SystemRunner")
            .collect();
        let mut problems = hits(path, module, first, &allowed, why);
        if !module.contains("Disabled::TestBuild") {
            problems.push(format!(
                "{path}: its tests may name SystemRunner only to assert that it refuses in a test \
                 build, and no longer assert Disabled::TestBuild"
            ));
        }
        return problems;
    }
    // In the library the whole file was already held to the library list.
    let forbidden: Vec<&str> = TEST_CODE_FORBIDDEN
        .iter()
        .copied()
        .filter(|token| !library || !LIBRARY_FORBIDDEN.contains(token))
        .collect();
    hits(path, module, first, &forbidden, why)
}

/// What is wrong with the given files (path relative to the root, content).
fn problems(files: &[(String, String)]) -> Vec<String> {
    let mut problems = Vec::new();
    for (path, text) in files {
        let path = path.as_str();
        if path == SELF {
            continue;
        }
        if path.ends_with("Cargo.toml") {
            problems.extend(manifest_problems(path, text));
            continue;
        }
        problems.extend(anywhere_problems(path, text));
        if all_test_code(path) {
            problems.extend(hits(
                path,
                text,
                1,
                TEST_CODE_FORBIDDEN,
                "tests never execute an external binary",
            ));
            continue;
        }
        let library = path.starts_with("src/")
            && path != "src/main.rs"
            && !path.starts_with("src/bin_support/");
        if library {
            problems.extend(hits(
                path,
                text,
                1,
                LIBRARY_FORBIDDEN,
                "the library holds no real runner and starts no process",
            ));
        }
        // An inline test module: everything from the first #[cfg(test)] on is test code.
        if let Some(start) = text.find("#[cfg(test)]") {
            let first = text[..start].lines().count() + 1;
            problems.extend(test_module_problems(path, &text[start..], first, library));
        }
    }
    problems
}

/// The files the scan reads: every Rust source and manifest of the workspace.
fn files() -> Vec<(String, String)> {
    let repo = meta::repo();
    let mut paths = vec!["Cargo.toml".to_owned()];
    for directory in ["src", "meta", "tests", "benches", "examples", "crates"] {
        if repo.path(directory).is_dir() {
            paths.extend(repo.files_under(directory, &[".rs", "Cargo.toml"]));
        }
    }
    if repo.path("build.rs").is_file() {
        paths.push("build.rs".to_owned());
    }
    repo.read_all(&paths)
}

#[test]
fn no_test_can_start_a_process() {
    let files = files();
    assert!(
        files.iter().any(|(path, _)| path == SYSTEM_RUNNER)
            && files
                .iter()
                .any(|(path, _)| path.starts_with("meta/tests/")),
        "the scan did not reach the runner or the meta-tests, so it proves nothing"
    );
    let problems = problems(&files);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// One planted way around the guard: a name, the file and its text, and the problem it must raise.
type Case = (&'static str, &'static str, String, &'static str);

/// The ways around the guard that an edit to a test or a source file could take.
fn source_cases() -> Vec<Case> {
    vec![
        (
            "an integration test running the binary",
            "tests/cli.rs",
            "let bin = env!(\"CARGO_BIN_EXE_monmux\");".to_owned(),
            "CARGO_BIN_EXE_",
        ),
        (
            "an integration test spawning",
            "tests/cli.rs",
            "let child = std::process::Command::new(\"x\");".to_owned(),
            "process::",
        ),
        (
            "a tests.rs module spawning",
            "src/backend/exec/tests.rs",
            "let child = Command::new(\"x\");".to_owned(),
            "Command::new",
        ),
        (
            "an inline test module spawning",
            "src/edid.rs",
            "fn parse() {}\n#[cfg(test)]\nmod tests {\n    use std::process::Command;\n}".to_owned(),
            "src/edid.rs:4: names process::",
        ),
        (
            "the library reaching the real runner",
            "src/cli/mod.rs",
            "use crate::bin_support::system_runner::SystemRunner;".to_owned(),
            "bin_support",
        ),
        (
            "the library using the process API",
            "src/cli/mod.rs",
            "use std::process::Command;".to_owned(),
            "process::",
        ),
        (
            "the library spawning through a re-export",
            "src/cli/mod.rs",
            "let child = Command::new(path);".to_owned(),
            "Command::new",
        ),
        (
            "a grouped import over several lines",
            "src/cli/mod.rs",
            "use std::{\n    fs,\n    process as proc,\n};".to_owned(),
            "imports std's process module in a group",
        ),
        (
            "a library doctest spawning",
            "src/backend/mod.rs",
            "/// ```\n/// std::process::Command::new(\"/usr/bin/ddcutil\").status();\n/// ```\npub struct Backend;"
                .to_owned(),
            "src/backend/mod.rs:2: a doctest names process::",
        ),
        (
            "an indented library doctest spawning",
            "src/backend/mod.rs",
            "/// Runs it:\n///\n///     std::process::Command::new(\"/usr/bin/ddcutil\").status();\npub struct Backend;"
                .to_owned(),
            "src/backend/mod.rs:3: a doctest names process::",
        ),
        (
            "an indented module doctest spawning, on its block's second line",
            "src/lib.rs",
            "//! Runs it:\n//!\n//!     let path = \"/usr/bin/ddcutil\";\n//!\n//!     Command::new(path).status();\n"
                .to_owned(),
            "src/lib.rs:5: a doctest names Command::new",
        ),
        (
            "a bench running the binary",
            "benches/switch.rs",
            "let path = env!(\"CARGO_BIN_EXE_monmux\");".to_owned(),
            "CARGO_BIN_EXE_",
        ),
        (
            "an example spawning",
            "examples/run.rs",
            "let child = Command::new(\"x\");".to_owned(),
            "Command::new",
        ),
        (
            "a build script spawning",
            "build.rs",
            "fn main() { let child = Command::new(\"git\"); }".to_owned(),
            "Command::new",
        ),
        (
            "a crate's test running a binary",
            "crates/catalog-gen/tests/x.rs",
            "let path = env!(\"CARGO_BIN_EXE_relnotes\");".to_owned(),
            "CARGO_BIN_EXE_",
        ),
    ]
}

/// The ways around the guard through a manifest, the meta-tests or the runner's own tests.
/// Doctests in the fence style the other cases do not use, and fences that only look closed.
fn fence_cases() -> Vec<Case> {
    vec![
        (
            "a doctest behind a shorter fence inside a longer one",
            "src/backend/mod.rs",
            "/// ~~~~\n/// let _ = r#\"\n/// ~~~\n/// \"#;\n/// std::process::Command::new(\"/bin/true\").status();\n/// ~~~~\npub struct Backend;"
                .to_owned(),
            "src/backend/mod.rs:5: a doctest names process::",
        ),
        (
            "a doctest behind a fence run followed by text",
            "src/backend/mod.rs",
            "/// ```\n/// let _ = \"\n/// ``` not a close\n/// \";\n/// std::process::Command::new(\"/bin/true\").status();\n/// ```\npub struct Backend;"
                .to_owned(),
            "src/backend/mod.rs:5: a doctest names process::",
        ),
            (
                "a tilde-fenced library doctest spawning, behind a backtick line inside the fence",
                "src/backend/mod.rs",
                "/// ~~~\n/// // ``` does not close a tilde fence\n/// std::process::Command::new(\"/usr/bin/ddcutil\").status();\n/// ~~~\npub struct Backend;"
                    .to_owned(),
                "src/backend/mod.rs:3: a doctest names process::",
            ),
    ]
}

fn other_cases(runner: &str) -> Vec<Case> {
    vec![
        (
            "a crate that runs the binary",
            "Cargo.toml",
            "[dev-dependencies]\nassert_cmd = \"2\"\n".to_owned(),
            "depends on assert_cmd",
        ),
        (
            "a table-form dependency",
            "meta/Cargo.toml",
            "[dev-dependencies.assert_cmd]\nversion = \"2\"\n".to_owned(),
            "depends on assert_cmd",
        ),
        (
            "a meta-test listing files through git, as an associated function",
            "meta/tests/x.rs",
            "let files = repo_meta::Repo::tracked(&meta::repo(), &[]);".to_owned(),
            "names ::tracked",
        ),
        (
            "a meta-test running git",
            "meta/tests/x.rs",
            "let scratch = ScratchRepo::new();".to_owned(),
            "ScratchRepo",
        ),
        (
            "the runner's tests no longer asserting the refusal",
            SYSTEM_RUNNER,
            meta::edited(runner, "Disabled::TestBuild", "Disabled::NoExecEnv"),
            "no longer assert Disabled::TestBuild",
        ),
        (
            "the runner's tests spawning",
            SYSTEM_RUNNER,
            format!("{runner}\n#[cfg(test)]\nmod more {{ fn x() {{ Command::new(\"x\"); }} }}"),
            "Command::new",
        ),
    ]
}

/// Each way around the guard is caught, and the unedited runner and plain comments pass.
#[test]
fn each_way_to_a_process_is_caught() {
    let runner = meta::repo().read(SYSTEM_RUNNER);
    let file = |path: &str, text: &str| vec![(path.to_owned(), text.to_owned())];
    assert_eq!(
        problems(&file(SYSTEM_RUNNER, &runner)),
        Vec::<String>::new()
    );
    assert!(problems(&file("tests/cli.rs", "// CARGO_BIN_EXE_ in a comment")).is_empty());
    assert!(
        problems(&file(
            "src/lib.rs",
            "//! the real runner is in src/bin_support/"
        ))
        .is_empty()
    );
    // An indented line that continues a paragraph is prose, not an indented code block.
    assert!(
        problems(&file(
            "src/lib.rs",
            "//! Nothing here calls\n//!     Command::new; the binary's runner does.\n"
        ))
        .is_empty()
    );
    for (name, path, text, want) in source_cases()
        .into_iter()
        .chain(fence_cases())
        .chain(other_cases(&runner))
    {
        let found = problems(&file(path, &text));
        assert!(
            found.iter().any(|problem| problem.contains(want)),
            "{name}: want a problem containing {want:?}, got {found:?}"
        );
    }
}
