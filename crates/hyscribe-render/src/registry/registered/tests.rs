// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::hooks::{Dispatch, ExtBlock, scoped};
use hyscribe_phpser::json_decode;

use super::*;

/// Extension blocks, one named in core's namespace, one gone, one unknown.
struct Two;

impl Dispatch for Two {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn block_names(&self) -> Vec<String> {
        [
            "ext/card",
            "core/code",
            "core/made-up",
            "ext/plain",
            "ext/gone",
        ]
        .map(String::from)
        .into()
    }

    fn block_type(&self, name: &str) -> Option<ExtBlock> {
        let json: &[u8] = match name {
            "ext/gone" | "ext/none" => return None,
            "ext/plain" => br#"{"name":"ext/plain"}"#,
            _ => {
                br#"{"name":"x","apiVersion":3,"title":null,"description":"D","category":null,
                "keywords":["k"],"blockHooks":{"core/group":"lastChild"},"variations":"file.php",
                "textdomain":"ext","usesContext":["postId"]}"#
            }
        };
        Some(ExtBlock {
            name: name.into(),
            metadata: json_decode(json).unwrap(),
            dynamic: name != "ext/plain",
        })
    }
}

fn keys(value: &Value) -> Vec<String> {
    let list = value.as_array().unwrap().iter();
    list.map(|(key, _)| String::from_utf8(key.to_php_string()).unwrap())
        .collect()
}

#[test]
fn extensions_blocks_follow_in_order_and_core_keeps_its_names() {
    assert_eq!(extension_blocks().count(), 0);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Two);
    scoped(&dispatch, || {
        let names: Vec<_> = extension_blocks().map(|block| block.name).collect();
        assert_eq!(names, ["ext/card", "ext/plain"]);
        assert!(extension_block("core/code").is_none());
        // Core's namespace is not an extension's, registered in core or not.
        assert!(extension_block("core/made-up").is_none());
        assert!(extension_block("ext/gone").is_none());
        assert!(extension_block("ext/none").is_none());
        let plain = extension_block("ext/plain").unwrap();
        assert!(!plain.dynamic);
        assert!(extension_block("ext/card").unwrap().dynamic);
        assert_eq!(
            keys(&Value::Array(plain.attributes)),
            ["lock", "metadata", "className", "style"]
        );
    });
}

#[test]
fn an_extension_block_has_the_fields_of_the_controller_in_order() {
    let dispatch: Arc<dyn Dispatch> = Arc::new(Two);
    scoped(&dispatch, || {
        let card = extension_block("ext/card").unwrap();
        let fields = card.fields();
        let order = "attributes is_dynamic api_version name title description icon category keywords parent ancestor allowed_blocks provides_context uses_context selectors supports styles textdomain example editor_script_handles script_handles view_script_handles view_script_module_ids editor_style_handles style_handles view_style_handles variations block_hooks editor_script script view_script editor_style style";
        assert_eq!(keys(fields).join(" "), order);
        let expected =
            br#"{"is_dynamic":true,"api_version":3,"name":"ext/card","title":"","description":"D",
            "icon":null,"category":null,"keywords":["k"],"parent":null,"ancestor":null,
            "allowed_blocks":null,"provides_context":null,"uses_context":["postId"],"selectors":[],
            "styles":[],"textdomain":null,"example":null,"editor_script_handles":[],
            "script_handles":[],"view_script_handles":[],"view_script_module_ids":[],
            "editor_style_handles":[],"style_handles":[],"view_style_handles":[],
            "variations":[],"block_hooks":{"core/group":"last_child"},"editor_script":null,
            "script":null,"view_script":null,"editor_style":null,"style":null}"#;
        let expected = json_decode(expected).unwrap();
        for (key, value) in expected.as_array().unwrap() {
            assert_eq!(fields.get(key), Some(value), "{key:?}");
        }
    });
}
