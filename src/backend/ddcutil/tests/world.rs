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

//! A fake system for the ddcutil backend: a sysfs tree, a /dev tree and a ddcutil binary that is
//! never run, because the runner is the recording one.

use std::fs;
use std::path::PathBuf;

use tempfile::TempDir;

use crate::backend::ddcutil::{Ddcutil, Options};
use crate::backend::exec::{Execution, RecordingRunner, Rule};
use crate::backend::tests::{LG_EDID, mkdir, write};
use crate::backend::{Backend, Display};

pub(super) const CONNECTOR: &str = "card1-DP-1";
pub(super) const BUS: &str = "i2c-5";

/// The options monmux's plan depends on, as `--help` lists them.
pub(super) const HELP_OUTPUT: &str =
    "  -e, --edid=256 char hex string\n  --i2c-source-addr=source address\n  --noverify\n";
/// What ddcutil 2.2.5 reports.
pub(super) const VERSION_OUTPUT: &str =
    "ddcutil 2.2.5\nCopyright (C) 2015-2026 Sanford Rockowitz\n";

/// A clean run with `stdout`.
pub(super) fn printed(stdout: &str) -> Execution {
    Execution::exited(0, stdout, "")
}

/// The rules of a good system: a recent ddcutil that knows the options, and a switch that works.
/// `ddcutil detect` fails: a connector sysfs names no bus for stays unplaced.
pub(super) fn good_rules() -> Vec<Rule> {
    vec![
        Rule::new("--version", printed(VERSION_OUTPUT)),
        Rule::new("--help", printed(HELP_OUTPUT)),
        Rule::new("setvcp", printed("")),
        Rule::new("detect --verbose", Execution::exited(1, "", "")),
    ]
}

/// A system with one connected, supported, writable display.
pub(super) struct World {
    /// Kept so the tree outlives the test.
    _root: TempDir,
    pub(super) sysfs: PathBuf,
    pub(super) dev: PathBuf,
    /// The ddcutil stand-in, its symlinks resolved: the form preflight reports.
    pub(super) binary: PathBuf,
    pub(super) runner: RecordingRunner,
}

impl World {
    /// The good system.
    pub(super) fn new() -> Self {
        Self::with_rules(good_rules())
    }

    /// The good system, its ddcutil answering from `rules`.
    pub(super) fn with_rules(rules: Vec<Rule>) -> Self {
        let root = tempfile::tempdir().expect("a scratch directory");
        let base = fs::canonicalize(root.path()).expect("a resolvable scratch directory");
        let world = Self {
            sysfs: base.join("sys"),
            dev: base.join("dev"),
            binary: base.join("bin").join("ddcutil"),
            _root: root,
            runner: RecordingRunner::new(rules),
        };
        mkdir(world.binary.parent().expect("a directory"));
        write(&world.binary, b"#!/bin/false\n", 0o755);
        world.add_display(CONNECTOR, Some(BUS), LG_EDID);
        world.add_bus(BUS);
        world
    }

    /// The backend over this system, with ddcutil pinned to the stand-in.
    pub(super) fn backend(&self) -> Ddcutil<'_> {
        self.backend_with(&self.runner, Some(self.binary.clone()))
    }

    /// The backend over this system, with another runner or another configured path.
    pub(super) fn backend_with<'runner>(
        &self,
        runner: &'runner RecordingRunner,
        path: Option<PathBuf>,
    ) -> Ddcutil<'runner> {
        Ddcutil::new(
            runner,
            Options {
                path,
                search_path: None,
                sysfs_root: self.sysfs.clone(),
                dev_root: self.dev.clone(),
            },
        )
    }

    /// Adds a connected connector whose ddc link, if any, points at `target`.
    pub(super) fn add_display(&self, name: &str, target: Option<&str>, edid: &[u8]) {
        let directory = self.sysfs.join(name);
        mkdir(&directory);
        write(&directory.join("status"), b"connected\n", 0o644);
        write(&directory.join("edid"), edid, 0o644);
        if let Some(target) = target {
            std::os::unix::fs::symlink(format!("../../../{target}"), directory.join("ddc"))
                .expect("a ddc link");
        }
    }

    /// Adds a connector with no monitor attached.
    pub(super) fn add_disconnected(&self, name: &str) {
        let directory = self.sysfs.join(name);
        mkdir(&directory);
        write(&directory.join("status"), b"disconnected\n", 0o644);
    }

    /// Adds a readable and writable stand-in for /dev/i2c-N.
    pub(super) fn add_bus(&self, name: &str) {
        mkdir(&self.dev);
        write(&self.dev.join(name), b"", 0o600);
    }

    /// Whether anything that could switch an input was run.
    pub(super) fn wrote(&self) -> bool {
        self.runner
            .lines()
            .iter()
            .any(|line| line.contains("setvcp"))
    }
}

/// Runs preflight and enumeration, which every write path depends on.
pub(super) fn ready(backend: &Ddcutil<'_>) -> Vec<Display> {
    backend
        .preflight()
        .expect("preflight accepts a good system");
    backend.enumerate().expect("enumeration succeeds")
}

/// The byte that makes an EDID block sum to zero.
pub(super) fn checksum(block: &[u8]) -> u8 {
    0_u8.wrapping_sub(
        block[..127]
            .iter()
            .fold(0_u8, |sum, byte| sum.wrapping_add(*byte)),
    )
}
