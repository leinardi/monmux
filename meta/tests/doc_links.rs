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

//! The offline documentation check: every relative link and fragment in the project's Markdown
//! resolves. It reads files only and needs no network: a link to a missing file, to a heading that
//! is not there, or out of the repository fails the build. Headings are matched under GitHub's
//! slug rules, numbered on repetition, and explicit HTML anchors count too.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

/// A pattern compiled once; every pattern here is a literal, so a failure is a typo caught by the
/// first test run.
fn pattern(source: &str) -> Regex {
    Regex::new(source).unwrap_or_else(|error| panic!("the pattern {source:?}: {error}"))
}

// The link patterns spell out Go's RE2 `\s`, `[\t\n\f\r ]`: the regex crate's `\s` is Unicode
// whitespace, so a no-break space (U+00A0) would end an unbracketed destination early and a broken
// target would pass as its valid prefix.
static INLINE_LINK: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r#"!?\[[^\]]*\]\([\t\n\f\r ]*(<[^>]*>|[^)\t\n\f\r ]+)(?:[\t\n\f\r ]+"[^"]*")?[\t\n\f\r ]*\)"#,
    )
});
static REFERENCE_DEF: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^[\t\n\f\r ]{0,3}\[[^\]]+\]:[\t\n\f\r ]*(<[^>]*>|[^\t\n\f\r ]+)"));
static ATX_HEADING: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*$"));
static HTML_ANCHOR: LazyLock<Regex> = LazyLock::new(|| pattern(r#"<a\s+(?:id|name)="([^"]+)""#));
static CODE_SPAN: LazyLock<Regex> = LazyLock::new(|| pattern(r"`+[^`]*`+"));
static LINK_IN_HEADING: LazyLock<Regex> = LazyLock::new(|| pattern(r"!?\[([^\]]*)\]\([^)]*\)"));
static HTML_TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"<[^>]+>"));
static EDGE_UNDERLINE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(^|[^\p{L}\p{N}])_+|_+([^\p{L}\p{N}]|$)"));
/// A combining mark or connector punctuation (`_`, U+203F UNDERTIE, ...): kept, as GitHub and Go's
/// `unicode.Pc` keep them.
static MARK_OR_CONNECTOR: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[\p{M}\p{Pc}]$"));
static URI_SCHEME: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[a-zA-Z][a-zA-Z0-9+.-]*:"));

/// Directories that hold no Markdown the project authors: git's own, build output, and local tool
/// and agent state. They are skipped wherever they appear.
const SKIPPED_DIRS: &[&str] = &[
    ".git",
    ".idea",
    ".cache",
    ".arl",
    ".serena",
    ".claude",
    "target",
    "dist",
    "dist-notes",
    "node_modules",
    "vendor",
];

/// The lines of a Markdown file that are prose, with fenced code blocks blanked out so line numbers
/// still match the file.
fn prose_lines(content: &str) -> Vec<String> {
    let mut fence: Option<&str> = None;
    content
        .split('\n')
        .map(|line| {
            let trimmed = line.trim();
            if let Some(marker) = fence {
                if trimmed.starts_with(marker) {
                    fence = None;
                }
                return String::new();
            }
            if let Some(marker) = ["```", "~~~"]
                .into_iter()
                .find(|marker| trimmed.starts_with(marker))
            {
                fence = Some(marker);
                return String::new();
            }
            line.to_owned()
        })
        .collect()
}

/// The fragments a Markdown file defines: its headings under GitHub's slug rules, numbered on
/// repetition, and any explicit HTML anchors.
fn anchors(content: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for line in prose_lines(content) {
        for capture in HTML_ANCHOR.captures_iter(&line) {
            found.insert(capture[1].to_owned());
        }
        let Some(heading) = ATX_HEADING.captures(&line) else {
            continue;
        };
        let slug = slug(&heading[2]);
        let count = seen.entry(slug.clone()).or_insert(0);
        if *count > 0 {
            found.insert(format!("{slug}-{count}"));
        } else {
            found.insert(slug);
        }
        *count += 1;
    }
    found
}

/// The anchor GitHub generates for a heading: the rendered text, lower-cased, with everything but
/// letters, combining marks, numbers, connector punctuation (the underscore among it), spaces and
/// hyphens removed, and each space turned into a hyphen.
fn slug(heading: &str) -> String {
    render_text(heading)
        .to_lowercase()
        .chars()
        .filter_map(|character| match character {
            ' ' => Some('-'),
            '-' | '_' => Some(character),
            other
                if other.is_alphanumeric()
                    || MARK_OR_CONNECTOR.is_match(other.encode_utf8(&mut [0; 4])) =>
            {
                Some(other)
            }
            _ => None,
        })
        .collect()
}

