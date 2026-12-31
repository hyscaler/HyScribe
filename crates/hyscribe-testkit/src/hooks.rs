// SPDX-License-Identifier: AGPL-3.0-or-later

//! A dispatcher for the hook points' tests: it records each hook fired with
//! its value and arguments as PHP values, and answers a filter with the
//! value given for its hook, or the value it was handed.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use hyscribe_model::hooks::{Dispatch, RegisteredTaxonomy, scoped};
use hyscribe_phpser::Value;

/// A hook fired: its name, its value (null for an action) and arguments.
pub type Fired = (String, Value, Vec<Value>);

/// Records the hooks fired, answers filters from its table and prints
/// what it was given for an action that prints.
pub struct Recorder {
    answers: BTreeMap<String, Value>,
    prints: BTreeMap<String, String>,
    fired: Mutex<Vec<Fired>>,
}

impl Recorder {
    /// A recorder answering the filters of `answers` and printing, for each
    /// hook of `prints`, its text before core's.
    pub fn new(answers: &[(&str, Value)], prints: &[(&str, &str)]) -> Arc<Recorder> {
        Arc::new(Recorder {
            answers: answers
                .iter()
                .map(|(hook, value)| ((*hook).into(), value.clone()))
                .collect(),
            prints: prints
                .iter()
                .map(|(hook, text)| ((*hook).into(), (*text).into()))
                .collect(),
            fired: Mutex::new(Vec::new()),
        })
    }

    /// The hooks fired so far, in order.
    pub fn fired(&self) -> Vec<Fired> {
        self.fired
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Dispatch for Recorder {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let answer = self.answers.get(hook).cloned();
        let mut fired = self.fired.lock().unwrap_or_else(PoisonError::into_inner);
        fired.push((hook.into(), value.clone(), args.to_vec()));
        answer.unwrap_or(value)
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.filter(hook, Value::Null, args);
    }

    fn printing(
        &self,
        hook: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        self.action(hook, args);
        let mut printed = self
            .prints
            .get(hook)
            .cloned()
            .unwrap_or_default()
            .into_bytes();
        printed.extend(core(None));
        printed
    }
}

/// Runs `run` with every hook attached, filters answered from `answers`,
/// and gives back what it returned and the hooks it fired, in order.
pub fn recorded<R>(answers: &[(&str, Value)], run: impl FnOnce() -> R) -> (R, Vec<Fired>) {
    recorded_printing(answers, &[], run)
}

/// [`recorded`] with the text of `prints` printed by the actions that print.
pub fn recorded_printing<R>(
    answers: &[(&str, Value)],
    prints: &[(&str, &str)],
    run: impl FnOnce() -> R,
) -> (R, Vec<Fired>) {
    let recorder = Recorder::new(answers, prints);
    let dispatch: Arc<dyn Dispatch> = recorder.clone();
    let ran = scoped(&dispatch, run);
    (ran, recorder.fired())
}

/// Callbacks that never run to their end: how many were due on each hook, and
/// what the filters leave.
struct Unrun(Mutex<BTreeMap<String, u64>>, Option<Value>);

impl Unrun {
    fn due(&self, hook: &str) {
        let mut due = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *due.entry(hook.into()).or_default() += 1;
    }
}

impl Dispatch for Unrun {
    fn attached(&self, hook: &str) -> bool {
        let due = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        due.contains_key(hook)
    }

    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        self.due(hook);
        self.1.clone().unwrap_or(value)
    }

    fn action(&self, hook: &str, _: &[Value]) {
        self.due(hook);
    }

    fn unrun(&self, hook: &str) -> u64 {
        let due = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        due.get(hook).copied().unwrap_or_default()
    }

    fn uncrossed(&self, hook: &str, _: bool) {
        self.due(hook);
    }
}

/// The dispatcher of a request whose extensions' callbacks on `hooks` do not
/// run to their end; the filters leave `answer`, or the value given.
pub fn unrun(hooks: &[&str], answer: Option<Value>) -> Arc<dyn Dispatch> {
    let due = hooks.iter().map(|hook| ((*hook).to_string(), 0));
    Arc::new(Unrun(Mutex::new(due.collect()), answer))
}

/// A name and its registration's arguments.
pub type Named = (String, Value);

