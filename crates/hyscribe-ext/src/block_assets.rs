// SPDX-License-Identifier: AGPL-3.0-or-later

//! The assets of a block type an extension registered from a `block.json`:
//! what `register_block_type_from_metadata()` registers for its `style`,
//! `viewStyle`, `editorStyle`, `script`, `viewScript`, `editorScript` and
//! `viewScriptModule`, and the handles `WP_Block::render()` and the block
//! editor enqueue. A `file:` entry names a file of the block's folder,
//! served from the package's `public/` at the same path; the `.asset.php`
//! beside a script is read as data from the block's own folder.

use std::path::Path;

use hyscribe_model::hooks::BlockAssets;
use hyscribe_phpser::Value;

use crate::asset_file::{AssetFile, MAX_BYTES, asset_file};
use crate::grants::relative;
use crate::site::{Asset, AssetKind, ScriptModule};

/// The most entries a field of `block.json` registers.
const MAX_ENTRIES: usize = 16;

/// What to register on the site for a block type, and what it enqueues.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Plan {
    /// The scripts and styles to register, each with the key and value of
    /// its `wp_script_add_data()` or `wp_style_add_data()`.
    pub(crate) assets: Vec<(Asset, Option<(String, String)>)>,
    /// The script modules to register.
    pub(crate) modules: Vec<ScriptModule>,
    /// The handles and ids the block enqueues.
    pub(crate) enqueue: BlockAssets,
}

/// `generate_block_asset_handle()` of a block outside core.
fn handle(name: &str, field: &str, index: usize) -> String {
    let suffix = match field {
        "style" => "style",
        "viewStyle" => "view-style",
        "editorStyle" => "editor-style",
        "editorScript" => "editor-script",
        "script" => "script",
        "viewScript" => "view-script",
        _ => "view-script-module",
    };
    let mut handle = format!("{}-{suffix}", name.replace('/', "-"));
    if index > 0 {
        handle.push_str(&format!("-{}", index + 1));
    }
    handle
}

/// The entries of a field, a string or a list of them.
fn entries(metadata: &Value, field: &str) -> Vec<String> {
    let text = |value: &Value| {
        let bytes = value.as_bytes()?;
        Some(String::from_utf8_lossy(bytes).into_owned()).filter(|text| !text.is_empty())
    };
    match metadata.get_str(field) {
        Some(Value::Array(list)) => list
            .iter()
            .take(MAX_ENTRIES)
            .map(|(_, value)| text(value).unwrap_or_default())
            .collect(),
        Some(value) => text(value).into_iter().collect(),
        None => Vec::new(),
    }
}

/// `remove_block_asset_path_prefix()`: the path a `file:` entry names.
fn file_of(entry: &str) -> Option<&str> {
    let path = entry.strip_prefix("file:")?;
    Some(path.strip_prefix("./").unwrap_or(path))
}

/// The path of a block's file inside `public/`, empty for none: it must
/// stay inside the package and exist, as `realpath()` makes PHP's URL.
fn served(public: &Path, block: &str, path: &str) -> String {
    let inside = format!("{block}/{path}");
    if path.is_empty() || !relative(&inside) || !public.join(&inside).is_file() {
        return String::new();
    }
    inside
}

/// The `.asset.php` beside the script at `path` of the block's `folder`:
/// what it names, nothing where there is none or it is more than data.
fn beside(folder: &Path, path: &str) -> AssetFile {
    let read = || {
        // `substr_replace( $path, '.asset.php', - strlen( '.js' ) )`.
        let stem = path.get(..path.len().checked_sub(".js".len())?)?;
        let file = format!("{stem}.asset.php");
        let path = folder.join(relative(&file).then_some(file)?);
        let bytes = crate::installed::read_at_most(&path, MAX_BYTES as u64).ok()?;
        asset_file(&bytes)
    };
    read().unwrap_or_default()
}

