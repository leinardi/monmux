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

//! The recording runner: the only runner a test uses. It records what it was asked to run and
//! answers from a script; it never starts a process.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Execution, Runner};

/// One invocation the [`RecordingRunner`] recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    /// The program the caller asked for.
    pub program: PathBuf,
    /// The arguments it was given.
    pub args: Vec<String>,
}

impl Call {
    /// The call as one line, `<program> <args...>`, the text a [`Rule`] matches against.
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = self.program.display().to_string();
        for arg in &self.args {
            line.push(' ');
            line.push_str(arg);
        }
        line
    }
}

/// What the [`RecordingRunner`] answers for the calls whose line contains `matching`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    matching: String,
    answer: Execution,
    times: Option<usize>,
}

impl Rule {
    /// Answers `answer` to every call whose line contains `matching`; an empty `matching` matches
    /// every call.
    #[must_use]
    pub fn new(matching: &str, answer: Execution) -> Self {
        Self {
            matching: matching.to_owned(),
            answer,
            times: None,
        }
    }

    /// The same rule, answering only its first `times` matching calls and then letting the next
    /// matching rule take over: how the same command answers differently the second time (the
    /// identity re-read at the last moment, for one).
    #[must_use]
    pub fn times(self, times: usize) -> Self {
        Self {
            times: Some(times),
            ..self
        }
    }
}

/// An answer computed from the call.
type Answer = Box<dyn Fn(&Call) -> Execution + Send + Sync>;

/// A runner that records every call and answers from rules, in order: the first rule that matches
/// and has answers left wins. It never starts a process.
pub struct RecordingRunner {
    rules: Vec<Rule>,
    answer: Option<Answer>,
    state: Mutex<State>,
}

/// What a [`RecordingRunner`] has seen.
#[derive(Default)]
struct State {
    used: Vec<usize>,
    calls: Vec<Call>,
}

impl RecordingRunner {
    /// A runner answering from `rules`.
    #[must_use]
    pub fn new(rules: Vec<Rule>) -> Self {
        let used = vec![0; rules.len()];
        Self {
            rules,
            answer: None,
            state: Mutex::new(State {
                used,
                calls: Vec::new(),
            }),
        }
    }

    /// A runner answering every call with `answer(call)`, for a test whose answer depends on the
    /// arguments rather than on a fixed script.
    #[must_use]
    pub fn answering(answer: impl Fn(&Call) -> Execution + Send + Sync + 'static) -> Self {
        Self {
            rules: Vec::new(),
            answer: Some(Box::new(answer)),
            state: Mutex::new(State::default()),
        }
    }

    /// Every call so far, in order.
    #[must_use]
    pub fn calls(&self) -> Vec<Call> {
        self.state().calls.clone()
    }

    /// The line of every call so far, in order.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        self.state().calls.iter().map(Call::line).collect()
    }

    /// The state; a test that panicked while holding it left nothing half-written worth refusing.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Runner for RecordingRunner {
    /// Records the call and answers it.
    ///
    /// # Panics
    ///
    /// No rule answers the call: a test fails loudly on an unplanned invocation rather than
    /// receiving an answer nobody wrote.
    fn run(&self, program: &Path, args: &[String]) -> Execution {
        let call = Call {
            program: program.to_path_buf(),
            args: args.to_vec(),
        };
        let mut state = self.state();
        state.calls.push(call.clone());
        if let Some(answer) = &self.answer {
            return answer(&call);
        }
        let line = call.line();
        for (index, rule) in self.rules.iter().enumerate() {
            let used = state.used.get(index).copied().unwrap_or_default();
            if !line.contains(&rule.matching) || rule.times.is_some_and(|times| used >= times) {
                continue;
            }
            if let Some(count) = state.used.get_mut(index) {
                *count += 1;
            }
            return rule.answer.clone();
        }
        drop(state);
        panic!("the recording runner has no rule for {line:?}");
    }
}