/// The heading text as rendered: link targets, HTML tags, emphasis markers and code-span backticks
/// stripped, the code itself kept.
fn render_text(heading: &str) -> String {
    let mut text = String::new();
    let mut last = 0;
    for span in CODE_SPAN.find_iter(heading) {
        text.push_str(&strip_inline(&heading[last..span.start()]));
        text.push_str(span.as_str().trim_matches('`'));
        last = span.end();
    }
    text.push_str(&strip_inline(&heading[last..]));
    text
}

/// Link targets, HTML tags and emphasis markers removed from heading text outside code spans.
fn strip_inline(text: &str) -> String {
    let text = LINK_IN_HEADING.replace_all(text, "$1");
    let text = HTML_TAG.replace_all(&text, "");
    let text = text.replace('*', "");
    EDGE_UNDERLINE.replace_all(&text, "${1}${2}").into_owned()
}

/// The link targets on one prose line, inline code spans excluded.
fn targets(line: &str) -> Vec<String> {
    let line = CODE_SPAN.replace_all(line, "");
    let mut found: Vec<String> = INLINE_LINK
        .captures_iter(&line)
        .map(|capture| capture[1].trim_matches(['<', '>']).to_owned())
        .collect();
    if let Some(capture) = REFERENCE_DEF.captures(&line) {
        found.push(capture[1].trim_matches(['<', '>']).to_owned());
    }
    found
}

/// A slash-separated relative path with "." and ".." resolved lexically, as Go's path.Clean
/// resolves them: a ".." that climbs above the start is kept, so the caller can see it leaves.
fn clean(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    }
}

/// Resolves links against a repository root, reading each linked document's anchors once.
struct Checker {
    root: PathBuf,
    anchors: HashMap<String, BTreeSet<String>>,
}

impl Checker {
    fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            anchors: HashMap::new(),
        }
    }

    /// The broken links of the Markdown file at a slash-separated path relative to the root, one
    /// line each: the file, the line number and what is wrong, separated by colons.
    fn check_file(&mut self, rel: &str) -> Vec<String> {
        let content = fs::read_to_string(self.root.join(rel))
            .unwrap_or_else(|error| panic!("reading {rel}: {error}"));
        let mut problems = Vec::new();
        for (index, line) in prose_lines(&content).iter().enumerate() {
            for target in targets(line) {
                if let Some(message) = self.check_target(rel, &target) {
                    problems.push(format!("{rel}:{}: {message}", index + 1));
                }
            }
        }
        problems
    }

    /// What is wrong with one link target of the file at "rel", if anything. Paths resolve
    /// logically, against the linking file's own directory, and then through any symlink on disk.
    fn check_target(&mut self, rel: &str, target: &str) -> Option<String> {
        if URI_SCHEME.is_match(target) || target.starts_with("//") {
            return None;
        }
        let (file, fragment) = target.split_once('#').unwrap_or((target, ""));
        let mut resolved = rel.to_owned();
        if !file.is_empty() {
            resolved = if let Some(absolute) = file.strip_prefix('/') {
                clean(absolute)
            } else {
                let directory = rel.rsplit_once('/').map_or("", |(directory, _)| directory);
                clean(&format!("{directory}/{file}"))
            };
            if resolved == ".." || resolved.starts_with("../") {
                return Some(format!("link {target:?} leaves the repository"));
            }
            if !self.root.join(&resolved).exists() {
                return Some(format!("link {target:?}: {resolved} does not exist"));
            }
        }
        if fragment.is_empty()
            || Path::new(&resolved)
                .extension()
                .is_none_or(|extension| extension != "md")
        {
            return None;
        }
        let root = &self.root;
        let known = self.anchors.entry(resolved.clone()).or_insert_with(|| {
            anchors(
                &fs::read_to_string(root.join(&resolved))
                    .unwrap_or_else(|error| panic!("reading {resolved}: {error}")),
            )
        });
        if known.contains(fragment) {
            None
        } else {
            Some(format!(
                "link {target:?}: {resolved} has no heading or anchor #{fragment}"
            ))
        }
    }
}

