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
use std::path::{Component, Path, PathBuf};

use config_layer::yaml::{self, Booleans, FileError, MissingFile};
use config_layer::{Location, Map, Node, Origin, Raw};

/// The environment variable that relocates the configuration home.
pub const XDG_CONFIG_HOME: &str = "XDG_CONFIG_HOME";
/// The environment variable naming the user's home directory, the fallback configuration home.
pub const HOME: &str = "HOME";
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
    /// `XDG_CONFIG_HOME` or `HOME` is a relative path, which 1.0 ignores, and the configuration
    /// file monmux 0.x read through it exists. Ignoring it would silently drop a serial pin that
    /// 0.x honoured, so the file is refused rather than skipped.
    #[error(
        "{variable} is the relative path {}, which monmux 1.0 ignores, but monmux 0.x read the \
         configuration file {} through it; a serial pin in that file would no longer be applied. \
         Set {variable} to {}, the absolute form of its value from the directory monmux runs in, \
         or move the file to {}",
        value.display(),
        file.display(),
        absolute.display(),
        destination(moved_to.as_deref())
    )]
    RelativeHome {
        /// `XDG_CONFIG_HOME` or `HOME`.
        variable: &'static str,
        /// The variable's relative value.
        value: PathBuf,
        /// The file 0.x read, resolved against the working directory and cleaned as Go cleaned it.
        file: PathBuf,
        /// The variable's value resolved against the working directory and cleaned: setting the
        /// variable to it makes 1.0 read `file`. An unrelated absolute path would not.
        absolute: PathBuf,
        /// Where 1.0 looks instead, when the variables name a location at all.
        moved_to: Option<PathBuf>,
    },
    /// `XDG_CONFIG_HOME` is a non-empty relative path with no configuration file under it, so
    /// monmux 0.x read none; 1.0 ignores the relative value and would read the `HOME` fallback,
    /// which exists. Its `ddcutil_path` or `m1ddc_path` would choose the tool that runs, and 0.x
    /// never applied it, so adopting it takes an explicit choice.
    #[error(
        "{XDG_CONFIG_HOME} is the relative path {}, which monmux 1.0 ignores; monmux 0.x read no \
         configuration through it, because {} does not exist, but 1.0 would read {} instead, a \
         file 0.x never applied. To use that file, set {XDG_CONFIG_HOME} to {} or unset it; to \
         keep reading no configuration, as 0.x did, move that file away",
        value.display(),
        file.display(),
        fallback.display(),
        fallback_home.display()
    )]
    UnappliedFallback {
        /// The variable's relative value.
        value: PathBuf,
        /// The file 0.x looked for, resolved against the working directory and cleaned; absent.
        file: PathBuf,
        /// The file 1.0 would read instead, under `HOME`.
        fallback: PathBuf,
        /// The absolute configuration home holding `fallback`: setting `XDG_CONFIG_HOME` to it
        /// adopts the file explicitly.
        fallback_home: PathBuf,
    },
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
/// The path is cleaned lexically, as Go's `filepath.Join` cleaned the one 0.x read: `/a/link/../x`
/// is `/a/x`, whatever `link` points at, so 1.0 reads exactly the file 0.x read.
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
        .or_else(|| absolute(HOME).map(|home| home.join(".config")))
        .map(|home| clean(&home.join(DIRECTORY).join(FILE_NAME)))
        .ok_or(ConfigError::NoHome)
}

/// `path` cleaned lexically, as Go's `filepath.Clean` does on Unix: repeated separators and `.`
/// segments go, a `..` removes the segment before it, a `..` right after the root is dropped, and
/// a relative path keeps its leading `..`s. Nothing is looked up on the filesystem, so a symbolic
/// link is never followed. An empty result is `.`.
fn clean(path: &Path) -> PathBuf {
    let mut cleaned = PathBuf::new();
    // The segments after the root, each a name or, in a relative path only, a leading `..`.
    let mut segments: Vec<Component<'_>> = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => cleaned.push(component),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(segments.last(), Some(Component::Normal(_))) {
                    segments.pop();
                } else if !cleaned.has_root() {
                    segments.push(component);
                }
            }
            Component::Normal(_) => segments.push(component),
        }
    }
    cleaned.extend(segments);
    if cleaned.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        cleaned
    }
}

