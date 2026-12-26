// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn read(file: &str) -> Option<AssetFile> {
    asset_file(file.as_bytes())
}

fn dependencies(list: &[(&str, bool)]) -> Vec<(String, bool)> {
    let list = list
        .iter()
        .map(|(name, dynamic)| ((*name).into(), *dynamic));
    list.collect()
}

#[test]
fn a_build_s_file_is_data() {
    let made =
        "<?php return array('dependencies' => array('wp-blocks', 'react'), 'version' => '0a1b');\n";
    assert_eq!(
        read(made),
        Some(AssetFile {
            handle: None,
            dependencies: dependencies(&[("wp-blocks", false), ("react", false)]),
            version: Some(Some("0a1b".into())),
        })
    );
    let module =
        "<?php RETURN Array('dependencies' => array('a', array('id' => 'b', 'import' => 'dynamic'),
        array('id' => 'c', 'import' => 'static')), 'version' => 12, 'type' => 'module');";
    assert_eq!(
        read(module),
        Some(AssetFile {
            handle: None,
            dependencies: dependencies(&[("a", false), ("b", true), ("c", false)]),
            version: Some(Some("12".into())),
        })
    );
    let hand = "<?php\n// One line.\n# Another.\n/* A\n * block. */\nreturn [\n\t\"handle\" => 'it\\'s',\n\t'dependencies' => [ \"a\\\\b\", ], // Last.\n\t'version' => null,\n] ; ?>\n";
    assert_eq!(
        read(hand),
        Some(AssetFile {
            handle: Some("it's".into()),
            dependencies: dependencies(&[("a\\b", false)]),
            version: None,
        })
    );
    let single = "<?php return array('handle' => '$v', 'version' => 'a\\n'); // end";
    assert_eq!(
        read(single),
        Some(AssetFile {
            handle: Some("$v".into()),
            dependencies: Vec::new(),
            version: Some(Some("a\\n".into())),
        })
    );
}

/// What PHP would take as WordPress's version, and entries it could not use.
#[test]
fn values_that_name_nothing() {
    for version in ["false", "''", "array()"] {
        let file = format!("<?php return array('version' => {version});");
        assert_eq!(read(&file).unwrap().version, Some(None), "{version}");
    }
    let file = "<?php return array('handle' => '', 'dependencies' => array('', 1, true, array('x'), array('id' => 2), 'k' => 'a'));";
    let read_as = read(file).unwrap();
    assert_eq!(read_as.handle, None);
    assert_eq!(read_as.dependencies, dependencies(&[("a", false)]));
    assert_eq!(read("<?php return [];"), Some(AssetFile::default()));
    let list = "<?php return array('dependencies' => 'a');";
    assert_eq!(read(list), Some(AssetFile::default()));
    let bytes = b"<?php return array('handle' => '\xff');";
    assert_eq!(asset_file(bytes), Some(AssetFile::default()));
}

#[test]
fn keys_are_php_s() {
    let entries = |file: &str| returned(file.as_bytes()).unwrap();
    let key = |name: &str| Key::String(name.into());
    assert_eq!(
        entries("<?php return ['a', 7 => 'b', 'k' => 'c', 'k' => 'd', 'e'];"),
        [
            (Key::Int(0), Value::String(b"a".to_vec())),
            (Key::Int(7), Value::String(b"b".to_vec())),
            (key("k"), Value::String(b"d".to_vec())),
            (Key::Int(8), Value::String(b"e".to_vec())),
        ]
    );
}

#[test]
fn a_file_with_more_than_data_is_not_read() {
    for file in [
        "",
        "return array();",
        "<?phpreturn array();",
        "<?php",
        "<?php array();",
        "<?php returned array();",
        "<?php returnarray();",
        "<?php return_array();",
        "<?php return 'a';",
        "<?php return ",
        "<?php return array()",
        "<?php return array(); /*",
        "<?php return [/*",
        "<?php return [9223372036854775807 => 'a'];",
        "<?php return [null_x];",
        "<?php return [1e5];",
        "<?php return array(); echo 1;",
        "<?php return array(); ?> text",
        "<?php $a = 1; return array();",
        "<?php return array('version' => time());",
        "<?php return array('version' => filemtime( __FILE__ ));",
        "<?php return array('version' => \"$v\");",
        "<?php return array('version' => \"a\\n\");",
        "<?php return array('version' => 'a' . 'b');",
        "<?php return array('version' => 1.5);",
        "<?php return array('version' => 1_000);",
        "<?php return array('version' => 010);",
        "<?php return array('version' => -1);",
        "<?php return array('version' => 99999999999999999999);",
        "<?php return array('version' => 'a);",
        "<?php return array('version' => 'a\\",
        "<?php return array(null => 1);",
        "<?php return array(1 2);",
        "<?php return array(,);",
        "<?php return array(1,,2);",
        "<?php return array(1];",
        "<?php return array 1;",
        "<?php return arrays(1);",
        "<?php return array(nullable);",
        "<?php /* return array();",
        "<?php // a ?>\nreturn array();",
        "<?php #[A]\nreturn array();",
    ] {
        assert_eq!(read(file), None, "{file}");
    }
}

#[test]
fn files_are_bounded() {
    let deep = |n: usize| format!("<?php return {}{};", "[".repeat(n), "]".repeat(n));
    assert!(read(&deep(MAX_DEPTH)).is_some());
    assert_eq!(read(&deep(MAX_DEPTH + 1)), None);
    let long = |n: usize| format!("<?php return [{}];", "0,".repeat(n));
    assert!(read(&long(MAX_ENTRIES)).is_some());
    assert_eq!(read(&long(MAX_ENTRIES + 1)), None);
    // Nested under keys, the same depth counts.
    let keyed = |n: usize| format!("<?php return {}1{};", "['a'=>".repeat(n), "]".repeat(n));
    assert!(read(&keyed(MAX_DEPTH)).is_some());
    assert_eq!(read(&keyed(MAX_DEPTH + 1)), None);
    // The limit is 64 KiB, as the constant is not what is under test.
    assert_eq!(MAX_BYTES, 65_536);
    let file = "<?php return [];";
    let padded = |n: usize| format!("{file}{}", " ".repeat(n - file.len()));
    assert!(read(&padded(65_536)).is_some());
    assert_eq!(read(&padded(65_537)), None);
    assert!(read(&padded(MAX_BYTES)).is_some());
    assert_eq!(read(&padded(MAX_BYTES + 1)), None);
}
