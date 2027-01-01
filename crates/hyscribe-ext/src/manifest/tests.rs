// SPDX-License-Identifier: AGPL-3.0-or-later

use super::toml::{Item, parse};
use super::*;
use crate::tests::grants;

const GUEST: &str = include_str!("../../guest/hyscribe.ext.toml");
const ADDON: &str = include_str!("../../guest/addon/hyscribe.ext.toml");
const THEME: &str = include_str!("../../guest/theme/hyscribe.ext.toml");

/// The smallest plugin manifest, with `extra` after its `[extension]`.
fn plugin(extra: &str) -> String {
    format!(
        "[extension]\nkind = \"plugin\"\nid = \"demo\"\nversion = \"1.0\"\nsdk = \"0.1\"\n\
         replaces = \"demo/demo.php\"\nlicense = \"GPL-2.0-or-later\"\nname = \"Demo\"\n{extra}"
    )
}

fn refused(text: &str) -> String {
    Manifest::parse(text.as_bytes()).expect_err(text)
}

#[test]
fn reads_the_test_extensions_manifest() {
    let manifest = Manifest::parse(GUEST.as_bytes()).unwrap();
    assert_eq!(manifest.kind, Kind::Plugin);
    assert_eq!(manifest.id, "hyscribe-test");
    assert_eq!(manifest.version, "0.1.0");
    assert_eq!(manifest.sdk, "0.10");
    let store = ["ext/store".to_string()];
    assert_eq!(manifest.grants.own_nonce, store.into());
    assert_eq!(manifest.grants.nonce_action.as_deref(), Some("ext_store"));
    assert_eq!(
        manifest.grants.guest_nonces,
        ["ext_guest".to_string()].into()
    );
    assert!(manifest.grants.salt_hmac);
    assert_eq!(
        manifest.replaces.as_deref(),
        Some("hyscribe-test/hyscribe-test.php")
    );
    assert_eq!(manifest.replaces_versions.as_deref(), Some(">=0.1"));
    assert_eq!(manifest.compatibility.as_deref(), Some("full"));
    assert_eq!(manifest.license, "Apache-2.0 OR MIT");
    assert_eq!(manifest.name, "HyScribe Test");
    assert_eq!(manifest.author, "HyScribe");
    assert_eq!(manifest.author_uri, "https://hyscribe.com/");
    assert_eq!(
        manifest.plugin_uri,
        "https://hyscribe.com/plugins/hyscribe-test/"
    );
    assert!(manifest.description.starts_with("Drives every call"));
    assert_eq!(manifest.grants, grants());
    assert_eq!(manifest.limits, Limits::default());
}

#[test]
fn reads_the_test_add_ons_manifest() {
    let manifest = Manifest::parse(ADDON.as_bytes()).unwrap();
    assert_eq!(manifest.kind, Kind::Plugin);
    assert_eq!(manifest.id, "hyscribe-test-addon");
    assert_eq!(manifest.grants, crate::tests::addon_grants());
}

#[test]
fn the_smallest_manifest_grants_nothing() {
    let manifest = Manifest::parse(plugin("").as_bytes()).unwrap();
    let own = Grants {
        plugin_file: Some("demo/demo.php".into()),
        ..Grants::default()
    };
    assert_eq!(manifest.grants, own);
    assert_eq!(manifest.description, "");
    assert_eq!(manifest.replaces_versions, None);
    assert_eq!(manifest.compatibility, None);
}

#[test]
fn limits_and_a_theme() {
    let asked = plugin("[limits]\ncall_ms = 200\nmemory_mib = +32\n");
    let manifest = Manifest::parse(asked.as_bytes()).unwrap();
    assert_eq!(
        manifest.limits,
        Limits::asked(&[("call_ms", 200), ("memory_mib", 32)]).unwrap()
    );
    let theme =
        "[extension]\nkind = 'theme'\nid = 't'\nversion = '1'\nsdk = '0.3'\nlicense = 'MIT'\n";
    let read = Manifest::parse(theme.as_bytes()).unwrap();
    assert_eq!((read.kind, read.name.as_str()), (Kind::Theme, ""));
    assert_eq!(Manifest::parse(THEME.as_bytes()).unwrap().kind, Kind::Theme);
    assert!(refused(&format!("{theme}replaces = 't/t.php'\n")).contains("a theme replaces no"));
    for shown in ["name", "description", "author", "author_uri", "plugin_uri"] {
        let named = format!("{theme}{shown} = 'T'\n");
        assert_eq!(
            refused(&named),
            "a theme's name and headers are read from its public/style.css"
        );
    }
    for sdk in ["0.1", "0.2"] {
        let older = theme.replace("0.3", sdk);
        assert_eq!(refused(&older), "a theme is built against SDK 0.3 or later");
    }
    assert!(refused(&format!("{theme}name = 1\n")).contains("name must be a string"));
    // A theme has no activate, upgrade or uninstall to make or drop a
    // table, so it owns none; it may still read or write another's.
    let later = theme.replace("0.3", "0.8");
    let owning = format!("{later}[database]\nown = ['t_log']\n");
    assert_eq!(
        refused(&owning),
        "a theme owns no table: it has no activate, upgrade or uninstall to make or drop one"
    );
    let reading = format!("{later}[database]\nread = ['posts']\nwrite = ['t_log']\n");
    assert!(Manifest::parse(reading.as_bytes()).is_ok());
}

