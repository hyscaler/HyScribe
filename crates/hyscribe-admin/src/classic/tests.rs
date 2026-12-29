// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the pages recorded from PHP leave out of the classic editor and of
//! its Ajax answers.

use hyscribe_model::{Term, TermOrder};
use hyscribe_phpser::json_decode;

use super::ajax::{
    added_terms, comments_xml, links_json, permalink_html, tag_search, taxonomy_labels,
    thumbnail_html, tree,
};
use super::*;
use crate::tests::{Role, SITE};

impl ClassicSite for Role {
    fn meta_entries(&self, _: u64) -> Vec<(u64, Vec<u8>, Vec<u8>)> {
        if self.variant() == "e5kept" {
            return vec![(2, b"_hidden".to_vec(), b"x".to_vec())];
        }
        let entries: [(u64, &[u8], &[u8]); 5] = [
            (1, b"size", b"L"),
            (2, b"_hidden", b"x"),
            (3, b"list", b"a:1:{i:0;i:1;}"),
            (4, b"text", b"s:3:\"a&b\";"),
            (5, b"broken", b"a:1:{"),
        ];
        entries
            .map(|(id, key, value)| (id, key.to_vec(), value.to_vec()))
            .to_vec()
    }
    fn meta_keys(&self) -> Vec<Vec<u8>> {
        if self.variant() == "e5boxesover" {
            return Vec::new();
        }
        vec![b"size10".to_vec(), b"_hidden".to_vec(), b"size9".to_vec()]
    }
    fn can_meta(&self, _: &str, _: u64, key: &[u8]) -> bool {
        key != b"broken"
    }
    fn pings(&self, _: u64) -> (Vec<u8>, Vec<u8>) {
        (b"http://a.test\nhttp://b.test".to_vec(), Vec::new())
    }
    fn sample(&self, post: &Post) -> (String, Vec<u8>) {
        (format!("{SITE}/%postname%/"), post.name.clone())
    }
    fn featured_images(&self, _: &str) -> bool {
        true
    }
}

fn ticket(status: &str) -> Post {
    Post {
        id: 9801,
        author: 1,
        date: "2026-11-02 10:00:00".into(),
        date_gmt: "2026-11-02 10:00:00".into(),
        modified: "2026-11-02 10:00:00".into(),
        modified_gmt: "2026-11-02 10:00:00".into(),
        title: b"A ticket".to_vec(),
        name: b"a-ticket".to_vec(),
        status: status.into(),
        post_type: "ext_ticket".into(),
        ..Post::default()
    }
}

/// The page of `post` for `site`, opened by `query`.
fn page(site: &Role, post: &Post, opened: &Opened) -> String {
    opened_in(site, post, opened).unwrap()
}

/// [`page`], none where the editor has no page of `post`.
fn opened_in(site: &Role, post: &Post, opened: &Opened) -> Option<String> {
    sent_to(b"curl", (site, post, opened))
}

/// [`opened_in`] as the browser `user_agent` gets it.
fn sent_to(user_agent: &[u8], (site, post, opened): (&Role, &Post, &Opened)) -> Option<String> {
    let browser = Browser {
        user_agent,
        mobile_hint: None,
        isolated: false,
    };
    let uri = "/hs-admin/post?post=9801&action=edit";
    let canonical = format!("{SITE}{uri}");
    let request = Request {
        canonical: &canonical,
        origin: SITE,
        uri,
        browser: &browser,
    };
    classic_editor(site, post, opened, &request)
}

/// The part of `page` from `start` to `end`.
fn part<'a>(page: &'a str, start: &str, end: &str) -> &'a str {
    let (_, rest) = page.split_once(start).unwrap_or_else(|| panic!("{page}"));
    rest.split_once(end).unwrap().0
}

/// A status core does not know has no name, and with `EMPTY_TRASH_DAYS=0`
/// the post is deleted.
#[test]
fn the_publish_box_names_what_core_knows() {
    let item = |status: &str| Post {
        post_type: "ext_item".into(),
        ..ticket(status)
    };
    let opened = Opened::default();
    let shown = page(&Role("own:administrator"), &item("ext-paid"), &opened);
    let status = part(&shown, "id=\"post-status-display\">", "</span>");
    assert_eq!(status.trim(), "");
    assert!(shown.contains("action=trash&amp;_wpnonce="));
    assert!(shown.contains(">Move to Trash</a>"));
    let shown = page(&Role("e0own:administrator"), &item("draft"), &opened);
    assert!(shown.contains("action=delete&amp;_wpnonce="));
    assert!(shown.contains(">Delete permanently</a>"));
}

