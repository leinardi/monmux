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

//! Go's two ways of quoting text, which the Go generator used and the committed document and
//! release notes carry: `%#q` (backquoted where it can be) and `%q` (double-quoted).

/// The text in backquotes, as Go's `%#q` writes it, which Markdown renders as code; text that
/// cannot be backquoted (a backquote, a control character) is double-quoted instead.
pub(crate) fn backquoted(text: &str) -> String {
    let can_backquote = !text.chars().any(|character| {
        character == '`'
            || character == '\u{7F}'
            || character == '\u{FEFF}'
            || (character < ' ' && character != '\t')
    });
    if can_backquote {
        format!("`{text}`")
    } else {
        quoted(text)
    }
}

/// The text double-quoted with its quotes and backslashes escaped, as Go's `%q` writes printable
/// ASCII. A control character is escaped the way Rust escapes it, which differs from Go only in
/// the spelling of the escape; the catalog rules keep control characters out of rendered text.
pub(crate) fn quoted(text: &str) -> String {
    format!("{text:?}")
}