#[test]
fn refuses_what_the_format_does_not_allow() {
    let cases: &[(&str, &str)] = &[
        ("[extension]\n", "kind must be plugin or theme"),
        (
            "[extension]\nkind = 'other'\n",
            "kind must be plugin or theme",
        ),
        (
            "[extension]\nkind = 1\n",
            "[extension] kind must be a string",
        ),
        (
            "[extension]\nkind = 'plugin'\nid = 'Demo'\n",
            "id must be a slug",
        ),
        (
            "[extension]\nkind = 'plugin'\nid = 'nul'\n",
            "id must be a slug",
        ),
        ("[extension]\nkind = 'plugin'\n", "id must be a slug"),
        (
            "[extension]\nkind = 'plugin'\nid = 'd'\n",
            "version must be given",
        ),
        (
            "[extension]\nkind = 'plugin'\nid = 'd'\nversion = 'a b'\n",
            "version must be a valid",
        ),
        (
            "[extension]\nkind = 'plugin'\nid = 'd'\nversion = '1'\nsdk = '0.11'\n",
            "sdk must be one of the versions this HyScribe links: 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 0.10",
        ),
    ];
    for (text, why) in cases {
        assert!(refused(text).contains(why), "{text}: {}", refused(text));
    }
    let more: &[(&str, &str)] = &[
        (
            "compatibility = 'some'\n",
            "compatibility must be a valid value",
        ),
        (
            "replaces_versions = '>=1\t'\n",
            "replaces_versions must be a valid value",
        ),
        ("name2 = 'x'\n", "[extension] has no key name2"),
        ("[other]\n", "has no table [other]"),
        (
            "[hooks]\nactions = 'init'\n",
            "actions must be a list of names",
        ),
        (
            "[hooks]\nactions = ['in it']\n",
            "actions must be a list of names",
        ),
        (
            "[hooks]\nactions = ['']\n",
            "actions must be a list of names",
        ),
        (
            "[hooks]\nactions = ['map_meta_cap']\n",
            "map_meta_cap is a sensitive hook",
        ),
        (
            "[hooks]\nfilters = ['rest_pre_dispatch']\n",
            "rest_pre_dispatch is a sensitive hook",
        ),
        (
            "[hooks]\nfilters = ['the_content', 'rest_pre_insert_page']\n",
            "rest_pre_insert_page is a sensitive hook",
        ),
        ("[hooks]\nonly = []\n", "[hooks] has no key only"),
        (
            "[capabilities]\nmail = 'yes'\n",
            "mail must be true or false",
        ),
        (
            "[capabilities]\nfilesystem = ['../x']\n",
            "filesystem ../x is not a folder",
        ),
        ("[constants]\nwrite = []\n", "[constants] has no key write"),
        ("[widgets]\nother = []\n", "[widgets] has no key other"),
        ("[templates]\nother = []\n", "[templates] has no key other"),
        (
            "[widgets]\nregisters = ['Bad Name']\n",
            "[widgets] registers must be a list of names without spaces",
        ),
        (
            "[capabilities]\nhash_schemes = ['wpcf7_submission', 'nonce']\n",
            "nonce is WordPress's own scheme: [capabilities] hash_schemes names its own",
        ),
        (
            "[capabilities]\nhash_schemes = ['a b']\n",
            "[capabilities] hash_schemes must be a list of names without spaces",
        ),
        (
            "[capabilities]\noptions = ['woo*']\n",
            "option prefix woo* is under 4 bytes",
        ),
        (
            "[capabilities]\noptions = ['woocommerce_*', 'blog_*']\n",
            "option prefix blog_* is under 4 bytes, has a * inside, or reaches an option of WordPress's or HyScribe's own",
        ),
        (
            "[capabilities]\noptions = ['wp_x_*']\n",
            "option prefix wp_x_* is under 4 bytes",
        ),
        (
            "[capabilities]\noptions = ['a*b']\n",
            "option a*b: a * ends a prefix",
        ),
        (
            "[capabilities]\ndb_tables = []\n",
            "[capabilities] has no key db_tables",
        ),
        ("[meta]\nkeys = ['*']\n", "a meta grant names its keys"),
        ("[meta]\nread = ['*']\n", "a meta grant names its keys"),
        ("[users]\nmeta = ['*']\n", "a meta grant names its keys"),
        (
            "[users]\nmeta = ['wpseo_title', 'session_tokens']\n",
            "session_tokens is user meta no extension reads",
        ),
        (
            "[transients]\nnames = ['*']\n",
            "a transient grant names its transients",
        ),
        (
            "[transients]\nsite = ['*']\n",
            "a transient grant names its transients",
        ),
        ("[transients]\nkeys = []\n", "[transients] has no key keys"),
        (
            "[roles]\nnames = ['ext', 'subscriber']\n",
            "subscriber is WordPress's own role: [roles] names its own",
        ),
        (
            "[roles]\nnames = ['Administrator']\n",
            "Administrator is WordPress's own role",
        ),
        (
            "[roles]\nnames = ['ext', 'manage_options']\n",
            "manage_options is WordPress's own capability, which its role's users would hold",
        ),
        (
            "[roles]\nnames = ['Level_10']\n",
            "Level_10 is WordPress's own capability, which its role's users would hold",
        ),
        (
            "[roles]\neditable = 'yes'\n",
            "[roles] editable must be true or false",
        ),
        ("[roles]\ncaps = []\n", "[roles] has no key caps"),
        ("[http]\nurls = []\n", "[http] has no key urls"),
        (
            "[request]\nclient = 1\n",
            "[request] client must be true or false",
        ),
        ("[request]\nserver = true\n", "[request] has no key server"),
        (
            "[users]\nprofiles = 'yes'\n",
            "[users] profiles must be true or false",
        ),
        ("[users]\nemails = true\n", "[users] has no key emails"),
        (
            "[limits]\ncall_ms = '200'\n",
            "[limits] call_ms must be an integer",
        ),
        (
            "[limits]\ncall_ms = 900\n",
            "call_ms must be from 50 to 500",
        ),
        ("[limits]\nwall_ms = 900\n", "[limits] has no key wall_ms"),
    ];
    for (extra, why) in more {
        let text = plugin(extra);
        assert!(refused(&text).contains(why), "{extra}: {}", refused(&text));
    }
    let description = format!("description = '{}'\n", "x".repeat(1_001));
    assert!(refused(&plugin(&description)).contains("description must be a valid value"));
    assert!(refused(&plugin("author = 'a\\u0007'\n").replace('\'', "\"")).contains("author"));
    assert!(refused(&"#".repeat(65 << 10)).contains("larger than"));
    assert!(refused("a = 1\n").contains("line 1: a is outside a table"));
    let largest = format!("{}{}", plugin(""), "#".repeat(65_536 - plugin("").len()));
    assert_eq!(largest.len(), 65_536);
    assert!(Manifest::parse(largest.as_bytes()).is_ok());
    assert!(
        Manifest::parse(b"[extension]\nid = '\xff'\n")
            .unwrap_err()
            .contains("not UTF-8")
    );
}

#[test]
fn a_plugin_replaces_a_plugin_file() {
    let without = plugin("").replace("replaces = \"demo/demo.php\"\n", "");
    for text in [
        without.clone(),
        plugin("").replace("demo/demo.php", "demo/demo.inc"),
        plugin("").replace("demo/demo.php", "demo/sub/demo.php"),
        plugin("").replace("demo/demo.php", "demo-demo.php"),
        plugin("").replace("demo/demo.php", "demo/.php"),
        plugin("").replace("demo/demo.php", "/demo.php"),
        plugin("").replace("demo/demo.php", "../demo/demo.php"),
        plugin("").replace("demo/demo.php", "Other/demo.php"),
        plugin("").replace("demo/demo.php", "other/Demo.php"),
        plugin("").replace("demo/demo.php", "other\\\\demo.php"),
    ] {
        assert!(
            refused(&text).contains("replaces must be a plugin file <folder>/<file>.php"),
            "{text}"
        );
    }
    // A renamed port keeps the original plugin's file (owner, 2026-12-06).
    let renamed = plugin("").replace("demo/demo.php", "contact-form-7/wp-contact-form-7.php");
    let manifest = Manifest::parse(renamed.as_bytes()).unwrap();
    let file = Some("contact-form-7/wp-contact-form-7.php");
    assert_eq!(manifest.replaces.as_deref(), file);
    assert_eq!(manifest.grants.plugin_file.as_deref(), file);
    // HyScribe's own folders are its own extensions' only.
    for folder in ["hyscribe", "hyscribe-test", "hyscribe_x"] {
        let text = plugin("").replace("demo/demo.php", &format!("{folder}/demo.php"));
        assert_eq!(
            refused(&text),
            format!(
                "[extension] replaces names {folder}/, a folder of HyScribe's own: only the extension {folder} may"
            )
        );
    }
    let own = plugin("")
        .replace("id = \"demo\"", "id = \"hyscribe-demo\"")
        .replace("demo/demo.php", "hyscribe-demo/demo.php");
    assert!(Manifest::parse(own.as_bytes()).is_ok());
    let other = plugin("").replace("demo/demo.php", "hyscrib/demo.php");
    assert!(Manifest::parse(other.as_bytes()).is_ok());
    for license in ["GPL-2.0-only", "GPL-2.0"] {
        let text = plugin("").replace("GPL-2.0-or-later", license);
        assert!(refused(&text).contains("ADR 0004"), "{license}");
    }
}

