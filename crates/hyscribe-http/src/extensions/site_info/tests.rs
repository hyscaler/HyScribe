// SPDX-License-Identifier: AGPL-3.0-or-later

use tokio::runtime::Handle;

use super::*;

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// The fixture with `options` set.
async fn site(options: &[(&str, &str)]) -> Site {
    let db = hyscribe_db::Db::connect(&hyscribe_testkit::fixture_database())
        .await
        .unwrap();
    let oracle = Some("http://127.0.0.1:8081".to_string());
    let mut site = Site::load(db, oracle.clone(), oracle).await.unwrap();
    for (name, value) in options {
        std::sync::Arc::make_mut(&mut site.options)
            .insert((*name).into(), value.as_bytes().to_vec());
    }
    site
}

fn asked(site: &Site, name: &str, args: &[Value]) -> Result<Value, &'static str> {
    tokio::task::block_in_place(|| {
        let reads = Reads::new(site, Handle::current());
        let answer = answer((site, &reads), name, args);
        reads.finish().unwrap();
        answer
    })
}

/// What `get_bloginfo()` answers here rather than as a theme's tag, and
/// the active plugins read from `active_plugins`.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_s_information_is_read_anywhere() {
    let plugins = "a:1:{i:0;s:19:\"akismet/akismet.php\";}";
    let options = [
        ("active_plugins", plugins),
        ("stylesheet", "child"),
        ("template", "parent"),
        ("admin_email", "owner@a.test"),
    ];
    let site = site(&options).await;
    let info = |show: &str| asked(&site, "get_bloginfo", &[text(show)]).unwrap();
    let themes = "http://127.0.0.1:8081/wp-content/themes";
    assert_eq!(
        info("stylesheet_url"),
        text(&format!("{themes}/child/style.css"))
    );
    assert_eq!(
        info("stylesheet_directory"),
        text(&format!("{themes}/child"))
    );
    assert_eq!(
        info("template_directory"),
        text(&format!("{themes}/parent"))
    );
    assert_eq!(info("version"), text(VERSION.trim()));
    assert_eq!(info("admin_email"), text("owner@a.test"));
    let display = [text("version"), text("display")];
    assert_eq!(asked(&site, "get_bloginfo", &display), Err(UNSERVED));
    let named = asked(&site, "get_bloginfo", &[]).unwrap();
    assert_eq!(
        named,
        asked(&site, "get_bloginfo", &[text("name")]).unwrap()
    );
    let file = [text("akismet/akismet.php")];
    assert_eq!(
        asked(&site, "is_plugin_active", &file),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        asked(&site, "is_plugin_inactive", &file),
        Ok(Value::Bool(false))
    );
    // The theme of another stylesheet than the embedded one is not read.
    assert_eq!(asked(&site, "wp_get_theme", &[]), Err(UNSERVED));
    assert_eq!(asked(&site, "is_plugin_active", &[]), Err(UNSERVED));
    assert_eq!(asked(&site, "get_locale", &[]), Ok(text("en_US")));
    let german = self::site(&[("WPLANG", "de_DE")]).await;
    assert_eq!(asked(&german, "get_locale", &[]), Err(UNSERVED));
}

