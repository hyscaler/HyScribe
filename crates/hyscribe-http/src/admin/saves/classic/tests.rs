// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_config::Constants;
use hyscribe_testkit::fixture_database;

use super::*;
use crate::admin::saves::posts::tests::own_posts;
use crate::admin::saves::tests::unread::Unread;
use crate::admin::saves::tests::{SITE, acted, asked, fields, settled, turn, types, writer};
use crate::admin::saves::{ajax_handler, handler};

const HOME: &str = "http://site.test";

fn linked(content: &str) -> Option<String> {
    let link = |id| format!("http://site.test/file-{id}/").into_bytes();
    attachment_links(content.as_bytes(), HOME, &link).map(|fixed| text(&fixed))
}

/// A link is the shortest text up to a closing tag that holds a character at
/// least, whole when its address stands last.
#[test]
fn an_attachment_s_link_is_read_whole() {
    let link = "<a rel=\"wp-att-7\" href=\"http://site.test/?attachment_id=7\">";
    let fixed = "<a rel=\"wp-att-7\" href=\"http://site.test/file-7/\">";
    assert_eq!(
        linked(&format!("- {link}b</a>")),
        Some(format!("- {fixed}b</a>"))
    );
    let empty = "</a> <a href=\"#\">c</a> ";
    assert_eq!(
        linked(&format!("- {link}{empty}{link}d</a>")),
        Some(format!("- {fixed}{empty}{fixed}d</a>"))
    );
    // The next link is looked for after the last one's end.
    let within = "<a b</a> ";
    assert_eq!(
        linked(&format!("- {link}{within}{link}d</a>")),
        Some(format!("- {fixed}{within}{fixed}d</a>"))
    );
    assert_eq!(linked(&format!("- {link}</a>")), None);
}

/// `_fix_attachment_links()` gives a link its attachment's permalink only
/// where `href` and `rel` name the same attachment of the site.
#[test]
fn attachment_links_take_the_permalink() {
    let anchor = |href: &str, rel: &str| format!("a <a href={href} rel={rel}>b</a> c");
    let fixed = linked(&anchor(
        "\"http://site.test/?attachment_id=7\"",
        "\"attachment wp-att-7\"",
    ));
    assert_eq!(
        fixed.as_deref(),
        Some("a <a href=\"http://site.test/file-7/\" rel=\"attachment wp-att-7\">b</a> c")
    );
    // Single quotes stay, and the scheme is not compared.
    let fixed = linked(&anchor(
        "'https://site.test/?attachment_id=7'",
        "'wp-att-7'",
    ));
    assert_eq!(
        fixed.as_deref(),
        Some("a <a href='http://site.test/file-7/' rel='wp-att-7'>b</a> c")
    );
    for (href, rel) in [
        ("\"http://site.test/?attachment_id=7\"", "\"wp-att-8\""),
        ("\"http://site.test/?attachment_id=7\"", "\"attachment\""),
        ("\"http://site.test/?attachment_id=7\"", "wp-att-7"),
        ("\"http://other.test/?attachment_id=7\"", "\"wp-att-7\""),
        ("\"http://site.test/?attachment_id=x\"", "\"wp-att-0\""),
        ("\"http://site.test/?attachment_id=7'", "\"wp-att-7\""),
        ("http://site.test/?attachment_id=7", "\"wp-att-7\""),
        ("\"http://site.test/?p=7\"", "\"wp-att-7\""),
    ] {
        assert_eq!(linked(&anchor(href, rel)), None, "{href} {rel}");
    }
    for cut in [
        "<a href=>b</a>",
        "<a href=",
        "<a href=\"x",
        "<a href=\"x\"",
        "<a >x",
        "<a >",
    ] {
        assert_eq!(linked(cut), None, "{cut}");
    }
    // The second of two links, and the same link twice.
    let one = "<a href=\"http://site.test/?attachment_id=7\" rel=\"wp-att-7\">b</a>";
    let fixed = linked(&format!("<a href=\"/\">x</a>{one}{one}")).unwrap();
    assert_eq!(fixed.matches("/file-7/").count(), 2);
}

/// A link is changed wherever it stands, inside one left open before it too,
/// as `str_replace()` finds it.
#[test]
fn a_link_is_changed_inside_an_open_one() {
    let link = |to: &str| format!("<a href=\"http://site.test/{to}\" rel=\"wp-att-7\">b</a>");
    let (plain, fixed) = (link("?attachment_id=7"), link("file-7/"));
    let content = |link: &str| format!("<a name=\"x\">{link} c {link}<a name=\"y\">d</a>e");
    assert_eq!(linked(&content(&plain)), Some(content(&fixed)));
}