#[test]
fn reads_the_toml_subset() {
    let text = "# a comment\r\n\n[a] # here too\nb = \"x\\\"\\\\\\b\\t\\n\\f\\r\\u00e9\\U0001F600\"\nc = 'lit\\eral'\n\
                d = -12\ne = 0\nf = true\ng = false\nh = [\n  'one', # first\n  \"two\",\n]\ni = []\nj = ['k']\n\
                [l]\nm = \"tab\there\"";
    let tables = parse(text).unwrap();
    let a = &tables[0];
    assert_eq!(a.0, "a");
    assert_eq!(
        a.1,
        vec![
            (
                "b".into(),
                Item::Text("x\"\\\u{8}\t\n\u{c}\r\u{e9}\u{1F600}".into())
            ),
            ("c".into(), Item::Text("lit\\eral".into())),
            ("d".into(), Item::Int(-12)),
            ("e".into(), Item::Int(0)),
            ("f".into(), Item::Bool(true)),
            ("g".into(), Item::Bool(false)),
            ("h".into(), Item::List(vec!["one".into(), "two".into()])),
            ("i".into(), Item::List(vec![])),
            ("j".into(), Item::List(vec!["k".into()])),
        ]
    );
    assert_eq!(
        tables[1],
        (
            "l".into(),
            vec![("m".into(), Item::Text("tab\there".into()))]
        )
    );
    assert_eq!(parse(""), Ok(vec![]));
}

#[test]
fn refuses_the_rest_of_toml() {
    let cases = [
        ("a = 1\n", "line 1: a is outside a table"),
        ("[a]\n[a]\n", "line 2: [a] is named twice"),
        ("[a]\nb = 1\nb = 2\n", "line 3: [a] b is named twice"),
        ("[a.b]\n", "expected ]"),
        ("[[a]]\n", "expected a bare key"),
        ("[a]\nb.c = 1\n", "expected ="),
        ("[a]\nb = 1.5\n", "unexpected text after the value"),
        ("[a]\nb = 1979-05-27\n", "unexpected text after the value"),
        ("[a]\nb = 007\n", "expected a value"),
        ("[a]\nb = +\n", "expected a value"),
        ("[a]\nb = 99999999999999999999\n", "expected a value"),
        ("[a]\nb = trueish\n", "unexpected text after the value"),
        ("[a]\nb = yes\n", "expected a value"),
        ("[a]\nb = tru\n", "expected a value"),
        ("[a]\n= 1\n", "line 2: expected a bare key"),
        ("[a]\nb = { c = 1 }\n", "expected a value"),
        (
            "[a]\nb = \"\"\"x\"\"\"\n",
            "unexpected text after the value",
        ),
        ("[a]\nb = \"open\n", "a control character in a string"),
        ("[a]\nb = \"open", "unterminated string"),
        ("[a]\nb = \"\\", "unterminated string"),
        ("[a]\nb = \"\\q\"\n", "an unknown escape"),
        (
            "[a]\nb = \"\\uD800\"\n",
            "an escape that is not a character",
        ),
        ("[a]\nb = \"\\u00\"\n", "an escape that is not a character"),
        (
            "[a]\nb = \"\\u00g0\"\n",
            "an escape that is not a character",
        ),
        ("[a]\nb = [1]\n", "expected a string"),
        ("[a]\nb = ['x' 'y']\n", "expected , or ] in the array"),
        ("[a]\nb = ['x',", "expected a string"),
        ("[a]\nb = 1 c\n", "unexpected text after the value"),
        ("[a]\nb = 1\rc\n", "unexpected text after the value"),
    ];
    for (text, why) in cases {
        let error = parse(text).expect_err(text);
        assert!(error.contains(why), "{text:?}: {error}");
    }
}

/// A Unicode escape cut short by the end of the text is no character.
#[test]
fn a_short_escape_at_the_end() {
    let error = parse("[a]\nb = \"\\u00").unwrap_err();
    assert!(
        error.contains("an escape that is not a character"),
        "{error}"
    );
}

/// `[database]` (SDK 0.7): its lists and flag, checked as `Tables` checks
/// them, and only for SDK 0.7 or later.
#[test]
fn database_tables_from_sdk_0_7() {
    let tables = "[database]\nown = ['log', 'log_meta']\nread = ['posts']\nwrite = ['shared']\npersonal = true\n";
    let text = plugin(tables).replace("sdk = \"0.1\"", "sdk = \"0.7\"");
    let manifest = Manifest::parse(text.as_bytes()).unwrap();
    let database = &manifest.grants.database;
    assert_eq!(database.own, ["log", "log_meta"].map(String::from).into());
    assert_eq!(database.read, ["posts"].map(String::from).into());
    assert_eq!(database.write, ["shared"].map(String::from).into());
    assert!(database.personal);
    assert_eq!(
        refused(&plugin(tables)),
        "[database] needs SDK 0.7 or later"
    );
    let sdk = |text: &str| text.replace("sdk = \"0.1\"", "sdk = \"0.7\"");
    let more = [
        ("[database]\nown = ['users']\n", "users is WordPress's"),
        (
            "[database]\npersonal = 'yes'\n",
            "[database] personal must be true or false",
        ),
        ("[database]\ntables = []\n", "[database] has no key tables"),
    ];
    for (extra, why) in more {
        let text = sdk(&plugin(extra));
        assert!(refused(&text).contains(why), "{extra}: {}", refused(&text));
    }
    let alter = plugin("[database]\nown = ['log']\nalter = true\n");
    assert_eq!(
        refused(&sdk(&alter)),
        "[database] alter needs SDK 0.10 or later"
    );
    let alter = alter.replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert!(
        Manifest::parse(alter.as_bytes())
            .unwrap()
            .grants
            .database
            .alter
    );
    assert!(since("0.7", "0.7") && since("0.7", "0.1") && !since("0.6", "0.7"));
}