/// `wp_get_theme()` of an installed classic theme reads its `style.css` as
/// PHP reads a theme's headers, each as `WP_Theme::get()` sanitizes it, and
/// gives none of where it lives; a name that is no folder's, or a theme
/// that is not installed, is not served.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_s_headers_are_public_only() {
    let dir = tempfile::tempdir().unwrap();
    let (plugins, themes) = (dir.path().join("plugins"), dir.path().join("themes"));
    let public = themes.join("kadence/public");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::create_dir_all(&plugins).unwrap();
    let style = "/*\nTheme Name: Kadence <b>Pro</b> <em>X</em>\nTheme URI: https://example.org/k\n\
        Author: Ann <script>x</script><a href=\"https://a.test\" onclick=\"x\">site</a>\n\
        Author URI: javascript:alert(1)\nDescription: A <strong>fast</strong> theme\n\
        Version: 1.<i>2</i>\nTemplate: parent\nText Domain: kadence\n*/\n";
    std::fs::write(public.join("style.css"), style).unwrap();
    std::fs::create_dir_all(themes.join("bare/public")).unwrap();
    std::fs::write(themes.join("bare/public/style.css"), "/* nothing */").unwrap();
    let with = |stylesheet: &str| {
        let options = [("stylesheet", stylesheet.to_string())];
        let (plugins, themes) = (plugins.clone(), themes.clone());
        async move {
            let options: Vec<(&str, &str)> =
                options.iter().map(|(k, v)| (*k, v.as_str())).collect();
            site(&options).await.with_extensions(&plugins, &themes)
        }
    };
    let headers = asked(&with("kadence").await, "wp_get_theme", &[]).unwrap();
    let get = |name: &str| headers.get_str(name).cloned().unwrap();
    assert_eq!(get("Name"), text("Kadence Pro <em>X</em>"));
    assert_eq!(get("Version"), text("1.2"));
    assert_eq!(get("Template"), text("parent"));
    assert_eq!(get("Stylesheet"), text("kadence"));
    assert_eq!(get("TextDomain"), text("kadence"));
    assert_eq!(get("ThemeURI"), text("https://example.org/k"));
    assert_eq!(get("AuthorURI"), text(""));
    assert_eq!(get("Description"), text("A <strong>fast</strong> theme"));
    assert_eq!(
        get("Author"),
        text("Ann <a href=\"https://a.test\">site</a>")
    );
    assert!(!format!("{headers:?}").contains("/themes/"));
    let bare = asked(&with("bare").await, "wp_get_theme", &[]).unwrap();
    assert_eq!(bare.get_str("Name"), Some(&text("bare")));
    assert_eq!(bare.get_str("Template"), Some(&text("bare")));
    for stylesheet in ["missing", "../bare", ".hidden", ""] {
        let site = with(stylesheet).await;
        assert_eq!(
            asked(&site, "wp_get_theme", &[]),
            Err(UNSERVED),
            "{stylesheet}"
        );
    }
    // Only a plain folder name is a theme: a hidden one, the folder of the
    // themes itself and a path out of it are not read, though each has a style.
    for hidden in [".hidden/public", "public", "nest/deep/public"] {
        let folder = themes.join(hidden);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("style.css"), "/*\nTheme Name: Out\n*/").unwrap();
    }
    std::fs::create_dir_all(dir.path().join("bare/public")).unwrap();
    std::fs::write(
        dir.path().join("bare/public/style.css"),
        "/*\nTheme Name: Out\n*/",
    )
    .unwrap();
    for stylesheet in [".hidden", "nest/deep", "../bare", "a\\b", "a:b"] {
        let site = with(stylesheet).await;
        let answer = asked(&site, "wp_get_theme", &[]);
        assert_eq!(answer, Err(UNSERVED), "{stylesheet}");
    }
    let nameless = with("").await;
    assert_eq!(asked(&nameless, "wp_get_theme", &[]), Err(UNSERVED));
    // The embedded theme answers the same headers, the author among them.
    let embedded = site(&[]).await;
    let own = embedded.theme.slug().to_string();
    let embedded = site(&[("stylesheet", &own)]).await;
    let headers = asked(&embedded, "wp_get_theme", &[]).unwrap();
    assert_eq!(headers.get_str("Stylesheet"), Some(&text(&own)));
    assert_eq!(headers.get_str("Author"), Some(&text("the WordPress team")));
    // Without extensions there is no folder to read.
    let none = site(&[("stylesheet", "kadence")]).await;
    assert_eq!(asked(&none, "wp_get_theme", &[]), Err(UNSERVED));
}

