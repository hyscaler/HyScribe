// SPDX-License-Identifier: AGPL-3.0-or-later

//! Classic menu writes: objects, items, auto-added pages, moves and
//! orphaned drafts.

use hyscribe_phpser::parse_str;

use super::*;
use crate::posts::wp_publish_post;
use crate::tests::{MISSING, admin, rolled_back};

const THEME: (&str, &str) = ("twentytwentyfive", "Twenty Twenty-Five");

fn fields(query: &str) -> Vec<(Key, Value)> {
    parse_str(query.as_bytes()).as_array().unwrap().to_vec()
}

fn custom(title: &str, url: &str, parent: u64, publish: bool) -> MenuItem {
    MenuItem {
        kind: b"custom".to_vec(),
        title: title.as_bytes().to_vec(),
        url: url.as_bytes().to_vec(),
        parent_id: Value::Int(parent.cast_signed()),
        publish,
        ..MenuItem::default()
    }
}

/// An item's caller keeps a write's own error, and takes a menu's
/// `WP_Error` for what it does not port.
#[test]
fn a_menu_error_is_the_write_s_own_or_not_ported() {
    let kept = Error::from(MenuError::Write(Error::InvalidText("last".into())));
    assert!(matches!(kept, Error::InvalidText(ref said) if said == "last"));
    for err in [
        MenuError::Exists(b"Main".to_vec()),
        MenuError::Term(crate::terms::TermError::MissingParent),
    ] {
        let unported = Error::from(err);
        assert!(matches!(
            unported,
            Error::Unported("an error of the menu's term")
        ));
    }
}

async fn add_menu(write: &mut Write<'_>, name: &[u8]) -> u64 {
    let id = wp_update_nav_menu_object(write, 0, name).await;
    id.unwrap()
}

async fn add_item(write: &mut Write<'_>, ctx: &Context, menu: i64, item: &MenuItem) -> u64 {
    let id = wp_update_nav_menu_item(write, ctx, (menu, 0), item).await;
    id.unwrap()
}

async fn post_row(write: &mut Write<'_>, id: u64) -> PostFields {
    let row = write.post(id).await;
    row.unwrap().unwrap()
}

async fn parent_of(write: &mut Write<'_>, id: u64) -> u64 {
    let parent = item_parent(write, id).await;
    parent.unwrap()
}

async fn set_parent(write: &mut Write<'_>, id: u64, parent: u64) {
    let value = Value::String(parent.to_string().into_bytes());
    let key = "_menu_item_menu_item_parent";
    let updated = update_metadata(write, Meta::Post, id, key, &value, &Value::Null).await;
    updated.unwrap();
}

async fn moved(write: &mut Write<'_>, ctx: &Context, at: (i64, Option<i64>), way: Move) {
    let done = move_menu_item(write, ctx, at, way).await;
    done.unwrap();
}

async fn menu_item_count(write: &mut Write<'_>, id: u64) -> usize {
    let term = write.term_in("nav_menu", id).await.unwrap().unwrap();
    let items = menu_items(write, &term, &SAVED).await;
    items.unwrap().len()
}

struct Five {
    main: u64,
    page: u64,
    child: u64,
    deep: u64,
    term: u64,
    last: u64,
}

async fn five_item_menu(write: &mut Write<'_>, ctx: &Context) -> Five {
    let main = add_menu(write, b"Main").await;
    let menu = main.cast_signed();
    let page_item = MenuItem {
        kind: b"post_type".to_vec(),
        object: b"page".to_vec(),
        object_id: Value::Int(2),
        publish: true,
        ..MenuItem::default()
    };
    let page = add_item(write, ctx, menu, &page_item).await;
    let child_item = custom(
        "It's a \"child\" \\ here",
        "http://example.test/child",
        page,
        true,
    );
    let child = add_item(write, ctx, menu, &child_item).await;
    let deep_item = custom("deep", "http://example.test/deep", child, true);
    let deep = add_item(write, ctx, menu, &deep_item).await;
    let term_item = MenuItem {
        kind: b"taxonomy".to_vec(),
        object: b"category".to_vec(),
        object_id: Value::Int(1),
        title: b"News".to_vec(),
        publish: true,
        ..MenuItem::default()
    };
    let term = add_item(write, ctx, menu, &term_item).await;
    let last_item = custom("last", "http://example.test/last", 0, true);
    let last = add_item(write, ctx, menu, &last_item).await;
    Five {
        main,
        page,
        child,
        deep,
        term,
        last,
    }
}