/// Reads the configuration from where [`path`] looks for it, after making sure no file is left
/// behind where monmux 0.x read it. 0.x used a non-empty `XDG_CONFIG_HOME`, else `HOME`, as given,
/// a relative value included, resolved against the working directory; 1.0 ignores a relative one.
/// When the file 0.x would have read through a relative value exists, and is not the file 1.0
/// reads anyway, loading fails rather than silently dropping a serial pin 0.x honoured: a switch
/// 0.x refused could otherwise write to another monitor. With no such file, the relative value is
/// ignored as before, unless it would make 1.0 adopt a file 0.x never read: with a relative
/// `XDG_CONFIG_HOME` and nothing under it, 0.x read no configuration at all, where 1.0 falls back
/// to `$HOME/.config`. When that fallback file exists, loading fails too, rather than letting its
/// tool paths choose which executable runs.
///
/// A relative `HOME` has no such case: 0.x used it only with `XDG_CONFIG_HOME` empty or unset,
/// and then 1.0 has no absolute home at all and fails with [`ConfigError::NoHome`].
///
/// `env` reads a variable; `working_directory` is what a relative value is resolved against, the
/// process's current directory in the binary.
///
/// # Errors
///
/// [`ConfigError::RelativeHome`] for a file left at the 0.x location,
/// [`ConfigError::UnappliedFallback`] for a fallback file 0.x never read, else what [`path`] and
/// [`load_from`] return.
pub fn load(
    env: impl Fn(&str) -> Option<OsString>,
    working_directory: &Path,
) -> Result<Config, ConfigError> {
    let found = path(&env);
    if let Some((variable, value, relative)) = relative_home(&env) {
        let file = clean(&working_directory.join(relative));
        let absolute = clean(&working_directory.join(&value));
        // An error other than "not there" is not proof of absence: 0.x would have failed to read
        // the file too, so it is refused.
        let present = !matches!(file.try_exists(), Ok(false));
        let moved_to = found.as_ref().ok().cloned();
        if present && !same_file(&file, moved_to.as_deref()) {
            return Err(ConfigError::RelativeHome {
                variable,
                value,
                file,
                absolute,
                moved_to,
            });
        }
        // Only through XDG_CONFIG_HOME: 0.x used a relative HOME only with XDG_CONFIG_HOME empty
        // or unset, and then 1.0 has no absolute home, so `moved_to` is `None`.
        if !present
            && let Some(fallback) = moved_to
            && !matches!(fallback.try_exists(), Ok(false))
        {
            // The fallback is <absolute HOME>/.config/monmux/config.yaml: its home is two up.
            let fallback_home = fallback
                .parent()
                .and_then(Path::parent)
                .map_or_else(PathBuf::new, Path::to_path_buf);
            return Err(ConfigError::UnappliedFallback {
                value,
                file,
                fallback,
                fallback_home,
            });
        }
    }
    load_from(&found?)
}

/// The configuration home 0.x used when it was a relative path: the variable, its value and the
/// file 0.x read under it, relative and cleaned as Go's `filepath.Join` cleaned it. `None` when
/// 0.x used an absolute home or none.
fn relative_home(
    env: impl Fn(&str) -> Option<OsString>,
) -> Option<(&'static str, PathBuf, PathBuf)> {
    let set = |name: &str| {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let (variable, value, home) = if let Some(value) = set(XDG_CONFIG_HOME) {
        (XDG_CONFIG_HOME, value.clone(), value)
    } else {
        let value = set(HOME)?;
        (HOME, value.clone(), value.join(".config"))
    };
    (!value.is_absolute()).then(|| {
        (
            variable,
            value,
            clean(&home.join(DIRECTORY).join(FILE_NAME)),
        )
    })
}

/// Whether `file` is the file 1.0 reads anyway, as when the working directory is `HOME` and
/// `XDG_CONFIG_HOME` is `.config`.
fn same_file(file: &Path, moved_to: Option<&Path>) -> bool {
    moved_to.is_some_and(|moved_to| {
        matches!(
            (file.canonicalize(), moved_to.canonicalize()),
            (Ok(left), Ok(right)) if left == right
        )
    })
}

/// Where the message tells the user to move a file left at the 0.x location.
fn destination(moved_to: Option<&Path>) -> String {
    moved_to.map_or_else(
        || format!("$XDG_CONFIG_HOME/{DIRECTORY}/{FILE_NAME} with an absolute {XDG_CONFIG_HOME}"),
        |moved_to| moved_to.display().to_string(),
    )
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