/// A transient grant keeps an options prefix's bounds since SDK 0.10; the
/// manifest of an earlier one still loads, its calls to core's transients
/// refused by the host whatever it names.
#[test]
fn transient_grants_are_bounded_since_sdk_0_10() {
    let at = |sdk: &str, entries: &str| {
        let text = plugin(&format!("[transients]\n{entries}\n"));
        text.replace("sdk = \"0.1\"", &format!("sdk = \"{sdk}\""))
    };
    for entries in [
        "names = ['abc*']",
        "names = ['doing_cron']",
        "site = ['update_*']",
        "names = ['ext_cache', 'feed_x']",
        "site = ['ext_site*', 'wp_x']",
    ] {
        let why = refused(&at("0.10", entries));
        assert!(why.starts_with("transient "), "{entries}: {why}");
        let older = Manifest::parse(at("0.9", entries).as_bytes());
        assert!(older.is_ok(), "{entries}: {:?}", older.as_ref().err());
    }
    let kept = at(
        "0.10",
        "names = ['ext_cache', 'ext_tmp_*']\nsite = ['ext_site*']",
    );
    assert!(Manifest::parse(kept.as_bytes()).is_ok());
}

/// A private comment type is a bare name of its own: lower case letters,
/// digits and `_`, 20 bytes at most, and none of WordPress's; a theme keeps
/// none.
#[test]
fn private_comment_types_are_names_of_their_own() {
    let own = |names: &str| {
        let text = plugin(&format!("[comments]\nprivate_types = [{names}]\n"));
        text.replace("sdk = \"0.1\"", "sdk = \"0.9\"")
    };
    let manifest = Manifest::parse(own("'order_note', 'webhook_delivery'").as_bytes()).unwrap();
    let kept: Vec<_> = manifest.private_types.iter().collect();
    assert_eq!(kept, ["order_note", "webhook_delivery"]);
    let refusal = |names: &str| refused(&own(names));
    for bad in [
        "'Order'",
        "'order-note'",
        "'a_name_over_twenty_by'",
        "'x%'",
        "'comment'",
        "'review'",
        "'pingback'",
        "'trackback'",
        "'note'",
        "'reaction'",
    ] {
        assert!(
            refusal(bad).contains("is not a comment type of its own"),
            "{bad}: {}",
            refusal(bad)
        );
    }
    let theme = "[extension]\nkind = 'theme'\nid = 't'\nversion = '1'\nsdk = '0.9'\nlicense = 'MIT'\n\
                 [comments]\nprivate_types = ['order_note']\n";
    assert_eq!(refused(theme), "a theme keeps no comment type private");
}