#[tokio::test]
async fn menu_objects_are_found_updated_and_deleted() {
    rolled_back(async |write| {
        let ctx = admin();
        let main = add_menu(write, b"Main").await;
        let side = add_menu(write, b"Side").await;
        let found = menu_object(write, main.cast_signed()).await.unwrap();
        assert_eq!(found.map(|m| m.term_id), Some(main));

        // Lookup by ID, else by slug, else by name; 0 and negatives are not IDs.
        let numbered = add_menu(write, b"432100").await;
        let renamed = TermArgs {
            name: Some(b"876500"),
            ..TermArgs::default()
        };
        let saved = wp_update_term(write, Taxonomy::NavMenu, numbered, &renamed).await;
        saved.unwrap();
        for (id, want) in [
            (432_100, Some(numbered)),
            (876_500, Some(numbered)),
            (0, None),
            (-main.cast_signed(), None),
            (MISSING.cast_signed(), None),
        ] {
            let menu = menu_object(write, id).await.unwrap();
            assert_eq!(menu.map(|m| m.term_id), want, "{id}");
        }

        // Duplicate name checks reject other menus and new menus, not the menu itself.
        let same = wp_update_nav_menu_object(write, main.cast_signed(), b"Main").await;
        assert_eq!(same.unwrap(), main);
        let dup = wp_update_nav_menu_object(write, main.cast_signed(), b"Side").await;
        assert!(matches!(dup, Err(MenuError::Exists(name)) if name == b"Side"));
        let dup_new = wp_update_nav_menu_object(write, 0, b"Main").await;
        assert!(matches!(dup_new, Err(MenuError::Exists(name)) if name == b"Main"));

        // Updating a menu resets its slug, description and parent as PHP does.
        let dirty = TermArgs {
            description: Some(b"Old note"),
            parent: Some(side.cast_signed()),
            ..TermArgs::default()
        };
        let saved = wp_update_term(write, Taxonomy::NavMenu, main, &dirty).await;
        saved.unwrap();
        let renamed = wp_update_nav_menu_object(write, main.cast_signed(), b"Main Menu").await;
        renamed.unwrap();
        let updated = write.term_in("nav_menu", main).await.unwrap().unwrap();
        assert_eq!(updated.slug, b"main-menu");
        assert!(updated.description.is_empty());
        assert_eq!(updated.parent, 0);

        // Deleting a menu removes its items and clears only its own locations.
        let home = custom("Home", "http://example.test/", 0, true);
        let item = add_item(write, &ctx, main.cast_signed(), &home).await;
        let counted = write.term_in("nav_menu", main).await.unwrap().unwrap();
        assert_eq!(counted.count, 1);
        let locations = vec![
            (key("primary"), id_value(main)),
            (key("footer"), id_value(side)),
        ];
        let placed = set_nav_menu_locations(write, THEME, locations).await;
        placed.unwrap();
        let first = wp_delete_nav_menu(write, &ctx, THEME, main.cast_signed()).await;
        assert!(first.unwrap());
        let second = wp_delete_nav_menu(write, &ctx, THEME, main.cast_signed()).await;
        assert!(!second.unwrap());
        assert!(write.post(item).await.unwrap().is_none());
        assert!(write.term_in("nav_menu", main).await.unwrap().is_none());
        let after = nav_menu_locations(write, THEME).await.unwrap();
        let expected = [
            (key("primary"), Value::Int(0)),
            (key("footer"), id_value(side)),
        ];
        assert_eq!(after, expected);
    })
    .await;
}

