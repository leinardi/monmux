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

use std::path::PathBuf;

use crate::backend::{Command, ExecuteError, validate_operation};
use crate::catalog::{Mechanism, Operation};
use crate::refusal::{REDACTION_MASK, Reason};

fn planned() -> Command {
    Command {
        path: PathBuf::from("/usr/bin/ddcutil"),
        args: ["--edid", "00ffffffffffff00", "setvcp", "0xF4", "0xD1"]
            .map(str::to_owned)
            .to_vec(),
        redact: vec![1],
    }
}

/// Go: `TestCommandMasksPrivateArgumentsByDefault`
#[test]
fn private_arguments_are_masked_by_default() {
    let rendered = planned().to_string();
    assert!(!rendered.contains("00ffffffffffff00"), "{rendered}");
    assert!(rendered.contains(REDACTION_MASK), "{rendered}");
    assert!(rendered.contains("setvcp 0xF4 0xD1"), "{rendered}");
}

/// Go: `TestCommandPrintsEverythingWhenAsked`
#[test]
fn everything_is_printed_when_asked() {
    assert_eq!(
        planned().render(true),
        "/usr/bin/ddcutil --edid 00ffffffffffff00 setvcp 0xF4 0xD1"
    );
}

/// The `Backend` trait's source, the declaration of every method.
fn trait_methods() -> Vec<String> {
    let source = include_str!("../mod.rs");
    let start = source
        .find("pub trait Backend {")
        .expect("the trait is declared");
    let body = &source[start..];
    let end = body.find("\n}\n").expect("the trait ends");
    let mut methods = Vec::new();
    let mut rest = &body[..end];
    while let Some(at) = rest.find("fn ") {
        let signature = &rest[at..];
        let close = signature.find(';').expect("a method ends");
        methods.push(signature[..close].to_owned());
        rest = &signature[close..];
    }
    methods
}

/// Whether a parameter list mentions `Command` as a type, however it is wrapped.
fn mentions_command(parameters: &str) -> bool {
    parameters.match_indices("Command").any(|(at, _)| {
        let before = parameters[..at].chars().next_back();
        let after = parameters[at + "Command".len()..].chars().next();
        !before.is_some_and(|letter| letter.is_alphanumeric() || letter == '_')
            && !after.is_some_and(|letter| letter.is_alphanumeric() || letter == '_')
    })
}

/// The parameters of a method signature, without its return type.
fn parameters(signature: &str) -> &str {
    let open = signature.find('(').expect("a parameter list");
    let close = signature.rfind(") ->").or_else(|| signature.rfind(')'));
    &signature[open..=close.expect("a closed parameter list")]
}

/// Command is an output of plan, never an input: nothing in the trait may accept one, or a caller
/// could hand a backend an executable of its choosing. Rust has no reflection, so the trait's own
/// declaration is read.
///
/// Go: `TestNoBackendMethodAcceptsACommand`
#[test]
fn no_backend_method_accepts_a_command() {
    let methods = trait_methods();
    assert_eq!(methods.len(), 7, "{methods:#?}");
    for method in &methods {
        assert!(
            !mentions_command(parameters(method)),
            "{method} can be handed a Command"
        );
    }
}

/// The scan is what enforces the invariant, so it is itself tested against parameter lists that do
/// carry a Command and ones that do not.
///
/// Go: `TestReachesFindsAWrappedCommand`
#[test]
fn the_scan_finds_a_wrapped_command() {
    for carrier in [
        "(&self, command: Command)",
        "(&self, command: &Command)",
        "(&self, commands: Vec<Command>)",
        "(&self, commands: HashMap<String, Command>)",
        "(&self, make: impl Fn(Command))",
        "(&self, command: crate::backend::Command)",
    ] {
        assert!(mentions_command(carrier), "{carrier}");
    }
    for innocent in [
        "(&self)",
        "(&self, display: &Display, operation: Operation)",
        "(&self, commander: Commander)",
        "(&self, planned: PlannedCommands)",
    ] {
        assert!(!mentions_command(innocent), "{innocent}");
    }
}

/// Execute is given the operation, not the plan, so it rebuilds the invocation itself. The type
/// system checks this one: the signature below compiles only while it holds.
///
/// Go: `TestExecuteTakesAnOperation`
#[test]
fn execute_takes_an_operation() {
    let execute: fn(
        &crate::backend::Fake,
        &crate::backend::Display,
        Operation,
    ) -> Result<(), ExecuteError> = crate::backend::Backend::execute;
    let _ = execute;
    let signature = trait_methods()
        .into_iter()
        .find(|method| method.starts_with("fn execute"))
        .expect("an execute method");
    assert!(signature.contains("operation: Operation"), "{signature}");
}

/// Go: `TestValidateOperationRejectsAnUnimplementedMechanism`, and m1ddc's
/// `TestPlanRejectsAMechanismThisBackendDoesNotImplement`
#[test]
fn an_unimplemented_mechanism_is_invalid() {
    let operation = super::lg_operation();
    assert_eq!(operation.mechanism(), Mechanism::LgAltInput);
    let refused = validate_operation(operation, &[Mechanism::InputSource])
        .expect_err("a mechanism the backend does not implement");
    assert_eq!(refused.reason, Reason::InvalidOperation);
    assert!(validate_operation(operation, &[Mechanism::LgAltInput]).is_ok());
    // A backend that implements several mechanisms lists them all, and the one the operation
    // carries has to be found among them rather than only in first position.
    assert!(
        validate_operation(operation, &[Mechanism::InputSource, Mechanism::LgAltInput]).is_ok()
    );
    // Implementing nothing is no fallback either.
    assert_eq!(
        validate_operation(operation, &[]).map_err(|refusal| refusal.reason),
        Err(Reason::InvalidOperation)
    );
}
