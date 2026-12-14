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

use crate::backend::m1ddc::decide::arguments;
use crate::catalog::Mechanism;

/// The end-to-end golden tests pin what the tested models' operations produce. This one pins the
/// argv for values the catalog does not hold.
///
/// Go: `TestArgumentsAreTheSetInvocation`
#[test]
fn the_arguments_are_the_set_invocation() {
    for (mechanism, value, want) in [
        (Mechanism::LgAltInput, 0xD1, ["set", "input-alt", "209"]),
        // m1ddc's prepareDDCWrite takes a 16-bit value and splits it into the SH/SL pair itself,
        // so 0x1D1 is handed over as 465 rather than clipped.
        (Mechanism::LgAltInput, 0x1D1, ["set", "input-alt", "465"]),
        // m1ddc's `set input` is the standard Input Source feature.
        (Mechanism::InputSource, 0x0F, ["set", "input", "15"]),
    ] {
        assert_eq!(arguments(mechanism, value), want, "{mechanism} 0x{value:X}");
    }
}
