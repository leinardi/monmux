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

//! The backend vocabulary's tests, and the helpers the backends' own tests share.

use std::path::Path;

use monmux_input::Name;

use crate::catalog::{self, Match, Operation};
use crate::edid::Identity;

mod check;
mod command;
mod fixtures;
mod toolpath;

/// The repository's test fixtures.
pub(crate) const TESTDATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/testdata");

/// The synthetic LG 38WR85QC-W EDID every backend test starts from.
pub(crate) const LG_EDID: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/testdata/backend/lg-38wr85qc-w.edid"
));

/// The catalog's operation for `input` on the model `identity` matches.
pub(crate) fn operation_for(identity: &Identity, input: &str) -> Operation {
    let Match::Exact(model) = catalog::match_identity(identity) else {
        panic!("the tested model no longer matches {identity:?}");
    };
    model
        .operation(input.parse().expect("a well-formed input name"))
        .unwrap_or_else(|| panic!("{} is no longer enabled for {input}", model.full_name()))
}

/// The tested LG's USB-C operation, through the identity it reports over DisplayPort.
pub(crate) fn lg_operation() -> Operation {
    operation_for(
        &Identity {
            manufacturer: "GSM".to_owned(),
            product_code: 0x77D3,
            ..Identity::default()
        },
        "usb-c",
    )
}

/// The planned commands of a golden file under tests/testdata/argv/: every line that is not a
/// comment, in order. tests/testdata/argv/README.md documents the format.
pub(crate) fn golden_argv(golden: &str) -> Vec<&str> {
    golden
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect()
}

/// One line of a golden argv file: the fixture, the display's label, the input, then the
/// arguments, separated by tabs.
pub(crate) fn argv_line(fixture: &str, label: &str, input: Name, args: &[String]) -> String {
    let mut fields = vec![fixture.to_owned(), label.to_owned(), input.to_string()];
    fields.extend_from_slice(args);
    fields.join("\t")
}

/// Bytes as lowercase hex, the form `--edid` takes and a SHA-256 is printed in.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02x}").expect("writing to a string");
        text
    })
}

/// Creates `path` and its parents, writable by their owner only, whatever the umask.
pub(crate) fn mkdir(path: &Path) {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o755)
        .create(path)
        .unwrap_or_else(|error| panic!("creating {path:?}: {error}"));
    chmod(path, 0o755);
}

/// Writes `contents` to `path` with permission bits `mode`.
pub(crate) fn write(path: &Path, contents: &[u8], mode: u32) {
    std::fs::write(path, contents).unwrap_or_else(|error| panic!("writing {path:?}: {error}"));
    chmod(path, mode);
}

/// Sets the permission bits of `path`.
pub(crate) fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
        .unwrap_or_else(|error| panic!("chmod {path:?}: {error}"));
}
