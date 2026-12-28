// SPDX-License-Identifier: AGPL-3.0-or-later

//! Saves of the Widgets panel's settings.

use hyscribe_phpser::{base64_encode, hash_hmac_md5};

use super::*;

/// The instance the oracle's cases sign.
const TEXT: &str = r#"a:4:{s:5:"title";s:6:"Signed";s:4:"text";s:8:"<b>x</b>";s:6:"filter";b:1;s:6:"visual";b:1;}"#;

/// `serialized` as the Customizer's scripts send it, with the signature of
/// `of`.
fn signed(serialized: &str, of: &str) -> String {
    let encoded = base64_encode(serialized.as_bytes());
    let hash = hash_hmac_md5(of.as_bytes(), b"AUTH_KEYAUTH_SALT");
    format!(
        r#"{{"value":{{"encoded_serialized_instance":"{encoded}","title":"","is_widget_customizer_js_value":true,"instance_hash_key":"{hash}"}}}}"#
    )
}

/// Each case leaves the rows and sends the answer PHP does.
#[tokio::test(flavor = "multi_thread")]
async fn every_widget_save_is_php_s() {
    let _saves = SAVES.lock().await;
    let text = signed(TEXT, TEXT);
    let one = |id: &str, params: &str| format!(r#"{{"{id}":{params}}}"#);
    let cases = [
        (
            "sidebar",
            201,
            one(
                "sidebars_widgets[wp_inactive_widgets]",
                r#"{"value":["text-2","Te xt_3<",7]}"#,
            ),
        ),
        (
            "new-sidebar",
            202,
            format!(
                r#"{{"sidebars_widgets[footer]":{{"value":["text-2"]}},"widget_text[2]":{text}}}"#
            ),
        ),
        (
            "bad-hash",
            203,
            one("widget_text[2]", &signed(TEXT, "other")),
        ),
        (
            "unsigned",
            204,
            one("widget_text[2]", r#"{"value":{"title":"Unsigned"}}"#),
        ),
        (
            "signed-false",
            205,
            one("widget_text[2]", &signed("b:0;", "b:0;")),
        ),
        ("empty", 206, one("widget_search[3]", r#"{"value":[]}"#)),
        (
            "raw",
            207,
            one(
                "widget_search[3]",
                r#"{"value":{"raw_instance":{"title":"Raw"}}}"#,
            ),
        ),
        (
            "raw-block",
            208,
            one(
                "widget_block[2]",
                r#"{"value":{"raw_instance":{"content":"<p>x</p><script>y</script>"}}}"#,
            ),
        ),
        (
            "raw-unfiltered-html",
            209,
            one(
                "widget_custom_html[4]",
                r#"{"value":{"raw_instance":{"title":"T","content":"<script>y</script>"}}}"#,
            ),
        ),
        (
            "draft",
            210,
            format!(
                r#"{{"widget_text[2]":{text},"sidebars_widgets[wp_inactive_widgets]":{{"value":["text-2"]}}}}"#
            ),
        ),
    ];
    for unfiltered in [false, true] {
        let rig = Rig::open("", unfiltered).await;
        for (name, n, data) in &cases {
            if name.ends_with("-unfiltered-html") != unfiltered {
                continue;
            }
            let case = format!("customize-widget-{name}");
            let status = if *name == "draft" { "draft" } else { "publish" };
            let post = saving(*n, Some(status), data, &[]);
            let action = async |conn: &mut Connection, ()| {
                let sent = rig.send(conn, 1, &post).await;
                let sent = sent.map_err(|err| format!("{err:?}"))?;
                assert_eq!(masked(&sent), php_answer(&case), "{case}");
                Ok(())
            };
            let report = check_writes(&rig.db, &case, async |_| Ok(()), action).await;
            report.unwrap();
        }
    }
}

/// Markup in an unsigned instance is filtered where the user may not post
/// it, though PHP stores it; a widget of no known class is left out.
#[tokio::test(flavor = "multi_thread")]
async fn a_raw_widget_never_stores_markup_its_user_may_not_post() {
    let _saves = SAVES.lock().await;
    let rig = Rig::new("").await;
    let mut conn = connect(&rig.db).await;
    let raw = r#"{"widget_custom_html[4]":{"value":{"raw_instance":{"title":"T","content":"<script>y</script>z"}}},"widget_media_image[4]":{"value":{"raw_instance":{"size":"medium"}}}}"#;
    let sent = rig.send(&mut conn, 1, &publishing(220, raw, &[])).await;
    sent.unwrap();
    let html = stored(&rig.db, "widget_custom_html").await.unwrap();
    assert!(html.contains(r#"i:4;a:2:{s:5:"title";s:1:"T";s:7:"content";s:1:"z";}"#));
    let image = stored(&rig.db, "widget_media_image").await.unwrap();
    assert!(image.contains(r#"i:4;a:1:{s:4:"size";s:6:"medium";}"#));
    let unknown = r#"{"widget_nothing[4]":{"value":[]}}"#;
    let sent = rig.send(&mut conn, 1, &publishing(221, unknown, &[])).await;
    assert!(unported(sent));
}

/// A widget whose class stored nothing yet, or no array, gets its option.
#[tokio::test(flavor = "multi_thread")]
async fn a_widget_goes_into_its_class_s_option() {
    let _saves = SAVES.lock().await;
    let broken = "DELETE FROM wp_options WHERE option_name = 'widget_search'; \
        UPDATE wp_options SET option_value = 'x' WHERE option_name = 'widget_text';";
    let rig = Rig::new(broken).await;
    let mut conn = connect(&rig.db).await;
    let empty = r#"{"widget_search[3]":{"value":[]}}"#;
    let sent = rig.send(&mut conn, 1, &publishing(222, empty, &[])).await;
    sent.unwrap();
    let search = stored(&rig.db, "widget_search").await;
    assert_eq!(search.as_deref(), Some("a:1:{i:3;a:0:{}}"));
    let text = r#"{"widget_text[3]":{"value":[]}}"#;
    let sent = rig.send(&mut conn, 1, &publishing(223, text, &[])).await;
    sent.unwrap();
    let text = stored(&rig.db, "widget_text").await;
    assert_eq!(text.as_deref(), Some("a:1:{i:3;a:0:{}}"));
}
