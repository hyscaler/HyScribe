// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the classic editor's scripts ask `admin-ajax.php` for: the sample
//! permalink, the featured image's box, the comments, the tags, the terms
//! added and the posts to link to.

use hyscribe_kses::{esc_html, strip_tags};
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
    let image = (image != -1 && image != 0).then(|| image.to_string().into_bytes());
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

/// `wp_ajax_ajax_tag_search()`: the names of the terms of `taxonomy` that
/// hold what follows the last comma of `asked`, one to a line; `number` of
/// them, all for 0.
pub fn tag_search(site: &dyn ClassicSite, taxonomy: &str, asked: &[u8], number: i64) -> Vec<u8> {
    let last = asked.rsplit(|b| *b == b',').next().unwrap_or_default();
    let search = php_trim(last);
    if search.len() < 2 {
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
/// types, those that hold `search` when given, or `false` for none.
pub fn links_json(site: &dyn ClassicSite, search: Option<&[u8]>, page: u64) -> Vec<u8> {
    let own = site.own_types();
    let public = own.iter().filter(|own| own.public);
    let mut post_types: Vec<String> = ["post", "page", "attachment"].map(String::from).to_vec();
    post_types.extend(public.map(|own| own.name.clone()));
    let search = text(search.unwrap_or_default());
    let skipped = page.saturating_sub(1).saturating_mul(LINKS.into());
    let terms = search_terms(&search);
    let searched = !terms.is_empty();
    let (found, _) = site.list_posts(&PostQuery {
        post_types,
        statuses: vec![StatusFilter {
            status: "publish".into(),
            author: None,
            post_type: None,
        }],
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
    let answer = if entries.is_empty() {
        Value::Bool(false)
    } else {
        list(entries)
    };
    let mut json = json_encode(&answer).unwrap_or_default();
    json.push(b'\n');
    json
}
