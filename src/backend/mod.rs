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

//! What monmux knows about the tools it drives. Phase 2 brings the runner, the one boundary between
//! monmux and an external program, and phase 5 the [`Display`] the policy decides over; the
//! `Backend` trait, ddcutil and m1ddc follow in phase 6.

mod display;
pub mod exec;

pub use display::{Display, Status};