#[tokio::test]
async fn menu_items_preserve_originals_order_and_errors() {
    rolled_back(async |write| {
        let ctx = admin();
        let main = add_menu(write, b"Main").await;
        let main_id = main.cast_signed();

        let default = MenuItem::default();
        let not_item = wp_update_nav_menu_item(write, &ctx, (main_id, 2), &default).await;
        assert!(matches!(not_item, Err(MenuError::NotAnItem)));
        let missing = (MISSING.cast_signed(), 0);
        let no_menu = wp_update_nav_menu_item(write, &ctx, missing, &default).await;
        assert!(matches!(no_menu, Err(MenuError::InvalidMenu)));

        // Menu 0 creates an orphaned draft at position 1 with its attr-title as excerpt.
        let orphan_data = MenuItem {
            attr_title: b"Tip".to_vec(),
            ..custom("Orphan", "http://example.test/orphan", 0, false)
        };
        let orphan = add_item(write, &ctx, 0, &orphan_data).await;
        let orphan_post = post_row(write, orphan).await;
        assert_eq!(orphan_post.status, "draft");
        assert_eq!(orphan_post.menu_order, 1);
        assert_eq!(orphan_post.excerpt, b"Tip");
        let stamp = get_metadata(write, Meta::Post, orphan, "_menu_item_orphaned").await;
        assert!(!stamp.unwrap().is_empty());

        // Child page and child category give `original()` non-zero parents and titles.
        let sub_page_args = PostArgs {
            post_type: "page".into(),
            title: b"Sub Page".to_vec(),
            parent: 2,
            status: "publish".into(),
            ..PostArgs::default()
        };
        let sub_page = wp_insert_post(write, &ctx, sub_page_args).await.unwrap();
        let cat_args = TermArgs {
            parent: Some(1),
            ..TermArgs::default()
        };
        let sub_cat = wp_insert_term(write, Taxonomy::Category, b"Sub Cat", &cat_args).await;
        let sub_cat = sub_cat.unwrap().term_id;

        // First item gets order 0; matching title clears post_title and sets content " ".
        let page_data = MenuItem {
            kind: b"post_type".to_vec(),
            object: b"page".to_vec(),
            object_id: id_value(sub_page),
            title: b"Sub Page".to_vec(),
            publish: true,
            ..MenuItem::default()
        };
        let page_item = add_item(write, &ctx, main_id, &page_data).await;
        let row = post_row(write, page_item).await;
        assert_eq!(row.menu_order, 0);
        assert_eq!(row.parent, 2);
        assert!(row.title.is_empty());
        assert_eq!(row.content, b" ");

        // Second item with position 0 gets items + 1 = 2; taxonomy parent and title match.
        let cat_data = MenuItem {
            kind: b"taxonomy".to_vec(),
            object: b"category".to_vec(),
            object_id: id_value(sub_cat),
            title: b"Sub Cat".to_vec(),
            description: b"Keep me".to_vec(),
            publish: true,
            ..MenuItem::default()
        };
        let cat_item = add_item(write, &ctx, main_id, &cat_data).await;
        let row = post_row(write, cat_item).await;
        assert_eq!(row.menu_order, 2);
        assert_eq!(row.parent, 1);
        assert!(row.title.is_empty());
        assert_eq!(row.content, b"Keep me");

        // Non-matching title is kept and leaves an empty description empty.
        let labeled_data = MenuItem {
            kind: b"taxonomy".to_vec(),
            object: b"category".to_vec(),
            object_id: Value::Int(1),
            title: b"Custom Label".to_vec(),
            publish: true,
            ..MenuItem::default()
        };
        let labeled = add_item(write, &ctx, main_id, &labeled_data).await;
        let row = post_row(write, labeled).await;
        assert_eq!(row.menu_order, 3);
        assert_eq!(row.title, b"Custom Label");
        assert!(row.content.is_empty());

        // Post type archive matches its archives label and keeps an existing parent.
        let archive_data = MenuItem {
            kind: b"post_type_archive".to_vec(),
            object: b"post".to_vec(),
            title: b"Post Archives".to_vec(),
            position: Value::Int(1),
            publish: true,
            ..MenuItem::default()
        };
        let target = (main_id, page_item.cast_signed());
        let archive = wp_update_nav_menu_item(write, &ctx, target, &archive_data).await;
        let archive = archive.unwrap();
        assert_eq!(archive, page_item);
        let row = post_row(write, archive).await;
        assert_eq!(row.parent, 2);
        assert!(row.title.is_empty());
        assert_eq!(row.content, b" ");

        let term = write.term_in("nav_menu", main).await.unwrap().unwrap();
        let listed = menu_items(write, &term, &SAVED).await.unwrap();
        assert_eq!(listed, [page_item, cat_item, labeled]);
    })
    .await;
}

