// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the classic editor's scripts ask `admin-ajax.php` for: the sample
//! permalink, the featured image's box, the comments, the tags, the terms
//! added and the posts to link to.

use hyscribe_kses::{esc_html, esc_url_raw, strip_tags};
use hyscribe_model::hooks::{apply_filters_taking_any, has_filter};
use hyscribe_model::{OrderBy, Post, PostQuery, StatusFilter, Term, TermOrder, TermQuery};
use hyscribe_phpser::{Value, is_empty_string, json_encode, php_trim};
use hyscribe_render::date::{self, Zone};
use hyscribe_render::formatting::sanitize_title;
use hyscribe_render::post::admin_title;
use hyscribe_render::{search_count, search_terms};

use super::boxes::{checklist_field, parents};
use super::{ClassicSite, sample_permalink};
use crate::actions::{ajax_response, wp_ajax};
use crate::comments::{self, CommentQuery, CommentsSite, comment_order};
use crate::media::attachment::featured_box;
use crate::own_taxonomies::{TaxLabels, TaxonomyScreen};
use crate::page::object;
use crate::posts::{PostType, terms_checklist_of};
use crate::text;
use crate::tools::personal_data::list;

/// The posts a page of the link dialog lists.
const LINKS: u32 = 20;

/// The comments the box asks for at a time.
const COMMENTS: u64 = 10;

/// `get_sample_permalink_html( $id, $title, $slug )`: with a `slug`, the
/// name it makes, or `title` where it is empty.
pub fn permalink_html(
    site: &dyn ClassicSite,
    post: &Post,
    (title, slug): (&[u8], Option<&[u8]>),
) -> String {
    let name = slug.map(|slug| {
        let given = if is_empty_string(slug) { title } else { slug };
        match sanitize_title(given) {
            name if name.is_empty() => post.id.to_string().into_bytes(),
            name => name,
        }
    });
    sample_permalink(site, post, name)
}

/// `wp_send_json_success( _wp_post_thumbnail_html( $image, $post ) )`;
/// `None` for a file whose image is not ported.
pub fn thumbnail_html(site: &dyn ClassicSite, post: &Post, image: i64) -> Option<Vec<u8>> {
    let kind = PostType::named(post.post_type.as_bytes(), site.own_types())?;
    let labels = kind.labels();
    let image = (image != 0).then(|| image.to_string().into_bytes());
    let names = (
        labels.set_featured_image.as_str(),
        labels.remove_featured_image.as_str(),
    );
    let html = crate::menu::clean_links(&featured_box(site, post, image, names)?);
    let answer = object(vec![
        ("success", Value::Bool(true)),
        ("data", Value::String(html.into_bytes())),
    ]);
    json_encode(&answer)
}

/// `wp_ajax_get_comments()`: the rows of the comments of the post `id`,
/// `start` skipped; none where it has no more.
pub fn comments_xml(site: &dyn CommentsSite, id: u64, start: u64) -> Option<String> {
    let order = comment_order("", "")?;
    let (found, _) = site.list_comments(&CommentQuery {
        approved: &["0", "1"],
        user: None,
        types: &[],
        search: None,
        order: &order,
        post: id,
        offset: start,
        number: COMMENTS,
    });
    if found.is_empty() {
        return None;
    }
    let rows = comments::ajax_rows(site, &found);
    let rows = format!("<response_data><![CDATA[{rows}]]></response_data>");
    let response = ajax_response("get-comments", ("comments", 0, "1"), &rows, &[]);
    Some(wp_ajax(&[response]))
}

