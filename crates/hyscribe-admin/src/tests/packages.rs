// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic themes of `reference/package-themes` and Twenty Twenty-One as
//! a package gives them, for the `pk` variants of the editors and the menu.

use std::sync::OnceLock;

use hyscribe_phpser::{Key, Value, json_decode, unserialize, wp_array_set};
use hyscribe_render::theme::{Package, Registers, Theme, classic_global_styles, packaged};

/// A fixture's file.
macro_rules! file {
    ($path:literal) => {
        include_bytes!(concat!(
            "../../../../reference/package-themes/themes/",
            $path
        ))
    };
}

/// A file of the themes that register patterns, parts and block styles.
macro_rules! registering {
    ($path:literal) => {
        include_bytes!(concat!(
            "../../../../reference/package-themes/registering/",
            $path
        ))
    };
}

/// The calls of a `registers.json` as the registries keep them after those
/// of `parent`.
fn registers(json: &[u8], parent: Registers) -> Registers {
    let mut all = parent;
    let calls = json_decode(json).unwrap();
    for (_, call) in calls.as_array().unwrap() {
        let call = call.as_array().unwrap();
        let text = |at: usize| String::from_utf8(call[at].1.to_php_string()).unwrap();
        let (registry, name, args) = (text(0), text(1), call[2].1.clone());
        if registry == "register_block_style" {
            let styled = args.get_str("name").cloned();
            let mut args = args;
            if args.get_str("label").is_none() {
                wp_array_set(&mut args, &["label"], styled.clone().unwrap());
            }
            let mut held = all.block_styles.iter_mut();
            let held = held
                .find(|(block, style)| *block == name && style.get_str("name") == styled.as_ref());
            match held {
                Some((_, style)) => *style = args,
                None => all.block_styles.push((name, args)),
            }
        }
    }
    all
}

/// `$_wp_theme_features` of Twenty Twenty-One, as PHP has them.
fn twenty_one() -> Vec<(String, Value)> {
    let rows = include_str!("../../../hyscribe-http/tests/golden/package-supports.tsv").lines();
    let rows = rows.map(|row| row.split_once('\t').unwrap());
    let rows = rows.filter(|(name, _)| *name != "style.css");
    rows.map(|(name, value)| {
        let value = unserialize(&hyscribe_testkit::unhex(value)).unwrap();
        (name.to_string(), value)
    })
    .collect()
}

/// The stylesheet the block style `handled` of `hs-parts` names, as the
/// theme registers it, and the editors enqueue it.
pub(super) fn enqueue_block_styles(site: &super::Role, assets: &mut crate::assets::Assets) {
    if site.theme_slug().starts_with("hs-parts") {
        let src = "/wp-content/themes/hs-parts/quote.css";
        assets.register_style("hs-parts-quote", src, "1.0");
        assets.enqueue_style("hs-parts-quote");
    }
}

/// The calls of a `supports.json` as `$_wp_theme_features` keeps them, a
/// repeated `html5` adding its types to the first's.
fn supports(json: &[u8]) -> Vec<(String, Value)> {
    let calls = json_decode(json).unwrap();
    let mut features: Vec<(String, Value)> = Vec::new();
    for (_, call) in calls.as_array().unwrap() {
        let call = call.as_array().unwrap();
        let args = call.iter().skip(1).map(|(_, arg)| arg.clone());
        let args: Vec<(Key, Value)> = (0..).map(Key::Int).zip(args).collect();
        let feature = String::from_utf8(call[0].1.to_php_string()).unwrap();
        let value = if args.is_empty() {
            Value::Bool(true)
        } else {
            Value::Array(args)
        };
        match features.iter_mut().find(|(known, _)| *known == feature) {
            Some((_, Value::Array(kept))) => {
                let (Value::Array(types), Some(Value::Array(more))) =
                    (&mut kept[0].1, value.get(&Key::Int(0)))
                else {
                    panic!("{feature} is repeated without types");
                };
                let more = more.iter().map(|(_, kind)| kind.clone());
                let next = types.len() as i64;
                types.extend((next..).map(Key::Int).zip(more));
            }
            _ => features.push((feature, value)),
        }
    }
    features
}

/// `add_editor_style( 'editor.css' )` of `hs-plain`.
pub(super) fn editor_style() -> (Vec<u8>, String) {
    let at = "http://127.0.0.1:8081/wp-content/themes/hs-plain/editor.css";
    (file!("hs-plain/editor.css").to_vec(), at.into())
}