#[tokio::test]
async fn auto_add_page_skips_menus_that_already_list_the_page() {
    rolled_back(async |write| {
        let ctx = admin();
        let main = add_menu(write, b"Main").await;
        let side = add_menu(write, b"Side").await;
        let third = add_menu(write, b"Third").await;
        let page_args = PostArgs {
            post_type: "page".into(),
            title: b"New Page".to_vec(),
            status: "draft".into(),
            ..PostArgs::default()
        };
        let new_page = wp_insert_post(write, &ctx, page_args).await.unwrap();
        let sample = MenuItem {
            kind: b"post_type".to_vec(),
            object: b"page".to_vec(),
            object_id: Value::Int(2),
            publish: true,
            ..MenuItem::default()
        };
        add_item(write, &ctx, main.cast_signed(), &sample).await;
        let draft_link = MenuItem {
            kind: b"post_type".to_vec(),
            object: b"page".to_vec(),
            object_id: id_value(new_page),
            ..MenuItem::default()
        };
        add_item(write, &ctx, third.cast_signed(), &draft_link).await;
        let auto_add = Value::Array(vec![
            (Key::Int(0), id_value(main)),
            (Key::Int(1), Value::Int(MISSING.cast_signed())),
            (Key::Int(2), id_value(third)),
            (Key::Int(3), id_value(side)),
        ]);
        let options = Value::Array(vec![(key("auto_add"), auto_add)]);
        let saved = update_option(write, "nav_menu_options", &options, None).await;
        saved.unwrap();
        wp_publish_post(write, &ctx, new_page, None).await.unwrap();

        assert_eq!(menu_item_count(write, main).await, 2);
        assert_eq!(menu_item_count(write, third).await, 1);
        assert_eq!(menu_item_count(write, side).await, 1);
    })
    .await;
}

#[test]
fn unchecked_boxes_are_passed_over() {
    let item = |query: &str| parse_str(query.as_bytes());
    let checked = item("menu-item-object-id=2&menu-item-db-id=0&menu-item-type=post_type");
    assert!(!unchecked(&checked));
    let new_link = item("menu-item-type=custom&menu-item-url=https://example.test/");
    assert!(!unchecked(&new_link));
    for query in [
        "menu-item-type=custom&menu-item-url=https://",
        "menu-item-type=custom&menu-item-url=http://",
        "menu-item-type=custom&menu-item-url=",
        "menu-item-type=custom&menu-item-db-id=0&menu-item-url=https://example.test/",
        "menu-item-type=post_type&menu-item-url=https://example.test/",
        "menu-item-db-id=0&menu-item-type=post_type&menu-item-url=http://example.test/y",
    ] {
        assert!(unchecked(&item(query)), "{query}");
    }
    assert!(blank(&item("menu-item-object-id="), "menu-item-object-id"));
    assert!(!blank(
        &item("menu-item-object-id=2"),
        "menu-item-object-id"
    ));
}

#[tokio::test]
async fn save_nav_menu_items_saves_orphans_and_checks_item_keys() {
    rolled_back(async |write| {
        let ctx = admin();
        let main = add_menu(write, b"Main").await;
        let old = custom("Old", "http://example.test/old", 0, true);
        let existing = add_item(write, &ctx, main.cast_signed(), &old).await;

        let form = fields(
            "menu-item[-1][menu-item-type]=custom&\
             menu-item[-1][menu-item-url]=https://example.test/a&\
             menu-item[-1][menu-item-title]=Link&\
             menu-item[-2][menu-item-type]=custom&\
             menu-item[-2][menu-item-url]=https://&\
             menu-item[-2][menu-item-title]=Blank&\
             menu-item[-3][menu-item-object-id]=2&\
             menu-item[-3][menu-item-db-id]=0&\
             menu-item[-3][menu-item-object]=page&\
             menu-item[-3][menu-item-type]=post_type&\
             menu-item[-3][menu-item-title]=Sample Page",
        );
        let items = lookup(&form, "menu-item").unwrap().as_array().unwrap();
        let orphans = wp_save_nav_menu_items(write, &ctx, 0, items).await;
        assert_eq!(orphans.unwrap().len(), 2);

        let none = wp_save_nav_menu_items(write, &ctx, MISSING.cast_signed(), items).await;
        assert!(none.unwrap().is_empty());

        // A key not matching `menu-item-db-id` inserts a new item instead of updating.
        let copy_query = format!(
            "menu-item-db-id={existing}&menu-item-object-id={existing}&\
             menu-item-type=custom&menu-item-title=Copy&\
             menu-item-url=http://example.test/copy"
        );
        let other_key = Key::Int(existing.cast_signed() + 1);
        let mismatched = [(other_key, parse_str(copy_query.as_bytes()))];
        let copied = wp_save_nav_menu_items(write, &ctx, main.cast_signed(), &mismatched).await;
        let copied = copied.unwrap();
        assert_eq!(copied.len(), 1);
        assert_ne!(copied[0], existing);
        assert_eq!(post_row(write, existing).await.title, b"Old");
        assert_eq!(post_row(write, copied[0]).await.title, b"Copy");

        // A matching key updates that item in place.
        let edit_query = format!(
            "menu-item-db-id={existing}&menu-item-object-id={existing}&\
             menu-item-type=custom&menu-item-title=Edited&\
             menu-item-url=http://example.test/edit"
        );
        let own_key = Key::Int(existing.cast_signed());
        let matching = [(own_key, parse_str(edit_query.as_bytes()))];
        let updated = wp_save_nav_menu_items(write, &ctx, main.cast_signed(), &matching).await;
        assert_eq!(updated.unwrap(), [existing]);
        assert_eq!(post_row(write, existing).await.title, b"Edited");
    })
    .await;
}

