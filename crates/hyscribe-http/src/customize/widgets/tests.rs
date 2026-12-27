// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;

use super::super::settings::Attachment;
use super::*;

/// A site that signs, whose theme edits widgets with blocks, and whose user
/// may post unfiltered HTML or not.
struct Stub {
    blocks: bool,
    unfiltered: bool,
    salted: bool,
}

const FILTERED: Stub = Stub {
    blocks: true,
    unfiltered: false,
    salted: true,
};

impl Reads for Stub {
    fn option(&self, _: &str) -> Value {
        Value::String(b"http://example.test".to_vec())
    }
    fn supports(&self, args: &[&str]) -> bool {
        self.blocks && args == ["widgets-block-editor"]
    }
    fn support(&self, _: &str, _: &str) -> Value {
        Value::Bool(false)
    }
    fn directory_uris(&self) -> (String, String) {
        (String::new(), String::new())
    }
    fn attachment(&self, _: u64) -> Option<Attachment> {
        None
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        self.salted
            .then(|| hyscribe_phpser::hash_hmac_md5(data, b"salt"))
    }
    fn unfiltered_html(&self) -> bool {
        self.unfiltered
    }
}

fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

fn sent(reads: &Stub, base: &str, value: &str) -> Option<Value> {
    match Widget::Instance(base.into()).sanitize(reads, &json(value)) {
        Sanitized::Value(value) => Some(value),
        _ => None,
    }
}

/// The value the Customizer's scripts carry for `serialized`, signed.
fn signed(serialized: &[u8]) -> String {
    let encoded = base64_encode(serialized);
    let hash = hyscribe_phpser::hash_hmac_md5(serialized, b"salt");
    format!(
        r#"{{"is_widget_customizer_js_value":true,"instance_hash_key":"{hash}","encoded_serialized_instance":"{encoded}"}}"#
    )
}