/// `[request] cookies`, `[options] read`, `[constants] read` and `[uploads]`
/// are of SDK 0.8 or later, the cookies it sets and `[headers]` of 0.9 or
/// later.
#[test]
fn the_basics_and_headers_need_their_sdk() {
    let sdk = |text: &str, version: &str| text.replace("sdk = \"0.1\"", version);
    for (extra, what, (before, since)) in [
        (
            "[request]\ncookies = ['a_cookie']\n",
            "[request] cookies",
            ("0.7", "0.8"),
        ),
        (
            "[options]\nread = ['blogname']\n",
            "[options] read",
            ("0.7", "0.8"),
        ),
        (
            "[constants]\nread = ['WC_REMOVE_ALL_DATA']\n",
            "[constants] read",
            ("0.7", "0.8"),
        ),
        (
            "[uploads]\nfiles = ['a.png']\n",
            "[uploads]",
            ("0.7", "0.8"),
        ),
        (
            "[uploads]\nfolders = ['logs']\n",
            "[uploads]",
            ("0.7", "0.8"),
        ),
        (
            "[database]\nindexes = ['posts.a(ID)']\n",
            "[database] indexes",
            ("0.7", "0.8"),
        ),
        (
            "[capabilities]\nimage_sizes = ['shop_thumb']\n",
            "[capabilities] image_sizes",
            ("0.7", "0.8"),
        ),
        (
            "[widgets]\nregisters = ['woocommerce_widget']\n",
            "[widgets] registers",
            ("0.8", "0.9"),
        ),
        (
            "[templates]\nown = ['templates/shop.php']\n",
            "[templates] own",
            ("0.8", "0.9"),
        ),
        (
            "[templates]\ntheme_part = true\n",
            "[templates] theme_part",
            ("0.8", "0.9"),
        ),
        (
            "[capabilities]\noptions = ['shop_page']\n[templates]\npages = ['shop_page']\n",
            "[templates] pages",
            ("0.8", "0.9"),
        ),
        (
            "[capabilities]\nimages = true\n",
            "[capabilities] images",
            ("0.8", "0.9"),
        ),
        (
            "[headers]\nread = ['Nonce']\n",
            "[headers] read",
            ("0.8", "0.9"),
        ),
        (
            "[headers]\nsend = ['Nonce']\n",
            "[headers] send",
            ("0.8", "0.9"),
        ),
        (
            "[headers]\nrange = true\n",
            "[headers] range",
            ("0.9", "0.10"),
        ),
        (
            "[headers]\nsend = ['Referrer-Policy']\n",
            "Referrer-Policy under [headers] send",
            ("0.9", "0.10"),
        ),
        (
            "[capabilities]\nblock_templates = ['single-product']\n",
            "[capabilities] block_templates",
            ("0.8", "0.9"),
        ),
        (
            "[capabilities]\nblock_template_parts = ['mini-cart']\n",
            "[capabilities] block_template_parts",
            ("0.8", "0.9"),
        ),
        (
            "[comments]\nprivate_types = ['order_note']\n",
            "[comments] private_types",
            ("0.8", "0.9"),
        ),
        (
            "[admin]\ndashboard_widgets = ['shop_status']\n",
            "[admin] dashboard_widgets",
            ("0.8", "0.9"),
        ),
        (
            "[admin]\nbar_nodes = ['view-store']\n",
            "[admin] bar_nodes",
            ("0.8", "0.9"),
        ),
        (
            "[admin]\ncore_settings = ['permalink']\n",
            "[admin] core_settings",
            ("0.8", "0.9"),
        ),
        (
            "[admin]\nhidden_items = ['tools.php/import.php']\n",
            "[admin] hidden_items",
            ("0.9", "0.10"),
        ),
        (
            "[users]\ncapabilities = true\n",
            "[users] capabilities",
            ("0.8", "0.9"),
        ),
        (
            "[request]\nset_cookies = ['cart']\n",
            "[request] set_cookies",
            ("0.8", "0.9"),
        ),
        (
            "[request]\nset_cookies = ['cart']\nscript_cookies = ['cart']\n",
            "[request] set_cookies",
            ("0.8", "0.9"),
        ),
        (
            "[capabilities]\npost_writes = ['rest']\n",
            "[capabilities] post_writes",
            ("0.8", "0.9"),
        ),
        (
            "[comments]\ntypes = ['review']\n",
            "[comments] types",
            ("0.8", "0.9"),
        ),
        (
            "[users]\nwrite = ['nickname']\n",
            "[users] write",
            ("0.8", "0.9"),
        ),
        (
            "[users]\nlogin_write = true\n",
            "[users] login_write",
            ("0.8", "0.9"),
        ),
        (
            "[rest]\nnamespaces = ['x/v1']\nown_nonce = ['x/v1']\nnonce_action = 'x'\n",
            "[rest] own_nonce",
            ("0.8", "0.9"),
        ),
        (
            "[capabilities]\nguest_nonces = ['ext_guest']\n",
            "[capabilities] guest_nonces",
            ("0.8", "0.9"),
        ),
        (
            "[capabilities]\nrender_blocks = true\n",
            "[capabilities] render_blocks",
            ("0.9", "0.10"),
        ),
        (
            "[capabilities]\nsalt_hmac = true\n",
            "[capabilities] salt_hmac",
            ("0.8", "0.9"),
        ),
        (
            "[roles]\neditable = true\n",
            "[roles] editable",
            ("0.8", "0.9"),
        ),
        (
            "[users]\nqueries = true\n",
            "[users] queries",
            ("0.8", "0.9"),
        ),
        (
            "[users]\ncreate = ['subscriber']\n",
            "[users] create",
            ("0.8", "0.9"),
        ),
        (
            "[users]\nown = ['first_name']\n",
            "[users] own",
            ("0.8", "0.9"),
        ),
        (
            "[users]\ncustomers = ['subscriber']\n",
            "[users] customers",
            ("0.9", "0.10"),
        ),
        (
            "[users]\ndelete_customers = ['subscriber']\n",
            "[users] delete_customers",
            ("0.9", "0.10"),
        ),
        (
            "[users]\nsign_in = true\n",
            "[users] sign_in",
            ("0.8", "0.9"),
        ),
        (
            "[users]\nsessions = true\n",
            "[users] sessions",
            ("0.8", "0.9"),
        ),
        (
            "[users]\nlog_out = true\n",
            "[users] log_out",
            ("0.8", "0.9"),
        ),
    ] {
        let old = sdk(&plugin(extra), &format!("sdk = \"{before}\""));
        assert_eq!(refused(&old), format!("{what} needs SDK {since} or later"));
        let new = sdk(&plugin(extra), &format!("sdk = \"{since}\""));
        assert!(Manifest::parse(new.as_bytes()).is_ok(), "{what}");
    }
    let template = plugin("[templates]\nown = ['../shop.php']\n");
    assert_eq!(
        refused(&sdk(&template, "sdk = \"0.9\"")),
        "[templates] own ../shop.php is not a PHP file inside the package"
    );
    let pages = plugin("[templates]\npages = ['shop_page']\n");
    assert_eq!(
        refused(&sdk(&pages, "sdk = \"0.9\"")),
        "[templates] pages shop_page is not an option of its own: name it in [capabilities] options"
    );
    let own = plugin("[request]\ncookies = ['wordpress_logged_in_x']\n");
    let own = sdk(&own, "sdk = \"0.8\"");
    assert_eq!(
        refused(&own),
        "wordpress_logged_in_x is WordPress's own cookie: no extension reads it"
    );
    let secrets = [
        (
            "'WC_REMOVE_ALL_DATA', 'AUTH_KEY'",
            "AUTH_KEY is a secret: no extension reads it",
        ),
        (
            "'DB_PASSWORD'",
            "DB_PASSWORD is a secret: no extension reads it",
        ),
        (
            "'wc_lower'",
            "[constants] read wc_lower is not a constant's name",
        ),
    ];
    let outside = ["'../a.png'", "'.htaccess'", "'logs/.x'", "'/a'"];
    for path in outside {
        let named = sdk(
            &plugin(&format!("[uploads]\nfiles = [{path}]\n")),
            "sdk = \"0.8\"",
        );
        let path = path.trim_matches('\'');
        let why = format!("[uploads] {path} is not a path within the uploads folder");
        assert_eq!(refused(&named), why);
    }
    for (names, why) in secrets {
        let named = sdk(
            &plugin(&format!("[constants]\nread = [{names}]\n")),
            "sdk = \"0.8\"",
        );
        assert_eq!(refused(&named), why);
    }
}

/// `[extension] requires` (SDK 0.9, ADR 0032) names items the manifest
/// asks for, and nothing else.
#[test]
fn requires_names_what_it_asks_for_from_sdk_0_9() {
    let asks = "[capabilities]\noptions = ['demo']\nmail = true\n[hooks]\nactions = ['init']\n";
    let sdk = |text: &str, version: &str| text.replace("sdk = \"0.1\"", version);
    let with = |requires: &str| {
        sdk(
            &plugin(&format!("requires = {requires}\n{asks}")),
            "sdk = \"0.9\"",
        )
    };
    let manifest =
        Manifest::parse(with("['capabilities.options:demo', 'hooks']").as_bytes()).unwrap();
    let required: BTreeSet<String> = ["capabilities.options:demo", "hooks"]
        .map(String::from)
        .into();
    assert_eq!(manifest.requires, required);
    assert!(
        Manifest::parse(plugin(asks).as_bytes())
            .unwrap()
            .requires
            .is_empty()
    );
    let old = sdk(
        &plugin(&format!("requires = ['hooks']\n{asks}")),
        "sdk = \"0.8\"",
    );
    assert_eq!(refused(&old), "[extension] requires needs SDK 0.9 or later");
    for (requires, why) in [
        (
            "['capabilities.options:other']",
            "[extension] requires capabilities.options:other, which this manifest does not ask for",
        ),
        (
            "['limits']",
            "[extension] requires limits, which this manifest does not ask for",
        ),
        (
            "['hooks.actions:init']",
            "[extension] requires hooks.actions:init, which this manifest does not ask for",
        ),
        (
            "'hooks'",
            "[extension] requires must be a list of names without spaces",
        ),
    ] {
        assert_eq!(refused(&with(requires)), why, "{requires}");
    }
    assert!(since("0.9", REQUIRES) && !since("0.8", REQUIRES));
}

/// `[init] reads` is a flag of SDK 0.9, and a key that is not it is refused.
#[test]
fn init_reads_are_a_flag_of_sdk_0_9() {
    let asks = "[init]\nreads = true\n";
    let sdk = |text: &str, version: &str| text.replace("sdk = \"0.1\"", version);
    let new = sdk(&plugin(asks), "sdk = \"0.9\"");
    assert!(Manifest::parse(new.as_bytes()).unwrap().grants.init_reads);
    let none = sdk(&plugin("[init]\nreads = false\n"), "sdk = \"0.9\"");
    assert!(!Manifest::parse(none.as_bytes()).unwrap().grants.init_reads);
    assert_eq!(
        refused(&plugin(asks)),
        "[init] reads needs SDK 0.9 or later"
    );
    let other = sdk(&plugin("[init]\nwrites = true\n"), "sdk = \"0.9\"");
    assert!(refused(&other).contains("writes"));
}