#[tokio::test]
async fn update_menu_items_updates_deletes_and_saves_auto_add() {
    rolled_back(async |write| {
        let ctx = admin();
        let main = add_menu(write, b"Main").await;
        let side = add_menu(write, b"Side").await;
        let (main_id, side_id) = (main.cast_signed(), side.cast_signed());
        let kept_item = custom("Kept", "http://example.test/kept", 0, true);
        let kept = add_item(write, &ctx, main_id, &kept_item).await;
        let dropped_item = custom("Dropped", "http://example.test/dropped", 0, true);
        let dropped = add_item(write, &ctx, main_id, &dropped_item).await;

        // Seed `auto_add` with a string key and a gone menu at key 4 so adding
        // `main` picks key 5 and prunes the gone menu.
        let seed_list = Value::Array(vec![
            (key("x"), id_value(side)),
            (Key::Int(4), Value::Int(MISSING.cast_signed())),
        ]);
        let seed = Value::Array(vec![(key("auto_add"), seed_list)]);
        let saved = update_option(write, "nav_menu_options", &seed, None).await;
        saved.unwrap();

        let copy_key = dropped.cast_signed() + 100;
        let query = format!(
            "menu-item-db-id[{kept}]={kept}&menu-item-title[{kept}]=Kept New&\
             menu-item-type[{kept}]=custom&\
             menu-item-url[{kept}]=http://example.test/kept&\
             menu-item-position[{kept}]=1&\
             menu-item-db-id[{copy_key}]={kept}&menu-item-title[{copy_key}]=Copied&\
             menu-item-type[{copy_key}]=custom&\
             menu-item-url[{copy_key}]=http://example.test/copy&\
             menu-item-position[{copy_key}]=2&\
             menu-item-db-id[2]=2&menu-item-title[2]=Page&\
             auto-add-pages=1"
        );
        let errors = update_menu_items(write, &ctx, main_id, &fields(&query)).await;
        assert!(matches!(errors.unwrap().as_slice(), [MenuError::NotAnItem]));
        assert_eq!(post_row(write, kept).await.title, b"Kept New");
        assert!(write.post(dropped).await.unwrap().is_none());
        let main_term = write.term_in("nav_menu", main).await.unwrap().unwrap();
        let remaining = menu_items(write, &main_term, &SAVED).await.unwrap();
        assert_eq!(remaining.len(), 2);
        assert_eq!(remaining[0], kept);
        assert_eq!(post_row(write, remaining[1]).await.title, b"Copied");
        let options = get_option(write, "nav_menu_options").await.unwrap();
        let expected = Value::Array(vec![
            (key("x"), Value::Int(side_id)),
            (Key::Int(5), Value::Int(main_id)),
        ]);
        assert_eq!(options.get_str("auto_add"), Some(&expected));

        // `auto-add-pages=0` is empty to PHP and removes `main` while leaving `side`.
        let off = format!(
            "menu-item-db-id[{kept}]={kept}&menu-item-title[{kept}]=Kept New&\
             menu-item-type[{kept}]=custom&\
             menu-item-url[{kept}]=http://example.test/kept&\
             menu-item-position[{kept}]=1&auto-add-pages=0"
        );
        let errors = update_menu_items(write, &ctx, main_id, &fields(&off)).await;
        assert!(errors.unwrap().is_empty());
        let options = get_option(write, "nav_menu_options").await.unwrap();
        let expected = Value::Array(vec![(key("x"), Value::Int(side_id))]);
        assert_eq!(options.get_str("auto_add"), Some(&expected));
    })
    .await;
}

