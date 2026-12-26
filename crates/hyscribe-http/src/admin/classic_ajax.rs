// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Ajax reads of the classic editor's boxes, once checked.

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::actions::Asked;
use hyscribe_admin::classic::ajax;
use hyscribe_admin::menu::{MenuUser as _, clean_links};
use hyscribe_admin::page::PageSite as _;
use hyscribe_admin::posts::PostsSite as _;
use hyscribe_kses::sanitize_key;
use hyscribe_phpser::{Value, absint};
use hyscribe_render::tag_buttons;

use crate::extensions::{link_query, taxonomy_object};

use super::saves::id_of;
use super::{Admin, HTML, JSON, XML, ajax_text, not_ported};

/// The answer to `action`, if it is one of these reads.
pub(super) fn read(admin: &Admin, asked: &Asked, action: &[u8]) -> Option<Response> {
    let sent = |value: Option<&Value>| value.map(Value::to_php_string);
    let html = |body: Vec<u8>| ajax_text(StatusCode::OK, HTML, body);
    let post = |name| admin.post(id_of(asked.post(name)));
    let taxonomy = |value: Option<&Value>| sanitize_key(&sent(value).unwrap_or_default());
    Some(match action {
        b"sample-permalink" => {
            let title = sent(asked.post("new_title")).unwrap_or_default();
            let slug = sent(asked.post("new_slug"));
            // Without the post, the check has refused the request.
            let post = post("post_id")?;
            let link = ajax::permalink_html(admin, &post, (&title, slug.as_deref()));
            html(clean_links(&link).into_bytes())
        }
        b"get-post-thumbnail-html" => {
            let image = asked.post("thumbnail_id").map_or(0, Value::to_int);
            match post("post_id").and_then(|post| ajax::thumbnail_html(admin, &post, image)) {
                Some(json) => ajax_text(StatusCode::OK, JSON, json),
                None => not_ported(),
            }
        }
        b"get-comments" => {
            let id = asked.request("p").map_or(0, absint);
            let start = asked.request("start").map_or(0, absint);
            match ajax::comments_xml(admin, id, start) {
                Some(xml) => ajax_text(StatusCode::OK, XML, clean_links(&xml).into_bytes()),
                None => html(b"1".to_vec()),
            }
        }
        b"ajax-tag-search" => {
            let search = sent(asked.get("q")).unwrap_or_default();
            let number = asked.get("number").map_or(0, Value::to_int);
            let name = taxonomy(asked.get("tax"));
            html(ajax::tag_search(
                admin,
                (&name, &taxonomy_object(&admin.reads.reads, &name)),
                &search,
                number,
            ))
        }
        b"get-tagcloud" => {
            let name = taxonomy(asked.post("tax"));
            let Some((labels, hierarchical)) =
                ajax::taxonomy_labels(&name, &admin.own_taxonomies())
            else {
                return Some(not_ported());
            };
            match tag_buttons(&admin.reads.reads, (&name, hierarchical)) {
                cloud if cloud.is_empty() => html(labels.not_found.into_bytes()),
                cloud => html(cloud),
            }
        }
        b"wp-link-ajax" => {
            let search = asked.post("term").or(asked.post("search"));
            let page = asked.post("page").map_or(1, absint);
            let types = admin.own_types();
            let own = types.iter().flat_map(|kind| &kind.taxonomies);
            let own: Vec<(String, bool)> = own
                .map(|taxonomy| (taxonomy.name.clone(), taxonomy.hierarchical))
                .collect();
            let option = |name: &str| admin.option(name).unwrap_or_default();
            let options = (option("category_children"), option("start_of_week"));
            let parse = |args: &Value| link_query(args, admin.user_id(), &options, &own);
            html(ajax::links_json(
                admin,
                sent(search).as_deref(),
                page,
                &parse,
            ))
        }
        _ => return None,
    })
}
