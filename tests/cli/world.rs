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

//! One invocation of monmux against the fake backend: no monitor, no configuration file and no
//! external binary anywhere. The fake records whether anything would have been written.

use std::io::{self, Write};
use std::num::NonZeroU32;
use std::path::PathBuf;

use monmux::backend::exec::Exit as ToolExit;
use monmux::backend::{Backend, Check, Command, Display, ExecuteError, Failure, Fake, Status};
use monmux::cli::{self, Deps, Exit};
use monmux::config::{Config, ConfigError};
use monmux::edid::Identity;
use monmux::refusal::Refusal;
use serde_json::Value;
use service_kit::BuildInfo;

/// The last line of every refusal.
pub const FOOTER: &str = "No DDC write was performed.";

/// The build stamps every run reports, as a release would stamp them.
pub const BUILD: BuildInfo = BuildInfo {
    version: "v1.2.3",
    commit: "0123456789ab",
    date: "2026-12-01T00:00:00Z",
};

/// What the fake reports it would run, shaped like a real ddcutil invocation so the dry-run output
/// is worth pinning; argument 1 is the private EDID hex.
pub fn planned() -> Command {
    Command {
        path: PathBuf::from("/usr/bin/ddcutil"),
        args: [
            "--edid",
            "00ffffffffffff001e6dd4770102030401230103",
            "setvcp",
            "0xF4",
            "0xD1",
            "--i2c-source-addr=0x50",
            "--noverify",
        ]
        .map(str::to_owned)
        .to_vec(),
        redact: vec![1],
    }
}

/// What the fake reports it would run for the Samsung G95NC's `hdmi2`: the vcp-input-source
/// write, VCP 0x60 with value 0x12 and no source-address option, as the ddcutil backend plans it.
pub fn planned_g95nc_hdmi2() -> Command {
    Command {
        path: PathBuf::from("/usr/bin/ddcutil"),
        args: [
            "--edid",
            "00ffffffffffff004c2d5f710102030401230103",
            "setvcp",
            "0x60",
            "0x12",
            "--noverify",
        ]
        .map(str::to_owned)
        .to_vec(),
        redact: vec![1],
    }
}

/// The tested LG, identified and writable.
pub fn supported() -> Display {
    Display {
        identity: Identity {
            manufacturer: "GSM".to_owned(),
            product_code: 0x77D4,
            serial_number: NonZeroU32::new(0x0102_0304),
            serial_string: Some("TESTSERIAL01".to_owned()),
            model_name: Some("LG ULTRAWIDE".to_owned()),
        },
        handle: "card1-DP-1".to_owned(),
        handle_private: false,
        label: "card1-DP-1".to_owned(),
        writable: true,
        status: Status::Ok,
    }
}

/// A macOS-shaped display: its handle is private data.
pub fn hidden() -> Display {
    Display {
        handle: "00000000-0000-4000-8000-000000000001".to_owned(),
        handle_private: true,
        label: "display 1".to_owned(),
        ..supported()
    }
}

/// A monitor the catalog knows nothing about, on a connector with no DDC channel.
pub fn unknown() -> Display {
    Display {
        identity: Identity {
            manufacturer: "XXX".to_owned(),
            product_code: 0x1234,
            ..Identity::default()
        },
        handle: "card1-HDMI-A-1".to_owned(),
        handle_private: false,
        label: "card1-HDMI-A-1".to_owned(),
        writable: false,
        status: Status::NoDdcChannel,
    }
}

/// A writable display no catalog entry claims: the case `--unsafe-model` exists for.
pub fn strange() -> Display {
    Display {
        identity: Identity {
            manufacturer: "XXX".to_owned(),
            product_code: 0x2701,
            ..Identity::default()
        },
        writable: true,
        status: Status::Ok,
        ..unknown()
    }
}

/// The Samsung G95NC reporting `product_code`, identified and writable. 0x7476 is DisplayPort and
/// 0x73D0 any HDMI input; 0x747A and 0x73D3 are the two with Picture-by-Picture on, and 0x747D and
/// 0x741E with Picture-in-Picture.
pub fn g95nc(product_code: u16) -> Display {
    Display {
        identity: Identity {
            manufacturer: "SAM".to_owned(),
            product_code,
            serial_number: NonZeroU32::new(0x0102_0304),
            serial_string: Some("TESTSERIAL01".to_owned()),
            model_name: Some("Odyssey G95NC".to_owned()),
        },
        ..supported()
    }
}

/// What the fake backend's doctor reports.
pub fn checks() -> Vec<Check> {
    vec![
        Check {
            name: "ddcutil binary".to_owned(),
            ok: true,
            detail: "/usr/bin/ddcutil".to_owned(),
        },
        Check {
            name: "card1-HDMI-A-1".to_owned(),
            ok: false,
            detail: "no-ddc-channel".to_owned(),
        },
    ]
}

/// A tool that ran and exited 1: the write status is unknown.
pub fn tool_failure() -> ExecuteError {
    ExecuteError::Failed(Failure {
        tool: "ddcutil",
        exit: Some(ToolExit::Code(1)),
        io_error: None,
    })
}