#[tokio::test]
async fn move_down_matches_php() {
    // First item moves under its next sibling and swaps menu orders.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        moved(write, &ctx, (f.page.cast_signed(), None), Move::Down).await;
        assert_eq!(parent_of(write, f.page).await, f.child);
        assert_eq!(post_row(write, f.page).await.menu_order, 1);
        let child = post_row(write, f.child).await;
        assert_eq!(child.menu_order, 1);
        assert_eq!(child.title, b"It's a \"child\"  here");
    })
    .await;

    // Nested item followed by a non-sibling bubbles out to its grandparent.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        let at = (f.deep.cast_signed(), Some(f.main.cast_signed()));
        moved(write, &ctx, at, Move::Down).await;
        assert_eq!(parent_of(write, f.deep).await, f.page);
        assert_eq!(post_row(write, f.deep).await.menu_order, 3);
    })
    .await;

    // Two siblings under the same parent swap orders and nest.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        set_parent(write, f.deep, f.page).await;
        moved(write, &ctx, (f.child.cast_signed(), None), Move::Down).await;
        assert_eq!(parent_of(write, f.child).await, f.deep);
        assert_eq!(post_row(write, f.child).await.menu_order, 3);
        assert_eq!(post_row(write, f.deep).await.menu_order, 2);
    })
    .await;

    // Last item bubbles out only when its parent is in the menu.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        set_parent(write, f.last, MISSING).await;
        moved(write, &ctx, (f.last.cast_signed(), None), Move::Down).await;
        assert_eq!(parent_of(write, f.last).await, MISSING);
        wp_delete_post(write, &ctx, f.term, true).await.unwrap();
        wp_delete_post(write, &ctx, f.last, true).await.unwrap();
        moved(write, &ctx, (f.deep.cast_signed(), None), Move::Down).await;
        assert_eq!(parent_of(write, f.deep).await, f.page);
    })
    .await;

    // Non-last item with a parent from another menu resets to 0.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        let side = add_menu(write, b"Side").await;
        let s1_item = custom("S1", "http://example.test/s1", 0, true);
        let s1 = add_item(write, &ctx, side.cast_signed(), &s1_item).await;
        let s2_item = custom("S2", "http://example.test/s2", s1, true);
        let s2 = add_item(write, &ctx, side.cast_signed(), &s2_item).await;
        set_parent(write, f.child, s2).await;
        moved(write, &ctx, (f.child.cast_signed(), None), Move::Down).await;
        assert_eq!(parent_of(write, f.child).await, 0);
    })
    .await;

    // A parent loop resets the item's parent to 0 rather than itself.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        set_parent(write, f.page, f.child).await;
        moved(write, &ctx, (f.child.cast_signed(), None), Move::Down).await;
        assert_eq!(parent_of(write, f.child).await, 0);
    })
    .await;
}

