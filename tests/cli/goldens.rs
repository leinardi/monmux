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

//! The JSON 1.0 contract, pinned byte for byte: every document in tests/testdata/json/ is what one
//! command line prints against one fake system. The GNOME extension copies the same files into its
//! own tests, so a change here is a change to the contract.
//!
//! `MONMUX_UPDATE_GOLDENS=1 cargo test --test cli goldens` rewrites them; review the diff before
//! committing it (tests/testdata/json/README.md).

use std::fs;
use std::path::PathBuf;

use monmux::backend::{ExecuteError, Status};
use monmux::cli::Exit;
use monmux::refusal::{Reason, Refusal};

use crate::world::{
    World, g95nc, hidden, planned_g95nc_hdmi2, strange, supported, tool_failure, unknown,
};

/// The variable that makes the tests write the goldens instead of comparing against them.
const UPDATE: &str = "MONMUX_UPDATE_GOLDENS";

/// Where the goldens live.
fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/testdata/json")
}

/// The target string `version --json` reports, which depends on the host; the golden carries a
/// placeholder in its place.
const TARGET_PLACEHOLDER: &str = "ARCH-OS";

/// One golden: the file, the system, the command line and the exit it pairs with.
struct Golden {
    name: &'static str,
    world: fn() -> World,
    args: &'static [&'static str],
    exit: Exit,
}

/// A system whose fake refuses with `refusal` at the step `place` names.
fn refusing(place: &str, refusal: Refusal) -> World {
    let mut world = World::lg();
    match place {
        "open" => world.open_refusal = Some(refusal),
        "preflight" => world.fake.preflight_error = Some(refusal),
        "enumerate" => world.fake.enumerate_error = Some(refusal),
        "ready" => world.fake.ready_error = Some(refusal),
        "plan" => world.fake.plan_error = Some(refusal),
        "execute" => world.fake.execute_error = Some(ExecuteError::Refused(refusal)),
        _ => panic!("no step {place}"),
    }
    world
}

/// A Samsung G95NC on a second connector, beside the tested LG.
fn second_g95nc() -> monmux::backend::Display {
    monmux::backend::Display {
        handle: "card1-DP-2".to_owned(),
        label: "card1-DP-2".to_owned(),
        ..g95nc(0x7476)
    }
}

/// The tested LG's identity, as a refusal raised after selection reports it.
fn lg_detected() -> Vec<monmux::edid::Identity> {
    vec![supported().identity]
}