/// Each case of `golden` that `site` answers as PHP does.
fn global_data(site: &Site, golden: &str) {
    let mut count = 0;
    for line in golden.lines() {
        let [name, args, answer] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let given = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let given: Vec<Value> = given
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.1.clone())
            .collect();
        let ours = asked(site, name, &given).unwrap();
        let ours = String::from_utf8(hyscribe_phpser::json_encode(&ours).unwrap()).unwrap();
        assert_eq!(ours, answer, "{name}{args}");
        count += 1;
    }
    assert_eq!(count, 20);
}

/// `wp_get_global_settings()` and `wp_get_global_styles()` of a block theme
/// and of a classic theme's package, against PHP with each active
/// (`reference/global-styles/golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn the_global_settings_and_styles_are_php_s() {
    let block = site(&[]).await;
    let golden = include_str!("../../../tests/golden/global-data-twentytwentyfive.tsv");
    global_data(&block, golden);
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let classic = crate::rest::tests::packages::serving(dir.path(), "hs-json", "").await;
    let golden = include_str!("../../../tests/golden/global-data-hs-json.tsv");
    global_data(&classic, golden);
    // The stylesheet follows the same choice: a classic package's own global
    // styles, not the embedded theme's.
    let name = "wp_get_global_stylesheet";
    let on_block = asked(&block, name, &[]).unwrap();
    let on_classic = asked(&classic, name, &[]).unwrap();
    assert_ne!(on_classic, Value::String(Vec::new()));
    assert_ne!(on_block, on_classic);
}

/// `wp_get_global_stylesheet( $types )` is the global styles' stylesheet of
/// the types asked for, the three of a default when there are none, `null`
/// or an empty list; what is no list of text is not served.
#[tokio::test(flavor = "multi_thread")]
async fn the_global_stylesheet_is_asked_by_type() {
    let site = site(&[]).await;
    let global = site.theme.global_styles();
    let sheet = |css: String| Value::String(css.into_bytes());
    let list = |names: &[&str]| {
        let names = names.iter().zip(0..);
        Value::Array(names.map(|(name, at)| (Key::Int(at), text(name))).collect())
    };
    let name = "wp_get_global_stylesheet";
    let whole = asked(&site, name, &[]).unwrap();
    assert_eq!(whole, sheet(global.stylesheet()));
    assert_eq!(asked(&site, name, &[Value::Null]).unwrap(), whole);
    assert_eq!(asked(&site, name, &[list(&[])]).unwrap(), whole);
    let variables = asked(&site, name, &[list(&["variables"])]).unwrap();
    assert_eq!(variables, sheet(global.stylesheet_of("variables")));
    assert_ne!(variables, whole);
    let several = asked(&site, name, &[list(&["presets", "variables"])]).unwrap();
    let both = format!(
        "{}{}",
        global.stylesheet_of("variables"),
        global.stylesheet_of("presets")
    );
    assert_eq!(several, sheet(both));
    // A name that is no type makes nothing.
    assert_eq!(
        asked(&site, name, &[list(&["x"])]),
        Ok(sheet(String::new()))
    );
    for refused in [text("variables"), Value::Int(1)] {
        assert_eq!(asked(&site, name, &[refused]), Err(UNSERVED));
    }
    let numbered = Value::Array(vec![(Key::Int(0), Value::Int(3))]);
    assert_eq!(asked(&site, name, &[numbered]), Err(UNSERVED));
    assert_eq!(
        asked(&site, name, &[Value::Null, Value::Null]),
        Err(UNSERVED)
    );
}

/// The theme's own origin is refused rather than answered as something else,
/// as is a path that is none.
#[tokio::test(flavor = "multi_thread")]
async fn other_contexts_of_the_global_data_are_not_served() {
    let site = site(&[]).await;
    let refused = [
        r#"[[],{"origin":"base"}]"#,
        r#"["layout"]"#,
        r#"[[],"core/button"]"#,
        r#"[[["layout"]]]"#,
        r#"[[],[],[]]"#,
    ];
    for args in refused {
        let given = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let given: Vec<Value> = given
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.1.clone())
            .collect();
        let answer = asked(&site, "wp_get_global_styles", &given);
        assert_eq!(answer, Err(UNSERVED), "{args}");
    }
}
