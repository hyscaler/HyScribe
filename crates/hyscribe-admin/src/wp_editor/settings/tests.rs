// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::wp_editor::{entry, string};

/// What `name` prints as with `value`, over core's `own` of it.
fn printed(name: &str, value: Value, own: Option<&str>) -> String {
    let core = own.map(|own| entry(name, string(own)));
    print(
        &Value::Array(vec![entry(name, value)]),
        &Value::Array(core.into_iter().collect()),
    )
}

/// An object or a list is printed as it is given, if it is data.
#[test]
fn a_literal_is_data() {
    for text in [
        "{}",
        "[]",
        "[ ]",
        "{a: 1, 'b' : [true,false , null,], \"c\":-2.5,}",
        "[{title:'It\\'s',items:[{text: \"None\", value: \"\"}]}]",
        "[\"\\x41\\u00e9\\n\\/\"]",
        "{$: 0,\t_b:\r\n1}",
    ] {
        assert_eq!(literal(text).as_deref(), Some(text), "{text}");
    }
    assert_eq!(literal("['<b>']").unwrap(), "['\\u003cb>']");
    assert_eq!(literal("['\\</script>']").unwrap(), "['\\u003c/script>']");
    for text in [
        "{a:alert(1)}",
        "{a:function(){}}",
        "{a:document}",
        "{a}",
        "{a 1}",
        "{1:1}",
        "{:1}",
        "{a:}",
        "{a:1 b:2}",
        "[1 2]",
        "[1.]",
        "[-]",
        "[,]",
        "[1",
        "['a]",
        "['a\n']",
        "[\"\\\n\"]",
        "['\\x4']",
        "['\\u12g4']",
        "['\\",
        "[`a`]",
        "[$a_1]",
        "[/a/]",
        "[1]+[2]",
        "[]</script>[]",
        "[1]//]",
        "",
    ] {
        assert_eq!(literal(text), None, "{text}");
    }
    let nested = |deep: usize| "{a:".repeat(deep) + "1" + &"}".repeat(deep);
    assert!(literal(&nested(MAX_NESTING)).is_some());
    assert!(literal(&nested(MAX_NESTING + 1)).is_none());
    let nested = |deep: usize| "[".repeat(deep) + &"]".repeat(deep);
    assert!(literal(&nested(MAX_NESTING + 1)).is_some());
    assert!(literal(&nested(MAX_NESTING + 2)).is_none());
    assert!(literal(&nested(100_000)).is_none());
}

/// A string is the script's as given, else its characters escaped.
#[test]
fn a_string_ends_where_it_is_closed() {
    for (text, printed) in [
        ("", "\"\""),
        ("a,b", "\"a,b\""),
        ("it's", "\"it's\""),
        ("a\\\"b\\n", "\"a\\\"b\\n\""),
        ("a\"b", "\"a\\\"b\""),
        ("a\\", "\"a\\\\\""),
        ("\\\"\"", "\"\\\\\\\"\\\"\""),
        ("a\nb", "\"a\\u000ab\""),
        ("</script>", "\"\\u003c/script>\""),
        ("\"</script>", "\"\\\"\\u003c/script>\""),
        ("\\u{1}", "\"\\\\u{1}\""),
    ] {
        assert_eq!(quoted(text), printed, "{text}");
    }
}

/// PHP prints an object, a list or a function as it is: a function is none
/// of this script's.
#[test]
fn settings_are_values_of_their_own() {
    for (value, shown) in [
        (Value::Bool(true), "{a:true}"),
        (Value::Bool(false), "{a:false}"),
        (Value::Null, "{a:\"\"}"),
        (Value::Int(5), "{a:\"5\"}"),
        (string("{b:1}"), "{a:{b:1}}"),
        (string("[1]"), "{a:[1]}"),
        (string("{b"), "{a:\"{b\"}"),
        (string("[b"), "{a:\"[b\"}"),
        (string("b]"), "{a:\"b]\"}"),
        (string("{"), "{a:\"{\"}"),
        (string("{b:c}"), "{}"),
        (string("function(){}"), "{}"),
        (string("function (){}"), "{}"),
        (string("(function(){})()"), "{}"),
        (string("function  (){}"), "{a:\"function  (){}\"}"),
        (string("functional"), "{a:\"functional\"}"),
    ] {
        assert_eq!(printed("a", value.clone(), None), shown, "{value:?}");
    }
    for (name, kept) in [("a_1", true), ("a-b", false), ("a b", false), ("1", false)] {
        let shown = printed(name, Value::Bool(true), None);
        assert_eq!(shown != "{}", kept, "{name}");
    }
}

/// What would run, load or let in a script keeps core's setting.
#[test]
fn a_refused_setting_is_core_s() {
    for name in ["setup", "init_instance_callback", "allow_script_urls"] {
        assert_eq!(printed(name, string("x"), None), "{}", "{name}");
        assert_eq!(printed(name, Value::Bool(true), None), "{}", "{name}");
    }
    let own = Some("{\"a\":\"b\"}");
    let kept = "{external_plugins:{\"a\":\"b\"}}";
    assert_eq!(printed("external_plugins", string("{}"), own), kept);
    assert_eq!(
        printed("external_plugins", string("{\"a\":\"b\"}"), own),
        kept
    );
    for (named, kept) in [
        ("lists, wp-x_1", true),
        ("../x", false),
        ("a.b", false),
        ("", true),
    ] {
        let shown = printed("plugins", string(named), Some("hr"));
        let named = if kept { named } else { "hr" };
        assert_eq!(shown, format!("{{plugins:\"{named}\"}}"));
    }
    assert_eq!(
        printed("formats", string("{a:b}"), Some("{a:1}")),
        "{formats:{a:1}}"
    );
}
