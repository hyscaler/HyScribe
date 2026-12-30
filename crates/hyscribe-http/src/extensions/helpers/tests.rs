// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn answer(site: &Site, name: &str, args: &[Value]) -> Result<Value, &'static str> {
    super::answer(site, &AllowedLists::default(), name, args)
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// Each function is HyScribe's own port, answering as PHP does
/// (`reference/sdk/helpers-golden.php`); `wp_kses()` keeps what its list
/// allows, and text these do not take is refused.
#[tokio::test(flavor = "multi_thread")]
async fn helpers_run_the_host_s_ports() {
    let site = crate::tests::oracle_site().await;
    let golden = include_str!("../../../../hyscribe-sdk/tests/golden/helpers.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [function, input, output] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        if !NAMES.contains(&function) {
            continue;
        }
        let input = Value::String(hyscribe_testkit::unhex(input));
        let answer = answer(&site, function, &[input]);
        assert_eq!(
            answer,
            Ok(Value::String(hyscribe_testkit::unhex(output))),
            "{line}"
        );
        seen += 1;
    }
    assert_eq!(seen, 14);
    let allowed = text("{\"a\":{\"href\":true}}");
    let kept = answer(
        &site,
        "wp_kses",
        &[text("<a href=\"/x\" id=\"y\">a</a><b>b</b>"), allowed],
    );
    assert_eq!(kept, Ok(text("<a href=\"/x\">a</a>b")));
    assert_eq!(answer(&site, "wp_kses", &[text("a")]), Err(UNSERVED));
    assert_eq!(answer(&site, "esc_js", &[Value::Int(1)]), Err(UNSERVED));
}

/// `safecss_filter_attr()` answers as text, and the wrapper attributes
/// outside a render callback are the extra ones alone.
#[tokio::test(flavor = "multi_thread")]
async fn style_helpers_answer() {
    let site = crate::tests::oracle_site().await;
    let css = answer(
        &site,
        "safecss_filter_attr",
        &[text("color:red;width:expression(1)")],
    );
    assert_eq!(css, Ok(text("color:red")));
    let name = "get_block_wrapper_attributes";
    let extra = Value::Array(vec![(
        hyscribe_phpser::Key::String(b"class".to_vec()),
        text("a"),
    )]);
    assert_eq!(answer(&site, name, &[extra]), Ok(text("class=\"a\"")));
    assert_eq!(answer(&site, name, &[]), Ok(text("")));
    assert_eq!(answer(&site, name, &[text("a")]), Err(UNSERVED));
}

/// The page of a request HyScribe does not handle is the one the `501`
/// middleware draws, whole, for an extension to send as it is. PHP has no
/// counterpart: its not handled page is HyScribe's own, so this is compared
/// with the host's page, not a golden.
#[tokio::test(flavor = "multi_thread")]
async fn the_not_handled_page_is_the_host_s_own() {
    let site = crate::tests::oracle_site().await;
    let page = answer(&site, "not_handled_page", &[]);
    assert_eq!(page, Ok(Value::String(crate::not_handled_page())));
    let Ok(Value::String(page)) = page else {
        panic!("{page:?}");
    };
    let page = String::from_utf8(page).unwrap();
    assert!(
        page.contains("<title>Not handled by HyScribe</title>"),
        "{page}"
    );
    assert!(page.contains("does not handle this request yet"), "{page}");
    assert_eq!(
        answer(&site, "not_handled_page", &[text("x")]),
        Err(UNSERVED)
    );
}

/// The text helpers of a theme's templates answer through `context.get`
/// too, and refuse what they do not port.
#[tokio::test(flavor = "multi_thread")]
async fn text_helpers_answer_to_context() {
    let site = crate::tests::oracle_site().await;
    let said = |name: &str, args: &[Value]| answer(&site, name, args);
    assert_eq!(
        said("wp_trim_words", &[text("a b c"), Value::Int(2)]),
        Ok(text("a b&hellip;"))
    );
    assert_eq!(
        said("number_format_i18n", &[Value::Int(12345)]),
        Ok(text("12,345"))
    );
    assert_eq!(said("is_email", &[text("nope")]), Ok(Value::Bool(false)));
    assert_eq!(
        said("wp_kses_allowed_html", &[text("strip")]),
        Ok(Value::Array(Vec::new()))
    );
    assert!(matches!(
        said("wp_kses_allowed_html", &[text("post")]),
        Ok(Value::Array(tags)) if tags.len() > 50
    ));
    assert_eq!(said("wpautop", &[Value::Int(1)]), Err(UNSERVED));
}

/// Puts its arguments beside the value of `wp_privacy_anonymize_data`.
struct Beside;

impl hyscribe_model::hooks::Dispatch for Beside {
    fn attached(&self, hook: &str) -> bool {
        matches!(hook, "wp_privacy_anonymize_data" | "sanitize_title")
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        let parts = std::iter::once(&value).chain(args);
        let parts: Vec<Vec<u8>> = parts.map(Value::to_php_string).collect();
        Value::String(parts.join(&b'|'))
    }

    fn filtering(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        let value = core(Some(10), value);
        let value = self.filter(hook, value, args);
        core(None, value)
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The `wp_privacy_anonymize_data` filter is given the anonymous data, the
/// type and the data; a type core does not know is made empty. `sanitize_title`
/// passes its real context to its filter.
#[tokio::test(flavor = "multi_thread")]
async fn anonymized_data_is_filtered() {
    let site = crate::tests::oracle_site().await;
    let of = |kind: &str| {
        let args = [text(kind), text("a@b.test")];
        answer(&site, "wp_privacy_anonymize_data", &args)
    };
    assert_eq!(of("text"), Ok(text("[deleted]")));
    assert_eq!(of("other"), Ok(text("")));
    let beside: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(Beside);
    let filtered = hyscribe_model::hooks::scoped(&beside, || of("text"));
    assert_eq!(filtered, Ok(text("[deleted]|text|a@b.test")));
    let slug = hyscribe_model::hooks::scoped(&beside, || {
        answer(&site, "sanitize_title", &[text("A B"), text("display")])
    });
    assert_eq!(slug, Ok(text("a-b|A B|display")));
}

/// The lists of `wp_kses()` are kept for the request: two lists in turn
/// each sanitize as their own, and a list changed in one byte is not the
/// one before.
#[tokio::test(flavor = "multi_thread")]
async fn wp_kses_lists_are_kept_by_their_text() {
    let site = crate::tests::oracle_site().await;
    let lists = AllowedLists::default();
    let kses =
        |html: &str, list: &str| super::answer(&site, &lists, "wp_kses", &[text(html), text(list)]);
    let html = "<a href=\"/x\">a</a><b>b</b>";
    let links = "{\"a\":{\"href\":true}}";
    let bold = "{\"b\":{}}";
    assert_eq!(kses(html, links), Ok(text("<a href=\"/x\">a</a>b")));
    assert_eq!(kses(html, bold), Ok(text("a<b>b</b>")));
    assert_eq!(kses(html, links), Ok(text("<a href=\"/x\">a</a>b")));
    assert_eq!(kses(html, "{\"a\":{\"id\":true}}"), Ok(text("<a>a</a>b")));
}