/// `wp_ajax_ajax_tag_search()`: the names of the terms of `taxonomy`, whose
/// object is `handed` to the filters, that hold what follows the last comma
/// of `asked`, one to a line; `number` of them, all for 0.
pub fn tag_search(
    site: &dyn ClassicSite,
    (taxonomy, handed): (&str, &Value),
    asked: &[u8],
    number: i64,
) -> Vec<u8> {
    let last = asked.rsplit(|b| *b == b',').next().unwrap_or_default();
    let search = php_trim(last);
    let args = || vec![handed.clone(), Value::String(search.to_vec())];
    let least = apply_filters_taking_any("term_search_min_chars", Value::Int(2), args).to_int();
    if least == 0 || i64::try_from(search.len()).is_ok_and(|given| given < least) {
        return Vec::new();
    }
    let limit = number.unsigned_abs();
    let found = site.list_terms(&TermQuery {
        taxonomy: taxonomy.into(),
        order: Some((TermOrder::Name, false)),
        name_like: Some(text(search)),
        limit: (limit > 0).then_some(limit),
        ..TermQuery::default()
    });
    let names: Vec<Vec<u8>> = found.into_iter().map(|term| term.name).collect();
    let hook = "ajax_term_search_results";
    if !has_filter(hook) {
        return names.join(&b'\n');
    }
    let names = list(names.into_iter().map(Value::String).collect());
    let names = apply_filters_taking_any(hook, names, args);
    // A name has no markup, nor has what a callback puts in its place.
    let names = names.as_array().unwrap_or_default().iter();
    let names: Vec<Vec<u8>> = names
        .map(|(_, name)| strip_tags(&name.to_php_string()))
        .collect();
    names.join(&b'\n')
}

/// The labels of `taxonomy`, core's or one of `own`, and whether it is
/// hierarchical.
pub fn taxonomy_labels(taxonomy: &str, own: &[TaxonomyScreen]) -> Option<(TaxLabels, bool)> {
    match taxonomy {
        "category" => Some((TaxLabels::registered(true, &[]), true)),
        "post_tag" => Some((TaxLabels::registered(false, &[]), false)),
        _ => own
            .iter()
            .find(|screen| screen.name == taxonomy)
            .map(|screen| (screen.labels.clone(), screen.hierarchical)),
    }
}

/// `_wp_ajax_add_hierarchical_term()`'s answer once the terms are added:
/// the checklist of the tree of `under`, those of `chosen` checked, and the
/// list of parents. Without `under`, no term was added.
pub fn added_terms(
    site: &dyn ClassicSite,
    (taxonomy, labels, assigns): (&str, &TaxLabels, bool),
    under: Option<u64>,
    chosen: &[u64],
) -> String {
    let terms = site.terms(taxonomy);
    let (what, id, position) = match under {
        Some(under) => (taxonomy, under, "-1"),
        None => ("object", 0, "1"),
    };
    let checklist = under.map_or_else(String::new, |under| {
        let terms = tree(&terms, under);
        let field = format!("{}[]", checklist_field(taxonomy));
        terms_checklist_of(site, terms, (taxonomy, &field), chosen, assigns)
            .replace(['\n', '\t'], "")
    });
    let checklist = format!("<response_data><![CDATA[{checklist}]]></response_data>");
    let parents = parents(taxonomy, labels, &terms);
    let supplemental: [(&str, &[u8]); 1] = [("newcat_parent", parents.as_bytes())];
    let action = format!("add-{taxonomy}");
    let response = ajax_response(&action, (what, id, position), &checklist, &supplemental);
    wp_ajax(&[response])
}

/// The term `id` of `terms`, then those below it, each after its parent.
pub(super) fn tree(terms: &[Term], id: u64) -> Vec<Term> {
    let mut found: Vec<Term> = terms.iter().filter(|term| term.id == id).cloned().collect();
    let mut at = 0;
    while let Some(parent) = found.get(at).map(|term| term.id) {
        at += 1;
        let below = terms.iter().filter(|term| term.parent == parent);
        let new: Vec<Term> = below
            .filter(|term| !found.iter().any(|found| found.id == term.id))
            .cloned()
            .collect();
        found.splice(at..at, new);
    }
    found
}

