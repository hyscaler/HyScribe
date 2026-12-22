// SPDX-License-Identifier: AGPL-3.0-or-later

//! The lists of the extensions' post types where the PHP goldens do not
//! reach: odd answers of the filters, and types registered in other ways.

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_phpser::json_decode;

use super::*;

/// The extensions' callbacks: each filter's answer; each action prints its
/// name.
struct Answers(Vec<(&'static str, &'static str)>);

impl Dispatch for Answers {
    fn attached(&self, hook: &str) -> bool {
        self.0.iter().any(|(name, _)| *name == hook)
    }
    fn filter(&self, hook: &str, _: Value, _: &[Value]) -> Value {
        let answer = self.0.iter().find(|(name, _)| *name == hook);
        json_decode(answer.unwrap().1.as_bytes()).unwrap()
    }
    fn action(&self, _: &str, _: &[Value]) {}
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
