// SPDX-License-Identifier: AGPL-3.0-or-later

//! The lists of the extensions' post types where the PHP goldens do not
//! reach: odd answers of the filters, and types registered in other ways.

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_phpser::{json_decode, lookup};

use super::*;
use crate::tests::{BROWSER, SITE};

fn records(site: &Role, status: &str) -> Option<Answer> {
    let args = ListArgs {
        post_type: PostType::named(b"ext_record", site.own_types()).unwrap(),
        status: status.into(),
        all_posts: Some("1".into()),
        ..ListArgs::default()
    };
    let uri = format!("/hs-admin/edit?post_type=ext_record&all_posts=1&post_status={status}");
    edit(site, &args, &format!("{SITE}{uri}"), SITE, &uri, &BROWSER)
}

#[test]
fn the_list_and_its_menu_need_the_registered_capability() {
    use crate::menu::{Look, admin_menu};

    let screen = Screen {
        pagenow: "edit.php",
        typenow: "ext_record",
        taxonomy: "",
        parent_file: None,
        submenu_file: None,
        plugin_page: None,
    };
    for (role, list, create) in [
        ("records:editor", false, false),
        ("records:administrator", false, false),
        ("records:creator", false, true),
        ("records:clerk", true, true),
        ("records:reviewer", true, false),
        ("records:manager", true, true),
        ("records:owner", true, true),
    ] {
        let site = Role(role);
        let bar = crate::admin_bar::admin_bar(&site, &BROWSER, None);
        assert_eq!(
            bar.contains("wp-admin-bar-new-ext_record"),
            create,
            "{role}"
        );
        if !list {
            assert!(matches!(records(&site, ""), Some(Answer::Denied(_))));
            let menu = admin_menu(&site, &screen, Look::Block, "").unwrap_or_default();
            assert!(!menu.contains("edit?post_type=ext_record"), "{role}");
            assert!(!menu.contains("post-new?post_type=ext_record"), "{role}");
            continue;
        }
        let menu = admin_menu(&site, &screen, Look::Block, "").unwrap();
        assert!(menu.contains("edit?post_type=ext_record"), "{role}");
        assert_eq!(
            menu.contains("post-new?post_type=ext_record"),
            create,
            "{role}"
        );
        let page = page(records(&site, ""));
        assert!(page.contains("My record"), "{role}");
        assert_eq!(page.contains("page-title-action"), create, "{role}");
    }
}

/// With only All Items left, PHP folds the submenu into its parent.
/// Without a submenu match, admin.php can refuse edit.php before edit.php
/// gets to its own check. Even a redirect must wait for that check.
#[test]
fn a_menu_refusal_precedes_the_lists_redirect() {
    let site = Role("records:limited");
    let args = ListArgs {
        post_type: PostType::named(b"ext_record", site.own_types()).unwrap(),
        sent_back: true,
        ..ListArgs::default()
    };
    assert!(site.can("list_records"));
    assert!(matches!(
        edit(&site, &args, SITE, SITE, "/hs-admin/edit", &BROWSER),
        Some(Answer::Denied(
            "Sorry, you are not allowed to access this page."
        ))
    ));
}

