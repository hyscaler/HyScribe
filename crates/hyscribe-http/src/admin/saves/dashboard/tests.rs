// SPDX-License-Identifier: AGPL-3.0-or-later

//! The dashboard's writes against the write oracle
//! (`reference/writes/actions-dashboard.php`), each statement budget short
//! of success failing first.

use hyscribe_db::Connection;
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;

use super::super::Stop;
use super::super::screen::tests::{ajax, answered, cut, run};
use super::super::tests::unread::Unread;
use super::super::tests::{SITE, asked, fields, turn, writer};
use super::*;

/// `$views_draft()`: the Quick Draft form's auto-draft, user 1's.
async fn drafted(write: &mut Write<'_>) -> Result<u64, Error> {
    quick_press_draft(write, &context(1, SITE, SITE, Default::default()), true).await
}

fn shown(err: Error) -> String {
    format!("{err:?}")
}

/// The save, from the auto-draft the form named, then the form's next one.
#[tokio::test(flavor = "multi_thread")]
async fn the_quick_draft_save_is_php_s() {
    let _turn = turn().await;
    let writer = writer().await;
    let setup = async |conn: &mut Connection| cut(&writer, conn, drafted).await.map_err(shown);
    let action = async |conn: &mut Connection, id: u64| {
        let query = format!(
            "action=post-quickdraft-save&post_ID={id}&post_type=post&post_title=A+quick+draft\
             &content=One+%26+%22two%22%0D%0Athree"
        );
        let saved = answered(&writer, conn, quickdraft_save, &query).await;
        assert!(matches!(saved, Ok(Answer::Page(page)) if page.is_empty()));
        cut(&writer, conn, drafted).await.map_err(shown)?;
        Ok(())
    };
    let db = fixture_database();
    let report = check_writes(&db, "admin-quickdraft-save", setup, action).await;
    report.unwrap();
    // The same with a `wp_insert_post_data` callback.
    let marked = async |conn: &mut Connection, id: u64| {
        let marks = super::super::tests::types::marks();
        hyscribe_model::hooks::within(Some(marks), action(conn, id)).await
    };
    let report = check_writes(&db, "admin-quickdraft-save-data", setup, marked).await;
    report.unwrap();
}

#[tokio::test]
async fn the_welcome_panel_s_state_is_php_s() {
    let writer = writer().await;
    let hidden = async |conn: &mut Connection, ()| {
        cut(&writer, conn, async |w| welcome(w, 1, false).await)
            .await
            .map_err(shown)
    };
    let db = fixture_database();
    let report = check_writes(&db, "admin-welcome-hidden", async |_| Ok(()), hidden).await;
    report.unwrap();
    ajax(
        "update-welcome-panel",
        "admin-ajax-welcome-panel",
        "visible=",
        super::super::Ajax::Text("1".into()),
    )
    .await;
}

#[test]
fn line_breaks_are_php_s() {
    assert_eq!(
        breaks(b"a\r\nb\rc\nd\n\re"),
        b"a<br />b<br />c<br />d<br /><br />e"
    );
}

/// A post the form does not name is not ported; a title or content not
/// sent is kept, and content already a paragraph block is kept as sent.
#[tokio::test]
async fn quick_drafts_php_keeps_as_they_are() {
    let _turn = turn().await;
    let _alone = hyscribe_testkit::writes::turn().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    for id in ["1", "0", "-4"] {
        let query = format!("action=post-quickdraft-save&post_ID={id}");
        let saved = run(&mut write, quickdraft_save, &query).await;
        assert!(
            matches!(saved, Err(Stop::Failed(Error::Unported(_)))),
            "{id}"
        );
    }
    let saved = async |write: &mut Write<'_>, query: &str| {
        let id = drafted(write).await.unwrap();
        let saved = run(write, quickdraft_save, &format!("post_ID={id}&{query}")).await;
        assert!(saved.is_ok());
        let post = write.post(id).await.unwrap().unwrap();
        (post.title, post.content)
    };
    // `wp_filter_post_kses()` closes the block.
    let marked = "content=+<!--+wp:paragraph+-->x";
    let block = b" <!-- wp:paragraph -->x<!-- /wp:paragraph -->".to_vec();
    let kept = (b"Auto Draft".to_vec(), block);
    assert_eq!(saved(&mut write, marked).await, kept);
    let titled = (b"Titled".to_vec(), b"0".to_vec());
    assert_eq!(
        saved(&mut write, "post_title=Titled&content=0").await,
        titled
    );
    let long = "A line longer than the mark of a block";
    let wrapped = format!("<!-- wp:paragraph -->{long}<!-- /wp:paragraph -->");
    let ours = saved(&mut write, &format!("content={long}")).await;
    assert_eq!(ours, (b"Auto Draft".to_vec(), wrapped.into_bytes()));
    let untouched = (b"Only".to_vec(), Vec::new());
    assert_eq!(saved(&mut write, "post_title=Only").await, untouched);
}