/// Appends the Markdown files under "directory" to "files", as slash-separated paths relative to
/// "root". Symlinks are not followed, so .claude/skills, a link to .agents/skills, would be read
/// once, under .agents.
fn walk(root: &Path, directory: &Path, files: &mut Vec<String>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("listing {}: {error}", directory.display()));
    for entry in entries {
        let entry =
            entry.unwrap_or_else(|error| panic!("listing {}: {error}", directory.display()));
        let kind = entry
            .file_type()
            .unwrap_or_else(|error| panic!("{}: {error}", entry.path().display()));
        let path = entry.path();
        if kind.is_dir() {
            let name = entry.file_name();
            if !SKIPPED_DIRS.iter().any(|skipped| name == *skipped) {
                walk(root, &path, files);
            }
        } else if kind.is_file() && path.extension().is_some_and(|extension| extension == "md") {
            let relative = path
                .strip_prefix(root)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            let parts: Vec<String> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            files.push(parts.join("/"));
        }
    }
}

/// Every Markdown file of the repository at "root", sorted.
fn markdown_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    walk(root, root, &mut files);
    files.sort();
    files
}

/// Go: `TestRelativeLinksResolve`
#[test]
fn every_relative_link_resolves() {
    let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let files = markdown_files(&root);
    // A walk that finds nothing would pass while checking nothing.
    for required in ["README.md", "AGENTS.md", "docs/architecture.md"] {
        assert!(
            files.iter().any(|file| file == required),
            "the walk did not reach {required}; it found {files:?}"
        );
    }
    let mut checker = Checker::new(&root);
    let problems: Vec<String> = files
        .iter()
        .flat_map(|file| checker.check_file(file))
        .collect();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The link check is not blind, on a scratch tree.
///
/// Go: `TestCheckerFindsBrokenLinks`
#[test]
fn broken_links_are_found() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let content = [
        "# Title",
        "## 1. Section — `monmux switch`",
        "[ok](b.md#heading-two) [ok](#1-section--monmux-switch) [ok](https://example.com/missing)",
        "[broken file](missing.md) [broken anchor](b.md#nope) `[in code](missing-too.md)`",
        "```text",
        "[in a fence](missing-three.md)",
        "```",
        "[outside](../outside.md)",
        "[nbsp](b.md\u{a0}x) [angle](<b.md>) [angle anchor](<b.md#heading-two>)",
        "[ref]: b.md\u{a0}y",
        "[angle ref]: <b.md>",
    ]
    .join("\n");
    fs::write(directory.path().join("a.md"), content).expect("a.md");
    fs::write(directory.path().join("b.md"), "# Heading Two\n").expect("b.md");
    let problems = Checker::new(directory.path()).check_file("a.md");
    assert_eq!(
        problems,
        [
            r#"a.md:4: link "missing.md": missing.md does not exist"#,
            r#"a.md:4: link "b.md#nope": b.md has no heading or anchor #nope"#,
            r#"a.md:8: link "../outside.md" leaves the repository"#,
            "a.md:9: link \"b.md\\u{a0}x\": b.md\u{a0}x does not exist",
            "a.md:10: link \"b.md\\u{a0}y\": b.md\u{a0}y does not exist",
        ]
    );
}

/// The GitHub slug rules the anchors follow.
///
/// Go: `TestSlug`
#[test]
fn headings_slug_as_github_does() {
    for (heading, want) in [
        (
            "HARD RULE: no monitor writes by any AI agent",
            "hard-rule-no-monitor-writes-by-any-ai-agent",
        ),
        ("Linux, on DisplayPort", "linux-on-displayport"),
        (
            "Hardware validation — for a human, by hand",
            "hardware-validation--for-a-human-by-hand",
        ),
        ("`--unsafe-model`", "--unsafe-model"),
        (
            "**Bold** and _emphasis_ with snake_case",
            "bold-and-emphasis-with-snake_case",
        ),
        ("[Linked](other.md) heading", "linked-heading"),
        ("Ünïcode Lëtters Stay", "ünïcode-lëtters-stay"),
        ("Cafe\u{301} Decomposed", "cafe\u{301}-decomposed"),
        ("A\u{203F}B", "a\u{203F}b"),
    ] {
        assert_eq!(slug(heading), want, "{heading:?}");
    }
}

/// Go's path.Clean, as the resolution uses it.
#[test]
fn paths_clean_lexically() {
    for (path, want) in [
        ("docs/./a.md", "docs/a.md"),
        ("docs/../a.md", "a.md"),
        ("/../a.md", "../a.md"),
        ("docs/../../a.md", "../a.md"),
        ("", "."),
    ] {
        assert_eq!(clean(path), want, "{path:?}");
    }
}