/// As many links as a post holds are changed in linear time, and as many
/// addresses without a quote are passed over in it.
#[test]
fn many_attachment_links_are_changed_in_linear_time() {
    let many = |to: &dyn Fn(usize) -> String| -> String {
        let links = (1..=40_000).map(|n| {
            let to = to(n);
            format!("<a href=\"http://site.test/{to}\" rel=\"wp-att-{n}\">b</a>")
        });
        links.collect()
    };
    let started = std::time::Instant::now();
    let fixed = linked(&many(&|n| format!("?attachment_id={n}")));
    assert!(fixed == Some(many(&|n| format!("file-{n}/"))));
    let bare = "href=".repeat(200_000);
    assert_eq!(linked(&format!("<a {bare}\">b</a>")), None);
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}

/// The first `rel` with a quote that names an attachment counts, and the
/// last number in it.
#[test]
fn a_rel_attribute_names_its_attachment() {
    for (attributes, id) in [
        ("rel=\"wp-att-12\"", 12),
        ("rel=x rel='a wp-att-3'", 3),
        ("rel=\"tag\" rel=\"wp-att-4\"", 4),
        ("rel=\"wp-att-1 wp-att-2\"", 2),
        ("rel=\"wp-att-5", 5),
        ("rel=\"wp-att-x\"", 0),
        ("rel=", 0),
        ("", 0),
    ] {
        assert_eq!(rel_id(attributes.as_bytes()), id, "{attributes}");
    }
}

/// What the classic form does not send, or sends as text, is refused.
#[test]
fn other_fields_than_the_form_s_are_refused() {
    let sent = |name: &str, value: Value| {
        let mut data = Data(Vec::new());
        data.set(name, value);
        sent_by_the_form(&data).is_ok()
    };
    let word = || Value::String(b"x".to_vec());
    for name in ["_format_link_url", "id3_artist", "tags_input"] {
        assert!(!sent(name, word()), "{name}");
    }
    for name in ["content", "metakeyinput", "post_title"] {
        assert!(sent(name, word()), "{name}");
        assert!(!sent(name, Value::Array(Vec::new())), "{name}");
    }
    for name in ["meta", "metavalue"] {
        assert!(sent(name, Value::Array(Vec::new())), "{name}");
    }
}

/// The time of the actions, after every date of the fixture.
const NOW: i64 = 1_800_000_000;

/// The form of the ticket `id`, `more` over its fields.
fn form(id: u64, more: &str) -> String {
    format!(
        "action=editpost&originalaction=editpost&post_type=ext_ticket&post_ID={id}&post_title=Kept&content=Its+text&excerpt=&post_author=1&comment_status=open&{more}"
    )
}