/// The editor and the excerpt's box hold what the post does.
#[test]
fn the_form_holds_the_content_and_the_excerpt() {
    let post = Post {
        content: b"Its <b>words</b>".to_vec(),
        excerpt: b"In \"short\"".to_vec(),
        ..ticket("draft")
    };
    let shown = page(&Role("e5own:administrator"), &post, &Opened::default());
    let excerpt = part(&shown, "id=\"excerpt\">", "</textarea>");
    assert_eq!(excerpt, "In &quot;short&quot;");
    let content = part(&shown, "id=\"content\">", "</textarea>");
    assert_eq!(content, "Its &lt;b&gt;words&lt;/b&gt;");
}

/// A draft dated this very second is published, one of the next is scheduled.
#[test]
fn a_draft_is_scheduled_only_past_now() {
    let button = |second: &str| {
        let draft = Post {
            date_gmt: format!("2026-11-12 16:13:{second}"),
            ..ticket("draft")
        };
        let site = Role("e5own:administrator");
        let shown = page(&site, &draft, &Opened::default());
        part(&shown, "id=\"original_publish\" value=\"", "\"").to_string()
    };
    assert_eq!([button("20"), button("21")], ["Publish", "Schedule"]);
}

/// A post's address shows where its type is public, not where only its
/// pages are.
#[test]
fn a_type_that_is_not_public_has_no_permalink_shown() {
    let shown = |kind: &str| {
        let post = Post {
            post_type: kind.into(),
            ..ticket("publish")
        };
        let site = Role("mixed:administrator");
        page(&site, &post, &Opened::default())
    };
    let slug_box = "id=\"edit-slug-box\"";
    assert!(shown("ext_item").contains(slug_box));
    let door = shown("ext_door");
    assert!(!door.contains(slug_box));
    // Without an editor of its own, the page has the one of a comment.
    assert!(door.contains("id=\"quicktags-js\""), "{door}");
    assert!(!door.contains("id=\"wp-content-wrap\""));
}

/// Revisions of one second are listed by ID, and a protected post's password
/// is kept from the hooks.
#[test]
fn a_post_s_revisions_and_password_are_read_as_php_reads_them() {
    revisions(&Role("own:administrator"), 9801);
    let query = crate::tests::POST_QUERIES.with_borrow(|queries| queries.last().cloned());
    let order = query.map(|query| query.order);
    assert_eq!(
        order,
        Some(vec![(OrderBy::Date, false), (OrderBy::Id, false)])
    );
    let locked = Post {
        password: b"secret".to_vec(),
        ..ticket("publish")
    };
    assert_eq!(hook_post(&locked), hook_post(&ticket("publish")));
}

/// Prints the name of each of the hooks where it is fired, given the post.
struct Printer(&'static [&'static str], Value);