#[tokio::test]
async fn move_up_and_delete_item_match_php() {
    // Child of the first item moves to top and swaps orders.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        moved(write, &ctx, (f.page.cast_signed(), None), Move::Up).await;
        assert_eq!(post_row(write, f.page).await.menu_order, 0);
        moved(write, &ctx, (f.child.cast_signed(), None), Move::Up).await;
        assert_eq!(parent_of(write, f.child).await, 0);
        assert_eq!(post_row(write, f.child).await.menu_order, 1);
        assert_eq!(post_row(write, f.page).await.menu_order, 1);
    })
    .await;

    // Deep item moves before its parent, under its grandparent.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        let at = (f.deep.cast_signed(), Some(f.main.cast_signed()));
        moved(write, &ctx, at, Move::Up).await;
        assert_eq!(parent_of(write, f.deep).await, f.page);
        assert_eq!(post_row(write, f.deep).await.menu_order, 2);
        assert_eq!(post_row(write, f.child).await.menu_order, 3);
    })
    .await;

    // Item not under the previous becomes a child of the previous, keeping order.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        moved(write, &ctx, (f.term.cast_signed(), None), Move::Up).await;
        assert_eq!(parent_of(write, f.term).await, f.deep);
        assert_eq!(post_row(write, f.term).await.menu_order, 4);
    })
    .await;

    // Under a top-level item with a nested item before it, moves beside that item.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        set_parent(write, f.last, f.term).await;
        moved(write, &ctx, (f.last.cast_signed(), None), Move::Up).await;
        assert_eq!(parent_of(write, f.last).await, f.child);
        assert_eq!(post_row(write, f.last).await.menu_order, 4);
        assert_eq!(post_row(write, f.term).await.menu_order, 5);
    })
    .await;

    // Same move when the preceding item's parent is missing resets parent to 0.
    rolled_back(async |write| {
        let ctx = admin();
        let f = five_item_menu(write, &ctx).await;
        set_parent(write, f.last, f.term).await;
        set_parent(write, f.deep, MISSING).await;
        moved(write, &ctx, (f.last.cast_signed(), None), Move::Up).await;
        assert_eq!(parent_of(write, f.last).await, 0);
        assert_eq!(post_row(write, f.last).await.menu_order, 4);
        assert_eq!(post_row(write, f.term).await.menu_order, 5);
    })
    .await;

    // Non-items and orphans do nothing; delete_menu_item deletes items only.
    rolled_back(async |write| {
        let ctx = admin();
        let orphan_item = custom("Orphan", "http://example.test/", 0, false);
        let orphan = add_item(write, &ctx, 0, &orphan_item).await;
        moved(write, &ctx, (2, None), Move::Up).await;
        moved(write, &ctx, (orphan.cast_signed(), None), Move::Up).await;
        let gone = (orphan.cast_signed(), Some(MISSING.cast_signed()));
        moved(write, &ctx, gone, Move::Down).await;
        assert!(!delete_menu_item(write, &ctx, 2).await.unwrap());
        assert!(!delete_menu_item(write, &ctx, -1).await.unwrap());
        assert!(write.post(2).await.unwrap().is_some());
        let deleted = delete_menu_item(write, &ctx, orphan.cast_signed()).await;
        assert!(deleted.unwrap());
        assert!(write.post(orphan).await.unwrap().is_none());
    })
    .await;
}

#[tokio::test]
async fn delete_orphaned_menu_items_uses_trash_cutoff() {
    rolled_back(async |write| {
        let mut ctx = admin();
        ctx.now = 1_700_000_000;
        let cutoff = ctx.now - i64::from(ctx.constants.empty_trash_days) * 86_400;
        let make = custom("Orphan", "http://example.test/", 0, false);
        let expired = add_item(write, &ctx, 0, &make).await;
        let fresh = add_item(write, &ctx, 0, &make).await;
        for (id, stamp) in [(expired, cutoff - 1), (fresh, cutoff)] {
            let stamp = Value::String(stamp.to_string().into_bytes());
            let key = "_menu_item_orphaned";
            let set = update_metadata(write, Meta::Post, id, key, &stamp, &Value::Null).await;
            set.unwrap();
        }
        delete_orphaned_menu_items(write, &ctx).await.unwrap();
        assert!(write.post(expired).await.unwrap().is_none());
        assert!(write.post(fresh).await.unwrap().is_some());
    })
    .await;
}

#[test]
fn absint_locations_normalizes_menu_ids() {
    let raw = Value::Array(vec![
        (key("primary"), Value::String(b"-5".to_vec())),
        (key("footer"), Value::Int(3)),
        (key("other"), Value::String(b"abc".to_vec())),
    ]);
    let expected = [
        (key("primary"), Value::Int(5)),
        (key("footer"), Value::Int(3)),
        (key("other"), Value::Int(0)),
    ];
    assert_eq!(absint_locations(&raw), expected);
    assert!(absint_locations(&Value::Null).is_empty());
}

