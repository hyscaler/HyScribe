// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension that has callbacks on some filters, for tests: each call is
//! kept as the hook and the arguments it was handed, and a text answer is
//! the text with a mark added after it.

use std::sync::{Arc, Mutex};

use hyscribe_model::hooks::Dispatch;
use hyscribe_phpser::Value;

/// The calls a [`Recorder`] has answered, the hook with its value and arguments.
pub(crate) type Calls = Arc<Mutex<Vec<(String, Vec<Value>)>>>;

/// Callbacks on `hooks` that answer a text as `value` and `mark`.
pub(crate) struct Recorder {
    hooks: &'static [&'static str],
    mark: &'static str,
    calls: Calls,
}

impl Recorder {
    /// The extension and the list of its calls.
    pub(crate) fn answering(
        hooks: &'static [&'static str],
        mark: &'static str,
    ) -> (Arc<dyn Dispatch>, Calls) {
        let calls = Calls::default();
        let recorder = Recorder {
            hooks,
            mark,
            calls: calls.clone(),
        };
        (Arc::new(recorder), calls)
    }
}

impl Dispatch for Recorder {
    fn attached(&self, hook: &str) -> bool {
        self.hooks.contains(&hook)
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let mut seen = vec![value.clone()];
        seen.extend_from_slice(args);
        self.calls.lock().unwrap().push((hook.to_string(), seen));
        match value {
            Value::String(text) => Value::String([&text[..], self.mark.as_bytes()].concat()),
            other => other,
        }
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.calls
            .lock()
            .unwrap()
            .push((hook.to_string(), args.to_vec()));
    }
}