fn built(slug: &str) -> Theme {
    let json = file!("hs-json/theme.json").as_slice();
    let added = |name: &str| (name.to_string(), Value::Bool(true));
    // Core's own come first, as `$_wp_theme_features` lists them.
    let mut features = vec![added("core-block-patterns"), added("widgets-block-editor")];
    let (style, files) = match slug {
        "hs-plain" => {
            features.extend(supports(file!("hs-plain/supports.json")));
            features.extend([added("editor-style"), added("menus")]);
            (file!("hs-plain/style.css").as_slice(), (None, None))
        }
        "hs-json" => {
            features.push(added("block-templates"));
            features.extend(supports(file!("hs-json/supports.json")));
            (file!("hs-json/style.css").as_slice(), (Some(json), None))
        }
        "hs-widgets" => {
            features.push(added("widgets"));
            (file!("hs-widgets/style.css").as_slice(), (None, None))
        }
        "twentytwentyone" => {
            features = twenty_one();
            (&b""[..], (None, None))
        }
        "hs-parts" | "hs-parts-child" => {
            let child = slug == "hs-parts-child";
            features = vec![added("block-template-parts")];
            features.extend(child.then(|| added("block-templates")));
            let json = registering!("hs-parts-child/theme.json").as_slice();
            (&b""[..], (child.then_some(json), None))
        }
        _ => {
            features.extend([added("block-templates"), added("align-wide")]);
            features.extend(supports(file!("hs-json/supports.json")));
            let files = (None, Some(json));
            (file!("hs-json-child/style.css").as_slice(), files)
        }
    };
    let support = |feature: &str| {
        let found = features.iter().find(|(name, _)| name == feature);
        found.map_or(Value::Bool(false), |(_, value)| value.clone())
    };
    let global = classic_global_styles(files, None, &support);
    let formats = features.iter().any(|(name, _)| name == "post-formats");
    let template = |file: &str, name: &str, types: &[&str]| {
        let types = types.iter().map(|name| name.to_string());
        (file.to_string(), name.to_string(), types.collect())
    };
    let templates = vec![
        template("page-plain.php", "Plain page", &["page"]),
        template("page-wide.php", "Wide page", &["page", "post"]),
    ];
    let own = registering!("hs-parts/registers.json");
    packaged(Package {
        slug: slug.into(),
        template: slug.trim_end_matches("-child").into(),
        style: String::from_utf8(style.to_vec()).unwrap(),
        global: global.into(),
        features,
        formats: if formats {
            vec!["aside", "quote", "gallery"]
        } else {
            Vec::new()
        },
        templates: if slug == "hs-plain" {
            templates
        } else {
            Vec::new()
        },
        variations: Box::new(Default::default),
        parts: Box::new(parts(slug)),
        registers: match slug {
            "hs-parts" => registers(own, Registers::default()),
            "hs-parts-child" => {
                let child = registering!("hs-parts-child/registers.json");
                registers(child, registers(own, Registers::default()))
            }
            _ => Registers::default(),
        },
    })
}

/// The files of the `parts` folder of `slug` and of its parent.
fn parts(slug: &str) -> fn() -> Files {
    match slug {
        "hs-parts" => || (own_parts(), Vec::new()),
        "hs-parts-child" => || {
            let footer = registering!("hs-parts-child/parts/footer.html").to_vec();
            let note = registering!("hs-parts-child/parts/note.html").to_vec();
            let own = vec![("footer".into(), footer), ("note".into(), note)];
            (own, own_parts())
        },
        _ => Default::default,
    }
}

/// The files of a theme and those of its parent.
type Files = (Vec<(String, Vec<u8>)>, Vec<(String, Vec<u8>)>);

fn own_parts() -> Vec<(String, Vec<u8>)> {
    let header = registering!("hs-parts/parts/header.html").to_vec();
    let note = registering!("hs-parts/parts/note.html").to_vec();
    vec![("header".into(), header), ("note".into(), note)]
}

/// The fixture `slug`, built once.
pub(super) fn theme(slug: &str) -> &'static Theme {
    static THEMES: [OnceLock<Theme>; 7] = [const { OnceLock::new() }; 7];
    let at = [
        "hs-plain",
        "hs-json",
        "hs-json-child",
        "hs-widgets",
        "hs-parts",
        "hs-parts-child",
        "twentytwentyone",
    ];
    let at = at.iter().position(|known| *known == slug).unwrap();
    THEMES[at].get_or_init(|| built(slug))
}
