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

//! monmux's configuration file. There is very little of it on purpose: a serial to pin to, and
//! where the two external tools live.
//!
//! Nothing here can widen what monmux is willing to do. The catalog decides which monitors and
//! inputs are write-enabled and is compiled into the binary; the backend is chosen by the operating
//! system. A configuration file can narrow a request or point at a different binary, and that is
//! all, which is why an unknown key is an error rather than something to ignore.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use config_layer::yaml::{self, Booleans, FileError, MissingFile};
use config_layer::{Location, Map, Node, Origin, Raw};

/// The environment variable that relocates the configuration home.
pub const XDG_CONFIG_HOME: &str = "XDG_CONFIG_HOME";
/// monmux's directory inside the configuration home.
pub const DIRECTORY: &str = "monmux";
/// The configuration file.
pub const FILE_NAME: &str = "config.yaml";

/// The whole of monmux's configuration; an absent or empty key is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    /// Pins every switch to one physical unit. It matches the alphanumeric serial string only,
    /// exactly as `--serial` does.
    pub serial: Option<String>,
    /// The ddcutil binary, for a Linux system where it is not on PATH or a specific build must be
    /// used.
    pub ddcutil_path: Option<PathBuf>,
    /// The same for m1ddc on macOS.
    pub m1ddc_path: Option<PathBuf>,
}

/// Why the configuration could not be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Neither `XDG_CONFIG_HOME` nor `HOME` names an absolute directory.
    #[error("cannot locate the configuration file: neither {XDG_CONFIG_HOME} nor HOME is set")]
    NoHome,
    /// The file exists but cannot be read or is not YAML.
    #[error("the configuration file cannot be read: {0}")]
    Unreadable(#[source] FileError),
    /// The file is YAML but not a configuration monmux understands; every problem is listed.
    #[error("the configuration file {} cannot be used: {}", path.display(), problems.join("; "))]
    Invalid {
        /// The file.
        path: PathBuf,
        /// What is wrong, each naming the key and where it is written.
        problems: Vec<String>,
    },
}

/// Where the configuration file is looked for: `$XDG_CONFIG_HOME/monmux/config.yaml`, or
/// `$HOME/.config/monmux/config.yaml` when that is unset. The location is the same on Linux and
/// macOS: a user with both machines should not have to remember two. A variable that is empty or
/// a relative path counts as unset, as the XDG specification says. `env` reads a variable.
///
/// # Errors
///
/// [`ConfigError::NoHome`] when neither variable gives a directory.
pub fn path(env: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, ConfigError> {
    let absolute = |name: &str| {
        env(name)
            .map(PathBuf::from)
            .filter(|directory| directory.is_absolute())
    };
    absolute(XDG_CONFIG_HOME)
        .or_else(|| absolute("HOME").map(|home| home.join(".config")))
        .map(|home| home.join(DIRECTORY).join(FILE_NAME))
        .ok_or(ConfigError::NoHome)
}

/// Reads the configuration at `path`. No file is the normal case, not an error: monmux works
/// without one. A file that exists but cannot be used is an error, because the user wrote it
/// meaning something by it.
///
/// # Errors
///
/// [`ConfigError::Unreadable`] or [`ConfigError::Invalid`], naming the file.
pub fn load_from(path: &Path) -> Result<Config, ConfigError> {
    let map = yaml::read_file(path, MissingFile::Empty, Booleans::AnyCase)
        .map_err(ConfigError::Unreadable)?;
    from_map(&map).map_err(|problems| ConfigError::Invalid {
        path: path.to_owned(),
        problems,
    })
}

/// The configuration a YAML mapping holds, or every problem with it.
fn from_map(map: &Map) -> Result<Config, Vec<String>> {
    let mut config = Config::default();
    let mut problems = Vec::new();
    // In the order the file writes them, so the problems read top to bottom.
    let mut entries: Vec<(&String, &Node)> = map.iter().collect();
    entries.sort_by_key(|(_, node)| location(node));
    for (key, node) in entries {
        let value = match text(key, node) {
            Ok(value) => value,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        match key.as_str() {
            "serial" => config.serial = value,
            "ddcutil_path" => config.ddcutil_path = value.map(PathBuf::from),
            "m1ddc_path" => config.m1ddc_path = value.map(PathBuf::from),
            // An unknown key is refused: a typo silently ignored would leave the user believing a
            // pin is in effect when it is not, and a serial pin protects a monitor they meant to
            // exclude.
            _ => problems.push(format!(
                "{key}{}: unknown key; the keys are serial, ddcutil_path and m1ddc_path",
                at(node)
            )),
        }
    }
    if problems.is_empty() {
        Ok(config)
    } else {
        Err(problems)
    }
}

/// A key's value as text: `None` for a null or an empty string. Anything else that is not text is
/// refused, a number included: an unquoted serial such as `0123` would be read as a number and
/// lose its leading zero, so it must be quoted.
fn text(key: &str, node: &Node) -> Result<Option<String>, String> {
    match &node.value {
        Raw::Null => Ok(None),
        Raw::Text(text) if text.is_empty() => Ok(None),
        Raw::Text(text) => Ok(Some(text.clone())),
        Raw::Int(_) | Raw::Wide(_) | Raw::Float(_) => Err(format!(
            "{key}{}: a number, not text; quote it, as in {key}: \"…\"",
            at(node)
        )),
        Raw::Bool(_) | Raw::List(_) | Raw::Map(_) => {
            Err(format!("{key}{}: must be text", at(node)))
        }
    }
}

/// Where the file writes a value; `None` for a value from elsewhere.
fn location(node: &Node) -> Option<Location> {
    if let Origin::Yaml(location) = &node.origin {
        Some(*location)
    } else {
        None
    }
}

/// Where a value is written, as ` (line L, column C)`.
fn at(node: &Node) -> String {
    location(node).map_or_else(String::new, |location| {
        format!(" (line {}, column {})", location.line, location.column)
    })
}

#[cfg(test)]
mod tests;
