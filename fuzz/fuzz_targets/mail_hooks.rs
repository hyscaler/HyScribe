// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension answers the mail hooks, as bytes: never a panic, and
//! an answer of the `wp_mail` filter that is taken is never larger than an
//! answer may be, whatever its shape. The message's own headers and text
//! are the bytes too, which the actions read the headers of.

#![no_main]

use std::sync::Arc;

use hyscribe_mail::{ExtHooks, Hooks, Mail};
use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_phpser::{Value, json_decode};
use libfuzzer_sys::fuzz_target;

/// Answers every filter with `answer`.
struct Answers(Value);

impl Dispatch for Answers {
    fn attached(&self, _: &str) -> bool {
        true
    }

    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        self.0.clone()
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

fuzz_target!(|data: &[u8]| {
    let (answer, text) = data.split_at(data.len() / 2);
    let answer = json_decode(answer).unwrap_or(Value::Null);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Answers(answer));
    let mail = Mail {
        to: b"a@example.test".to_vec(),
        subject: b"Hi".to_vec(),
        message: text.to_vec(),
        headers: text.to_vec(),
        attachments: Vec::new(),
    };
    scoped(&dispatch, || {
        let taken = ExtHooks.wp_mail(mail.clone());
        let size = taken.to.len() + taken.subject.len() + taken.message.len() + taken.headers.len();
        assert!(size <= 2 << 20 || taken == mail);
        let _ = ExtHooks.pre_wp_mail(&taken);
        ExtHooks.wp_mail_succeeded(&mail);
        ExtHooks.wp_mail_failed(&mail, "why");
    });
});