/// `[users] capabilities` is the grant `user_can()` of another user needs.
#[test]
fn users_capabilities_is_a_flag() {
    let text = plugin("[users]\ncapabilities = true\n").replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    let manifest = Manifest::parse(text.as_bytes()).unwrap();
    assert!(manifest.grants.capabilities_of_users);
    assert!(!manifest.grants.profiles);
    let text = plugin("").replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    assert!(
        !Manifest::parse(text.as_bytes())
            .unwrap()
            .grants
            .capabilities_of_users
    );
}

/// Hosts the owner names, cron recurrences and the background envelope
/// (SDK 0.9): read as flags and names, and refused for an earlier SDK or a
/// recurrence that is not one.
#[test]
fn hosts_recurrences_and_the_background_need_sdk_0_9() {
    let text = plugin(
        "[http]\ndynamic = true\n[hooks]\nschedules = ['every_minute=60']\nbackground = true\n",
    )
    .replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    let manifest = Manifest::parse(text.as_bytes()).unwrap();
    assert!(manifest.grants.dynamic_hosts && manifest.grants.background);
    assert_eq!(
        manifest.grants.recurrences(),
        [("every_minute".to_owned(), 60)]
    );
    for (extra, what) in [
        ("[http]\ndynamic = true\n", "[http] dynamic"),
        ("[hooks]\nschedules = ['a=60']\n", "[hooks] schedules"),
        ("[hooks]\nbackground = true\n", "[hooks] background"),
    ] {
        let early = plugin(extra).replace("sdk = \"0.1\"", "sdk = \"0.8\"");
        assert_eq!(refused(&early), format!("{what} needs SDK 0.9 or later"));
        let on = plugin(extra).replace("sdk = \"0.1\"", "sdk = \"0.9\"");
        assert!(Manifest::parse(on.as_bytes()).is_ok(), "{what}");
    }
    // Off, neither flag asks for anything of an earlier SDK.
    let off = plugin("[http]\ndynamic = false\n[hooks]\nbackground = false\n");
    assert!(Manifest::parse(off.as_bytes()).is_ok());
    let sdk = |extra: &str| plugin(extra).replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    assert_eq!(
        refused(&sdk("[http]\ndynamic = 1\n")),
        "[http] dynamic must be true or false"
    );
    for (entry, why) in [
        ("often", "is not <name>=<seconds>"),
        ("Often=60", "is not <name>=<seconds>"),
        ("a=59", "is not <name>=<seconds>"),
        ("a=604801", "is not <name>=<seconds>"),
        ("a=060", "is not <name>=<seconds>"),
        ("a=6x", "is not <name>=<seconds>"),
        ("=60", "is not <name>=<seconds>"),
        ("daily=60", "is WordPress's own recurrence"),
        ("weekly=3600", "is WordPress's own recurrence"),
    ] {
        let text = sdk(&format!("[hooks]\nschedules = ['{entry}']\n"));
        let why_not = refused(&text);
        assert!(why_not.contains(why), "{entry}: {why_not}");
    }
    assert_eq!(
        refused(&sdk("[hooks]\nschedules = ['a=60', 'a=120']\n")),
        "[hooks] schedules names a twice"
    );
    let nine: Vec<String> = (0..9).map(|n| format!("'r{n}=60'")).collect();
    let many = sdk(&format!("[hooks]\nschedules = [{}]\n", nine.join(", ")));
    assert_eq!(
        refused(&many),
        "[hooks] schedules names more than 8 recurrences"
    );
}

/// A host pattern (SDK 0.10): `*.` before a domain of two labels or more
/// that is no shared suffix, never earlier and never anywhere else.
#[test]
fn host_patterns_stand_before_a_domain_only() {
    let sdk = |extra: &str, version: &str| {
        plugin(extra).replace("sdk = \"0.1\"", &format!("sdk = \"{version}\""))
    };
    let ok = sdk(
        "[http]\nhosts = ['*.api.mailchimp.com', 'www.example.com']\n",
        "0.10",
    );
    let manifest = Manifest::parse(ok.as_bytes()).unwrap();
    assert!(manifest.grants.host("us1.api.mailchimp.com"));
    assert_eq!(
        refused(&sdk("[http]\nhosts = ['*.api.mailchimp.com']\n", "0.9")),
        "[http] hosts with * need SDK 0.10 or later"
    );
    for entry in [
        "*.com",
        "*.co.uk",
        "*.github.io",
        "*",
        "a.*.example.com",
        "*example.com",
        "*.*.example.com",
        "**.example.com",
        "*.EXAMPLE.com",
        "*.a_b.example.com",
    ] {
        let text = sdk(&format!("[http]\nhosts = ['{entry}']\n"), "0.10");
        assert!(refused(&text).contains("is not a pattern"), "{entry}");
    }
}

/// `[http] redirect_hosts` (SDK 0.10): read as names, a pattern allowed,
/// and refused for an earlier SDK.
#[test]
fn redirect_hosts_need_sdk_0_10() {
    let text = "[http]\nredirect_hosts = ['pay.example.com', '*.auth.example.org']\n";
    let on = plugin(text).replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    let manifest = Manifest::parse(on.as_bytes()).unwrap();
    assert!(manifest.grants.redirects_to("https://x.auth.example.org/a"));
    assert!(!manifest.grants.host("pay.example.com"));
    let early = plugin(text).replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    assert_eq!(
        refused(&early),
        "[http] redirect_hosts needs SDK 0.10 or later"
    );
    let named = plugin("[http]\nredirect_dynamic = true\n");
    let why = refused(&named.replace("sdk = \"0.1\"", "sdk = \"0.9\""));
    assert_eq!(why, "[http] redirect_dynamic needs SDK 0.10 or later");
    let bad = plugin("[http]\nredirect_hosts = ['localhost']\n")
        .replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert!(refused(&bad).contains("redirect_hosts localhost"));
}

/// `[assets] remote_hosts` and `remote_admin_hosts` (SDK 0.10): scripts and
/// styles of other sites, each for its kind of page, refused for an earlier
/// SDK and for a host that is no name.
#[test]
fn remote_asset_hosts_need_sdk_0_10() {
    let text = "[assets]\nremote_hosts = ['cdn.example.com']\nremote_admin_hosts = ['*.admin.example.org']\n";
    let on = plugin(text).replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    let manifest = Manifest::parse(on.as_bytes()).unwrap();
    assert!(
        manifest
            .grants
            .loads_from("https://cdn.example.com/a.js", false)
    );
    assert!(
        !manifest
            .grants
            .loads_from("https://cdn.example.com/a.js", true)
    );
    assert!(
        manifest
            .grants
            .loads_from("https://x.admin.example.org/a.js", true)
    );
    for key in ["remote_hosts", "remote_admin_hosts"] {
        let early = plugin(&format!("[assets]\n{key} = ['cdn.example.com']\n"))
            .replace("sdk = \"0.1\"", "sdk = \"0.9\"");
        assert_eq!(
            refused(&early),
            "[assets] remote_hosts needs SDK 0.10 or later"
        );
    }
    let bad = plugin("[assets]\nremote_hosts = ['localhost']\n")
        .replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert!(refused(&bad).contains("remote_hosts localhost"));
    let unknown =
        plugin("[assets]\nhosts = ['a.example.com']\n").replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert!(!refused(&unknown).is_empty());
}

