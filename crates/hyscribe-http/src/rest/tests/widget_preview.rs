// SPDX-License-Identifier: AGPL-3.0-or-later

//! The preview of a legacy widget the block widgets editor draws, against
//! PHP's answers to `reference/rest/widget-render.list`.

use hyscribe_testkit::{RestCase, rest_cases, rest_headers};

use super::golden::serve_case_by;
use super::packages::serving;
use super::roles::{differs, replay};
use super::writes::{fresh_with, saves};
use super::*;
use crate::tests::{PINNED_NOW, recorded_at};

/// The site with the salts `widget-render.php` signs instances with.
pub(crate) fn salted(site: Site) -> Arc<Site> {
    let salts = ["LOGGED_IN_KEY", "LOGGED_IN_SALT", "NONCE_KEY", "NONCE_SALT"];
    let auth = [("AUTH_KEY", "test-"), ("AUTH_SALT", "salt")];
    let salts = salts.map(|name| (name, name)).into_iter().chain(auth);
    let salts = salts.map(|(name, value)| (name, Secret::new(value)));
    Arc::new(site.with_salts(salts.collect()))
}

/// The cases of `golden` whose widget is not one of `left`.
pub(crate) fn cases_but(golden: &str, left: &[&str]) -> Vec<RestCase> {
    let mut cases = rest_cases(golden);
    cases.retain(|case| {
        let id = case.target.split("widget-types/").nth(1).unwrap();
        !left.contains(&id.split('/').next().unwrap())
    });
    cases
}

/// Under classic themes with sidebars, a `theme.json` and block styles, and
/// supports of their own, on the day of the recording, which the calendar
/// marks. The video of a media widget is not ported, on a page as here.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_previews_widgets_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    for (theme, golden, clock) in [
        (
            "hs-widgets",
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render-hs-widgets.tsv"),
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render-hs-widgets.clock"),
        ),
        (
            "hs-json",
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render-hs-json.tsv"),
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render-hs-json.clock"),
        ),
        (
            "hs-plain",
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render-hs-plain.tsv"),
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render-hs-plain.clock"),
        ),
    ] {
        let packages = tempfile::tempdir().unwrap();
        let site = salted(serving(packages.path(), theme, "").await);
        let handle = Handle::current();
        let answers = move || {
            let cases = cases_but(golden, &["media_video", "ext_widget"]);
            assert_eq!(cases.len(), 54);
            let differ = cases.iter().filter_map(|case| {
                let plugins = Routes::of(&site, b"", now(), &handle);
                let served = serve_case_by((&site, plugins), &handle, case);
                let headers = rest_headers(&served.headers);
                let body = String::from_utf8(served.body).unwrap();
                differs(case, (served.status, headers, body))
            });
            differ.collect::<Vec<_>>()
        };
        let clock = recorded_at(clock);
        let differ = tokio::task::spawn_blocking(move || PINNED_NOW.sync_scope(clock, answers));
        let differ = differ.await.unwrap();
        assert!(
            differ.is_empty(),
            "{theme} {}\n{}",
            differ.len(),
            differ.join("\n")
        );
    }
}

/// Under the block themes, without extensions; the plugin's widget is
/// `an_extension_s_widget_is_previewed_as_php`'s.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_theme_previews_widgets_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    for (theme, golden, clock) in [
        (
            "twentytwentyfive",
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render.tsv"),
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render.clock"),
        ),
        (
            "twentytwentyfour",
            include_str!(
                "../../../../hyscribe-rest/tests/golden/widget-render-twentytwentyfour.tsv"
            ),
            include_str!(
                "../../../../hyscribe-rest/tests/golden/widget-render-twentytwentyfour.clock"
            ),
        ),
        (
            "ipsum",
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render-ipsum.tsv"),
            include_str!("../../../../hyscribe-rest/tests/golden/widget-render-ipsum.clock"),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        fresh_with(&format!(
            "UPDATE wp_options SET option_value = '{theme}' WHERE option_name IN ('stylesheet', 'template');"
        ))
        .await;
        let db = hyscribe_db::Db::connect(&saves()).await.unwrap();
        let home = Some("http://127.0.0.1:8081".to_string());
        let site = Site::load(db, home.clone(), home).await.unwrap();
        let site = salted(site.with_sessions(Sessions::new(dir.path())));
        let cases = cases_but(golden, &["media_video", "ext_widget"]);
        assert_eq!(cases.len(), 54);
        let clock = recorded_at(clock);
        PINNED_NOW.scope(clock, replay(&site, &cases, "")).await;
    }
}