/// A configuration file monmux will not use.
pub fn broken_config() -> ConfigError {
    ConfigError::Invalid {
        path: PathBuf::from("/home/test/.config/monmux/config.yaml"),
        problems: vec![
            "color (line 1, column 1): unknown key; the keys are serial, ddcutil_path and \
             m1ddc_path"
                .to_owned(),
        ],
    }
}

/// A pin left where monmux 0.x read it, through a relative `XDG_CONFIG_HOME`.
pub fn relative_home_config() -> ConfigError {
    ConfigError::RelativeHome {
        variable: "XDG_CONFIG_HOME",
        value: PathBuf::from("xdg"),
        file: PathBuf::from("/home/test/xdg/monmux/config.yaml"),
        absolute: PathBuf::from("/home/test/xdg"),
        moved_to: Some(PathBuf::from("/home/test/.config/monmux/config.yaml")),
    }
}

/// A `HOME` fallback 0.x never read, through a relative `XDG_CONFIG_HOME` with nothing under it.
pub fn unapplied_fallback_config() -> ConfigError {
    ConfigError::UnappliedFallback {
        value: PathBuf::from("xdg"),
        file: PathBuf::from("/home/test/xdg/monmux/config.yaml"),
        fallback: PathBuf::from("/home/test/.config/monmux/config.yaml"),
        absolute: PathBuf::from("/home/test/xdg"),
        fallback_home: PathBuf::from("/home/test/.config"),
    }
}

/// One system monmux runs on.
pub struct World {
    /// The backend.
    pub fake: Fake,
    /// What the configuration file says.
    pub config: Config,
    /// Whether the configuration file is broken instead.
    pub config_broken: bool,
    /// How it is broken: [`broken_config`] unless a test says otherwise.
    pub broken_with: fn() -> ConfigError,
    /// What opening the backend refuses with, instead of returning the fake.
    pub open_refusal: Option<Refusal>,
    /// The build stamps.
    pub build: BuildInfo,
}

/// What the user saw.
pub struct Ran {
    /// Everything printed on stdout.
    pub stdout: String,
    /// Everything printed on stderr.
    pub stderr: String,
    /// The exit.
    pub exit: Exit,
}

impl Ran {
    /// stdout as the one JSON document a --json run prints.
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|error| panic!("not one JSON document ({error}):\n{}", self.stdout))
    }
}

impl World {
    /// A system with `displays` attached; the tested LG when there are none.
    pub fn new(displays: Vec<Display>) -> Self {
        let mut fake = Fake::new();
        "ddcutil".clone_into(&mut fake.name);
        fake.displays = if displays.is_empty() {
            vec![supported()]
        } else {
            displays
        };
        fake.checks = checks();
        fake.planned = Some(planned());
        Self {
            fake,
            config: Config::default(),
            config_broken: false,
            broken_with: broken_config,
            open_refusal: None,
            build: BUILD,
        }
    }

    /// A system with the tested LG attached.
    pub fn lg() -> Self {
        Self::new(Vec::new())
    }

    /// Runs one command line, the program name excluded.
    pub fn run(&self, args: &[&str]) -> Ran {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let exit = self.run_into(args, &mut stdout, &mut stderr);
        Ran {
            stdout: String::from_utf8(stdout).unwrap_or_else(|error| panic!("stdout: {error}")),
            stderr: String::from_utf8(stderr).unwrap_or_else(|error| panic!("stderr: {error}")),
            exit,
        }
    }

    /// Runs one command line into the given streams, which a test can make fail.
    pub fn run_into(&self, args: &[&str], stdout: &mut dyn Write, stderr: &mut dyn Write) -> Exit {
        let config = || {
            if self.config_broken {
                Err((self.broken_with)())
            } else {
                Ok(self.config.clone())
            }
        };
        let backend = |_: &Config| -> Result<Box<dyn Backend + '_>, Refusal> {
            match &self.open_refusal {
                Some(refusal) => Err(refusal.clone()),
                None => Ok(Box::new(&self.fake)),
            }
        };
        cli::run(
            args.iter().copied(),
            Deps {
                config: &config,
                backend: &backend,
                build: self.build,
                stdout,
                stderr,
            },
        )
    }

    /// Whether anything was sent to a monitor.
    pub fn wrote(&self) -> bool {
        !self.fake.executed().is_empty()
    }
}

/// An output that refuses every write, as a closed pipe does.
pub struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The caveat the compiled-in catalog records for one input of the Samsung G95NC, the entry that
/// records caveats; read from the catalog so a reworded caveat changes no test.
pub fn caveat_of(input: &str) -> &'static str {
    let model = monmux::catalog::find("Samsung/G95NC")
        .unwrap_or_else(|| panic!("the Samsung G95NC is not in the catalog"));
    let name = input
        .parse()
        .unwrap_or_else(|error| panic!("{input}: {error}"));
    model
        .input_caveat(name)
        .unwrap_or_else(|| panic!("the G95NC records no caveat for {input}"))
}
