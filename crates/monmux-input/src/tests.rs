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

use std::num::NonZeroU32;

use super::{Kind, MixedNumbering, Name, ParseError, check_numbering};

fn name(text: &str) -> Name {
    text.parse()
        .unwrap_or_else(|error| panic!("{text:?}: {error}"))
}

fn port(number: u32) -> Option<NonZeroU32> {
    NonZeroU32::new(number)
}

/// Go: `TestParseAcceptsAKindAndAnOptionalNumber`
#[test]
fn a_kind_and_an_optional_number_parse_and_print_back() {
    for (text, kind, number) in [
        ("dp", Kind::Dp, 0),
        ("hdmi", Kind::Hdmi, 0),
        ("hdmi1", Kind::Hdmi, 1),
        ("hdmi2", Kind::Hdmi, 2),
        ("hdmi10", Kind::Hdmi, 10),
        ("usb-c", Kind::UsbC, 0),
        ("usb-c2", Kind::UsbC, 2),
        ("dvi", Kind::Dvi, 0),
        ("vga", Kind::Vga, 0),
        ("thunderbolt", Kind::Thunderbolt, 0),
        ("thunderbolt2", Kind::Thunderbolt, 2),
    ] {
        let parsed = name(text);
        assert_eq!(parsed, Name::new(kind, port(number)), "{text}");
        assert_eq!(parsed.to_string(), text);
    }
}

/// Go: `TestParseRejectsAnythingElse`
#[test]
fn anything_else_is_refused() {
    let unknown = |kind: &str| Err(ParseError::UnknownKind(kind.to_owned()));
    let malformed = |digits: &str| Err(ParseError::MalformedNumber(digits.to_owned()));
    for (text, want) in [
        ("", unknown("")),
        ("DP", unknown("DP")),
        ("displayport", unknown("displayport")),
        ("usbc", unknown("usbc")),
        ("scart", unknown("scart")),
        ("1", unknown("")),
        ("0xD0", unknown("")),
        ("hdmi-1", unknown("hdmi-")),
        ("hdmi 1", unknown("hdmi ")),
        ("usb-c-2", unknown("usb-c-")),
        ("hdmi0", malformed("0")),
        ("hdmi01", malformed("01")),
        ("hdmi1x", malformed("1x")),
        (
            "hdmi99999999999999999999",
            malformed("99999999999999999999"),
        ),
    ] {
        assert_eq!(text.parse::<Name>(), want, "{text:?}");
    }
}

/// Go: `TestLabelsDeriveFromTheParts`
#[test]
fn labels_derive_from_the_parts() {
    for (text, label) in [
        ("dp", "DisplayPort"),
        ("hdmi", "HDMI"),
        ("hdmi3", "HDMI 3"),
        ("usb-c", "USB-C"),
        ("usb-c2", "USB-C 2"),
        ("dvi", "DVI"),
        ("vga", "VGA"),
        ("thunderbolt2", "Thunderbolt 2"),
    ] {
        assert_eq!(name(text).label(), label, "{text}");
    }
}

/// Go: `TestEveryKindHasItsOwnLabel`
#[test]
fn every_kind_has_its_own_label() {
    let mut seen = Vec::new();
    for kind in Kind::ALL {
        assert_ne!(
            kind.label(),
            kind.as_str(),
            "{kind} has no human-readable label"
        );
        assert!(
            !seen.contains(&kind.label()),
            "{} is used twice",
            kind.label()
        );
        seen.push(kind.label());
    }
}

/// Go: `TestCompareOrdersByKindThenByPort`
#[test]
fn names_sort_by_kind_then_by_port() {
    let mut names: Vec<Name> = [
        "thunderbolt",
        "hdmi10",
        "usb-c2",
        "vga",
        "hdmi2",
        "usb-c",
        "usb-c1",
        "dvi",
        "dp",
        "hdmi",
        "hdmi1",
    ]
    .into_iter()
    .map(name)
    .collect();
    names.sort();
    let sorted: Vec<String> = names.iter().map(Name::to_string).collect();
    assert_eq!(
        sorted,
        [
            "dp",
            "hdmi",
            "hdmi1",
            "hdmi2",
            "hdmi10",
            "usb-c",
            "usb-c1",
            "usb-c2",
            "dvi",
            "vga",
            "thunderbolt"
        ]
    );
}

/// Go: `TestCheckNumberingRejectsAKindWrittenBothWays`
#[test]
fn a_kind_written_both_bare_and_numbered_is_refused() {
    for (case, texts, want) in [
        ("bare kinds only", vec!["dp", "usb-c", "hdmi"], Ok(())),
        (
            "numbered ports only",
            vec!["hdmi1", "hdmi2", "usb-c1"],
            Ok(()),
        ),
        ("a mix across kinds", vec!["dp", "hdmi1", "hdmi2"], Ok(())),
        ("nothing at all", vec![], Ok(())),
        (
            "one kind bare and numbered",
            vec!["usb-c", "usb-c2"],
            Err(MixedNumbering(vec![Kind::UsbC])),
        ),
        (
            "the numbered one first",
            vec!["hdmi2", "hdmi"],
            Err(MixedNumbering(vec![Kind::Hdmi])),
        ),
    ] {
        let names: Vec<Name> = texts.into_iter().map(name).collect();
        assert_eq!(check_numbering(&names), want, "{case}");
    }
    assert_eq!(
        MixedNumbering(vec![Kind::Hdmi, Kind::UsbC]).to_string(),
        "\"hdmi\", \"usb-c\" written both bare and numbered"
    );
}