/// `wp_ajax_wp_link_ajax()`: a page of the published posts of the public
/// types, those that hold `search` when given, or `false` for none. `parse`
/// reads what the `wp_link_query_args` filters ask for, which narrows it.
pub fn links_json(
    site: &dyn ClassicSite,
    asked: Option<&[u8]>,
    page: u64,
    parse: &dyn Fn(&Value) -> Option<PostQuery>,
) -> Vec<u8> {
    let own = site.own_types();
    let public = own.iter().filter(|own| own.public);
    let mut post_types: Vec<String> = ["post", "page", "attachment"].map(String::from).to_vec();
    post_types.extend(public.map(|own| own.name.clone()));
    let search = text(asked.unwrap_or_default());
    let skipped = page.saturating_sub(1).saturating_mul(LINKS.into());
    let mut args = Value::Null;
    if has_filter("wp_link_query_args") || has_filter("wp_link_query") {
        let string = |text: &[u8]| Value::String(text.to_vec());
        let names = post_types.iter().map(|name| string(name.as_bytes()));
        let mut given = vec![
            ("post_type", list(names.collect())),
            ("suppress_filters", Value::Bool(true)),
            ("update_post_term_cache", Value::Bool(false)),
            ("update_post_meta_cache", Value::Bool(false)),
            ("post_status", string(b"publish")),
            ("posts_per_page", Value::Int(LINKS.into())),
        ];
        given.extend(asked.map(|asked| ("s", string(asked))));
        given.push(("offset", Value::Int(skipped.cast_signed())));
        args = apply_filters_taking_any("wp_link_query_args", object(given), Vec::new);
    }
    let terms = search_terms(&search);
    let searched = !terms.is_empty();
    let published = StatusFilter {
        status: "publish".into(),
        author: None,
        post_type: None,
    };
    let narrowed = parse(&args).map(|mut query| {
        query.post_types.retain(|name| post_types.contains(name));
        query.statuses = vec![published.clone()];
        query.statuses_out = None;
        query
    });
    let query = narrowed.unwrap_or(PostQuery {
        post_types,
        statuses: vec![published],
        search: terms,
        search_count: search_count(&search),
        sentence: search,
        logged_in: true,
        limit: LINKS,
        order: if searched {
            vec![(OrderBy::Relevance, false), (OrderBy::Date, false)]
        } else {
            Vec::new()
        },
        offset: u32::try_from(skipped).unwrap_or(u32::MAX),
        ..PostQuery::default()
    });
    let found = match query.post_types.is_empty() {
        true => Vec::new(),
        false => site.list_posts(&query).0,
    };
    let info = |post: &Post| match post.post_type.as_str() {
        "post" => date::format("Y/m/d", &post.date, Zone::Utc).into_bytes(),
        "page" => b"Page".to_vec(),
        name => own
            .iter()
            .find(|own| own.name == name)
            .map_or(b"Media".to_vec(), |own| {
                own.labels.singular_name.clone().into_bytes()
            }),
    };
    let entries: Vec<_> = found
        .iter()
        .map(|post| {
            let title = esc_html(&strip_tags(&admin_title(post)));
            object(vec![
                ("ID", Value::Int(post.id.cast_signed())),
                ("title", Value::String(php_trim(title.as_bytes()).to_vec())),
                (
                    "permalink",
                    Value::String(site.permalink(post).into_bytes()),
                ),
                ("info", Value::String(info(post))),
            ])
        })
        .collect();
    let mut entries = list(entries);
    if has_filter("wp_link_query") {
        entries = apply_filters_taking_any("wp_link_query", entries, || vec![args]);
        entries = plain_links(&entries);
    }
    let answer = if entries.is_empty() {
        Value::Bool(false)
    } else {
        entries
    };
    let mut json = json_encode(&answer).unwrap_or_default();
    json.push(b'\n');
    json
}

/// The entries a `wp_link_query` callback leaves, each as the dialog takes
/// one: its script puts the texts in the page as they are.
fn plain_links(entries: &Value) -> Value {
    let entries = entries.as_array().unwrap_or_default().iter();
    let entry = |entry: &Value| {
        let held = |name: &str| entry.get_str(name).map(Value::to_php_string);
        let held = |name: &str| held(name).unwrap_or_default();
        let shown = |name: &str| Value::String(esc_html(&held(name)).into_bytes());
        object(vec![
            (
                "ID",
                Value::Int(entry.get_str("ID").map_or(0, Value::to_int)),
            ),
            ("title", shown("title")),
            ("permalink", Value::String(esc_url_raw(&held("permalink")))),
            ("info", shown("info")),
        ])
    };
    let entries = entries.filter(|(_, value)| value.as_array().is_some());
    list(entries.map(|(_, value)| entry(value)).collect())
}