/// The scripts are given an instance signed, with its title, and whole where
/// the block editor edits it; an instance already so stays, and a sidebar
/// lists the widgets that are registered.
#[test]
fn the_frame_is_given_signed_instances() {
    let show = |reads: &Stub, base: &str, value: &str| {
        let shown = Widget::Instance(base.into()).for_js(reads, &[], json(value));
        String::from_utf8(hyscribe_phpser::json_encode(&shown).unwrap()).unwrap()
    };
    let shown = show(&FILTERED, "text", r#"{"title":"T"}"#);
    let serialized = b"a:1:{s:5:\"title\";s:1:\"T\";}";
    let hash = FILTERED.wp_hash(serialized).unwrap();
    let encoded = base64_encode(serialized);
    let fields = format!(
        r#"{{"encoded_serialized_instance":"{encoded}","title":"T","is_widget_customizer_js_value":true,"instance_hash_key":"{hash}""#
    );
    assert_eq!(
        shown,
        format!(r#"{fields},"raw_instance":{{"title":"T"}}}}"#)
    );
    let classic = Stub {
        blocks: false,
        ..FILTERED
    };
    assert_eq!(
        show(&classic, "text", r#"{"title":"T"}"#),
        format!("{fields}}}")
    );
    assert!(show(&FILTERED, "text", "[]").ends_with(r#""raw_instance":{}}"#));
    assert!(show(&classic, "text", r#"{"title":""}"#).contains(r#""title":"","#));
    let unsalted = Stub {
        salted: false,
        ..classic
    };
    assert!(show(&unsalted, "text", "[]").contains("instance_hash_key\":\"\""));
    let sent = r#"{"is_widget_customizer_js_value":true}"#;
    assert_eq!(show(&FILTERED, "text", sent), sent);
    let listed = Widget::Sidebar.for_js(
        &FILTERED,
        &[b"text-2".to_vec()],
        json(r#"["gone-2","text-2","gone"]"#),
    );
    assert_eq!(listed, json(r#"["text-2"]"#));
    // A numbered widget of a class an extension registers stays.
    let promo = async {
        let ids = json(r#"["promo-2","gone-2","promo","text-2"]"#);
        Widget::Sidebar.for_js(&FILTERED, &[b"text-2".to_vec()], ids)
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let dispatch: std::sync::Arc<dyn hooks::Dispatch> =
        std::sync::Arc::new(crate::admin::saves::widgets::tests::Promo(None));
    let listed = runtime.block_on(hooks::within(Some(dispatch), promo));
    assert_eq!(listed, json(r#"["promo-2","text-2"]"#));
    let none = Widget::Sidebar.for_js(&FILTERED, &[], Value::Null);
    assert_eq!(none, Value::Array(Vec::new()));
}

/// Each stored instance is registered, each posted one too, and a class
/// without either by its first.
#[test]
fn the_registered_widgets_take_in_the_posted_ones() {
    let option = |name: &str| {
        let stored = match name {
            "widget_text" => r#"a:2:{i:4;a:0:{}s:12:"_multiwidget";i:1;}"#,
            _ => r#"a:1:{s:12:"_multiwidget";i:1;}"#,
        };
        Some(stored.as_bytes().to_vec())
    };
    let pair = |base: &str, number: &str| (base.to_string(), number.to_string());
    let posted = [pair("text", "4"), pair("text", "9"), pair("search", "7")];
    let found = registered(&option, &posted);
    let of = |base: &str| -> Vec<&str> {
        let found = found.iter().filter(|(known, _)| known == base);
        found.map(|(_, number)| number.as_str()).collect()
    };
    assert_eq!(of("text"), ["4", "9"]);
    assert_eq!(of("search"), ["7"]);
    assert_eq!(of("meta"), ["1"]);
    assert_eq!(registered(&|_| None, &posted), posted);
    assert_eq!(numbered("widget_text[2]"), Some(pair("text", "2")));
    assert_eq!(numbered("sidebars_widgets[a]"), None);
    assert_eq!(numbered("widget_text"), None);
    assert_eq!(numbered("widget_text]"), None);
}

/// A sidebar's widgets are a list of IDs of the characters IDs have.
#[test]
fn a_sidebar_keeps_the_characters_of_ids() {
    let clean = |value: &str| match Widget::Sidebar.sanitize(&FILTERED, &json(value)) {
        Sanitized::Value(value) => value,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        clean(r#"{"a":"text-2","b":"Te xt_3<","c":7}"#),
        json(r#"["text-2","ext_3","7"]"#)
    );
    assert_eq!(clean(r#""text-2""#), json(r#"["text-2"]"#));
    assert_eq!(clean("[]"), json("[]"));
}

/// Only an instance the site signed is read back, whole and as an array.
#[test]
fn an_instance_is_read_back_only_as_it_was_signed() {
    let instance = json(r#"{"title":"T"}"#);
    let good = signed(&encode(&instance));
    assert_eq!(sent(&FILTERED, "text", &good), Some(instance));
    assert_eq!(sent(&FILTERED, "text", "[]"), Some(json("[]")));
    let unsalted = Stub {
        salted: false,
        ..FILTERED
    };
    assert_eq!(sent(&unsalted, "text", &good), None);
    let other = signed(&encode(&json(r#"{"title":"U"}"#)));
    let (_, hash) = good.split_once("instance_hash_key").unwrap();
    let (_, other_hash) = other.split_once("instance_hash_key").unwrap();
    let (hash, other_hash) = (hash.get(..36).unwrap(), other_hash.get(..36).unwrap());
    let refused = [
        good.replace(hash, other_hash),
        good.replace(":true", ":false"),
        good.replace("instance_hash_key", "hash"),
        good.replace("encoded_serialized_instance", "encoded"),
        // The same bytes to a lenient decoder.
        good.replace("\"}", "!\"}"),
        signed(b"b:0;"),
        signed(b"i:7;"),
        signed(b"a:1:{"),
        signed(br#"O:8:"stdClass":0:{}"#),
        r#"{"title":"T"}"#.into(),
        r#""text""#.into(),
    ];
    for value in &refused {
        assert_eq!(sent(&FILTERED, "text", value), None, "{value}");
    }
}

/// An instance of the block editor is taken unsigned where the theme edits
/// widgets with blocks, and filtered for a user without unfiltered HTML.
#[test]
fn a_raw_instance_is_filtered_by_its_class() {
    let unfiltered = Stub {
        unfiltered: true,
        ..FILTERED
    };
    let classic = Stub {
        blocks: false,
        ..FILTERED
    };
    let raw = |fields: &str| format!(r#"{{"raw_instance":{fields}}}"#);
    let markup = r#"{"content":"<p>x</p><script>y</script>"}"#;
    assert_eq!(
        sent(&FILTERED, "block", &raw(markup)),
        Some(json(r#"{"content":"<p>x</p>"}"#))
    );
    assert_eq!(sent(&unfiltered, "block", &raw(markup)), Some(json(markup)));
    let html = r#"{"title":"T","content":"<script>y</script>z","more":"<script>"}"#;
    assert_eq!(
        sent(&FILTERED, "custom_html", &raw(html)),
        Some(json(r#"{"title":"T","content":"z"}"#))
    );
    for (reads, base, value) in [
        (&classic, "block", raw(markup)),
        (&FILTERED, "not_core", raw(markup)),
        (&unfiltered, "block", raw(r#""text""#)),
        (&FILTERED, "search", raw(r#""text""#)),
        (&FILTERED, "block", raw(r#"{"content":["a"]}"#)),
        (&FILTERED, "block", raw("null")),
    ] {
        assert_eq!(sent(reads, base, &value), None, "{base} {value}");
    }
}

/// An RSS widget keeps the link and the error its feed gave the editor.
#[test]
fn a_raw_rss_instance_keeps_what_its_feed_gave() {
    let kept = |more: &str| {
        let raw = format!(r#"{{"raw_instance":{{"url":"http://a.test/feed"{more}}}}}"#);
        let instance = sent(&FILTERED, "rss", &raw).unwrap();
        let field = |name: &str| instance.get_str(name).cloned().unwrap();
        (field("link"), field("error"))
    };
    let (none, no) = (Value::String(Vec::new()), Value::Bool(false));
    assert_eq!(kept(""), (none.clone(), no.clone()));
    assert_eq!(
        kept(r#","link":"http://a.test/","error":false"#),
        (Value::String(b"http://a.test/".to_vec()), no.clone())
    );
    assert_eq!(kept(r#","link":"javascript:x""#), (none.clone(), no));
    assert_eq!(
        kept(r#","error":"<b>No</b> feed""#),
        (none, Value::String(b"No feed".to_vec()))
    );
}

/// A widget's setting is its class's instance where its ID ends in a number.
#[test]
fn a_widget_s_setting_is_named_by_its_number() {
    for (id, setting) in [
        ("text-3", "widget_text[3]"),
        ("my-pages-12", "widget_my-pages[12]"),
        ("text", "widget_text"),
        ("text-", "widget_text-"),
        ("text-3b", "widget_text-3b"),
        ("-3", "widget_-3"),
        (
            "text-99999999999999999999",
            "widget_text-99999999999999999999",
        ),
    ] {
        assert_eq!(setting_id(id), setting);
    }
    // A bracket that closes and none that opens it numbers nothing.
    assert!(matches!(named("widget_text]"), Some(Err(_))));
}