/// The Customizer's `auto_add` of a menu keeps the menus that are gone, and
/// writes the option only where it changes.
#[tokio::test]
async fn customizer_auto_add_keeps_the_other_menus() {
    rolled_back(async |write| {
        let stored = async |write: &mut Write<'_>| {
            let options = get_option(write, "nav_menu_options").await;
            options.unwrap()
        };
        let listing = |menus: Vec<(Key, Value)>| {
            Value::Array(vec![
                (key("other"), Value::Int(9)),
                (key("auto_add"), Value::Array(menus)),
            ])
        };
        let seed = listing(vec![
            (key("x"), Value::Int(7)),
            (Key::Int(4), Value::Int(8)),
        ]);
        let saved = update_option(write, "nav_menu_options", &seed, None).await;
        saved.unwrap();
        // Neither changes the list, so its keys stay.
        for (id, on) in [(7, true), (9, false)] {
            set_auto_add(write, id, on).await.unwrap();
            assert_eq!(stored(write).await, seed, "{id}");
        }
        set_auto_add(write, 9, true).await.unwrap();
        let numbered = |menus: &[i64]| {
            let menus = menus.iter().map(|menu| Value::Int(*menu));
            (0..).map(Key::Int).zip(menus).collect::<Vec<_>>()
        };
        assert_eq!(stored(write).await, listing(numbered(&[7, 8, 9])));
        set_auto_add(write, 8, false).await.unwrap();
        assert_eq!(stored(write).await, listing(numbered(&[7, 9])));

        // One that lists none yet gets a list, even an empty one.
        let first = Value::String(b"text".to_vec());
        for (held, kept) in [
            (Value::Array(vec![]), vec![]),
            (Value::Array(vec![(key("auto_add"), Value::Null)]), vec![]),
            (first.clone(), vec![(Key::Int(0), first)]),
        ] {
            let saved = update_option(write, "nav_menu_options", &held, None).await;
            saved.unwrap();
            set_auto_add(write, 9, false).await.unwrap();
            let mut expected = kept;
            expected.push((key("auto_add"), Value::Array(vec![])));
            assert_eq!(stored(write).await, Value::Array(expected));
        }
        let text = Value::Array(vec![(key("auto_add"), Value::Int(1))]);
        let saved = update_option(write, "nav_menu_options", &text, None).await;
        saved.unwrap();
        let refused = set_auto_add(write, 9, true).await;
        assert!(matches!(refused, Err(Error::Unported(_))));
    })
    .await;
    crate::tests::fails_at_each_step(
        async |_: &mut Write<'_>| (),
        async |write, ()| set_auto_add(write, 9, true).await,
    )
    .await;
}

/// A menu the Customizer saves keeps the description and parent it gives,
/// which its value then shows, and an item it saves as a draft is one.
#[tokio::test]
async fn customizer_menus_have_a_description_and_a_parent() {
    rolled_back(async |write| {
        let main = add_menu(write, b"Main").await;
        let about = Some((&br"It\'s about"[..], main.cast_signed()));
        let side = save_menu(write, 0, b"Side", about).await.unwrap();
        set_auto_add(write, side.cast_signed(), true).await.unwrap();
        let shown = |name: &str, description: &str, parent: u64, auto_add: bool| {
            Value::Array(vec![
                (key("name"), Value::String(name.into())),
                (key("description"), Value::String(description.into())),
                (key("parent"), id_value(parent)),
                (key("auto_add"), Value::Bool(auto_add)),
            ])
        };
        let side_id = side.cast_signed();
        let value = customized_menu(write, side_id).await.unwrap();
        assert_eq!(value, shown("Side", "It's about", main, true));
        let value = customized_menu(write, main.cast_signed()).await.unwrap();
        assert_eq!(value, shown("Main", "", 0, false));
        for gone in [-1, 0, MISSING.cast_signed()] {
            let value = customized_menu(write, gone).await.unwrap();
            assert_eq!(value, shown("", "", 0, false), "{gone}");
        }

        let ctx = admin();
        let link = custom("Link", "http://example.test/link", 0, true);
        let id = add_item(write, &ctx, side_id, &link).await;
        let status = |item: &MenuItem| {
            let args = item.args(None);
            args.get_str("menu-item-status").unwrap().to_php_string()
        };
        assert_eq!(status(&link), b"publish");
        let draft = MenuItem {
            publish: false,
            draft: true,
            ..link
        };
        let saved = wp_update_nav_menu_item(write, &ctx, (side_id, id.cast_signed()), &draft);
        assert_eq!(saved.await.unwrap(), id);
        assert_eq!(post_row(write, id).await.status, "draft");
        assert_eq!(status(&draft), b"draft");
    })
    .await;
}

/// The filters before a save leave an item's texts as they leave a post's.
#[test]
fn item_texts_are_filtered_as_a_post_s_are() {
    let given = |text: &str| text.as_bytes().to_vec();
    let texts = (
        given("It's <b>b</b><script>x</script>"),
        given("<i>t</i> \\ \"q\""),
        given("<p>d</p><script>x</script>"),
    );
    let clean = (
        given("It's <b>b</b>"),
        given("<i>t</i> \\ \"q\""),
        given("<p>d</p>"),
    );
    assert_eq!(save_pre(&admin(), texts), clean);
}
