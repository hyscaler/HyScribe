// SPDX-License-Identifier: AGPL-3.0-or-later

//! `flush_rewrite_rules()`: the `rewrite_rules` option as the permalink
//! options make it, and the random content rules' flush when a page or
//! post at the random base changes (`wp_random_content_flush_rewrite_rules_for_post()`).

use hyscribe_db::PostFields;
use hyscribe_db::Write;
use hyscribe_model::hooks::{self, RewriteItem};
use hyscribe_phpser::{Key, Value, lookup};
use hyscribe_render::permalinks::{Permalinks, home_path};
use hyscribe_render::rewrite_rules::{
    self, AddedRule, Endpoint, Registered, Settings, Tag, page_by_path, page_by_path_of, page_path,
    random_base, rules, shares_base, taxonomy_base,
};
use hyscribe_render::types::{PostType, Taxonomy};

use crate::Error;
use crate::options::{delete_option, get_option, update_option};

/// `wp_is_random_content_redirect_enabled()`: random content redirects are
/// on, as the `wp_enable_random_content_redirect` filter leaves them.
pub fn random_enabled() -> bool {
    hyscribe_model::hooks::apply_filters("wp_enable_random_content_redirect", true, &[])
}

/// `get_option( $name )` as text.
async fn text(write: &mut Write<'_>, name: &str) -> Result<String, Error> {
    let value = get_option(write, name).await?;
    Ok(String::from_utf8_lossy(&value.to_php_string()).into_owned())
}

/// What the extensions registered as the rules' generator takes it.
fn registered(items: &[RewriteItem]) -> Vec<Registered> {
    items
        .iter()
        .map(|item| match item {
            RewriteItem::Rule(regex, query, top) => Registered::Rule(AddedRule {
                regex: regex.clone(),
                query: query.clone(),
                top: *top,
            }),
            RewriteItem::PostType(name, args) => {
                Registered::PostType(PostType::registered(name, args))
            }
            RewriteItem::Taxonomy(own) => Registered::Taxonomy(Taxonomy::registered(
                &own.name,
                &own.object_types,
                &own.args,
            )),
            RewriteItem::Endpoint(name, places, query_var) => Registered::Endpoint(Endpoint {
                name: name.clone(),
                places: i64::from(*places),
                query_var: query_var.clone(),
            }),
            RewriteItem::Tag(tag, regex, query) => Registered::Tag(Tag {
                tag: tag.clone(),
                regex: regex.clone(),
                query: query.clone(),
            }),
        })
        .collect()
}

/// Whether a post type registered with `args` is publicly queryable and
/// randomable, as `WP_Post_Type::set_props()` decides: `publicly_queryable`
/// is by default `public`, and `randomable` is by default `publicly_queryable`
/// with a `has_archive`.
pub fn kind_of(args: &Value) -> (bool, bool) {
    let entries = args.as_array().unwrap_or_default();
    let given = |key| lookup(entries, key).filter(|value| **value != Value::Null);
    let truthy = |value: &Value| !value.is_empty();
    let public = given("public").is_some_and(truthy);
    let queryable = given("publicly_queryable").map_or(public, truthy);
    let randomable = given("randomable").map_or(
        queryable && given("has_archive").is_some_and(truthy),
        truthy,
    );
    (queryable, randomable)
}

/// The randomable post types an extension registered, each with the slug of
/// its rule under the random base (`WP_Rewrite::random_rewrite_rules()`):
/// `has_archive` when it is a string, else the rewrite slug, which is the
/// type's name unless given; none for a type with `rewrite` off.
pub fn rule_types(registered: Vec<(String, Value)>) -> Vec<(String, String)> {
    let mut types = Vec::new();
    for (name, args) in registered {
        if !kind_of(&args).1 {
            continue;
        }
        let entries = args.as_array().unwrap_or_default();
        let text = |value: Option<&Value>| match value {
            Some(Value::String(text)) => Some(String::from_utf8_lossy(text).into_owned()),
            _ => None,
        };
        let rewrite = lookup(entries, "rewrite");
        let slug = match rewrite {
            Some(Value::Bool(false)) => continue,
            Some(Value::Array(given)) => text(lookup(given, "slug")),
            _ => None,
        };
        let slug = text(lookup(entries, "has_archive"))
            .or(slug)
            .unwrap_or_else(|| name.clone());
        types.push((name, slug));
    }
    types
}