/// An extension that sends the post type to the classic editor.
struct Classic;

impl hyscribe_model::hooks::Dispatch for Classic {
    fn attached(&self, hook: &str) -> bool {
        hook == "use_block_editor_for_post_type"
    }
    fn filter(
        &self,
        _: &str,
        _: hyscribe_phpser::Value,
        args: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        assert_eq!(args[0].to_php_string(), b"post");
        hyscribe_phpser::Value::Bool(false)
    }
    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
    fn printing(
        &self,
        _: &str,
        _: &[hyscribe_phpser::Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        core(None)
    }
}

/// `use_block_editor_for_post_type` false: the form's text is saved as
/// typed, without the paragraph block the block editor needs.
#[tokio::test(flavor = "multi_thread")]
async fn quick_drafts_of_a_classic_post_type_are_not_wrapped() {
    let _turn = turn().await;
    let _alone = hyscribe_testkit::writes::turn().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let id = drafted(&mut write).await.unwrap();
    let query = format!("post_ID={id}&content=A+line+longer+than+the+mark+of+a+block");
    let saving = run(&mut write, quickdraft_save, &query);
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Classic);
    let handle = tokio::runtime::Handle::current();
    let saved = hyscribe_model::hooks::scoped(&dispatch, || {
        tokio::task::block_in_place(|| handle.block_on(saving))
    });
    assert!(saved.is_ok());
    let content = write.post(id).await.unwrap().unwrap().content;
    assert_eq!(content, b"A line longer than the mark of a block");
}

/// A Quick Draft keeps a PDF from the uploads, which `wp_upload_dir()`
/// puts under `siteurl` (the site's `admin_url()`), not under a home URL
/// elsewhere.
#[tokio::test]
async fn quick_drafts_keep_pdfs_from_the_site_url() {
    let _turn = turn().await;
    let _alone = hyscribe_testkit::writes::turn().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let id = drafted(&mut write).await.unwrap();
    let pdf = "<object type=\"application/pdf\" data=\"http://127.0.0.1:8081/a.pdf\"></object>";
    let post = fields(&format!("post_ID={id}&content={}", pdf.replace(' ', "+")));
    let asked = Asked {
        home: "http://home.example.test",
        form: None,
        ..asked("/hs-admin/post", &[], &post)
    };
    assert!(
        quickdraft_save(&mut write, &asked, &Unread::default())
            .await
            .is_ok()
    );
    let content = write.post(id).await.unwrap().unwrap().content;
    // PHP 7.2's kses writes the attributes sorted by their text.
    let kept = "<object data=\"http://127.0.0.1:8081/a.pdf\" type=\"application/pdf\"></object>";
    let paragraph = format!("<!-- wp:paragraph -->{kept}<!-- /wp:paragraph -->");
    assert_eq!(String::from_utf8(content).unwrap(), paragraph);
}