/// The plan for the block type `name` of `metadata`, whose folder is
/// `block` inside the `package`, and its served files under `public`.
pub(crate) fn plan(
    name: &str,
    (metadata, block): (&Value, &str),
    (package, public): (&Path, &Path),
) -> Plan {
    let mut plan = Plan::default();
    let version = metadata
        .get_str("version")
        .and_then(Value::as_bytes)
        .map(|v| String::from_utf8_lossy(v).into_owned());
    let folder = package.join(block);
    for field in [
        "editorScript",
        "script",
        "viewScript",
        "editorStyle",
        "style",
        "viewStyle",
    ] {
        let (kind, enqueue) = match field {
            "editorScript" => (AssetKind::Script, &mut plan.enqueue.editor_scripts),
            "script" => (AssetKind::Script, &mut plan.enqueue.scripts),
            "viewScript" => (AssetKind::Script, &mut plan.enqueue.view_scripts),
            "editorStyle" => (AssetKind::Style, &mut plan.enqueue.editor_styles),
            "style" => (AssetKind::Style, &mut plan.enqueue.styles),
            _ => (AssetKind::Style, &mut plan.enqueue.view_styles),
        };
        for (index, entry) in entries(metadata, field).into_iter().enumerate() {
            if entry.is_empty() {
                continue;
            }
            let Some(path) = file_of(&entry) else {
                enqueue.push(entry);
                continue;
            };
            let src = served(public, block, path);
            let file = match kind {
                AssetKind::Script => beside(&folder, path),
                AssetKind::Style => AssetFile::default(),
            };
            let data = match field {
                _ if src.is_empty() => None,
                "viewScript" => Some(("strategy", "defer".to_string())),
                // The style may be inlined.
                "editorStyle" | "style" | "viewStyle" => Some(("path", src.clone())),
                _ => None,
            };
            let handle = file.handle.unwrap_or_else(|| handle(name, field, index));
            let asset = Asset {
                kind,
                handle: handle.clone(),
                src,
                deps: file.dependencies.into_iter().map(|(dep, _)| dep).collect(),
                version: file.version.unwrap_or_else(|| version.clone()),
                placement: String::new(),
            };
            let data = data.map(|(key, value)| (key.to_string(), value));
            plan.assets.push((asset, data));
            enqueue.push(handle);
        }
    }
    let interactive = metadata
        .get_path(&["supports", "interactivity"])
        .is_some_and(|supported| {
            supported == &Value::Bool(true)
                || supported.get_str("interactive") == Some(&Value::Bool(true))
        });
    for (index, entry) in entries(metadata, "viewScriptModule")
        .into_iter()
        .enumerate()
    {
        if entry.is_empty() {
            continue;
        }
        let Some(path) = file_of(&entry) else {
            plan.enqueue.modules.push(entry);
            continue;
        };
        let id = handle(name, "viewScriptModule", index);
        let file = beside(&folder, path);
        plan.modules.push(ScriptModule {
            id: id.clone(),
            src: served(public, block, path),
            deps: file.dependencies,
            // PHP's `false`, WordPress's version, when neither names one.
            version: file.version.unwrap_or_else(|| version.clone()),
            in_footer: interactive,
            fetchpriority: if interactive { "low" } else { "auto" }.into(),
        });
        plan.enqueue.modules.push(id);
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata(json: &str) -> Value {
        hyscribe_phpser::json_decode(json.as_bytes()).unwrap()
    }

    fn package(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let at = dir.path().join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, "a{}").unwrap();
        }
        dir
    }

    #[test]
    fn handles_are_generated_as_php_names_them() {
        let names = [
            ("style", 0, "a-b-style"),
            ("style", 1, "a-b-style-2"),
            ("editorStyle", 0, "a-b-editor-style"),
            ("editorScript", 1, "a-b-editor-script-2"),
            ("viewStyle", 0, "a-b-view-style"),
            ("script", 2, "a-b-script-3"),
            ("viewScript", 0, "a-b-view-script"),
            ("viewScriptModule", 0, "a-b-view-script-module"),
        ];
        for (field, index, expected) in names {
            assert_eq!(handle("a/b", field, index), expected);
        }
    }

    #[test]
    fn file_entries_register_assets_and_plain_ones_are_enqueued_as_they_are() {
        let public = package(&["blocks/x/a.css", "blocks/x/v.js", "blocks/x/m.mjs"]);
        let json = r#"{"version":"1.2","style":["file:./a.css","shared-style"],
            "viewStyle":"shared-view","viewScript":"file:v.js","script":["file:./gone.js"],
            "editorScript":"file:v.js","editorStyle":["file:a.css","wp-edit"],
            "viewScriptModule":["file:./m.mjs","@scope/mod"]}"#;
        let folders = (Path::new("/none"), public.path());
        let plan = plan("ns/x", (&metadata(json), "blocks/x"), folders);
        let made: Vec<_> = plan
            .assets
            .iter()
            .map(|(asset, data)| {
                let data = data.as_ref().map(|(key, value)| format!("{key}={value}"));
                (asset.handle.as_str(), asset.src.as_str(), data)
            })
            .collect();
        assert_eq!(
            made,
            [
                ("ns-x-editor-script", "blocks/x/v.js", None),
                ("ns-x-script", "", None),
                (
                    "ns-x-view-script",
                    "blocks/x/v.js",
                    Some("strategy=defer".into())
                ),
                (
                    "ns-x-editor-style",
                    "blocks/x/a.css",
                    Some("path=blocks/x/a.css".into())
                ),
                (
                    "ns-x-style",
                    "blocks/x/a.css",
                    Some("path=blocks/x/a.css".into())
                ),
            ]
        );
        let versions = plan
            .assets
            .iter()
            .map(|(asset, _)| asset.version.as_deref());
        assert!(versions.clone().all(|version| version == Some("1.2")));
        assert!(plan.assets.iter().all(|(asset, _)| asset.deps.is_empty()));
        assert_eq!(plan.enqueue.editor_scripts, ["ns-x-editor-script"]);
        assert_eq!(plan.enqueue.editor_styles, ["ns-x-editor-style", "wp-edit"]);
        assert_eq!(plan.enqueue.styles, ["ns-x-style", "shared-style"]);
        assert_eq!(plan.enqueue.view_styles, ["shared-view"]);
        assert_eq!(plan.enqueue.scripts, ["ns-x-script"]);
        assert_eq!(plan.enqueue.view_scripts, ["ns-x-view-script"]);
        assert_eq!(
            plan.enqueue.modules,
            ["ns-x-view-script-module", "@scope/mod"]
        );
        assert_eq!(plan.modules.len(), 1);
        assert_eq!(plan.modules[0].src, "blocks/x/m.mjs");
        assert!(!plan.modules[0].in_footer);
    }

    /// A script's `.asset.php` gives its dependencies, version and handle;
    /// one that is more than data, over a script's name too short or out of
    /// the folder gives none.
    #[test]
    fn asset_files_are_read_beside_their_scripts() {
        let public = package(&["b/v.js", "b/w.js", "b/x.js", "b/m.js", "b/js", "b/éab"]);
        let own = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(own.path().join("b")).unwrap();
        for (file, text) in [
            (
                "b/v.asset.php",
                "<?php return array('dependencies' => array('wp-hooks'), 'version' => 'v2');",
            ),
            (
                "b/w.asset.php",
                "<?php return array('handle' => 'other', 'version' => false);",
            ),
            ("b/x.asset.php", "<?php return array('version' => time());"),
            (
                "b/m.asset.php",
                "<?php return array('dependencies' => array(array('id' => 'm', 'import' => 'dynamic')), 'version' => 'v3');",
            ),
            ("out.asset.php", "<?php return array('version' => 'out');"),
        ] {
            std::fs::write(own.path().join(file), text).unwrap();
        }
        let json = r#"{"version":"1","viewScript":["file:v.js","file:w.js","file:x.js","file:js","file:../out.js","file:éab"],
            "viewScriptModule":"file:m.js"}"#;
        let folders = (own.path(), public.path());
        let plan = plan("a/b", (&metadata(json), "b"), folders);
        let made: Vec<_> = plan
            .assets
            .iter()
            .map(|(asset, _)| (asset.handle.as_str(), asset.version.as_deref()))
            .collect();
        assert_eq!(
            made,
            [
                ("a-b-view-script", Some("v2")),
                ("other", None),
                ("a-b-view-script-3", Some("1")),
                ("a-b-view-script-4", Some("1")),
                ("a-b-view-script-5", Some("1")),
                ("a-b-view-script-6", Some("1")),
            ]
        );
        assert_eq!(plan.assets[0].0.deps, ["wp-hooks"]);
        assert_eq!(plan.modules[0].deps, [("m".to_string(), true)]);
        assert_eq!(plan.modules[0].version.as_deref(), Some("v3"));
    }

    #[test]
    fn an_interactive_block_loads_its_module_late() {
        let public = package(&["b/m.mjs"]);
        for supports in [
            r#"{"interactivity":true}"#,
            r#"{"interactivity":{"interactive":true}}"#,
        ] {
            let json = format!(r#"{{"supports":{supports},"viewScriptModule":"file:m.mjs"}}"#);
            let folders = (Path::new("/none"), public.path());
            let made = plan("a/b", (&metadata(&json), "b"), folders);
            assert!(made.modules[0].in_footer, "{supports}");
            assert_eq!(made.modules[0].fetchpriority, "low");
            assert_eq!(made.modules[0].version, None);
        }
    }

    #[test]
    fn files_outside_the_package_and_empty_entries_register_nothing() {
        let public = package(&["b/a.css", "a.css"]);
        let json = r#"{"style":["file:../a.css","","file:","file:/etc/passwd"],"script":[1,null],"viewScript":"file:gone.js","viewScriptModule":["",1]}"#;
        let made = plan(
            "a/b",
            (&metadata(json), "b"),
            (public.path(), public.path()),
        );
        let unserved = |(asset, data): &(Asset, Option<_>)| asset.src.is_empty() && data.is_none();
        assert!(made.assets.iter().all(unserved));
        assert!(made.modules.is_empty());
        assert!(made.enqueue.modules.is_empty());
        let many = format!(r#"{{"style":[{}]}}"#, vec![r#""s""#; 40].join(","));
        let made = plan(
            "a/b",
            (&metadata(&many), "b"),
            (public.path(), public.path()),
        );
        assert_eq!(made.enqueue.styles.len(), MAX_ENTRIES);
    }
}