/// The post types and taxonomies a request's extensions registered and the
/// feature its theme supports, with no callback on any hook.
struct Registered(Vec<Named>, Vec<RegisteredTaxonomy>, Option<&'static str>);

impl Dispatch for Registered {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn post_types(&self) -> Vec<Named> {
        self.0.clone()
    }

    fn taxonomies(&self) -> Vec<RegisteredTaxonomy> {
        self.1.clone()
    }

    fn theme_supports(&self, feature: &str) -> bool {
        self.2 == Some(feature)
    }
}

/// The dispatcher of a request whose extensions registered `post_types` and
/// `taxonomies`, which every capability check within it reads.
pub fn registered(
    post_types: Vec<Named>,
    taxonomies: Vec<RegisteredTaxonomy>,
) -> Arc<dyn Dispatch> {
    Arc::new(Registered(post_types, taxonomies, None))
}

/// What a request's extensions registered as settings.
struct Settings(Vec<Named>);

impl Dispatch for Settings {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn settings(&self) -> Vec<Named> {
        self.0.clone()
    }
}

/// The dispatcher of a request whose extensions registered `settings`, each
/// an option and its arguments.
pub fn settings(settings: Vec<Named>) -> Arc<dyn Dispatch> {
    Arc::new(Settings(settings))
}

/// The dispatcher of a request whose classic theme supports `feature` alone.
pub fn theme(feature: Option<&'static str>) -> Arc<dyn Dispatch> {
    Arc::new(Registered(Vec::new(), Vec::new(), feature))
}

/// What the callbacks of `reference/front-gaps/images.php` answer on each
/// image filter, for its `change`, `false` and `nonsense` cases.
pub fn image_filter_answer(hook: &str, case: &str) -> Value {
    use hyscribe_phpser::Key;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let name = |name: &str| Key::String(name.as_bytes().to_vec());
    let list = |parts: Vec<(Key, Value)>| Value::Array(parts);
    let sized = |file: &str, width: i64, height: i64| {
        let mut parts = vec![(name("file"), text(file))];
        parts.extend([
            (name("width"), Value::Int(width)),
            (name("height"), Value::Int(height)),
        ]);
        list(parts)
    };
    let source = |url: &str, descriptor: &str, value: i64| {
        list(vec![
            (name("url"), text(url)),
            (name("descriptor"), text(descriptor)),
            (name("value"), Value::Int(value)),
        ])
    };
    match (hook, case) {
        (_, "false") => Value::Bool(false),
        ("wp_get_attachment_image_src", "change") => list(vec![
            (Key::Int(0), text("http://o.test/x.jpg")),
            (Key::Int(1), Value::Int(50)),
            (Key::Int(2), Value::Int(40)),
            (Key::Int(3), Value::Bool(true)),
        ]),
        ("wp_calculate_image_srcset_meta", "change") => list(vec![
            (name("file"), text("2020/a.jpg")),
            (name("width"), Value::Int(1000)),
            (name("height"), Value::Int(500)),
            (
                name("sizes"),
                list(vec![(name("m"), sized("a-300x150.jpg", 300, 150))]),
            ),
        ]),
        ("max_srcset_image_width", "change") => Value::Int(999),
        ("max_srcset_image_width", "nonsense") => text("wide"),
        ("wp_calculate_image_srcset", "change") => list(vec![
            (Key::Int(500), source("http://o.test/a b.jpg", "w", 500)),
            (Key::Int(250), source("http://o.test/c.jpg", "x", 2)),
        ]),
        ("wp_calculate_image_sizes", "change") => text("50vw"),
        ("wp_calculate_image_sizes", "nonsense") => Value::Int(7),
        ("wp_img_tag_add_auto_sizes", "change") => Value::Int(1),
        ("wp_img_tag_add_auto_sizes", "nonsense") => list(vec![]),
        _ => {
            assert_eq!(case, "nonsense", "{hook}");
            text("zzz")
        }
    }
}

#[cfg(test)]
mod tests {
    use hyscribe_model::hooks::{apply_filters, do_action};

    use super::*;

    #[test]
    fn the_settings_registered_are_read() {
        let named = vec![("ext_shown".to_string(), Value::Null)];
        let request = settings(named.clone());
        let read = scoped(&request, || {
            do_action("init", &[]);
            assert_eq!(apply_filters("the_title", 1_u64, &[]), 1);
            hyscribe_model::hooks::settings()
        });
        assert_eq!(read, named);
        assert_eq!(request.filter("x", Value::Null, &[]), Value::Null);
        request.action("x", &[]);
    }

    #[test]
    fn prints_for_the_actions_that_print() {
        use hyscribe_model::hooks::{Core, do_action_printing};
        let prints = [("shown", "<p>ext</p>")];
        let (got, fired) = recorded_printing(&[], &prints, || {
            let core = || vec![Core::at(10, || b"<p>core</p>".to_vec())];
            (
                do_action_printing("shown", &[&7_u64], core()),
                do_action_printing("quiet", &[], core()),
            )
        });
        assert_eq!(got.0, b"<p>ext</p><p>core</p>");
        assert_eq!(got.1, b"<p>core</p>");
        assert_eq!(
            fired[0],
            ("shown".to_string(), Value::Null, vec![Value::Int(7)])
        );
        assert_eq!(fired.len(), 2);
    }

    #[test]
    fn registrations_are_the_thread_s() {
        let types = vec![("ext_ticket".to_string(), Value::Int(1))];
        let taxonomies = vec![RegisteredTaxonomy {
            name: "ext_kind".into(),
            object_types: vec!["post".into()],
            args: Value::Int(2),
        }];
        let request = registered(types.clone(), taxonomies.clone());
        scoped(&request, || {
            assert_eq!(hyscribe_model::hooks::post_types(), types);
            assert_eq!(hyscribe_model::hooks::taxonomies(), taxonomies);
            do_action("act", &[]);
            assert_eq!(apply_filters("kept", 3_i64, &[]), 3);
        });
        request.action("act", &[]);
        assert_eq!(request.filter("kept", Value::Int(3), &[]), Value::Int(3));
    }

    #[test]
    fn records_and_answers_every_hook() {
        let answers = [("answered", Value::Int(2))];
        let (got, fired) = recorded(&answers, || {
            do_action("act", &[&1_i64]);
            (
                apply_filters("answered", 1_i64, &[]),
                apply_filters("kept", 3_i64, &[]),
            )
        });
        assert_eq!(got, (2, 3));
        let expected = [
            ("act".to_string(), Value::Null, vec![Value::Int(1)]),
            ("answered".to_string(), Value::Int(1), vec![]),
            ("kept".to_string(), Value::Int(3), vec![]),
        ];
        assert_eq!(fired, expected);
    }
}