/// `[admin] scripts` (SDK 0.10) asks for its own scripts on hs-admin
/// screens; an earlier SDK refuses it, and a value that is no flag too.
#[test]
fn admin_scripts_need_sdk_0_10() {
    let text = plugin("[admin]\nscripts = true\n");
    let on = text.replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert!(Manifest::parse(on.as_bytes()).unwrap().grants.admin_scripts);
    let off = plugin("").replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert!(
        !Manifest::parse(off.as_bytes())
            .unwrap()
            .grants
            .admin_scripts
    );
    let early = text.replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    assert_eq!(refused(&early), "[admin] scripts needs SDK 0.10 or later");
    let unflagged = plugin("[admin]\nscripts = ['x']\n").replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert_eq!(refused(&unflagged), "[admin] scripts must be true or false");
}

/// `[comments] display` (SDK 0.10) lets its templates print a page's
/// comments; an earlier SDK refuses it.
#[test]
fn comments_display_needs_sdk_0_10() {
    let at = |sdk: &str, on: &str| {
        let manifest = plugin(&format!("[comments]\ndisplay = {on}\n"));
        manifest.replace("sdk = \"0.1\"", &format!("sdk = \"{sdk}\""))
    };
    let shows = |manifest: &str| {
        let manifest = Manifest::parse(manifest.as_bytes()).unwrap();
        manifest.grants.comment_display
    };
    assert!(shows(&at("0.10", "true")));
    assert!(!shows(&at("0.9", "false")));
    let early = refused(&at("0.9", "true"));
    assert_eq!(early, "[comments] display needs SDK 0.10 or later");
}

/// `[comments] client` (SDK 0.10) asks for the commenter's IP address in the
/// comment filters; an earlier SDK refuses it, and `pre_comment_approved`
/// is a sensitive hook, named under `[hooks] sensitive` only.
#[test]
fn comments_client_needs_sdk_0_10() {
    let on = plugin("[comments]\nclient = true\n").replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    let manifest = Manifest::parse(on.as_bytes()).unwrap();
    assert!(manifest.grants.comment_client);
    let early = plugin("[comments]\nclient = true\n").replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    assert_eq!(refused(&early), "[comments] client needs SDK 0.10 or later");
    let off = plugin("[comments]\nclient = false\n");
    assert!(
        !Manifest::parse(off.as_bytes())
            .unwrap()
            .grants
            .comment_client
    );
    let plain = plugin("[hooks]\nfilters = ['pre_comment_approved']\n")
        .replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert!(refused(&plain).contains("pre_comment_approved is a sensitive hook"));
    let named = plugin("[hooks]\nsensitive = ['pre_comment_approved']\n")
        .replace("sdk = \"0.1\"", "sdk = \"0.10\"");
    assert!(Manifest::parse(named.as_bytes()).is_ok());
}

/// `[comments] status`, `[uploads] sideload` and `contents` (SDK 0.10) are
/// flags of their own, refused for an earlier SDK.
#[test]
fn comment_status_sideload_and_contents_need_sdk_0_10() {
    let set = |grants: &Grants| {
        let users = grants.own_email;
        let comments = grants.comment_status || grants.comment_delete || users;
        comments || grants.upload_sideload || grants.upload_contents
    };
    let flags = [
        ("[comments]\nstatus = true\n", "[comments] status"),
        ("[comments]\ndelete = true\n", "[comments] delete"),
        ("[users]\nown_email = true\n", "[users] own_email"),
        (
            "[uploads]\nsideload = true\nfolders = ['x']\n",
            "[uploads] sideload",
        ),
        ("[uploads]\ncontents = true\n", "[uploads] contents"),
    ];
    for (text, key) in flags {
        let on = plugin(text).replace("sdk = \"0.1\"", "sdk = \"0.10\"");
        let manifest = Manifest::parse(on.as_bytes()).unwrap();
        assert!(set(&manifest.grants));
        let early = plugin(text).replace("sdk = \"0.1\"", "sdk = \"0.9\"");
        assert_eq!(refused(&early), format!("{key} needs SDK 0.10 or later"));
        let off = plugin(&text.replace("true", "false")).replace("sdk = \"0.1\"", "sdk = \"0.10\"");
        let manifest = Manifest::parse(off.as_bytes()).unwrap();
        assert!(!set(&manifest.grants));
    }
}

/// `[capabilities] change_posts` and `[taxonomies] assign` (SDK 0.10) are
/// refused for an earlier SDK.
#[test]
fn changes_of_other_posts_need_sdk_0_10() {
    let lists = [
        (
            "[capabilities]\nother_posts = ['post']\nchange_posts = ['post']\n",
            "[capabilities] change_posts",
        ),
        (
            "[taxonomies]\nread = ['brand']\nassign = ['brand']\n",
            "[taxonomies] assign",
        ),
        (
            "[taxonomies]\nwrite = ['pa_*']\n",
            "a wildcard of [taxonomies] write",
        ),
        (
            "[roles]\nnames = ['customer']\ncapabilities = ['shop_run']\n[users]\nprofiles = true\nserved = ['customer:shop_run']\n",
            "[users] served",
        ),
    ];
    for (text, key) in lists {
        let on = plugin(text).replace("sdk = \"0.1\"", "sdk = \"0.10\"");
        let grants = Manifest::parse(on.as_bytes()).unwrap().grants;
        assert_eq!(
            grants.change_posts.len()
                + grants.assign_taxonomies.len()
                + grants.taxonomies.len()
                + grants.served_users.len(),
            1
        );
        let early = plugin(text).replace("sdk = \"0.1\"", "sdk = \"0.9\"");
        let why = refused(&early);
        assert!(why.starts_with(key) && why.contains("0.10"), "{why}");
    }
}

/// A form's check can always be turned off from the server, so no manifest
/// requires the hook that decides one.
#[test]
fn a_form_check_is_never_required() {
    for hook in crate::grants::FORM_CHECKS {
        let text =
            format!("requires = ['hooks.sensitive:{hook}']\n[hooks]\nsensitive = ['{hook}']\n");
        let text = plugin(&text).replace("sdk = \"0.1\"", "sdk = \"0.9\"");
        let why = format!(
            "[extension] requires hooks.sensitive:{hook}, which the server must always be able to refuse"
        );
        assert_eq!(refused(&text), why, "{hook}");
    }
    let text =
        plugin("requires = ['hooks.sensitive:login_head']\n[hooks]\nsensitive = ['login_head']\n");
    let text = text.replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    assert!(Manifest::parse(text.as_bytes()).is_ok());
}

