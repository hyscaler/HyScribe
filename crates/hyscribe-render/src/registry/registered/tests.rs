// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::hooks::{BlockAssets, Dispatch, ExtBlock, scoped};

use super::*;

/// Extension blocks, one of them named in core's namespace and one gone.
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
        ["ext/card", "core/code", "ext/plain", "ext/gone"]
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
            skips_inner: false,
        })
    }

    fn block_assets(&self, name: &str) -> Option<BlockAssets> {
        (name == "ext/card").then(|| BlockAssets {
            styles: vec!["s1".into(), "s2".into()],
            scripts: vec!["j".into()],
            ..BlockAssets::default()
        })
    }
}

fn names(only: Option<&[u8]>) -> Vec<String> {
    let all = registered_blocks(only);
    all.map(|block| String::from_utf8(block.name().to_vec()).unwrap())
        .collect()
}

fn keys(value: &Value) -> Vec<String> {
    let list = value.as_array().unwrap().iter();
    list.map(|(key, _)| String::from_utf8(key.to_php_string()).unwrap())
        .collect()
}

#[test]
fn core_lists_come_first_and_core_keeps_its_names() {
    assert!(!core_registered("block_types").is_empty());
    assert!(core_registered("no_such_list").is_empty());
    let core = names(None);
    assert!(core.iter().any(|name| name == "core/code"));
    assert!(!core.iter().any(|name| name.starts_with("ext/")));
    let dispatch: Arc<dyn Dispatch> = Arc::new(Two);
    scoped(&dispatch, || {
        let all = names(None);
        assert_eq!(all[core.len()..], ["ext/card", "ext/plain"]);
        assert_eq!(all[..core.len()], core[..]);
        assert_eq!(names(Some(b"ext/card")), ["ext/card"]);
        assert_eq!(names(Some(b"core/code")), ["core/code"]);
        assert!(names(Some(b"ext/gone")).is_empty());
        assert!(names(Some(b"ext/none")).is_empty());
        assert!(names(Some(&[0xff, b'/'])).is_empty());
        let code = registered_blocks(Some(b"core/code")).next().unwrap();
        assert!(matches!(code, RegisteredBlock::Core(_)));
    });
}

#[test]
fn a_block_says_whether_it_renders_and_what_attributes_it_takes() {
    let dispatch: Arc<dyn Dispatch> = Arc::new(Two);
    scoped(&dispatch, || {
        let dynamic = |name: &[u8]| registered_blocks(Some(name)).next().unwrap().is_dynamic();
        assert!(dynamic(b"core/archives"));
        assert!(!dynamic(b"core/code"));
        assert!(dynamic(b"ext/card"));
        assert!(!dynamic(b"ext/plain"));
        let core = registered_blocks(Some(b"core/code")).next().unwrap();
        assert!(core.attributes().get_str("content").is_some());
        let own = registered_blocks(Some(b"ext/plain")).next().unwrap();
        assert_eq!(
            keys(&own.attributes()),
            ["lock", "metadata", "className", "style"]
        );
    });
}

#[test]
fn an_extension_block_has_the_fields_of_the_controller_in_order() {
    let dispatch: Arc<dyn Dispatch> = Arc::new(Two);
    scoped(&dispatch, || {
        let card = registered_blocks(Some(b"ext/card")).next().unwrap();
        let fields = card.fields();
        let order = "attributes is_dynamic api_version name title description icon category keywords parent ancestor allowed_blocks provides_context uses_context selectors supports styles textdomain example editor_script_handles script_handles view_script_handles view_script_module_ids editor_style_handles style_handles view_style_handles variations block_hooks editor_script script view_script editor_style style";
        assert_eq!(keys(&fields).join(" "), order);
        let expected =
            br#"{"is_dynamic":true,"api_version":3,"name":"ext/card","title":"","description":"D",
            "icon":null,"category":null,"keywords":["k"],"parent":null,"ancestor":null,
            "allowed_blocks":null,"provides_context":null,"uses_context":["postId"],"selectors":[],
            "styles":[],"textdomain":null,"example":null,"editor_script_handles":[],
            "script_handles":["j"],"view_script_handles":[],"view_script_module_ids":[],
            "editor_style_handles":[],"style_handles":["s1","s2"],"view_style_handles":[],
            "variations":[],"block_hooks":{"core/group":"last_child"},"editor_script":null,
            "script":"j","view_script":null,"editor_style":null,"style":"s1"}"#;
        let expected = json_decode(expected).unwrap();
        for (key, value) in expected.as_array().unwrap() {
            assert_eq!(fields.get(key), Some(value), "{key:?}");
        }
        let core = registered_blocks(Some(b"core/code")).next().unwrap();
        assert!(matches!(core.fields(), Cow::Borrowed(_)));
    });
}