/// Every golden.
#[expect(
    clippy::too_many_lines,
    reason = "one table, one entry per document, read top to bottom"
)]
fn goldens() -> Vec<Golden> {
    vec![
        Golden {
            name: "switch-sent",
            world: World::lg,
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Success,
        },
        Golden {
            name: "switch-sent-assumed-caveat",
            world: || {
                let mut world = World::new(vec![strange()]);
                world.fake.planned = Some(planned_g95nc_hdmi2());
                world
            },
            args: &[
                "switch",
                "hdmi2",
                "--unsafe-model",
                "Samsung/G95NC",
                "--json",
            ],
            exit: Exit::Success,
        },
        Golden {
            name: "switch-dry-run",
            world: World::lg,
            args: &["switch", "usb-c", "--dry-run", "--json"],
            exit: Exit::Success,
        },
        Golden {
            name: "switch-dry-run-show-serial",
            world: World::lg,
            args: &["switch", "usb-c", "--dry-run", "--json", "--show-serial"],
            exit: Exit::Success,
        },
        Golden {
            name: "switch-dry-run-private-handle",
            world: || World::new(vec![hidden()]),
            args: &["switch", "usb-c", "--dry-run", "--json"],
            exit: Exit::Success,
        },
        Golden {
            name: "switch-dry-run-private-handle-show-serial",
            world: || World::new(vec![hidden()]),
            args: &["switch", "usb-c", "--dry-run", "--json", "--show-serial"],
            exit: Exit::Success,
        },
        Golden {
            name: "switch-refused-backend-unavailable",
            world: || {
                refusing(
                    "open",
                    Refusal::new(Reason::BackendUnavailable).with_detail(
                        "monmux supports Linux (ddcutil) and macOS (m1ddc); this is freebsd.",
                    ),
                )
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-backend-not-ready",
            world: || {
                refusing(
                    "preflight",
                    Refusal::new(Reason::BackendNotReady)
                        .with_detail("ddcutil was not found on PATH"),
                )
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-enumeration-failed",
            world: || {
                refusing(
                    "enumerate",
                    Refusal::new(Reason::EnumerationFailed)
                        .with_detail("reading /sys/class/drm: permission denied"),
                )
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-no-displays",
            world: || {
                let mut world = World::lg();
                world.fake.displays.clear();
                world
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-display-not-writable",
            world: || {
                World::new(vec![monmux::backend::Display {
                    writable: false,
                    status: Status::NoDdcChannel,
                    ..supported()
                }])
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-unknown-monitor",
            world: || World::new(vec![strange()]),
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-ambiguous-catalog",
            world: || {
                refusing(
                    "ready",
                    Refusal::new(Reason::AmbiguousCatalog).with_detected(lg_detected()),
                )
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-unsupported-mode",
            world: || {
                refusing(
                    "ready",
                    Refusal::new(Reason::UnsupportedMode)
                        .with_detail("Picture-by-Picture is on.")
                        .with_detected(lg_detected()),
                )
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-multiple-candidates",
            world: || World::new(vec![supported(), second_g95nc()]),
            args: &["switch", "dp", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-multiple-candidates-show-serial",
            world: || World::new(vec![supported(), second_g95nc()]),
            args: &["switch", "dp", "--json", "--show-serial"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-input-not-enabled",
            world: World::lg,
            args: &["switch", "hdmi9", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-serial-mismatch",
            world: World::lg,
            args: &["switch", "usb-c", "--serial", "TESTSERIAL02", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-target-not-ready",
            world: || {
                refusing(
                    "ready",
                    Refusal::new(Reason::TargetNotReady)
                        .with_detail("/dev/i2c-5 cannot be opened for reading and writing.")
                        .with_detected(lg_detected()),
                )
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-identity-changed",
            world: || {
                refusing(
                    "execute",
                    Refusal::new(Reason::IdentityChanged)
                        .with_detail("card1-DP-1 now reports another EDID.")
                        .with_detected(lg_detected()),
                )
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-refused-invalid-operation",
            world: || {
                refusing(
                    "plan",
                    Refusal::new(Reason::InvalidOperation)
                        .with_detail("Mechanism lg-alt-input is not implemented by this backend."),
                )
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "switch-failed-execution",
            world: || {
                let mut world = World::lg();
                world.fake.execute_error = Some(tool_failure());
                world
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Failed,
        },
        Golden {
            name: "switch-failed-execution-assumed",
            world: || {
                let mut world = World::new(vec![strange()]);
                world.fake.execute_error = Some(tool_failure());
                world
            },
            args: &["switch", "hdmi", "--unsafe-model", "AOC/Q27P1B", "--json"],
            exit: Exit::Failed,
        },
        Golden {
            name: "switch-failed-config",
            world: || {
                let mut world = World::lg();
                world.config_broken = true;
                world
            },
            args: &["switch", "usb-c", "--json"],
            exit: Exit::Failed,
        },
        Golden {
            name: "switch-invalid-input",
            world: World::lg,
            args: &["switch", "scart", "--json"],
            exit: Exit::Usage,
        },
        Golden {
            name: "switch-invalid-unsafe-model",
            world: World::lg,
            args: &["switch", "hdmi", "--unsafe-model", "Q27P1B", "--json"],
            exit: Exit::Usage,
        },
        Golden {
            name: "switch-usage-missing-input",
            world: World::lg,
            args: &["switch", "--json"],
            exit: Exit::Usage,
        },
        Golden {
            name: "switch-usage-extra-argument",
            world: World::lg,
            args: &["switch", "usb-c", "hdmi", "--json"],
            exit: Exit::Usage,
        },
        Golden {
            name: "switch-usage-unknown-flag",
            world: World::lg,
            args: &["switch", "usb-c", "--json", "--nonesuch"],
            exit: Exit::Usage,
        },
        Golden {
            name: "switch-usage-carrying-a-serial",
            world: World::lg,
            args: &[
                "switch",
                "usb-c",
                "--serial",
                "TESTSERIAL01",
                "--json",
                "--show-serial",
                "--nonesuch",
            ],
            exit: Exit::Usage,
        },
        Golden {
            name: "switch-usage-serial-twice",
            world: World::lg,
            args: &[
                "switch",
                "usb-c",
                "--json",
                "--serial",
                "TESTSERIAL01",
                "--serial=TESTSERIAL01",
            ],
            exit: Exit::Usage,
        },
        Golden {
            name: "switch-usage-show-serial-after-double-dash",
            world: World::lg,
            args: &[
                "switch",
                "--serial",
                "TESTSERIAL01",
                "--json",
                "--",
                "--show-serial",
                "extra",
            ],
            exit: Exit::Usage,
        },
        Golden {
            name: "switch-usage-show-serial-as-a-value",
            world: World::lg,
            args: &[
                "switch",
                "usb-c",
                "--unsafe-model",
                "--show-serial",
                "--json",
            ],
            exit: Exit::Usage,
        },
        Golden {
            name: "info",
            world: || World::new(vec![supported(), hidden(), unknown()]),
            args: &["info", "--json"],
            exit: Exit::Success,
        },
        Golden {
            name: "info-show-serial",
            world: || World::new(vec![supported(), hidden(), unknown()]),
            args: &["info", "--json", "--show-serial"],
            exit: Exit::Success,
        },
        Golden {
            name: "info-problem",
            world: || {
                refusing(
                    "preflight",
                    Refusal::new(Reason::BackendNotReady)
                        .with_detail("ddcutil was not found on PATH"),
                )
            },
            args: &["info", "--json"],
            exit: Exit::Refused,
        },
        Golden {
            name: "info-usage",
            world: World::lg,
            args: &["info", "TESTSERIAL01", "--json"],
            exit: Exit::Usage,
        },
        Golden {
            name: "catalog-list-filtered",
            world: World::lg,
            args: &["catalog", "list", "Q27P1B", "--json"],
            exit: Exit::Success,
        },
        Golden {
            name: "catalog-list-empty",
            world: World::lg,
            args: &["catalog", "list", "nothing-like-a-model", "--json"],
            exit: Exit::Success,
        },
        Golden {
            name: "catalog-show",
            world: World::lg,
            args: &["catalog", "show", "LG/38WR85QC-W", "--json"],
            exit: Exit::Success,
        },
        Golden {
            name: "catalog-show-unknown",
            world: World::lg,
            args: &["catalog", "show", "38WR85QC-W", "--json"],
            exit: Exit::Usage,
        },
        Golden {
            name: "version",
            world: World::lg,
            args: &["version", "--json"],
            exit: Exit::Success,
        },
    ]
}

/// What a run printed, the host's target replaced by its placeholder.
fn printed(golden: &Golden) -> String {
    let world = (golden.world)();
    let ran = world.run(golden.args);
    assert_eq!(ran.exit, golden.exit, "{}: {}", golden.name, ran.stderr);
    if !golden.args.contains(&"--unsafe-model") {
        assert_eq!(
            ran.stderr, "",
            "{}: a --json run printed prose",
            golden.name
        );
    }
    if ["dry-run", "invalid", "usage"]
        .iter()
        .any(|kind| golden.name.contains(kind))
    {
        assert!(!world.wrote(), "{}: wrote to a monitor", golden.name);
    }
    let target = format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS);
    ran.stdout.replace(
        &format!("\"{target}\""),
        &format!("\"{TARGET_PLACEHOLDER}\""),
    )
}

/// Every golden matches what its command line prints, or is rewritten under `MONMUX_UPDATE_GOLDENS`.
#[test]
fn every_document_matches_its_golden() {
    let update = std::env::var_os(UPDATE).is_some();
    let mut stale = Vec::new();
    for golden in goldens() {
        let path = directory().join(format!("{}.json", golden.name));
        let actual = printed(&golden);
        if update {
            fs::write(&path, &actual).expect("a writable golden");
            continue;
        }
        let expected = fs::read_to_string(&path).unwrap_or_default();
        if expected != actual {
            stale.push(format!("{}:\n{actual}", path.display()));
        }
    }
    assert!(
        stale.is_empty(),
        "stale goldens; rerun with {UPDATE}=1 and review the diff:\n{}",
        stale.join("\n")
    );
}

/// Every file in the directory is a golden this test writes: none is left behind by a renamed one.
#[test]
fn no_golden_is_orphaned() {
    let names: Vec<String> = goldens()
        .iter()
        .map(|golden| format!("{}.json", golden.name))
        .collect();
    for entry in fs::read_dir(directory()).expect("tests/testdata/json") {
        let name = entry
            .expect("an entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        assert!(
            name == "README.md" || names.contains(&name),
            "{name} is not written by any golden"
        );
    }
}

/// Every refusal reason has a golden, so a new one cannot reach the contract unpinned.
#[test]
fn every_refusal_reason_has_a_golden() {
    let names: Vec<&str> = goldens().iter().map(|golden| golden.name).collect();
    for reason in Reason::ALL {
        let name = format!("switch-refused-{reason}");
        assert!(names.contains(&name.as_str()), "{name} is missing");
    }
}

/// The closed sets serialise as the names the text output and the documentation use.
#[test]
fn closed_sets_serialise_as_their_names() {
    for reason in Reason::ALL {
        assert_eq!(
            serde_json::to_value(reason).ok(),
            Some(reason.as_str().into())
        );
    }
    for mechanism in monmux::catalog::Mechanism::ALL {
        assert_eq!(
            serde_json::to_value(mechanism).ok(),
            Some(mechanism.as_str().into())
        );
    }
    for grade in monmux::catalog::Grade::ALL {
        assert_eq!(
            serde_json::to_value(grade).ok(),
            Some(grade.as_str().into())
        );
    }
    for status in [
        Status::Ok,
        Status::NoDdcChannel,
        Status::EdidUnreadable,
        Status::NoUuid,
        Status::BuiltIn,
    ] {
        assert_eq!(
            serde_json::to_value(status).ok(),
            Some(status.as_str().into())
        );
    }
}