/// A manifest of an earlier SDK keeps reading when hooks it names as plain
/// become sensitive: they are asked for as such. One of SDK 0.9, or a hook
/// that always was sensitive, is refused.
#[test]
fn hooks_made_sensitive_move_for_earlier_sdks() {
    let set = |names: &[&str]| names.iter().map(|name| (*name).to_string()).collect();
    let text = plugin(
        "[capabilities]\noptions = ['demo']\n[hooks]\n\
         actions = ['wp_head', 'login_head', 'login_footer']\n\
         filters = ['login_head', 'the_title', 'sanitize_option_demo', 'sanitize_option_home', 'option_page_capability_demo']\n\
         sensitive = ['map_meta_cap']\n",
    );
    let made: BTreeSet<String> = set(&[
        "login_footer",
        "login_head",
        "option_page_capability_demo",
        "sanitize_option_home",
    ]);
    for sdk in ["0.1", "0.8"] {
        let text = text.replace("sdk = \"0.1\"", &format!("sdk = \"{sdk}\""));
        let read = Manifest::parse(text.as_bytes()).unwrap();
        assert_eq!(read.made_sensitive, made, "{sdk}");
        assert_eq!(read.grants.actions, set(&["wp_head"]));
        let filters = set(&["sanitize_option_demo", "the_title"]);
        assert_eq!(read.grants.filters, filters);
        assert_eq!(read.grants.sensitive, &made | &set(&["map_meta_cap"]));
    }
    let later = text.replace("sdk = \"0.1\"", "sdk = \"0.9\"");
    assert_eq!(
        refused(&later),
        "login_footer is a sensitive hook: name it under [hooks] sensitive"
    );
    let kept = |sdk: &str| {
        let text = plugin(
            "[hooks]\nfilters = ['wp_revisions_to_keep', 'wp_book_revisions_to_keep', 'revisions_to_keep']\n",
        );
        text.replace("sdk = \"0.1\"", &format!("sdk = \"{sdk}\""))
    };
    let read = Manifest::parse(kept("0.9").as_bytes()).unwrap();
    let made = set(&["wp_book_revisions_to_keep", "wp_revisions_to_keep"]);
    assert_eq!(read.made_sensitive, made);
    assert_eq!(read.grants.filters, set(&["revisions_to_keep"]));
    assert_eq!(
        refused(&kept("0.10")),
        "wp_book_revisions_to_keep is a sensitive hook: name it under [hooks] sensitive"
    );
    // An earlier SDK ran nothing for a link's own action, so none is approved.
    let acts = |sdk: &str| {
        let text = plugin("[hooks]\nactions = ['admin_action_copy', 'admin_actions']\n");
        text.replace("sdk = \"0.1\"", &format!("sdk = \"{sdk}\""))
    };
    let read = Manifest::parse(acts("0.9").as_bytes()).unwrap();
    assert_eq!(read.made_sensitive, set(&["admin_action_copy"]));
    assert_eq!(read.grants.actions, set(&["admin_actions"]));
    assert_eq!(
        refused(&acts("0.10")),
        "admin_action_copy is a sensitive hook: name it under [hooks] sensitive"
    );
    // SDK 0.10 made more sensitive.
    let form = |sdk: &str| {
        let text = plugin("[hooks]\nactions = ['login_enqueue_scripts']\n");
        text.replace("sdk = \"0.1\"", &format!("sdk = \"{sdk}\""))
    };
    for sdk in ["0.8", "0.9"] {
        let read = Manifest::parse(form(sdk).as_bytes()).unwrap();
        assert_eq!(read.made_sensitive, set(&["login_enqueue_scripts"]));
    }
    assert_eq!(
        refused(&form("0.10")),
        "login_enqueue_scripts is a sensitive hook: name it under [hooks] sensitive"
    );
    assert_eq!(
        refused(&plugin("[hooks]\nfilters = ['authenticate']\n")),
        "authenticate is a sensitive hook: name it under [hooks] sensitive"
    );
}

#[test]
fn longer_calls_name_only_plugin_handlers() {
    let with = |name: &str| {
        let extra = format!(
            "[rest]\nnamespaces = ['shop/v1']\n[hooks]\n\
             actions = ['init', 'wp_loaded', 'parse_request', 'wp', 'template_redirect', 'wp_ajax_buy']\n\
             long_calls = ['{name}']\n"
        );
        plugin(&extra).replace("sdk = \"0.1\"", "sdk = \"0.10\"")
    };
    for name in [
        "wp_loaded:action=buy",
        "parse_request:cart=pay",
        "wp:submit=order",
        "template_redirect:action=buy",
        "wp_ajax_buy",
        "/shop/v1/order",
    ] {
        let text = with(name);
        let manifest = Manifest::parse(text.as_bytes()).unwrap();
        assert_eq!(manifest.grants.long_calls, [name.to_owned()].into());
    }
    for name in [
        "init",
        "init:action=buy",
        "parse_request",
        "parse_request:action",
        "wp:*=pay",
        "wp:action=*",
        "wp_ajax_*",
        "wp_loaded:action=",
        "wp_loaded:=order",
        "wp_ajax_nopriv_buy",
        "/shop/v1",
        "/shop/v10/order",
        "/shop/v1/*",
        "/other/v1/order",
    ] {
        assert_eq!(
            refused(&with(name)),
            format!("[hooks] long_calls has no such handler {name}")
        );
    }
    let valid = with("wp_ajax_buy");
    let old = valid.replace("0.10", "0.9");
    let undeclared = with("wp:action=buy").replace("'wp', ", "");
    assert_eq!(
        refused(&undeclared),
        "[hooks] long_calls has no such handler wp:action=buy"
    );
    let theme = "[extension]\nkind = 'theme'\nid = 't'\nversion = '1'\nsdk = '0.10'\n\
                 license = 'MIT'\n[hooks]\nactions = ['wp_ajax_buy']\nlong_calls = ['wp_ajax_buy']\n";
    for text in [old.as_str(), theme] {
        assert_eq!(
            refused(text),
            "[hooks] long_calls needs a plugin of SDK 0.10 or later"
        );
    }
    let required = valid.replace(
        "[rest]",
        "requires = ['hooks.long_calls:wp_ajax_buy']\n[rest]",
    );
    assert_eq!(
        refused(&required),
        "a longer call for wp_ajax_buy must be optional"
    );
    let absent = valid.replace("long_calls = ['wp_ajax_buy']", "");
    assert!(
        Manifest::parse(absent.as_bytes())
            .unwrap()
            .grants
            .long_calls
            .is_empty()
    );
}