#[test]
fn private_rows_and_view_counts_use_the_same_registered_capability() {
    for (role, count) in [
        ("records:clerk", 1),
        ("records:reviewer", 1),
        ("records:manager", 2),
        ("records:owner", 2),
    ] {
        for status in ["", "private"] {
            let page = page(records(&Role(role), status));
            let count_label = format!(r#"<span class="count">({count})</span>"#);
            for label in ["All", "Private"] {
                assert!(page.contains(&format!("{label} {count_label}")), "{role}");
            }
            assert!(page.contains("My record"));
            assert_eq!(page.contains("Their record"), count == 2, "{role}");
            let manager = role == "records:manager";
            assert_eq!(page.contains("action=trash"), manager, "{role}");
            assert_eq!(page.contains("id=\"inline_902\""), manager, "{role}");
            assert!(page.contains("id=\"inline_901\""), "{role}");
            assert!(!page.contains(r#"<option value="publish">"#), "{role}");
        }
    }
}

/// The extensions' callbacks: each filter's answer; each action prints its
/// name. An answer of `first` keeps the first entry of what it is handed.
struct Answers(Vec<(&'static str, &'static str)>);

impl Dispatch for Answers {
    fn attached(&self, hook: &str) -> bool {
        self.0.iter().any(|(name, _)| *name == hook)
    }
    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        match self.0.iter().find(|(name, _)| *name == hook).unwrap().1 {
            "first" => Value::Array(value.as_array().unwrap()[..1].to_vec()),
            answer => json_decode(answer.as_bytes()).unwrap(),
        }
    }
    fn action(&self, _: &str, _: &[Value]) {}
    fn printing(
        &self,
        hook: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        let args: Vec<String> = args.iter().map(|arg| text(&arg.to_php_string())).collect();
        [
            core(None),
            format!("[{hook} {}]", args.join(" ")).into_bytes(),
        ]
        .concat()
    }
}

fn with<R>(answers: &[(&'static str, &'static str)], run: impl FnOnce() -> R) -> R {
    let dispatch: Arc<dyn Dispatch> = Arc::new(Answers(answers.to_vec()));
    scoped(&dispatch, run)
}

fn kind(args: &str, taxonomies: Vec<OwnTaxonomy>) -> PostType {
    let args = json_decode(args.as_bytes()).unwrap();
    let own = OwnType::registered("ext_item", &args, taxonomies);
    PostType::named(b"ext_item", vec![own]).unwrap()
}

fn taxonomy(name: &str, args: &str) -> OwnTaxonomy {
    OwnTaxonomy::registered(name, &json_decode(args.as_bytes()).unwrap())
}

fn item() -> Post {
    Post {
        post_type: "ext_item".into(),
        ..hello()
    }
}

fn keys(columns: &[Column]) -> Vec<&str> {
    columns.iter().map(|column| column.key.as_str()).collect()
}

fn primary(columns: &[Column]) -> Option<&str> {
    let primary = columns.iter().find(|column| column.primary)?;
    Some(&primary.key)
}

#[test]
fn a_type_without_screens_has_no_list() {
    let own = |args: &str| {
        let args = json_decode(args.as_bytes()).unwrap();
        vec![OwnType::registered("ext_item", &args, Vec::new())]
    };
    assert!(PostType::named(b"ext_item", own("{}")).is_none());
    assert!(PostType::named(b"ext_other", own(r#"{"show_ui":true}"#)).is_none());
    assert!(PostType::named(b"ext_item", own(r#"{"show_ui":true}"#)).is_some());
}

/// The type an extension registered, and the order vars a list's hooks read.
#[test]
fn a_list_s_order_is_told_as_wp_edit_posts_query_sets_it() {
    assert!(PostType::default().own().is_none());
    let flat = kind(r#"{"show_ui":true}"#, Vec::new());
    assert_eq!(flat.own().unwrap().name, "ext_item");
    let tree = kind(r#"{"show_ui":true,"hierarchical":true}"#, Vec::new());
    let told = |kind: &PostType, status: &str, asked: Option<(&str, &str)>| {
        let args = ListArgs {
            status: status.into(),
            orderby: asked.map(|(orderby, _)| orderby.into()),
            order: asked.map(|(_, order)| order.into()),
            ..ListArgs::default()
        };
        order_vars(kind, &args)
    };
    let pair = |orderby: &str, order: &str| (orderby.to_owned(), order.to_owned());
    assert_eq!(told(&flat, "", None), pair("", ""));
    assert_eq!(told(&flat, "draft", None), pair("modified", ""));
    assert_eq!(told(&flat, "pending", None), pair("modified", "ASC"));
    let asked = Some(("title", "desc"));
    assert_eq!(told(&flat, "pending", asked), pair("title", "desc"));
    assert_eq!(told(&tree, "", None), pair("menu_order title", "asc"));
    assert_eq!(told(&tree, "", asked), pair("title", "desc"));
}

#[test]
fn columns_take_what_fits_of_an_answer() {
    let kind = kind(r#"{"show_ui":true}"#, Vec::new());
    let answer = r#"{"cb":"x","a\"b":"Out","a<b":"Out","list":["Out"],"sku":"SKU","odd key":7}"#;
    let of = |answers: &[(&'static str, &'static str)]| with(answers, || columns(&kind, "", false));
    let listed = of(&[("manage_posts_columns", answer)]);
    assert_eq!(keys(&listed), ["cb", "sku", "odd key"]);
    assert_eq!(listed.last().unwrap().label, "7");
    // Without a title, the first column but the boxes is the primary one.
    assert_eq!(primary(&listed), Some("sku"));
    // An answer that is not an array changes nothing.
    let kept = of(&[("manage_ext_item_posts_columns", "false")]);
    assert_eq!(keys(&kept), ["cb", "title", "date"]);
    assert_eq!(primary(&kept), Some("title"));
    let boxes = of(&[("manage_edit-ext_item_columns", r#"{"cb":"x"}"#)]);
    assert_eq!((keys(&boxes), primary(&boxes)), (vec!["cb"], None));
    // The primary column is one of the list's.
    for (answer, column) in [
        (r#""date""#, "date"),
        (r#""none""#, "title"),
        (r#""""#, "title"),
    ] {
        let listed = of(&[("list_table_primary_column", answer)]);
        assert_eq!(primary(&listed), Some(column), "{answer}");
    }
    // A callback is handed the columns.
    let first = of(&[("manage_posts_columns", "first")]);
    assert_eq!(keys(&first), ["cb"]);
    assert_eq!(first[0].label, "<input type=\"checkbox\" />");
    // No array sorts nothing.
    let unsorted = of(&[("manage_edit-ext_item_sortable_columns", "null")]);
    assert!(unsorted.iter().all(|column| column.sort.is_none()));
}

#[test]
fn sortable_entries_read_as_php_reads_them() {
    let read = |json: &str| {
        sortable(&json_decode(json.as_bytes()).unwrap()).map(|sort| {
            let texts = [sort.orderby, sort.abbr, sort.caption].map(Cow::into_owned);
            (texts, sort.desc_first, sort.initial)
        })
    };
    let texts =
        |orderby: &str, abbr: &str, caption: &str| [orderby, abbr, caption].map(String::from);
    assert_eq!(read(r#""""#), None);
    assert_eq!(read("[]"), None);
    assert_eq!(read(r#""sku""#), Some((texts("sku", "", ""), false, None)));
    assert_eq!(
        read(r#"["sku",1,"SKU","By SKU.","asc"]"#),
        Some((texts("sku", "SKU", "By SKU."), true, Some("asc")))
    );
    assert_eq!(
        read(r#"["sku",0,false,null,"desc"]"#),
        Some((texts("sku", "", ""), false, Some("desc")))
    );
    assert_eq!(
        read(r#"{"1":true,"4":"up"}"#),
        Some((texts("", "", ""), true, None))
    );
}

#[test]
fn terms_link_by_the_taxonomy_s_query_var() {
    let site = Role("administrator");
    let cell = |args: &str, key: &str| {
        let kind = kind(r#"{"show_ui":true}"#, vec![taxonomy("category", args)]);
        column_default(&site, &kind, &hello(), key)
    };
    let named = cell(r#"{"query_var":"shelf"}"#, "taxonomy-category");
    assert!(named.contains("?shelf=uncategorized\""), "{named}");
    let unnamed = cell(r#"{"query_var":false}"#, "taxonomy-category");
    assert!(
        unnamed.contains("?taxonomy=category&#038;term=uncategorized\""),
        "{unnamed}"
    );
    // A column of a taxonomy that is not the type's.
    assert_eq!(cell("{}", "taxonomy-ext_none"), none(""));
}

#[test]
fn a_type_not_viewable_has_no_view_link() {
    let site = Role("administrator");
    let actions = |args: &str| post_row_actions(&site, &kind(args, Vec::new()), &item(), false);
    assert!(actions(r#"{"public":true}"#).contains("<span class='view'>"));
    let private = actions(r#"{"show_ui":true}"#);
    assert!(!private.contains("<span class='view'>"));
    assert!(private.contains("<span class='inline hide-if-no-js'>"));
    // Of a hierarchical type, through its own filter; none left print none.
    let tree = kind(r#"{"public":true,"hierarchical":true}"#, Vec::new());
    let emptied = with(
        &[("page_row_actions", "[]"), ("post_row_actions", "null")],
        || post_row_actions(&site, &tree, &item(), false),
    );
    assert!(!emptied.contains("<span"), "{emptied}");
}

/// A label or a term cannot be read as a condition or a placeholder of the
/// editors' templates.
#[test]
fn inline_editors_print_labels_as_they_are() {
    let label = "{?bulk}%tax%{/title}";
    let args = format!(r#"{{"labels":{{"name":"{label}"}}}}"#);
    let hierarchical = format!(r#"{{"hierarchical":true,"labels":{{"name":"{label}"}}}}"#);
    let kind = kind(
        r#"{"show_ui":true,"supports":["title","trackbacks"]}"#,
        vec![
            taxonomy("ext_tag", &args),
            taxonomy("ext_cat", &hierarchical),
        ],
    );
    let site = Role("administrator");
    let listed = columns(&kind, "", false);
    let form = inline_edit(&site, &kind, &item(), (&listed, 3), "", false);
    assert_eq!(form.matches(label).count(), 2, "{form}");
    assert!(form.contains("name=\"ping_status\""));
    assert!(!form.contains("name=\"comment_status\""));
}

/// A list filtered to no links, months or filters, and a type's own word
/// for an empty trash.
#[test]
fn a_list_without_links_prints_none() {
    let kind = kind(
        r#"{"show_ui":true,"labels":{"not_found":"Nothing","not_found_in_trash":""}}"#,
        Vec::new(),
    );
    let listed = columns(&kind, "", false);
    let listing = Listing {
        kind,
        filter: "trash".into(),
        page: 1,
        pages: 1,
        mode: "list".into(),
        ..Listing::default()
    };
    let url = format!("{}/hs-admin/edit?post_type=ext_item", crate::tests::SITE);
    let page = with(
        &[
            ("views_edit-ext_item", "[]"),
            ("disable_months_dropdown", "true"),
        ],
        || {
            list_content(
                &Role("administrator"),
                &listing,
                (&listed, &[]),
                (&url, crate::tests::SITE),
                "/hs-admin/edit?post_type=ext_item",
            )
        },
    );
    assert!(!page.contains("subsubsub"));
    assert!(!page.contains("filter-by-date") && !page.contains("post-query-submit"));
    assert!(page.contains(">Nothing</td>"), "{page}");
}

/// A column of a hierarchical type's own, its taxonomy's column, and a row
/// without a title.
#[test]
fn cells_of_a_tree_are_printed_by_its_actions() {
    let site = Role("administrator");
    let shelf = taxonomy(
        "ext_shelf",
        r#"{"show_admin_column":true,"show_in_quick_edit":false,"labels":{"name":"Shelves"}}"#,
    );
    let carton = taxonomy("ext_box", "{}");
    let kind = kind(
        r#"{"public":true,"hierarchical":true}"#,
        vec![shelf, carton],
    );
    let listed = columns(&kind, "", false);
    assert_eq!(keys(&listed), ["cb", "title", "taxonomy-ext_shelf", "date"]);
    let data = inline_data(&site, &kind, &item());
    assert!(
        data.contains("id=\"ext_box_1\"") && !data.contains("ext_shelf"),
        "{data}"
    );

    let untitled = Post {
        title: b"0".to_vec(),
        ..item()
    };
    let printed = with(
        &[
            (
                "manage_ext_item_posts_columns",
                r#"{"sku":"SKU","size":"Size"}"#,
            ),
            ("manage_pages_custom_column", ""),
            ("manage_ext_item_posts_custom_column", ""),
        ],
        || {
            let listed = columns(&kind, "", false);
            let level = Level::Flat(0);
            row(&site, (&kind, &untitled), (&listed, &[]), "", false, level)
        },
    );
    let cell = |key: &str| {
        format!("[manage_pages_custom_column {key} 1][manage_ext_item_posts_custom_column {key} 1]")
    };
    assert!(
        printed.contains(&format!(
            "aria-label=\"no title\">{}<div class=\"row-actions\">",
            cell("sku")
        )),
        "{printed}"
    );
    assert!(
        printed.contains(&format!("data-colname=\"Size\">{}</td>", cell("size"))),
        "{printed}"
    );
}

/// The toolbar links to the archive of a public type shown in it.
#[test]
fn a_list_links_to_its_type_s_archive() {
    let site = Role("own:administrator");
    let url = format!("{}/hs-admin/edit", crate::tests::SITE);
    let browser = Browser {
        user_agent: b"",
        mobile_hint: None,
        isolated: false,
    };
    let page = |name: &str| {
        let args = ListArgs {
            post_type: PostType::named(name.as_bytes(), site.own_types()).unwrap(),
            ..ListArgs::default()
        };
        let answer = edit(&site, &args, &url, SITE, "/hs-admin/edit", &browser);
        let Some(Answer::Page(html)) = answer else {
            panic!("{answer:?}");
        };
        html
    };
    let shown = page("ext_item");
    assert!(shown.contains("id='wp-admin-bar-archive'"), "{shown}");
    assert!(shown.contains("?post_type=ext_item'>See &lt;all&gt;</a>"));
    for name in ["ext_private", "ext_off", "ext_none"] {
        assert!(!page(name).contains("wp-admin-bar-archive"), "{name}");
    }
}

/// Each column of a plugin's own has its boxes, core's have none; Quick
/// Edit alone keeps the author of a type without authors.
#[test]
fn own_columns_have_boxes_in_both_editors() {
    let kind = kind(r#"{"show_ui":true}"#, Vec::new());
    let form = with(
        &[
            (
                "manage_posts_columns",
                r#"{"cb":"","title":"Title","sku":"SKU"}"#,
            ),
            ("quick_edit_custom_box", ""),
            ("bulk_edit_custom_box", ""),
        ],
        || {
            let listed = columns(&kind, "", false);
            inline_edit(
                &Role("administrator"),
                &kind,
                &item(),
                (&listed, 3),
                "",
                false,
            )
        },
    );
    let (quick, bulk) = form.split_once("id=\"bulk-edit\"").unwrap();
    assert_eq!(quick.matches("_custom_box ").count(), 1, "{quick}");
    assert!(quick.contains("[quick_edit_custom_box sku ext_item ]"));
    assert_eq!(bulk.matches("_custom_box ").count(), 1, "{bulk}");
    assert!(bulk.contains("[bulk_edit_custom_box sku ext_item]"));
    let author = "<input type=\"hidden\" name=\"post_author\" value=\"\" />";
    assert!(quick.contains(author) && !bulk.contains(author));
}

#[test]
fn a_filter_turns_the_months_off() {
    let listing = Listing {
        kind: kind(r#"{"show_ui":true}"#, Vec::new()),
        ..Listing::default()
    };
    let nav = |answers: &[(&'static str, &'static str)]| {
        with(answers, || {
            let site = Role("administrator");
            let nav = Nav {
                months: Nav::new(&site, &listing).months.map(|_| vec![(2026, 12)]),
                bulk: Vec::new(),
            };
            tablenav(&site, &listing, "top", &nav, String::new())
        })
    };
    assert!(nav(&[]).contains("filter-by-date"));
    assert!(nav(&[("disable_months_dropdown", "false")]).contains("filter-by-date"));
    assert!(!nav(&[("disable_months_dropdown", "true")]).contains("filter-by-date"));
}

/// A filter that keeps the arguments it was handed.
struct Seen(std::sync::Mutex<Vec<Value>>);

impl Dispatch for Seen {
    fn attached(&self, hook: &str) -> bool {
        hook == "post_row_actions"
    }
    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        self.0.lock().unwrap().extend_from_slice(args);
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

#[test]
fn row_actions_hand_no_post_password_to_an_extension() {
    let seen = Arc::new(Seen(std::sync::Mutex::new(Vec::new())));
    let dispatch: Arc<dyn Dispatch> = seen.clone();
    let post = Post {
        password: b"hunter2".to_vec(),
        ..item()
    };
    let kind = kind(r#"{"public":true}"#, Vec::new());
    scoped(&dispatch, || {
        post_row_actions(&Role("administrator"), &kind, &post, false)
    });
    let args = seen.0.lock().unwrap();
    assert_eq!(args.len(), 1);
    let Value::Object { properties, .. } = &args[0] else {
        panic!("a WP_Post");
    };
    assert_eq!(
        lookup(properties, "post_password"),
        Some(&Value::String(Vec::new()))
    );
}

/// A type registered with `capabilities` and no `map_meta_cap` asks for the
/// registered names themselves: a user with only the one to list sees no
/// Quick Edit data, so no password, and no row actions.
#[test]
fn explicit_capabilities_guard_the_screen_and_a_password() {
    use crate::menu::{Look, admin_menu};

    let screen = Screen {
        pagenow: "edit.php",
        typenow: "ext_raw",
        taxonomy: "",
        parent_file: None,
        submenu_file: None,
        plugin_page: None,
    };
    let list = |role: &'static str| {
        let site = Role(role);
        let uri = "/hs-admin/edit?post_type=ext_raw";
        let args = ListArgs {
            post_type: PostType::named(b"ext_raw", site.own_types()).unwrap(),
            ..ListArgs::default()
        };
        edit(&site, &args, &format!("{SITE}{uri}"), SITE, uri, &BROWSER)
    };
    let nobody = Role("rawcaps:nobody");
    assert!(matches!(list("rawcaps:nobody"), Some(Answer::Denied(_))));
    let menu = admin_menu(&nobody, &screen, Look::Block, "").unwrap_or_default();
    assert!(!menu.contains("edit?post_type=ext_raw"), "{menu}");

    let only = page(list("rawcaps:lister"));
    assert!(only.contains("Raw record"), "{only}");
    assert!(!only.contains("s3cret"), "{only}");
    assert!(!only.contains("id=\"inline_951\""), "{only}");
    assert!(!only.contains("class=\"editinline\""), "{only}");

    let full = page(list("rawcaps:full"));
    assert!(full.contains("id=\"inline_951\""), "{full}");
    assert!(full.contains("s3cret"), "{full}");
    let menu = admin_menu(&Role("rawcaps:full"), &screen, Look::Block, "").unwrap();
    assert!(menu.contains("edit?post_type=ext_raw"), "{menu}");
}

/// A label an extension registers is text wherever it is printed.
#[test]
fn registered_labels_print_as_text() {
    use crate::menu::{Look, admin_menu};

    let site = Role("evil:administrator");
    let uri = "/hs-admin/edit?post_type=ext_evil";
    let args = ListArgs {
        post_type: PostType::named(b"ext_evil", site.own_types()).unwrap(),
        ..ListArgs::default()
    };
    let list = page(edit(
        &site,
        &args,
        &format!("{SITE}{uri}"),
        SITE,
        uri,
        &BROWSER,
    ));
    let screen = Screen {
        pagenow: "edit.php",
        typenow: "ext_evil",
        taxonomy: "",
        parent_file: None,
        submenu_file: None,
        plugin_page: None,
    };
    let menu = admin_menu(&site, &screen, Look::Block, "").unwrap();
    for (what, html) in [("list", &list), ("menu", &menu)] {
        assert!(!html.contains("<script>alert(1)"), "{what}");
        assert!(html.contains("&lt;script&gt;alert(1)"), "{what}");
        assert!(!html.contains("&amp;lt;"), "{what}");
    }
    assert!(list.contains("colspanchange"), "{list}");
}

#[test]
fn the_parent_selector_is_bounded_and_needs_page_attributes() {
    let own = kind(r#"{"show_ui":true,"hierarchical":true}"#, Vec::new());
    assert_eq!(
        published_query(&own, MAX_PARENT_OPTIONS).limit,
        MAX_PARENT_OPTIONS
    );
    for (args, offered) in [
        (
            r#"{"show_ui":true,"hierarchical":true,"supports":["title","page-attributes"]}"#,
            true,
        ),
        (
            r#"{"show_ui":true,"hierarchical":true,"supports":["title"]}"#,
            false,
        ),
        (
            r#"{"show_ui":true,"supports":["title","page-attributes"]}"#,
            false,
        ),
    ] {
        assert_eq!(
            has_parent_selector(&kind(args, Vec::new())),
            offered,
            "{args}"
        );
    }
    assert!(has_parent_selector(&PAGE) && !has_parent_selector(&POST));
    // A chain of parents indents only so far.
    let chain: Vec<Post> = (1..=40)
        .map(|id| Post {
            id,
            parent: id - 1,
            title: b"p".to_vec(),
            ..item()
        })
        .collect();
    let options = page_options(&chain, "");
    let deepest = "&nbsp;".repeat(MAX_PARENT_INDENT * 3);
    assert!(
        options.contains(&format!("level-39\" value=\"40\">{deepest}p")),
        "{options}"
    );
    assert!(!options.contains(&format!("{deepest}&nbsp;")), "{options}");
}

#[test]
fn columns_and_sortable_columns_are_bounded() {
    let kind = kind(r#"{"show_ui":true}"#, Vec::new());
    let many: Vec<String> = (0..80).map(|n| format!(r#""k{n}":"Label {n}""#)).collect();
    let long = "x".repeat(MAX_COLUMN_LABEL + 1);
    let columns_json: &'static str = Box::leak(
        format!(r#"{{"title":"Title","long":"{long}",{}}}"#, many.join(",")).into_boxed_str(),
    );
    // The entries past the bound are not read, whatever columns they name.
    let sorts: Vec<String> = (0..MAX_COLUMNS)
        .map(|n| format!(r#""z{n}":"s{n}""#))
        .chain(["\"k0\":\"late\"".to_string()])
        .collect();
    let sorts_json: &'static str = Box::leak(format!("{{{}}}", sorts.join(",")).into_boxed_str());
    let listed = with(
        &[
            ("manage_edit-ext_item_columns", columns_json),
            ("manage_edit-ext_item_sortable_columns", sorts_json),
        ],
        || columns(&kind, "", false),
    );
    assert_eq!(listed.len(), MAX_COLUMNS);
    assert!(listed.iter().all(|column| column.key != "long"));
    assert_eq!(listed[0].key, "title");
    let sorted: Vec<&str> = listed
        .iter()
        .filter(|column| column.sort.is_some())
        .map(|column| column.key.as_str())
        .collect();
    assert!(sorted.is_empty(), "{sorted:?}");
}

/// Records the order of the hooks it is asked about.
struct Order(std::sync::Mutex<Vec<String>>);

impl Dispatch for Order {
    fn attached(&self, hook: &str) -> bool {
        matches!(
            hook,
            "admin_head" | "manage_edit-ext_item_columns" | "views_edit-ext_item"
        )
    }
    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        self.0.lock().unwrap().push(hook.into());
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
    fn printing(
        &self,
        hook: &str,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        self.0.lock().unwrap().push(hook.into());
        core(None)
    }
}

#[test]
fn the_header_hooks_run_before_the_list_is_built() {
    let site = Role("own:administrator");
    let args = ListArgs {
        post_type: PostType::named(b"ext_item", site.own_types()).unwrap(),
        ..ListArgs::default()
    };
    let order = Arc::new(Order(std::sync::Mutex::new(Vec::new())));
    let dispatch: Arc<dyn Dispatch> = order.clone();
    let uri = "/hs-admin/edit?post_type=ext_item";
    let answer = scoped(&dispatch, || {
        edit(&site, &args, &format!("{SITE}{uri}"), SITE, uri, &BROWSER)
    });
    assert!(page(answer).contains("wp-list-table"));
    let seen = order.0.lock().unwrap();
    let at = |hook: &str| seen.iter().position(|seen| seen == hook).unwrap();
    assert!(
        at("admin_head") < at("manage_edit-ext_item_columns"),
        "{seen:?}"
    );
    assert!(at("admin_head") < at("views_edit-ext_item"), "{seen:?}");
}

#[test]
fn a_type_with_categories_gets_their_column_and_dropdown() {
    let site = Role("administrator");
    let nav = |args: &str| {
        let kind = kind(args, Vec::new());
        let listing = Listing {
            kind: kind.clone(),
            ..Listing::default()
        };
        let columns = keys(&columns(&kind, "", false))
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>();
        (
            columns,
            tablenav(
                &site,
                &listing,
                "top",
                &Nav::new(&site, &listing),
                String::new(),
            ),
        )
    };
    let (columns, with) = nav(r#"{"show_ui":true,"taxonomies":["category"]}"#);
    assert!(columns.contains(&"categories".to_string()), "{columns:?}");
    assert!(with.contains("name='cat'"), "{with}");
    let (columns, without) = nav(r#"{"show_ui":true}"#);
    assert!(!columns.contains(&"categories".to_string()));
    assert!(!without.contains("name='cat'"), "{without}");
}

/// The bulk actions are asked of the extensions once for both menus, and
/// a group of them prints as an `optgroup`.
struct Bulky(std::sync::Mutex<usize>);

impl Dispatch for Bulky {
    fn attached(&self, hook: &str) -> bool {
        hook == "bulk_actions-edit-ext_item"
    }
    fn filter(&self, _: &str, mut value: Value, _: &[Value]) -> Value {
        *self.0.lock().unwrap() += 1;
        let stock = json_decode(br#"{"restock":"Restock","a\"b":"x","deep":{"n":1}}"#).unwrap();
        if let Value::Array(entries) = &mut value {
            entries.push((Key::String(b"Stock".to_vec()), stock));
        }
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

#[test]
fn bulk_actions_are_asked_once_and_may_be_grouped() {
    let site = Role("administrator");
    let kind = kind(r#"{"show_ui":true}"#, Vec::new());
    let listing = Listing {
        kind,
        posts: vec![item()],
        ..Listing::default()
    };
    let asked = Arc::new(Bulky(std::sync::Mutex::new(0)));
    let dispatch: Arc<dyn Dispatch> = asked.clone();
    let (top, bottom) = scoped(&dispatch, || {
        let nav = Nav::new(&site, &listing);
        (
            tablenav(&site, &listing, "top", &nav, String::new()),
            tablenav(&site, &listing, "bottom", &nav, String::new()),
        )
    });
    assert_eq!(*asked.0.lock().unwrap(), 1);
    for menu in [&top, &bottom] {
        assert!(menu.contains("<optgroup label=\"Stock\">"), "{menu}");
        assert!(
            menu.contains("<option value=\"restock\">Restock</option>"),
            "{menu}"
        );
        assert!(menu.contains("</optgroup>"), "{menu}");
        assert!(!menu.contains("deep") && !menu.contains("a\"b"), "{menu}");
    }
    // An answer that is no array leaves the core actions.
    let kept = with(&[("bulk_actions-edit-ext_item", "null")], || {
        tablenav(
            &site,
            &listing,
            "top",
            &Nav::new(&site, &listing),
            String::new(),
        )
    });
    assert!(
        kept.contains("value=\"edit\"") && kept.contains("value=\"trash\""),
        "{kept}"
    );
}

/// Where the primary column is another one, the title's cell has no row
/// actions: they follow the primary column.
#[test]
fn the_title_without_the_primary_column_has_no_row_actions() {
    let site = Role("administrator");
    let kind = kind(r#"{"show_ui":true}"#, Vec::new());
    let printed = with(&[("list_table_primary_column", r#""date""#)], || {
        let listed = columns(&kind, "", false);
        row(
            &site,
            (&kind, &item()),
            (&listed, &[]),
            "",
            false,
            Level::Flat(0),
        )
    });
    assert!(printed.contains("title column-title"), "{printed}");
    assert!(printed.contains("column-primary"), "{printed}");
    let (_, title) = printed.split_once("column-title").unwrap();
    let (title, _) = title.split_once("</th>").unwrap();
    assert!(!title.contains("row-actions"), "{title}");
}

/// A custom column is printed by the hook of its list: a hierarchical
/// type's by `manage_pages_custom_column`, any other's by
/// `manage_posts_custom_column`, then the type's own.
#[test]
fn a_custom_column_is_printed_by_its_list_s_hook() {
    let site = Role("administrator");
    let answers = [
        ("manage_pages_custom_column", ""),
        ("manage_posts_custom_column", ""),
        ("manage_ext_item_posts_custom_column", ""),
    ];
    for (args, general) in [
        (
            r#"{"show_ui":true,"hierarchical":true}"#,
            "manage_pages_custom_column",
        ),
        (r#"{"show_ui":true}"#, "manage_posts_custom_column"),
    ] {
        let kind = kind(args, Vec::new());
        let printed = with(&answers, || column_default(&site, &kind, &item(), "sku"));
        let expected = format!("[{general} sku 1][manage_ext_item_posts_custom_column sku 1]");
        assert_eq!(printed, expected, "{args}");
    }
}

/// The link of a term in a post of an extension's type carries the type.
#[test]
fn a_term_link_of_an_extension_s_post_names_its_type() {
    let site = Role("administrator");
    let own = vec![taxonomy("category", r#"{"query_var":"shelf"}"#)];
    let kind = kind(r#"{"show_ui":true}"#, own);
    let cell = column_default(&site, &kind, &item(), "taxonomy-category");
    assert!(
        cell.contains("?post_type=ext_item&#038;shelf=uncategorized\""),
        "{cell}"
    );
}
