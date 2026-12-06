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