/// An administrator's Quick Draft is saved unfiltered where the `.env`
/// allows unfiltered HTML.
#[tokio::test]
async fn quick_drafts_follow_unfiltered_html() {
    let _turn = turn().await;
    let _alone = hyscribe_testkit::writes::turn().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let id = drafted(&mut write).await.unwrap();
    let post = fields(&format!(
        "post_ID={id}&content=%3Cscript%3Ex%3C%2Fscript%3E"
    ));
    let asked = asked("/hs-admin/post", &[], &post);
    let site = crate::admin::saves::tests::unfiltered::Unfiltered {
        authors: false,
        denied: &[],
    };
    assert!(quickdraft_save(&mut write, &asked, &site).await.is_ok());
    let content = write.post(id).await.unwrap().unwrap().content;
    let paragraph = "<!-- wp:paragraph --><script>x</script><!-- /wp:paragraph -->";
    assert_eq!(String::from_utf8(content).unwrap(), paragraph);
}

/// The Status tab's counts are kept as the transient PHP keeps.
#[tokio::test]
async fn the_site_status_counts_are_php_s() {
    let counts = "counts[good]=5&counts[recommended]=1&counts[critical]=0";
    ajax(
        "health-check-site-status-result",
        "admin-ajax-site-status-result",
        counts,
        super::super::Ajax::Json("{\"success\":true}".into()),
    )
    .await;
}

/// The Events and News widget's two Ajax requests, answered without a
/// fetch: the feed loader prints PHP's error for each of the two blocked
/// feeds and nothing for another widget, and the events answer PHP's error
/// JSON.
#[tokio::test]
async fn the_events_widget_answers_without_a_fetch() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let primary = super::super::ajax_handler(b"dashboard-widgets").unwrap();
    // PHP 7.2's own output with `WP_HTTP_BLOCK_EXTERNAL` on.
    let both = "<div class=\"rss-widget\"><p><strong>RSS Error:</strong> WP HTTP Error: User has \
                blocked requests through HTTP to the URL: https://wordpress.org/news/feed/.</p></div>\
                <div class=\"rss-widget\"><p><strong>RSS Error:</strong> WP HTTP Error: User has \
                blocked requests through HTTP to the URL: https://planet.wordpress.org/feed/.</p></div>"
        .to_string();
    let get = fields("action=dashboard-widgets&widget=dashboard_primary");
    let first = asked("/hs-admin/admin-ajax", &get, &[]);
    let answer = primary(&mut write, &first, &Unread::default()).await;
    assert_eq!(answer.ok(), Some(super::super::Ajax::Text(both)));
    let get = fields("action=dashboard-widgets&widget=dashboard_right_now");
    let other = asked("/hs-admin/admin-ajax", &get, &[]);
    let answer = primary(&mut write, &other, &Unread::default()).await;
    assert_eq!(answer.ok(), Some(super::super::Ajax::Text(String::new())));
    let events = super::super::ajax_handler(b"get-community-events").unwrap();
    let post = fields("action=get-community-events");
    let sent = asked("/hs-admin/admin-ajax", &[], &post);
    let answer = events(&mut write, &sent, &Unread::default()).await;
    let error = r#"{"success":false,"data":{"error":"User has blocked requests through HTTP to the URL: https:\/\/api.wordpress.org\/events\/1.0\/."}}"#;
    assert_eq!(answer.ok(), Some(super::super::Ajax::Json(error.into())));
}

/// A quick draft's save shows to the next read of the post.
#[tokio::test(flavor = "multi_thread")]
async fn a_quick_draft_shows_to_the_next_read() {
    let saves = super::super::tests::Scratch::load().await;
    let mut write = saves.writer.begin().await.unwrap();
    let id = drafted(&mut write).await.unwrap();
    write.commit().await.unwrap();
    let post = async || saves.db.post(id).await.unwrap().unwrap();
    let query = format!(
        "action=post-quickdraft-save&post_ID={id}&post_type=post&post_title=A+quick+draft&content=Text"
    );
    let site = Unread::default();
    let save = saves.run((quickdraft_save, &site), ("", &query));
    let (was, now) = hyscribe_testkit::cache::through(&saves.db, post, save).await;
    assert_eq!(
        (was.status.as_str(), now.status.as_str()),
        ("auto-draft", "draft")
    );
    assert_eq!(now.title, b"A quick draft");
}