/// The classic editor's actions save nothing where one of their statements
/// fails, and answer as PHP does what each request asks for.
#[tokio::test(flavor = "multi_thread")]
async fn an_action_of_the_classic_editor_is_whole_or_nothing() {
    let _turn = turn().await;
    let writer = &writer().await;
    let fixture = fixture_database();
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&fixture.host)
        .port(fixture.port)
        .database(&fixture.name)
        .username(&fixture.user)
        .password(fixture.password.expose());
    let mut conn = <hyscribe_db::Connection as sqlx::Connection>::connect_with(&options)
        .await
        .unwrap();
    let mut outer = sqlx::Connection::begin(&mut conn).await.unwrap();
    let conn = sqlx::Acquire::acquire(&mut outer).await.unwrap();
    let tickets = [
        (8961, "ext_ticket", "publish"),
        (8962, "ext_ticket", "draft"),
        (8963, "ext_ticket", "draft"),
        (8964, "ext_closed", "publish"),
        (8965, "ext_ticket", "publish"),
        (8966, "ext_closed", "draft"),
    ];
    own_posts(writer, conn, (&tickets, &[])).await.unwrap();
    for loops in [
        "UPDATE wp_posts SET post_status = 'auto-draft' WHERE ID IN (8963, 8966)",
        "UPDATE wp_posts SET post_type = 'ext_unwritable' WHERE ID = 8965",
        "INSERT INTO wp_terms (term_id, name, slug) VALUES (8971, 'A', 'a'), (8972, 'B', 'b')",
        "INSERT INTO wp_term_taxonomy (term_id, taxonomy, description, parent) VALUES (8971, 'category', '', 8972), (8972, 'category', '', 8971)",
    ] {
        sqlx::query(loops).execute(&mut *conn).await.unwrap();
    }
    let mut write = writer.begin_on(conn).await.unwrap();
    let mut rows = Vec::new();
    for (post, key) in [
        (8961, "size"),
        (8961, "colour"),
        (8961, "_hidden"),
        (8962, "size"),
    ] {
        let value = Value::String(b"1".to_vec());
        let row = add_metadata(&mut write, Meta::Post, post, key, &value, false).await;
        rows.push(row.unwrap().unwrap());
    }
    let pretty = Value::String(b"/%postname%/".to_vec());
    hyscribe_write::options::update_option(&mut write, "permalink_structure", &pretty, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let [size, colour, protected, other] = rows[..] else {
        panic!("{rows:?}");
    };
    let site = Unread(Constants::default(), false, None, None);
    let mut act = async |user: u64, screen: &str, query: &str, body: &str| {
        let (get, post) = (fields(query), fields(body));
        let uri = format!("/hs-admin/{screen}?{query}");
        let asked = Asked {
            user,
            now: NOW,
            ..asked(&uri, &get, &post)
        };
        let action = hyscribe_admin::actions::action(screen, &asked);
        let answer = async {
            if screen == "admin-ajax" {
                let handler = ajax_handler(&action).unwrap();
                let saved = acted(writer, conn, (handler, &site), &asked).await;
                saved.map(|saved| format!("{saved:?}"))
            } else {
                let handler = handler(screen, &action).unwrap();
                let saved = acted(writer, conn, (handler, &site), &asked).await;
                saved.map(|saved| format!("{saved:?}"))
            }
        };
        hyscribe_model::hooks::within(Some(types::request()), answer).await
    };
    let link = format!("<a href=\"{SITE}/?attachment_id=7\" rel=\"wp-att-7\">it</a>");
    let link = text(&hyscribe_phpser::rawurlencode(link.as_bytes()));
    let linked = form(
        8961,
        &format!(
            "content={}&save=Update&meta[{size}][key]=size&meta[{size}][value]=2&meta[{other}][key]=size&meta[{other}][value]=3&meta[{protected}][key]=shown&meta[{protected}][value]=4&deletemeta[{colour}]=Delete&deletemeta[x]=Delete&metakeyselect=%23NONE%23&metakeyinput=weight&metavalue=5&visibility=public",
            link
        ),
    );
    let saved = act(1, "post", "", &linked).await.unwrap();
    assert!(saved.contains("message=1"), "{saved}");
    let locked = act(1, "post", "post=8961&action=edit&get-post-lock=1", "").await;
    assert!(locked.unwrap().contains("post?post=8961&action=edit"));
    let preview =
        |id: u64, more: &str| form(id, more).replace("action=editpost&", "action=preview&");
    let shown = act(
        1,
        "post",
        "",
        &preview(8961, "post_title=New&_thumbnail_id=0"),
    )
    .await;
    let shown = shown.unwrap();
    assert!(
        shown.contains("preview_id=8961&preview_nonce=nonce-post_preview_8961&_thumbnail_id=-1"),
        "{shown}"
    );
    let again = act(
        1,
        "post",
        "",
        &preview(8961, "post_title=Newer&_thumbnail_id=7"),
    )
    .await;
    assert!(again.unwrap().contains("_thumbnail_id=7"));
    let own = act(1, "post", "", &preview(8962, "post_status=draft")).await;
    assert!(own.unwrap().ends_with("/?p=8962\")"));
    for (user, id, more, said) in [
        (0, 8961, "", "Sorry, you are not allowed to edit this post."),
        (
            1,
            8961,
            "edit_date=1&aa=2026&mm=02&jj=31&hh=1&mn=1&ss=1",
            "Invalid date.",
        ),
        (
            1,
            8962,
            "edit_date=1&aa=2026&mm=02&jj=31&hh=1&mn=1&ss=1",
            "Invalid date.",
        ),
    ] {
        let died = act(user, "post", "", &preview(id, more)).await.unwrap();
        assert_eq!(died, format!("Died({said:?})"));
    }
    let add = |id: u64, more: &str| format!("action=add-meta&post_id={id}&{more}");
    let change = |row: u64, key: &str, value: &str| {
        format!("action=add-meta&meta[{row}][key]={key}&meta[{row}][value]={value}")
    };
    let provided = "Text(\"Please provide a custom field value.\")";
    for (body, said) in [
        (
            add(8961, "metakeyselect=%23NONE%23&metakeyinput="),
            "Text(\"1\")",
        ),
        (add(8961, "metakeyinput=_mine&metavalue=1"), provided),
        (
            add(8961, "metakeyinput=height&metavalue=1"),
            "changed: false",
        ),
        (
            add(8963, "metakeyinput=height&metavalue=1"),
            "changed: false",
        ),
        (
            change(size, "+", "1"),
            "Text(\"Please provide a custom field name.\")",
        ),
        (change(999_999, "size", "1"), "Text(\"0\")"),
        (change(protected, "size", "1"), "Text(\"-1\")"),
        (change(size, "_size", "1"), "Text(\"-1\")"),
        (change(size, "size", "9"), "changed: true"),
        (change(size, "size", "9"), "changed: true"),
        (format!("action=delete-meta&id={protected}"), "Text(\"-1\")"),
        (format!("action=delete-meta&id={size}"), "Text(\"1\")"),
        (format!("action=delete-meta&id={size}"), "Text(\"1\")"),
        (
            "action=add-category&newcategory=One,,Two,One&newcategory_parent=1&post_category[]=1"
                .into(),
            "under: Some(1)",
        ),
        (
            "action=add-category&newcategory=Three&newcategory_parent=-1".into(),
            "chosen: [",
        ),
    ] {
        let answer = act(1, "admin-ajax", "", &body).await.unwrap();
        assert!(answer.contains(said), "{body}: {answer}");
    }
    // What the forms do not send is not ported.
    for (screen, body) in [
        ("post", form(8961, "meta[1][key][]=x&meta[1][value]=1")),
        ("post", form(8961, "tags_input=x")),
        ("post", form(8965, "save=Update")),
        ("post", preview(8961, "content[]=x")),
        ("post", preview(8961, "edit_date=1&aa=x")),
        ("post", preview(8965, "")),
        ("post", preview(8964, "")),
        ("post", preview(1, "")),
        ("admin-ajax", add(8961, "metakeyinput[]=x")),
        ("admin-ajax", add(8966, "metakeyinput=height&metavalue=1")),
        (
            "admin-ajax",
            change(size, "", "1").replace("[key]", "[key][]"),
        ),
        ("admin-ajax", "action=add-meta&meta=x".into()),
        ("admin-ajax", "action=add-category&newcategory[]=x".into()),
        (
            "admin-ajax",
            "action=add-category&newcategory=x&newcategory_parent=99999".into(),
        ),
        (
            "admin-ajax",
            "action=add-category&newcategory=x&newcategory_parent=8971".into(),
        ),
    ] {
        let answer = act(1, screen, "", &body).await;
        assert!(
            matches!(answer, Err(Error::Unported(_))),
            "{body}: {answer:?}"
        );
    }
    let plain = act(1, "post", "", &form(8961, "save=Update")).await;
    assert!(plain.unwrap().contains("message=1"));
    // What the post holds already is no autosave, and the address names none.
    let same = act(1, "post", "", &preview(8961, "_thumbnail_id=7")).await;
    let same = same.unwrap();
    assert!(same.ends_with("/?p=8961\")"), "{same}");
    let again = act(1, "post", "", &preview(8961, "post_title=Newer")).await;
    assert!(again.unwrap().contains("preview_id=8961"));
    // The heartbeat's autosave.
    let mut beat = async |user: u64, sent: &str| {
        let sent = parse(sent);
        let request = asked("/hs-admin/admin-ajax", &[], &[]);
        let asked = Asked {
            user,
            now: NOW,
            ..request
        };
        let saved = settled(async |budget| {
            let mut write = writer.begin_on(conn).await?;
            write.fail_after(budget);
            let saved = heartbeat_autosave(&mut write, (&asked, &site), &sent).await?;
            write.commit().await.map(|()| saved).map_err(Error::from)
        });
        hyscribe_model::hooks::within(Some(types::request()), saved).await
    };
    let autosave = |id: u64, more: &str| {
        format!(
            "post_id={id}&post_type=ext_ticket&post_title=Typed&content=More&excerpt=&_wpnonce=nonce-update-post_{id}&{more}"
        )
    };
    let bad_date = "edit_date=1&aa=2026&mm=02&jj=31&hh=1&mn=1&ss=1";
    let failed = |message: &str| Ok((false, message.to_string()));
    let invalid = "Invalid date.";
    for (user, sent, said) in [
        (
            1,
            autosave(8961, "_wpnonce=no"),
            failed("Error while saving."),
        ),
        (
            0,
            autosave(8961, ""),
            failed("Sorry, you are not allowed to edit this item."),
        ),
        (1, autosave(8961, bad_date), failed(invalid)),
        (1, autosave(8962, bad_date), Err(invalid)),
        (
            1,
            autosave(8961, "content=Its+text&post_title=Kept"),
            failed("Error while saving."),
        ),
    ] {
        assert_eq!(beat(user, &sent).await.unwrap(), said, "{sent}");
    }
    for id in [8961, 8961, 8962, 8963] {
        let (saved, message) = beat(1, &autosave(id, "catslist=1,2"))
            .await
            .unwrap()
            .unwrap();
        assert!(saved && message.starts_with("Draft saved at "), "{message}");
    }
    for sent in [
        "=x".to_string(),
        autosave(8961, "tags_input=x"),
        autosave(1, ""),
    ] {
        let answer = beat(1, &sent).await;
        assert!(
            matches!(answer, Err(Error::Unported(_))),
            "{sent}: {answer:?}"
        );
    }
}

/// The value `$_POST` has of `sent` as an array's fields, or the text after `=`.
fn parse(sent: &str) -> Value {
    match sent.strip_prefix('=') {
        Some(text) => Value::String(text.as_bytes().to_vec()),
        None => Value::Array(fields(sent)),
    }
}
