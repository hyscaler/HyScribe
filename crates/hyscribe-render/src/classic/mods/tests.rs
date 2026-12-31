// SPDX-License-Identifier: AGPL-3.0-or-later

//! The mods' own logic; `hyscribe-http`'s tests check the tags that read
//! them against PHP's answers (`reference/theme-tags`) and the writes
//! against the write oracle.

use std::collections::HashMap;

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_testkit::hooks::recorded;

use super::*;

/// Options only.
#[derive(Default)]
struct Options(HashMap<&'static str, &'static [u8]>);

impl Site for Options {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.get(name).map(|value| value.to_vec())
    }

    fn home_url(&self) -> Vec<u8> {
        self.option("home").unwrap_or_default()
    }

    fn post(&self, _: u64) -> Option<Post> {
        None
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }
}

fn site(options: &[(&'static str, &'static [u8])]) -> Options {
    Options(options.iter().copied().collect())
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn array(pairs: &[(&str, Value)]) -> Value {
    let pairs = pairs
        .iter()
        .map(|(key, value)| (Key::from_php_string(key.as_bytes().to_vec()), value.clone()));
    Value::Array(pairs.collect())
}

/// The mods `stored` read, as `theme_mods_t`.
fn with_mods(stored: &'static [u8]) -> Mods {
    let site = site(&[("theme_mods_t", stored), ("siteurl", b"http://s.test")]);
    Mods::read(&site, ("p", "t"))
}

#[test]
fn a_modern_option_never_looks_up_the_old_name() {
    let mods = crate::theme::mods(
        "t",
        |name| {
            assert_eq!(name, "theme_mods_t");
            Some(b"a:0:{}".to_vec())
        },
        || panic!("the theme header was read"),
        |_| panic!("the modern option was migrated"),
    );
    assert_eq!(mods, Value::Array(Vec::new()));
}

/// `get_theme_mods()`: an option that is not an array reads as none, and
/// the theme's name is used only when the modern option is false.
#[test]
fn mods_are_read_as_php_reads_them() {
    assert_eq!(with_mods(b"s:1:\"x\";").entries(), &[][..]);
    assert_eq!(with_mods(b"b:0;").entries(), &[][..]);
    assert_eq!(with_mods(b"N;").entries(), &[][..]);
    assert_eq!(with_mods(b"not serialized").entries(), &[][..]);
    assert_eq!(with_mods(b"a:1:{i:0;}").entries(), &[][..]);
    assert_eq!(with_mods(b"a:1:{s:1:\"a\";i:1;}").entries().len(), 1);
    let none = site(&[("current_theme", b"T")]);
    assert_eq!(Mods::read(&none, ("p", "t")).entries(), &[][..]);
    let old = b"a:1:{s:1:\"a\";i:7;}";
    let legacy = site(&[("current_theme", b"T"), ("mods_T", old)]);
    let expected = [(Key::String(b"a".to_vec()), Value::Int(7))];
    assert_eq!(Mods::read(&legacy, ("p", "t")).entries(), &expected);
    let header = site(&[("mods_Twenty Twenty-Five", old)]);
    assert_eq!(
        header.theme_mods("twentytwentyfive").as_array().unwrap(),
        expected
    );
    let missing = site(&[("mods_t", old), ("theme_mods_t", b"b:0;")]);
    assert_eq!(missing.theme_mods("t").as_array().unwrap(), expected);
    let current = site(&[("mods_t", old), ("theme_mods_t", b"N;")]);
    assert_eq!(current.theme_mods("t"), Value::Array(Vec::new()));
    let kept = site(&[
        ("theme_mods_t", b"a:0:{}"),
        ("mods_T", old),
        ("current_theme", b"T"),
    ]);
    assert!(Mods::read(&kept, ("p", "t")).entries().is_empty());
    let mut mods = with_mods(b"a:0:{}");
    mods.written(vec![(Key::Int(1), Value::Int(2))]);
    assert_eq!(mods.entries(), &[(Key::Int(1), Value::Int(2))][..]);
}

/// `get_theme_mod()`: a mod set, else its default with the directory
/// URIs for a `sprintf()` pattern, through the filters; `site_logo` comes
/// before the custom logo.
#[test]
fn mods_answer_with_their_defaults() {
    let mods = with_mods(b"a:2:{s:1:\"a\";s:1:\"x\";s:11:\"custom_logo\";i:5;}");
    let plain = site(&[]);
    let get = |name: &str, default: &str| mods.get(&plain, name, text(default));
    assert_eq!(get("a", "d"), Ok(text("x")));
    assert_eq!(get("b", "d"), Ok(text("d")));
    let uris = "http://s.test/wp-content/themes/p|http://s.test/wp-content/themes/t";
    assert_eq!(get("b", "%1$s|%2$s"), Ok(text(uris)));
    assert_eq!(get("b", "%s|%s%"), Ok(text(uris)));
    assert_eq!(
        get("b", "%s%%"),
        Ok(text("http://s.test/wp-content/themes/p%"))
    );
    assert_eq!(
        get("b", "%s%\n"),
        Ok(text("http://s.test/wp-content/themes/p\n"))
    );
    assert_eq!(get("b", "%3$s"), Err(Unserved));
    assert_eq!(get("b", "%2s"), Err(Unserved));
    assert_eq!(get("b", "%%s %$s 50%"), Ok(text("%%s %$s 50%")));
    assert_eq!(get("custom_logo", ""), Ok(Value::Int(5)));
    let logo = site(&[("site_logo", b"9")]);
    assert_eq!(mods.get(&logo, "custom_logo", Value::Null), Ok(text("9")));
    assert_eq!(mods.get(&logo, "a", Value::Null), Ok(text("x")));
    let (filtered, fired) = recorded(&[("theme_mod_b", text("f"))], || get("b", "d"));
    assert_eq!(filtered, Ok(text("f")));
    assert_eq!(fired.last().unwrap().0, "theme_mod_b");
}

/// The theme's directory URIs go through `theme_root_uri` and the
/// directory filters, the slug encoded but for its slashes.
#[test]
fn directory_uris_take_their_filters() {
    let plain = site(&[("siteurl", b"http://s.test")]);
    let (uri, fired) = recorded(&[], || {
        directory_uri(&plain, "a b/c", "template_directory_uri")
    });
    assert_eq!(uri, b"http://s.test/wp-content/themes/a%20b/c");
    let hooks: Vec<&str> = fired.iter().map(|(hook, _, _)| hook.as_str()).collect();
    assert_eq!(hooks, ["theme_root_uri", "template_directory_uri"]);
}

/// `set_theme_mod()` and `remove_theme_mod()` give the mods to write, the
/// new value through `pre_set_theme_mod_{$name}`; the custom logo, and the
/// last mod of a theme with one, are not ported.
#[test]
fn mods_change_as_php_changes_them() {
    let mut mods = with_mods(b"a:2:{s:1:\"a\";s:1:\"x\";i:7;N;}");
    let (set, fired) = recorded(&[], || mods.set("a", text("y")));
    let set = set.unwrap();
    assert_eq!(fired[0].2, [text("x")]);
    assert_eq!(
        set,
        array(&[("a", text("y")), ("7", Value::Null)])
            .as_array()
            .unwrap()
    );
    let added = mods.set("7", text("s")).unwrap();
    assert_eq!(added.len(), 2);
    let (new, fired) = recorded(&[], || mods.set("n", Value::Int(1)));
    assert_eq!(new.unwrap().len(), 3);
    assert_eq!(fired[0].2, [Value::Bool(false)]);
    assert_eq!(mods.set("custom_logo", Value::Int(1)), Err(Unserved));
    assert_eq!(mods.remove("none", false), Ok(None));
    assert_eq!(mods.remove("7", false), Ok(None));
    let removed = mods.remove("a", false).unwrap().unwrap();
    assert_eq!(removed, array(&[("7", Value::Null)]).as_array().unwrap());
    mods.written(array(&[("a", text("x"))]).as_array().unwrap().to_vec());
    assert_eq!(mods.remove("a", false), Ok(Some(Vec::new())));
    assert_eq!(mods.remove("a", true), Err(Unserved));
    mods.written(
        array(&[("custom_logo", Value::Int(1)), ("b", text("y"))])
            .as_array()
            .unwrap()
            .to_vec(),
    );
    assert_eq!(mods.remove("custom_logo", false), Err(Unserved));
    assert!(mods.remove("b", true).unwrap().is_some());
}

/// `_custom_background_cb()`: nothing for the default color and no image, a
/// color or an image's style otherwise, with the values the style allows.
#[test]
fn the_custom_background_style_is_the_mods_and_their_defaults() {
    let plain = site(&[]);
    let defaults = || {
        [
            text("d1e4dd"),
            text(""),
            text("center"),
            text("bottom"),
            text("cover"),
            text("no-repeat"),
            text("fixed"),
        ]
    };
    let style =
        |mods: &'static [u8], site: &dyn Site| with_mods(mods).background_style(site, defaults());
    assert_eq!(style(b"a:0:{}", &plain), Ok(Vec::new()));
    let zero = b"a:2:{s:16:\"background_color\";s:1:\"0\";s:16:\"background_image\";s:1:\"0\";}";
    assert_eq!(style(zero, &plain), Ok(Vec::new()));
    let color = style(b"a:1:{s:16:\"background_color\";s:3:\"f00\";}", &plain).unwrap();
    let want = "<style id=\"custom-background-css\">\nbody.custom-background { background-color: #f00; }\n</style>\n";
    assert_eq!(String::from_utf8(color).unwrap(), want);
    let named = style(b"a:1:{s:16:\"background_color\";s:3:\"red\";}", &plain).unwrap();
    assert!(
        String::from_utf8(named)
            .unwrap()
            .contains("background-color: red;")
    );
    let image = b"a:1:{s:16:\"background_image\";s:25:\"http://example.test/a.png\";}";
    let printed = String::from_utf8(style(image, &plain).unwrap()).unwrap();
    assert!(printed.contains(
        " background-image: url(\"http://example.test/a.png\"); background-position: center bottom; background-size: cover; background-repeat: no-repeat; background-attachment: fixed; }"
    ));
    let odd = b"a:5:{s:16:\"background_image\";s:25:\"http://example.test/a.png\";s:21:\"background_position_x\";s:1:\"x\";s:15:\"background_size\";s:1:\"y\";s:17:\"background_repeat\";s:1:\"z\";s:21:\"background_attachment\";s:1:\"w\";}";
    let printed = String::from_utf8(style(odd, &plain).unwrap()).unwrap();
    assert!(printed.contains("background-position: left bottom; background-size: auto; background-repeat: repeat; background-attachment: scroll;"));
    let closing = b"a:1:{s:16:\"background_color\";s:9:\"</style>x\";}";
    assert_eq!(style(closing, &plain), Err(Unserved));
    // A default that is a `sprintf()` pattern the two theme URIs cannot fill
    // is not ported, whichever of the seven it is.
    for at in 0..7 {
        let mut defaults = [
            text("d1e4dd"),
            text("http://x.test/a.png"),
            text(""),
            text(""),
            text(""),
            text(""),
            text(""),
        ];
        defaults[at] = text("%3$s");
        let result = with_mods(b"a:0:{}").background_style(&plain, defaults);
        assert_eq!(result, Err(Unserved), "default {at}");
    }
}

/// `set_url_scheme()` and `maybe_hash_hex_color()` of the background's
/// values: a site served over HTTPS has an `https` image, and a hex color
/// has its `#`.
#[test]
fn the_background_follows_the_site_s_scheme_and_hashes_hex() {
    let site = site(&[("home", b"https://example.test")]);
    let defaults = [
        text(""),
        text(""),
        text(""),
        text(""),
        text(""),
        text(""),
        text(""),
    ];
    let image = b"a:2:{s:16:\"background_image\";s:25:\"http://example.test/a.png\";s:16:\"background_color\";s:7:\"#abcdef\";}";
    let printed = with_mods(image).background_style(&site, defaults).unwrap();
    let printed = String::from_utf8(printed).unwrap();
    assert!(
        printed.contains("url(\"https://example.test/a.png\")"),
        "{printed}"
    );
    assert!(printed.contains("background-color: #abcdef;"), "{printed}");
}

/// `set_url_scheme( $url )`: the request's scheme replaces any scheme, also
/// `https` on an `http` request, and a `//` URL gains it.
#[test]
fn the_background_url_takes_the_request_s_scheme() {
    let plain = site(&[]);
    let secure = site(&[("home", b"https://example.test")]);
    let scheme = |site: &Options, url: &[u8]| String::from_utf8(set_url_scheme(site, url)).unwrap();
    assert_eq!(
        scheme(&plain, b"https://x.test/a.png"),
        "http://x.test/a.png"
    );
    assert_eq!(scheme(&plain, b" //x.test/a.png "), "http://x.test/a.png");
    assert_eq!(
        scheme(&secure, b"http://x.test/a.png"),
        "https://x.test/a.png"
    );
    assert_eq!(scheme(&secure, b"//x.test/a.png"), "https://x.test/a.png");
    assert_eq!(
        scheme(&secure, b"ftp_1://x.test/a.png"),
        "https://x.test/a.png"
    );
    assert_eq!(scheme(&secure, b"/a.png"), "/a.png");
    assert_eq!(scheme(&secure, b"://a.png"), "://a.png");
    assert_eq!(scheme(&secure, b"a.png"), "a.png");
    assert_eq!(scheme(&secure, b""), "");
}

/// `body_class()`'s custom background: a color other than the default, or
/// an image.
#[test]
fn custom_background_needs_a_change() {
    let plain = site(&[]);
    let defaults = || (text("d1e4dd"), text(""));
    let same = with_mods(b"a:1:{s:16:\"background_color\";s:6:\"d1e4dd\";}");
    assert_eq!(same.custom_background(&plain, defaults()), Ok(false));
    let white = with_mods(b"a:1:{s:16:\"background_color\";s:3:\"fff\";}");
    assert_eq!(white.custom_background(&plain, defaults()), Ok(true));
    let image = with_mods(b"a:1:{s:16:\"background_image\";s:5:\"i.png\";}");
    assert_eq!(image.custom_background(&plain, defaults()), Ok(true));
    let none = with_mods(b"a:0:{}");
    assert_eq!(none.custom_background(&plain, defaults()), Ok(false));
    let pattern = (text("d1e4dd"), text("%s/i.png"));
    assert_eq!(none.custom_background(&plain, pattern), Ok(true));
    let bad = (text("d1e4dd"), text("%3$s"));
    assert_eq!(none.custom_background(&plain, bad), Err(Unserved));
    let bad = (text("%3$s"), text(""));
    assert_eq!(none.custom_background(&plain, bad), Err(Unserved));
}