impl hooks::Dispatch for Printer {
    fn attached(&self, hook: &str) -> bool {
        self.0.contains(&hook)
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
    fn printing(
        &self,
        hook: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        if !self.attached(hook) {
            return core(None);
        }
        assert_eq!(args, std::slice::from_ref(&self.1), "{hook}");
        format!("[{hook}]").into_bytes()
    }
}

/// The form's hooks print where `edit-form-advanced.php` and its boxes fire
/// them, each given the post.
#[test]
fn the_form_s_hooks_print_in_place() {
    const HOOKS: [&str; 12] = [
        "post_edit_form_tag",
        "edit_form_top",
        "edit_form_before_permalink",
        "edit_form_after_title",
        "edit_form_after_editor",
        "submitpost_box",
        "post_submitbox_minor_actions",
        "post_submitbox_misc_actions",
        "post_submitbox_start",
        "page_attributes_misc_attributes",
        "edit_form_advanced",
        "dbx_post_sidebar",
    ];
    let lease = Post {
        post_type: "ext_lease".into(),
        ..ticket("publish")
    };
    let printer: std::sync::Arc<dyn hooks::Dispatch> =
        std::sync::Arc::new(Printer(&HOOKS, hook_post(&lease)));
    let shown = hooks::scoped(&printer, || {
        page(&Role("e5own:administrator"), &lease, &Opened::default())
    });
    let mut at = Vec::new();
    for hook in HOOKS {
        let found: Vec<usize> = shown
            .match_indices(&format!("[{hook}]"))
            .map(|(at, _)| at)
            .collect();
        assert_eq!(found.len(), 1, "{hook}");
        at.extend(found);
    }
    assert!(at.is_sorted(), "{at:?}");
}

/// `add_meta_box()` with the id of a box already there keeps core's in the
/// `core` priority, moves it to another place or takes its own.
#[test]
fn an_extension_s_box_takes_the_place_of_core_s() {
    let shown = page(
        &Role("e5boxesover:administrator"),
        &ticket("publish"),
        &Opened::default(),
    );
    assert!(shown.contains(">Excerpt</h2>") && !shown.contains("Not This"));
    let advanced = part(&shown, "id=\"advanced-sortables\"", "id=\"wpfooter\"");
    let moved = advanced.find("Moved Box").unwrap();
    assert!(advanced.find("Ext First Box").unwrap() < moved);
    assert!(advanced.contains("Box commentstatusdiv of post 9801"));
    assert_eq!(shown.matches("id=\"commentstatusdiv\"").count(), 1);
    assert_eq!(shown.matches("id=\"ext_box_normal\"").count(), 1);
    assert!(shown.find("Ext New Box").unwrap() < shown.find("Ext Second Box").unwrap());
    assert!(!shown.contains("Ext Normal Box"));
    // The site has no key to offer for a custom field.
    assert!(shown.contains("id=\"metakeyinput\"") && !shown.contains("id=\"metakeyselect\""));
}

/// The box lists the fields the user may edit: none under a protected key,
/// nor an array or a value that does not unserialize to text.
#[test]
fn the_custom_fields_box_lists_texts() {
    let site = Role("e5own:administrator");
    let shown = page(&site, &ticket("draft"), &Opened::default());
    let table = part(&shown, "id='the-list'", "</table>");
    assert_eq!(table.matches("<tr id='meta-").count(), 2, "{table}");
    assert!(table.contains("cols='30'>L</textarea>"));
    assert!(table.contains("cols='30'>a&amp;b</textarea>"));
    let keys = part(&shown, "id=\"metakeyselect\"", "</select>");
    let nine = keys.find("size9").unwrap();
    assert!(nine < keys.find("size10").unwrap() && !keys.contains("_hidden"));
}

/// A revision that is gone leaves its notice without a date, and an unknown
/// number has none.
#[test]
fn a_notice_is_said_only_where_core_has_one() {
    let site = Role("e5own:administrator");
    for (message, revision, said) in [
        ("5", Some("77"), Some("Post restored to revision from .")),
        ("-4", None, Some("Post updated.")),
        ("99", None, None),
        ("x", None, None),
    ] {
        let opened = Opened {
            message: Some(message),
            revision,
            ..Opened::default()
        };
        let shown = page(&site, &ticket("publish"), &opened);
        let found = shown.contains("id=\"message\"");
        assert_eq!(found, said.is_some(), "{message}");
        assert!(said.is_none_or(|said| shown.contains(said)), "{message}");
    }
}

/// A post is restored from a revision of its own: the address names no other
/// post's.
#[test]
fn a_notice_dates_a_revision_of_the_post_only() {
    let site = Role("e5kept:administrator");
    for (revision, dated) in [("77", true), ("78", false), ("79", false)] {
        let opened = Opened {
            message: Some("5"),
            revision: Some(revision),
            ..Opened::default()
        };
        let shown = page(&site, &ticket("publish"), &opened);
        let said = part(&shown, "restored to revision from ", "</p>");
        assert_eq!(said != ".", dated, "{revision}: {said}");
    }
}

/// The text an address gives a new post stays text where it has a tag, in
/// each field a browser reads as it is; other text is as PHP prints it.
#[test]
fn a_new_post_s_text_from_its_address_stays_text() {
    let post = Post {
        title: b"A &lt;b&gt;bold&lt;/b&gt; name".to_vec(),
        excerpt: b"Tom &amp; Jerry".to_vec(),
        content: b"&lt;p&gt;One&lt;/p&gt;".to_vec(),
        ..ticket("auto-draft")
    };
    let made = |made| {
        let opened = Opened {
            new: made,
            ..Opened::default()
        };
        page(&Role("e5own:administrator"), &post, &opened)
    };
    let shown = made(true);
    assert!(shown.contains("value=\"A &amp;lt;b&amp;gt;bold&amp;lt;/b&amp;gt; name\""));
    let excerpt = part(&shown, "id=\"excerpt\">", "</textarea>");
    assert_eq!(excerpt, "Tom &amp; Jerry");
    let content = part(&shown, "id=\"content\">", "</textarea>");
    assert_eq!(content, "&amp;lt;p&amp;gt;One&amp;lt;/p&amp;gt;");
    let excerpt = part(&made(false), "id=\"excerpt\">", "</textarea>").to_string();
    assert_eq!(excerpt, "Tom &amp;amp; Jerry");
}

/// The dialog of links takes what the site shows, a page at a time.
#[test]
fn the_link_dialog_names_each_type() {
    let site = Role("administrator");
    let json = links_json(&site, None, 1, &|_| None);
    let entries = json_decode(json.strip_suffix(b"\n").unwrap()).unwrap();
    let entries = entries.as_array().unwrap();
    assert!(!entries.is_empty());
    let info: Vec<_> = entries
        .iter()
        .map(|(_, entry)| text(entry.get_str("info").unwrap().as_bytes().unwrap()))
        .collect();
    assert!(info.contains(&"Page".to_string()), "{info:?}");
    assert_eq!(
        links_json(&site, Some(b"no such words here"), 1, &|_| None),
        b"false\n"
    );
    assert_eq!(links_json(&site, None, 9, &|_| None), b"false\n");
    assert_eq!(links_json(&site, None, u64::MAX, &|_| None), b"false\n");
    links_json(&site, Some(b"open doors"), 1, &|_| None);
    let query = crate::tests::POST_QUERIES.with_borrow(|queries| queries.last().cloned());
    let query = query.unwrap();
    assert_eq!((&*query.sentence, query.search_count), ("open doors", 2));
    let order = [(OrderBy::Relevance, false), (OrderBy::Date, false)];
    assert_eq!(query.order, order);
}

/// A term's tree is the term, then each below it after its parent; terms
/// that are each other's parents are listed once.
#[test]
fn a_tree_holds_each_term_below_once() {
    let terms = [(1, 0), (2, 0), (3, 1), (4, 3), (5, 1), (6, 7), (7, 6)].map(|(id, parent)| Term {
        id,
        parent,
        ..Term::default()
    });
    let ids = |id| -> Vec<u64> { tree(&terms, id).iter().map(|term| term.id).collect() };
    assert_eq!(ids(1), [1, 3, 4, 5]);
    assert_eq!(ids(2), [2]);
    assert_eq!(ids(6), [6, 7]);
    assert!(ids(8).is_empty());
}

/// The tags are searched by what follows the last comma, two bytes at the
/// least.
#[test]
fn tags_are_searched_by_the_last_name() {
    let site = Role("terms:administrator");
    let category = ("category", &Value::Null);
    let all = tag_search(&site, category, b"at", 0);
    assert!(tag_search(&site, category, b"at, x ", 0).is_empty());
    let asked = |number: i64| {
        crate::tests::TERM_QUERIES.with_borrow_mut(Vec::clear);
        tag_search(&site, category, b"one, at ", number);
        crate::tests::TERM_QUERIES.with_borrow(|queries| {
            let query = queries.last().unwrap();
            assert_eq!(query.name_like.as_deref(), Some("at"));
            assert_eq!(query.taxonomy, "category");
            assert_eq!(query.order, Some((TermOrder::Name, false)));
            query.limit
        })
    };
    assert_eq!((asked(0), asked(3), asked(-3)), (None, Some(3), Some(3)));
    drop(all);
}

#[test]
fn a_taxonomy_has_its_own_labels() {
    let own = crate::menu::MenuUser::own_taxonomies(&Role("e5own:administrator"));
    let of = |name: &str| {
        let found = taxonomy_labels(name, &own);
        found.map(|(labels, hierarchical)| (labels.not_found, hierarchical))
    };
    assert_eq!(of("category"), Some(("No categories found.".into(), true)));
    assert_eq!(of("post_tag"), Some(("No tags found.".into(), false)));
    assert_eq!(of("ext_label").map(|(_, tree)| tree), Some(true));
    assert_eq!(of("ext_other"), None);
}

/// The answer holds the tree of the term added under, or no term where none
/// was added, and the parents in both.
#[test]
fn an_added_term_is_answered_with_its_tree() {
    let site = Role("administrator");
    let (labels, _) = taxonomy_labels("category", &[]).unwrap();
    let of = |under| added_terms(&site, ("category", &labels, true), under, &[1]);
    let added = of(Some(1));
    assert!(added.contains("<category id='1' position='-1'>"), "{added}");
    assert!(added.contains("name=\"post_category[]\""), "{added}");
    assert!(added.contains("checked='checked'"), "{added}");
    let none = of(None);
    assert!(none.contains("<object id='0' position='1'>"), "{none}");
    assert!(none.contains("<response_data><![CDATA[]]>"), "{none}");
    for answer in [added, none] {
        assert!(answer.contains("<newcat_parent><![CDATA[<select  name='newcategory_parent'"));
    }
}

/// A name typed for the permalink is made a slug: of the title where it is
/// empty, else the post's ID where nothing is left of it.
#[test]
fn the_sample_permalink_takes_the_name_asked() {
    let site = Role("e5own:administrator");
    let post = ticket("publish");
    let name = |title: &str, slug: Option<&str>| {
        let html = permalink_html(&site, &post, (title.as_bytes(), slug.map(str::as_bytes)));
        part(&html, "id=\"editable-post-name-full\">", "<").to_string()
    };
    assert_eq!(name("New", None), "a-ticket");
    assert_eq!(name("New", Some("My Name")), "my-name");
    assert_eq!(name("New Title", Some("")), "new-title");
    assert_eq!(name("???", Some("")), "9801");
}

/// The featured image's box of a post of no known type, or of a file whose
/// image is not ported, has no answer.
#[test]
fn a_thumbnail_is_answered_for_a_known_type() {
    let site = Role("e5own:administrator");
    let html = |post: &Post, image| {
        thumbnail_html(&site, post, image).map(|json| String::from_utf8(json).unwrap())
    };
    let none = html(&ticket("draft"), -1).unwrap();
    assert!(none.starts_with("{\"success\":true,\"data\":\""), "{none}");
    assert!(none.contains("Set featured image"), "{none}");
    assert_eq!(html(&ticket("draft"), 0).unwrap(), none);
    let other = Post {
        post_type: "ext_gone".into(),
        ..ticket("draft")
    };
    assert_eq!(html(&other, -1), None);
}

#[test]
fn the_comments_box_asks_ten_at_a_time() {
    let site = Role("administrator");
    let first = comments_xml(&site, 1, 0).unwrap();
    assert!(first.contains("<comments id='0' position='1'>"), "{first}");
    assert_eq!(crate::tests::COMMENTS_ASKED.get(), 10);
    assert_eq!(comments_xml(&site, 1, 10), None);
}

/// An autosave made after the post is told of where it says something else,
/// each field compared with the text the form is given.
#[test]
fn a_newer_autosave_is_compared_with_the_form() {
    let post = Post {
        title: b"A & b".to_vec(),
        content: b"One  & <b>two</b>".to_vec(),
        excerpt: b"In short".to_vec(),
        ..ticket("draft")
    };
    let saved = Post {
        id: 9802,
        name: b"9801-autosave-v1".to_vec(),
        title: b"A &amp; b".to_vec(),
        content: b"One & <b>two</b>".to_vec(),
        modified_gmt: "2026-11-02 10:00:01".into(),
        ..post.clone()
    };
    let read = |saved: &Post, rich| newer_autosave(&post, std::slice::from_ref(saved), rich);
    assert_eq!(read(&saved, true), Some((9802, false)));
    // Without the visual editor the content is given escaped.
    assert_eq!(read(&saved, false), Some((9802, true)));
    let escaped = Post {
        content: b"One &amp; &lt;b&gt;two&lt;/b&gt;".to_vec(),
        ..saved.clone()
    };
    assert_eq!(read(&escaped, false), Some((9802, false)));
    let other = b"other".to_vec();
    for changed in [
        Post {
            title: other.clone(),
            ..saved.clone()
        },
        Post {
            content: other.clone(),
            ..saved.clone()
        },
        Post {
            excerpt: other,
            ..saved.clone()
        },
    ] {
        assert_eq!(read(&changed, true), Some((9802, true)));
    }
    // Saved in the post's second, or no autosave.
    let same = Post {
        modified_gmt: post.modified_gmt.clone(),
        ..saved.clone()
    };
    assert_eq!(read(&same, true), None);
    assert_eq!(newer_autosave(&post, &[ticket("inherit")], true), None);
    assert_eq!(newer_autosave(&ticket("auto-draft"), &[saved], true), None);
}

/// The page tells of an autosave that says something else, lists one that
/// says the same no more, and gives an auto draft no title. A type nobody
/// registered has no page, and a featured file that is no image shows none.
#[test]
fn a_page_is_of_what_the_site_knows() {
    let site = Role("e5kept:administrator");
    let shown = |post: &Post| opened_in(&site, post, &Opened::default());
    let notice = "There is an autosave of this post that is more recent";
    let same = shown(&ticket("draft")).unwrap();
    assert!(!same.contains(notice) && same.contains("value=\"A ticket\""));
    let renamed = Post {
        title: b"Renamed".to_vec(),
        ..ticket("draft")
    };
    assert!(shown(&renamed).unwrap().contains(notice));
    assert!(!shown(&ticket("auto-draft")).unwrap().contains("A ticket"));
    let of = |kind: &str| Post {
        post_type: kind.into(),
        ..ticket("publish")
    };
    assert_eq!(shown(&of("ext_gone")), None);
    let file = shown(&of("ext_lease")).unwrap();
    let kept = part(&file, "<div id=\"postimagediv\"", "</div>\n</div>");
    assert!(kept.contains("Set featured image") && !kept.contains("<img"));
}

/// The boxes the user hid stay in the page, hidden, and the Custom Fields
/// box lists no field where every one is protected.
#[test]
fn a_hidden_box_and_a_box_without_fields() {
    let site = Role("e5kept:administrator");
    let shown = page(&site, &ticket("publish"), &Opened::default());
    let class = |id: &str| part(&shown, &format!("id=\"{id}\" class=\""), "\"").to_string();
    assert!(class("postexcerpt").contains("hide-if-js"), "{shown}");
    assert!(!class("slugdiv").contains("hide-if-js"));
    assert!(shown.contains("<table id=\"list-table\" style=\"display: none;\">"));
    assert_eq!(fields::meta_row(&site, (2, b"_hidden", b"x")), None);
}

/// `enter_title_here` is asked with the post, and callbacks of
/// `page_attributes_dropdown_pages_args` that answer no array leave core's.
#[test]
fn the_title_s_text_and_the_parents_are_asked_for() {
    let site = Role("e5own:administrator");
    let lease = Post {
        post_type: "ext_lease".into(),
        ..ticket("publish")
    };
    let look = || page(&site, &lease, &Opened::default());
    let answers = [
        ("enter_title_here", crate::page::text("Name <it>")),
        ("page_attributes_dropdown_pages_args", Value::Bool(false)),
    ];
    let (shown, fired) = hyscribe_testkit::hooks::recorded(&answers, look);
    assert!(shown.contains(">Name <it></label>"), "{shown}");
    let asked = |hook: &str| {
        let found = fired.iter().find(|(name, ..)| name == hook).unwrap();
        found.2.clone()
    };
    for (hook, _) in &answers {
        assert_eq!(asked(hook), [hook_post(&lease)], "{hook}");
    }
    let parents = |page: &str| part(page, "id=\"pageparentdiv\"", "menu_order").to_string();
    assert_eq!(parents(&shown), parents(&look()));
}

/// A post's status is named as the box does.
#[test]
fn the_publish_box_names_each_status() {
    let site = Role("e5own:administrator");
    for (status, named) in [
        ("private", "Privately Published"),
        ("future", "Scheduled"),
        ("pending", "Pending Review"),
    ] {
        let shown = page(&site, &ticket(status), &Opened::default());
        let shown = part(&shown, "id=\"post-status-display\">", "</span>");
        assert_eq!(shown.trim(), named);
    }
}

/// Gives the content's editor a class for TinyMCE's body.
struct Classed(&'static str);

impl hooks::Dispatch for Classed {
    fn attached(&self, hook: &str) -> bool {
        ["wp_editor_settings", "user_can_richedit"].contains(&hook)
    }
    fn filter(&self, hook: &str, mut value: Value, _: &[Value]) -> Value {
        if hook == "user_can_richedit" {
            return Value::Bool(true);
        }
        let class = Value::String(self.0.into());
        hyscribe_phpser::wp_array_set(&mut value, &["tinymce", "body_class"], class);
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

/// The settings of an editor without TinyMCE.
struct Plain;

impl hooks::Dispatch for Plain {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_editor_settings"
    }
    fn filter(&self, _: &str, mut value: Value, _: &[Value]) -> Value {
        hyscribe_phpser::wp_array_set(&mut value, &["tinymce"], Value::Bool(false));
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

/// The content is escaped once for its field, with TinyMCE, without it and in
/// a browser it does not run in, but a new post's keeps its tags as text.
#[test]
fn the_content_s_field_holds_the_text_of_an_address_in_every_editor() {
    let held = |agent: &[u8], new, content: &[u8]| {
        let post = Post {
            content: content.to_vec(),
            ..ticket("draft")
        };
        let opened = Opened {
            new,
            ..Opened::default()
        };
        let role = Role("e5own:administrator");
        let shown = sent_to(agent, (&role, &post, &opened)).unwrap();
        let shown = part(&shown, "<textarea class=\"wp-editor-area\"", "</textarea>");
        shown.split_once("id=\"content\">").unwrap().1.to_string()
    };
    let every = |new, content: &[u8]| {
        let firefox = b"Mozilla/5.0 (X11; rv:120.0) Gecko/20100101 Firefox/120.0";
        let plain: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(Plain);
        [
            held(firefox, new, content),
            held(b"Lynx/2.8", new, content),
            hooks::scoped(&plain, || held(firefox, new, content)),
        ]
    };
    assert_eq!(every(true, b"&lt;b&gt;"), ["&amp;lt;b&amp;gt;"; 3]);
    let [rich, others @ ..] = every(false, b"<b>");
    assert_eq!(rich, "&lt;b&gt;");
    assert_eq!(others[0], "&lt;b&gt;");
    // PHP leaves the content of an editor a plugin takes TinyMCE from as is.
    assert_eq!(others[1], "<b>");
}

/// The body class of an editor's settings ends TinyMCE's own.
#[test]
fn tinymce_s_body_takes_the_class_of_the_settings() {
    let shown = |class| {
        let classed: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(Classed(class));
        hooks::scoped(&classed, || {
            let site = Role("e5own:administrator");
            page(&site, &ticket("draft"), &Opened::default())
        })
    };
    let body = "page-template-default locale-en-us";
    assert!(shown("ext-own").contains(&format!("{body} ext-own")));
    let plain = shown("");
    assert!(plain.contains(body), "{plain}");
    assert!(!plain.contains(&format!("{body} ")));
}

/// A type without comments has the Discussion box while either of its posts'
/// comments and pings are open.
#[test]
fn the_discussion_box_is_shown_where_comments_or_pings_are_open() {
    let site = Role("e5own:administrator");
    for (comments, pings) in [
        ("open", "closed"),
        ("closed", "open"),
        ("open", "open"),
        ("closed", "closed"),
    ] {
        let lease = Post {
            post_type: "ext_lease".into(),
            comment_status: comments.into(),
            ping_status: pings.into(),
            ..ticket("publish")
        };
        let shown = page(&site, &lease, &Opened::default());
        let open = (comments, pings) != ("closed", "closed");
        assert_eq!(shown.contains("id=\"commentstatusdiv\""), open);
        assert_eq!(shown.contains("id=\"commentsdiv\""), open);
    }
}

/// Core's post or page `id`, a draft with content.
fn core(kind: &str, id: u64) -> Post {
    Post {
        id,
        post_type: kind.into(),
        content: b"Words".to_vec(),
        ..ticket("draft")
    }
}

/// The privacy policy page says where its guide is, to a user who manages
/// it, and no other page does.
#[test]
fn the_privacy_policy_page_leads_to_its_guide() {
    let said = |role: &'static str, id| {
        let shown = page(&Role(role), &core("page", id), &Opened::default());
        let notice = "<div class=\"notice notice-warning inline wp-pp-notice\"><p>Need help putting together your new Privacy Policy page? ";
        let guide = format!(
            "<a href=\"{SITE}/hs-admin/options-privacy?tab=policyguide\" target=\"_blank\">View Privacy Policy Guide. "
        );
        assert_eq!(shown.contains(notice), shown.contains(&guide), "{shown}");
        shown.contains(notice)
    };
    assert!(said("s2published:administrator", 2));
    assert!(!said("s2published:administrator", 3));
    assert!(!said("s2published:editor", 2));
    assert!(!said("administrator", 2));
}

/// The page of posts says so and has no editor while it is empty, and never
/// a template.
#[test]
fn the_page_of_posts_has_no_editor_while_empty() {
    let shown = |id, content: &[u8]| {
        let post = Post {
            content: content.to_vec(),
            ..core("page", id)
        };
        let shown = page(&Role("s1privacy:administrator"), &post, &Opened::default());
        [
            "<div class=\"notice notice-warning inline\"><p>You are currently editing the page that shows your latest posts.</p></div>",
            "id=\"postdivrich\"",
            "name=\"page_template\"",
        ]
        .map(|part| shown.contains(part))
    };
    assert_eq!(shown(3, b""), [true, false, false]);
    assert_eq!(shown(3, b"Words"), [false, true, false]);
    assert_eq!(shown(2, b""), [false, true, true]);
    assert_eq!(shown(2, b"Words"), [false, true, true]);
}

/// The script that gives the editor the window's height comes with an editor
/// and with the page of posts, which has none, but not to a phone.
#[test]
fn the_full_height_script_comes_with_an_editor() {
    let empty = Post {
        content: Vec::new(),
        ..core("page", 3)
    };
    let door = core("ext_door", 9801);
    let scripted = |agent: &[u8], role: &'static str, post: &Post| {
        let shown = sent_to(agent, (&Role(role), post, &Opened::default())).unwrap();
        shown.contains("id=\"editor-expand-js\"")
    };
    let posts = "s1privacy:administrator";
    assert!(scripted(b"curl", posts, &empty));
    assert!(scripted(b"curl", posts, &core("post", 3)));
    assert!(!scripted(b"Mobile", posts, &core("post", 3)));
    assert!(!scripted(b"curl", "mixed:administrator", &door));
    let class = |agent: &[u8], role: &'static str| {
        let post = core("post", 3);
        let shown = sent_to(agent, (&Role(role), &post, &Opened::default())).unwrap();
        part(&shown, "id=\"postdivrich\" class=\"", "\"").contains("wp-editor-expand")
    };
    assert!(class(b"curl", posts) && !class(b"Mobile", posts));
    assert!(!class(b"curl", "s2missing:administrator"));
}

/// A sticky post's Publish box says so, and who may edit others' posts can
/// change it; a password or a private post hides it, and pages have none.
#[test]
fn the_publish_box_sticks_posts() {
    let read = |role: &'static str, post: Post| {
        let shown = page(&Role(role), &post, &Opened::default());
        let label = part(&shown, "id=\"post-visibility-display\">", "</span>");
        let kept = "id=\"hidden-post-sticky\" value=\"sticky\"";
        let asked = "<input id=\"sticky\" name=\"sticky\" type=\"checkbox\" value=\"sticky\"";
        let of = |field: &str| {
            let (_, rest) = shown.split_once(field)?;
            Some(rest.split_once('>').unwrap().0.contains("checked"))
        };
        (label.trim().to_string(), of(kept), of(asked))
    };
    let admin = "posts:administrator";
    let sticky = || ("Public, Sticky".to_string(), Some(true), Some(true));
    assert_eq!(read(admin, core("post", 304)), sticky());
    let plain = ("Public".to_string(), Some(false), Some(false));
    assert_eq!(read(admin, core("post", 305)), plain);
    let (label, kept, asked) = read("posts:author", core("post", 304));
    assert_eq!(
        (label.as_str(), kept, asked),
        ("Public, Sticky", Some(true), None)
    );
    let locked = Post {
        password: b"open".to_vec(),
        ..core("post", 304)
    };
    assert_eq!(read(admin, locked).0, "Password protected");
    let private = Post {
        status: "private".into(),
        ..core("post", 304)
    };
    assert_eq!(read(admin, private).0, "Private");
    let page = ("Public".to_string(), None, None);
    assert_eq!(read(admin, core("page", 304)), page);
}

/// A draft of the Customizer's changes says when it is published.
#[test]
fn a_draft_of_a_changeset_says_so() {
    let link = "\">unpublished customization changes</a>";
    let site = Role("s2published:administrator");
    let shown = page(&site, &core("page", 2), &Opened::default());
    let start = "<div class=\"notice notice-info notice-alt inline\"><p>This draft comes from your <a href=\"";
    assert_eq!(
        part(&shown, start, link),
        format!("{SITE}/hs-admin/customize?changeset_uuid=a%20b%26c")
    );
    let published = Post {
        status: "publish".into(),
        ..core("page", 2)
    };
    for post in [published, core("page", 3)] {
        assert!(!page(&site, &post, &Opened::default()).contains(link));
    }
}

/// Posts and pages have their help, boxes hidden until the user shows them,
/// and dialogs that lead to their own lists.
#[test]
fn posts_and_pages_have_core_s_parts() {
    let site = Role("h9locks:administrator");
    let shown = |post: &Post| page(&site, post, &Opened::default());
    let [post, one, own] = [
        shown(&core("post", 303)),
        shown(&core("page", 303)),
        page(
            &Role("e5own:administrator"),
            &ticket("draft"),
            &Opened::default(),
        ),
    ];
    let tabs = |page: &str| {
        let ids = page.split("id=\"tab-panel-").skip(1);
        ids.map(|id| id.split_once('"').unwrap().0.to_string())
            .collect::<Vec<_>>()
    };
    let of_posts = [
        "customize-display",
        "title-post-editor",
        "inserting-media",
        "publish-box",
        "discussion-settings",
    ];
    assert_eq!(tabs(&post), of_posts);
    assert_eq!(
        tabs(&one),
        ["about-pages", "inserting-media", "page-attributes"]
    );
    assert!(tabs(&own).is_empty());
    let format = "<li><strong>Format</strong> &mdash;";
    let featured = "<li><strong>Featured image</strong> &mdash;";
    assert!(post.contains(format) && post.contains(featured));
    let plain = Role("s2unset:administrator");
    let plain = page(&plain, &core("post", 303), &Opened::default());
    assert!(!plain.contains(format) && plain.contains(featured));
    let sidebar = "class=\"contextual-help-sidebar\">";
    assert!(part(&post, sidebar, "</div>").contains("write-posts-classic-editor"));
    assert!(part(&one, sidebar, "</div>").contains("pages-add-new-screen"));
    let class =
        |page: &str, id: &str| part(page, &format!("id=\"{id}\" class=\""), "\"").to_string();
    for page in [&post, &one] {
        assert!(class(page, "postcustom").contains("hide-if-js"));
        assert!(class(page, "slugdiv").contains("hide-if-js"));
    }
    assert!(!class(&own, "postcustom").contains("hide-if-js"));
    let help = "Need help? Use the Help tab above the screen title.";
    assert!(one.contains(help) && !post.contains(help) && !own.contains(help));
    // The dialog a user who loses the lock sees, then that of a held post.
    let back = |page: &str, start: &str| {
        let dialog = part(page, "id=\"post-lock-dialog\"", "\n\t</div>\n\t").to_string();
        assert!(dialog.contains(start), "{dialog}");
        ["edit\"", "edit?post_type=page\""]
            .map(|list| dialog.contains(&format!("href=\"{SITE}/hs-admin/{list}")))
    };
    let of = |role: &'static str, kind| page(&Role(role), &core(kind, 801), &Opened::default());
    let free = |kind| {
        back(
            &of("a8lockfreecount:administrator", kind),
            "post-taken-over",
        )
    };
    assert_eq!([free("post"), free("page")], [[true, false], [false, true]]);
    let held = |kind| {
        back(
            &of("a8lockcount:administrator", kind),
            "post-locked-message",
        )
    };
    assert_eq!([held("post"), held("page")], [[true, false], [false, true]]);
}
