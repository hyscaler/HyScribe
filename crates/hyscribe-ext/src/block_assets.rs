// SPDX-License-Identifier: AGPL-3.0-or-later

//! The assets of a block type an extension registered from a `block.json`:
//! what `register_block_type_from_metadata()` registers for its `style`,
//! `viewStyle`, `script`, `viewScript` and `viewScriptModule`, and the
//! handles `WP_Block::render()` enqueues. A `file:` entry names a file of
//! the block's folder, served from the package's `public/` at the same
//! path; a script's `.asset.php` is code and is not read, so a file has
//! no dependencies of its own.

use std::path::Path;

use hyscribe_model::hooks::BlockAssets;
use hyscribe_phpser::Value;

use crate::grants::relative;
use crate::site::{Asset, AssetKind, ScriptModule};

/// The most entries a field of `block.json` registers.
const MAX_ENTRIES: usize = 16;

/// What to register on the site for a block type, and what it enqueues.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Plan {
    /// The scripts and styles to register.
    pub(crate) assets: Vec<Asset>,
    /// `wp_script_add_data()` and `wp_style_add_data()`: kind, handle, key
    /// and value.
    pub(crate) data: Vec<(AssetKind, String, String, String)>,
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

/// The plan for the block type `name` of `metadata`, whose folder is
/// `block` inside the package and whose files are under `public`.
pub(crate) fn plan(name: &str, metadata: &Value, block: &str, public: &Path) -> Plan {
    let mut plan = Plan::default();
    let version = metadata
        .get_str("version")
        .and_then(Value::as_bytes)
        .map(|v| String::from_utf8_lossy(v).into_owned());
    for field in ["style", "viewStyle", "script", "viewScript"] {
        let style = matches!(field, "style" | "viewStyle");
        let kind = if style {
            AssetKind::Style
        } else {
            AssetKind::Script
        };
        for (index, entry) in entries(metadata, field).into_iter().enumerate() {
            if entry.is_empty() {
                continue;
            }
            let Some(path) = file_of(&entry) else {
                plan_enqueue(&mut plan, style, entry);
                continue;
            };
            let handle = handle(name, field, index);
            let src = served(public, block, path);
            if !src.is_empty() {
                // The style may be inlined, a viewScript is deferred.
                if style {
                    plan.data
                        .push((kind, handle.clone(), "path".into(), src.clone()));
                } else if field == "viewScript" {
                    plan.data
                        .push((kind, handle.clone(), "strategy".into(), "defer".into()));
                }
            }
            plan.assets.push(Asset {
                kind,
                handle: handle.clone(),
                src,
                deps: Vec::new(),
                version: version.clone(),
                placement: String::new(),
            });
            plan_enqueue(&mut plan, style, handle);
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
        plan.modules.push(ScriptModule {
            id: id.clone(),
            src: served(public, block, path),
            deps: Vec::new(),
            // PHP's `false`, WordPress's version, when `block.json` has none.
            version: version.clone(),
            in_footer: interactive,
            fetchpriority: if interactive { "low" } else { "auto" }.into(),
        });
        plan.enqueue.modules.push(id);
    }
    plan
}

/// Puts a handle among the styles or the scripts a block enqueues.
fn plan_enqueue(plan: &mut Plan, style: bool, handle: String) {
    let list = if style {
        &mut plan.enqueue.styles
    } else {
        &mut plan.enqueue.scripts
    };
    list.push(handle);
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
            "viewScript":"file:v.js","script":["file:./gone.js"],
            "viewScriptModule":["file:./m.mjs","@scope/mod"]}"#;
        let plan = plan("ns/x", &metadata(json), "blocks/x", public.path());
        let handles: Vec<_> = plan.assets.iter().map(|a| a.handle.as_str()).collect();
        assert_eq!(handles, ["ns-x-style", "ns-x-script", "ns-x-view-script"]);
        assert_eq!(plan.assets[0].src, "blocks/x/a.css");
        assert_eq!(plan.assets[0].version.as_deref(), Some("1.2"));
        assert_eq!(plan.assets[1].src, "");
        assert_eq!(plan.assets[2].src, "blocks/x/v.js");
        assert_eq!(
            plan.data,
            [
                (
                    AssetKind::Style,
                    "ns-x-style".into(),
                    "path".into(),
                    "blocks/x/a.css".into()
                ),
                (
                    AssetKind::Script,
                    "ns-x-view-script".into(),
                    "strategy".into(),
                    "defer".into()
                ),
            ]
        );
        assert_eq!(plan.enqueue.styles, ["ns-x-style", "shared-style"]);
        assert_eq!(plan.enqueue.scripts, ["ns-x-script", "ns-x-view-script"]);
        assert_eq!(
            plan.enqueue.modules,
            ["ns-x-view-script-module", "@scope/mod"]
        );
        assert_eq!(plan.modules.len(), 1);
        assert_eq!(plan.modules[0].src, "blocks/x/m.mjs");
        assert!(!plan.modules[0].in_footer);
    }

    #[test]
    fn an_interactive_block_loads_its_module_late() {
        let public = package(&["b/m.mjs"]);
        for supports in [
            r#"{"interactivity":true}"#,
            r#"{"interactivity":{"interactive":true}}"#,
        ] {
            let json = format!(r#"{{"supports":{supports},"viewScriptModule":"file:m.mjs"}}"#);
            let made = plan("a/b", &metadata(&json), "b", public.path());
            assert!(made.modules[0].in_footer, "{supports}");
            assert_eq!(made.modules[0].fetchpriority, "low");
            assert_eq!(made.modules[0].version, None);
        }
    }

    #[test]
    fn files_outside_the_package_and_empty_entries_register_nothing() {
        let public = package(&["b/a.css", "a.css"]);
        let json = r#"{"style":["file:../a.css","","file:","file:/etc/passwd"],"script":[1,null],"viewScript":"file:gone.js","viewScriptModule":["",1]}"#;
        let made = plan("a/b", &metadata(json), "b", public.path());
        assert!(made.assets.iter().all(|asset| asset.src.is_empty()));
        assert!(made.data.is_empty());
        assert!(made.modules.is_empty());
        assert!(made.enqueue.modules.is_empty());
        let many = format!(r#"{{"style":[{}]}}"#, vec![r#""s""#; 40].join(","));
        let made = plan("a/b", &metadata(&many), "b", public.path());
        assert_eq!(made.enqueue.styles.len(), MAX_ENTRIES);
    }
}