/// `flush_rewrite_rules()`'s `rewrite_rules` option, with the rules, types
/// and taxonomies the request's extensions registered, as PHP stores them
/// with its plugins loaded. The `.htaccess` it also writes on Apache is not
/// written.
///
/// Where no extension answers (the command line, cron) and a plugin is
/// active, its rules are unknown: the option is deleted, not stored without
/// them, and PHP's next load makes the whole list and stores it
/// (`WP_Rewrite::wp_rewrite_rules()` does when the option is empty).
pub async fn flush_rewrite_rules(write: &mut Write<'_>) -> Result<(), Error> {
    if !hooks::in_scope() && !get_option(write, "active_plugins").await?.is_empty() {
        delete_option(write, "rewrite_rules").await?;
        return Ok(());
    }
    let items = registered(&hooks::rewritten());
    let types = rule_types(hooks::post_types());
    let structure = text(write, "permalink_structure").await?;
    // `get_option()` runs `_wp_filter_taxonomy_base()` on both.
    let category_base = taxonomy_base(text(write, "category_base").await?.as_bytes());
    let tag_base = taxonomy_base(text(write, "tag_base").await?.as_bytes());
    let page_on_front = text(write, "page_on_front").await?;
    let home = text(write, "home").await?;
    let base = random_base(&get_option(write, "wp_random_base").await?.to_php_string());
    let random = random_enabled().then_some(base.as_str());
    let settings = Settings {
        structure: &structure,
        category_base: &category_base,
        tag_base: &tag_base,
        page_on_front: &page_on_front,
        home_path: home_path(&home),
        registered: &items,
        random_base: random,
        random_types: &types,
    };
    let mut rules = rules(&settings);
    // A page or post at the base has the request, so it has no rule.
    if random.is_some() && base_taken(write, &structure, &base).await? {
        let regex = format!("{}{base}/?$", Permalinks::new(&structure, "", "").root());
        rules.retain(|(seen, _)| *seen != regex);
    }
    let rules = rules.into_iter().map(|(regex, query)| {
        (
            Key::String(regex.into_bytes()),
            Value::String(query.into_bytes()),
        )
    });
    let value = if structure.is_empty() {
        Value::String(Vec::new())
    } else {
        Value::Array(rules.collect())
    };
    update_option(write, "rewrite_rules", &value, None).await?;
    Ok(())
}

/// `random_rewrite_rules()`'s check for a published page, or with the post
/// name alone as the structure a post, at `base`.
async fn base_taken(write: &mut Write<'_>, structure: &str, base: &str) -> Result<bool, Error> {
    let share = shares_base(structure);
    let parts = page_path(base);
    let mut names = parts.clone();
    names.sort();
    names.dedup();
    let pages = write.named_pages(&names).await?;
    let posts = if share {
        write.named_posts(&names).await?
    } else {
        Vec::new()
    };
    Ok(rewrite_rules::taken(
        page_by_path(&parts, &pages),
        page_by_path_of(&parts, &posts, "post"),
        share,
    ))
}

/// `wp_random_content_flush_rewrite_rules_for_post()` on
/// `wp_after_insert_post` for post `id`, which `before` was when it was
/// updated, and on `after_delete_post` for a post `deleted`: a page or,
/// where posts share the base, a post named like the random base flushes
/// the rules.
pub(crate) async fn random_content_flush(
    write: &mut Write<'_>,
    id: u64,
    before: Option<&PostFields>,
    deleted: Option<&PostFields>,
) -> Result<(), Error> {
    let now = match deleted {
        Some(_) => None,
        None => write.post(id).await?,
    };
    // Only a page or a post can hold the base.
    let candidates = [now.as_ref(), before, deleted];
    let candidates: Vec<&PostFields> = candidates
        .into_iter()
        .flatten()
        .filter(|post| matches!(post.post_type.as_str(), "page" | "post"))
        .collect();
    if candidates.is_empty() {
        return Ok(());
    }
    let structure = text(write, "permalink_structure").await?;
    if structure.is_empty() || !random_enabled() {
        return Ok(());
    }
    let base = random_base(&get_option(write, "wp_random_base").await?.to_php_string());
    let share = shares_base(&structure);
    let at_base = |post: &&PostFields| {
        post.name == base.as_bytes()
            && ((post.post_type == "page" && post.parent == 0)
                || (post.post_type == "post" && share))
    };
    if candidates.iter().any(at_base) {
        flush_rewrite_rules(write).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
