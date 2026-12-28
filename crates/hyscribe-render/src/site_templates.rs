// SPDX-License-Identifier: AGPL-3.0-or-later

//! The site editor's `wp_template` and `wp_template_part` posts, used in
//! place of the theme's files, their content as saved, with the blocks
//! extensions hooked into them.

use hyscribe_model::block_templates::part_of;
use hyscribe_model::hooks::{apply_filters_taking_any, has_filter};
use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Key, Value, is_empty_string};

use crate::block_hooks::{
    Callback, TemplateFields, apply_block_hooks_to_content, ignored_meta, in_template_part,
    template_context,
};
use crate::template_types::theme_default_type;

use crate::formatting::sanitize_title_for_query;
use crate::post::page_template_slug;
use crate::site::{Request, Site};
use crate::theme::Theme;

/// The published posts of `post_type` for `theme` named one of `names`,
/// newest first, as `WP_Query` finds them with a `wp_theme` taxonomy query.
fn theme_posts(site: &dyn Site, theme: &[u8], post_type: &str, names: &[&[u8]]) -> Vec<Post> {
    let names = names
        .iter()
        .map(|name| String::from_utf8_lossy(&sanitize_title_for_query(name)).into_owned())
        .collect();
    let posts = site.query(&PostQuery {
        post_types: vec![post_type.to_string()],
        names,
        limit: u32::MAX,
        ..PostQuery::default()
    });
    let of_theme = |post: &Post| names_term(&site.post_terms(post.id, "wp_theme"), theme);
    posts.into_iter().filter(of_theme).collect()
}

/// Whether one of `terms` is named `name`, as the database's collation
/// compares names: how a taxonomy query on `wp_theme` by name finds posts.
pub fn names_term(terms: &[Term], name: &[u8]) -> bool {
    terms
        .iter()
        .any(|term| term.name.eq_ignore_ascii_case(name))
}

/// The filter of what `get_block_templates()` finds.
pub const FOUND: &str = "get_block_templates";

/// The most templates its answer is read for.
const MOST_FOUND: usize = 1024;

fn list(values: impl IntoIterator<Item = Value>) -> Value {
    let values = values.into_iter().enumerate();
    Value::Array(
        values
            .map(|(n, value)| (Key::Int(n as i64), value))
            .collect(),
    )
}

/// `apply_filters( 'get_block_templates', $query_result, $query,
/// $template_type )`: each template an array of its fields, the slugs of
/// those `saved` in the query's `slug__not_in` as PHP has added them. An
/// answer that is no list leaves what was found, and a template without a
/// slug is dropped.
pub fn filter_found(
    found: Vec<Value>,
    mut query: Vec<(Key, Value)>,
    saved: Option<Vec<Vec<u8>>>,
    kind: &str,
) -> Vec<Value> {
    let args = || {
        let saved = saved.map(|slugs| list(slugs.into_iter().map(Value::String)));
        query.extend(saved.map(|slugs| (Key::String(b"slug__not_in".to_vec()), slugs)));
        let kind = Value::String(kind.as_bytes().to_vec());
        vec![Value::Array(query), kind]
    };
    let slug = |template: &Value| {
        let slug = template.get_str("slug").and_then(Value::as_bytes);
        slug.is_some_and(|slug| !slug.is_empty())
    };
    match apply_filters_taking_any(FOUND, list(found.iter().cloned()), args) {
        Value::Array(kept) => {
            let kept = kept.into_iter().map(|(_, template)| template).filter(slug);
            kept.take(MOST_FOUND).collect()
        }
        _ => found,
    }
}

/// `resolve_block_template()`'s template for a visitor: its slug, and its
/// content as `locate_block_template()` takes it, where an emptied one
/// shows its file.
pub fn block_template(
    theme: &Theme,
    site: &dyn Site,
    candidates: &[String],
) -> Option<(Vec<u8>, Vec<u8>)> {
    let slugs: Vec<&[u8]> = candidates.iter().map(String::as_bytes).collect();
    let mut unique = slugs.clone();
    unique.sort_unstable();
    unique.dedup();
    let mut posts = theme_posts(site, theme.slug().as_bytes(), "wp_template", &slugs);
    posts.truncate(unique.len());
    // A slug not asked for has no priority, which PHP takes as 0.
    let priority = |slug: &[u8]| slugs.iter().position(|s| *s == slug).unwrap_or(0);
    let files = candidates
        .iter()
        .filter(|slug| !posts.iter().any(|post| post.name == slug.as_bytes()))
        .filter_map(|slug| theme.template(std::slice::from_ref(slug)))
        .map(|(slug, content)| {
            let (title, description) = file_text(theme, slug.as_bytes(), false);
            let text = Text::new(title, description, "publish", "theme");
            (
                priority(slug.as_bytes()),
                slug.into_bytes(),
                content.to_vec(),
                text,
            )
        })
        .collect::<Vec<_>>();
    // Then those the extensions registered, leaving out a slug the theme
    // has a file of or the site saved.
    let registered = site.registered_templates();
    let plugins = registered
        .iter()
        .filter(|template| slugs.contains(&template.slug.as_bytes()))
        .filter(|template| {
            !posts
                .iter()
                .any(|post| post.name == template.slug.as_bytes())
        })
        .filter(|template| {
            theme
                .template(std::slice::from_ref(&template.slug))
                .is_none()
        })
        .map(|template| {
            let text = Text::new(
                template.title.clone(),
                template.description.clone(),
                "publish",
                "plugin",
            );
            let slug = template.slug.clone().into_bytes();
            (priority(&slug), slug, template.content.clone(), text)
        })
        .collect::<Vec<_>>();
    let customised = posts.into_iter().map(|post| {
        let file = theme.template(&[String::from_utf8_lossy(&post.name).into_owned()]);
        let content = match file {
            Some((_, file)) if is_empty_string(&post.content) => file.to_vec(),
            _ => post.content,
        };
        let text = Text::new(post.title, post.excerpt, &post.status, "custom");
        (priority(&post.name), post.name, content, text)
    });
    let hooked = |(_, slug, content, text): (usize, Vec<u8>, Vec<u8>, Text)| {
        let context =
            template_context(&text.fields(theme.slug().as_bytes(), &slug, &content, None));
        let hooked = apply_block_hooks_to_content(
            &content,
            &context,
            Callback::InsertAndSet,
            theme.slug().as_bytes(),
        );
        (slug, hooked, text)
    };
    let found = customised.chain(files).chain(plugins);
    // The first of those of the highest priority, as PHP's sort is stable.
    if !has_filter(FOUND) {
        let first = found.min_by_key(|(at, ..)| *at).map(hooked);
        return first.map(|(slug, content, _)| (slug, content));
    }
    let file = |slug: &[u8]| {
        let file = theme.template(&[String::from_utf8_lossy(slug).into_owned()]);
        file.map(|(_, content)| content.to_vec())
    };
    let mut saved = Vec::new();
    let mut objects = Vec::new();
    for one in found {
        let (slug, content, text) = hooked(one);
        saved.extend((text.source == "custom").then(|| slug.clone()));
        let fields = text.fields(theme.slug().as_bytes(), &slug, &content, None);
        let mut object = template_context(&fields);
        if let Value::Array(entries) = &mut object {
            let has_file = Value::Bool(file(&slug).is_some());
            entries.push((Key::String(b"has_theme_file".to_vec()), has_file));
        }
        objects.push(object);
    }
    let asked = list(slugs.iter().map(|slug| Value::String(slug.to_vec())));
    let query = vec![(Key::String(b"slug__in".to_vec()), asked)];
    let text = |template: &Value, name: &str| {
        let text = template.get_str(name).and_then(Value::as_bytes);
        text.unwrap_or_default().to_vec()
    };
    let kept = filter_found(objects, query, Some(saved), "wp_template").into_iter();
    let kept = kept.map(|template| (text(&template, "slug"), text(&template, "content")));
    let (slug, content) = kept.min_by_key(|(slug, _)| priority(slug))?;
    let content = match file(&slug) {
        Some(file) if is_empty_string(&content) => file,
        _ => content,
    };
    Some((slug, content))
}

/// What a template's title, description, status and source are.
struct Text {
    title: Vec<u8>,
    description: Vec<u8>,
    status: String,
    source: &'static str,
}

impl Text {
    fn new(title: Vec<u8>, description: Vec<u8>, status: &str, source: &'static str) -> Self {
        Self {
            title,
            description,
            status: status.to_string(),
            source,
        }
    }

    /// The `WP_Block_Template` fields of `slug` hooks are handed.
    fn fields<'a>(
        &'a self,
        theme: &'a [u8],
        slug: &'a [u8],
        content: &'a [u8],
        area: Option<&'a [u8]>,
    ) -> TemplateFields<'a> {
        TemplateFields {
            theme,
            slug,
            kind: if area.is_some() {
                "wp_template_part"
            } else {
                "wp_template"
            },
            area,
            title: &self.title,
            description: &self.description,
            status: &self.status,
            source: self.source,
            content,
        }
    }
}

/// The title and description of a theme's template file, as
/// `_build_block_template_result_from_file()` has them: a default type's
/// own, else the `title` of `theme.json`'s entry, else the slug.
fn file_text(theme: &Theme, slug: &[u8], part: bool) -> (Vec<u8>, Vec<u8>) {
    if !part && let Some(found) = theme_default_type(theme, slug) {
        return found;
    }
    let list = theme.theme_json_list(if part {
        "templateParts"
    } else {
        "customTemplates"
    });
    let title = list
        .iter()
        .rfind(|entry| entry.get_str("name").map(Value::to_php_string).as_deref() == Some(slug))
        .and_then(|entry| entry.get_str("title"))
        .map(Value::to_php_string)
        .filter(|title| !is_empty_string(title));
    (title.unwrap_or_else(|| slug.to_vec()), Vec::new())
}

/// The template part `slug` the site has: its published post for the
/// theme, newest first, with its area term, else the theme's file.
pub(crate) fn template_part(
    theme: &Theme,
    site: &dyn Site,
    slug: &[u8],
) -> Option<(Vec<u8>, Vec<u8>)> {
    let stylesheet = theme.slug().as_bytes();
    if let Some(saved) = saved_part(theme, site, stylesheet, slug) {
        return Some(saved);
    }
    let (content, area) = theme.part(slug)?;
    let (title, description) = file_text(theme, slug, true);
    let text = Text::new(title, description, "publish", "theme");
    let context = template_context(&text.fields(stylesheet, slug, content, Some(area)));
    let hooked = in_template_part(content, None, &context, Callback::InsertAndSet, stylesheet);
    Some((hooked, area.to_vec()))
}

/// The newest published `wp_template_part` post of `slug` with the
/// `wp_theme` term `theme_name`, and its area.
fn saved_part(
    theme: &Theme,
    site: &dyn Site,
    theme_name: &[u8],
    slug: &[u8],
) -> Option<(Vec<u8>, Vec<u8>)> {
    let post = theme_posts(site, theme_name, "wp_template_part", &[slug])
        .into_iter()
        .next()?;
    let areas = site.post_terms(post.id, "wp_template_part_area");
    let area = areas
        .into_iter()
        .next()
        .map_or_else(|| b"uncategorized".to_vec(), |term| term.name);
    let meta = site.post_meta(post.id, "_wp_ignored_hooked_blocks");
    let ignored = ignored_meta(meta.as_deref());
    let text = Text::new(
        post.title.clone(),
        post.excerpt.clone(),
        &post.status,
        "custom",
    );
    let context = template_context(&text.fields(theme_name, slug, &post.content, Some(&area)));
    let content = in_template_part(
        &post.content,
        ignored.as_ref(),
        &context,
        Callback::InsertAndSet,
        theme.slug().as_bytes(),
    );
    Some((content, area))
}

/// A template part of a plugin, where a `core/template-part` block names
/// the plugin's own theme, `namespace/namespace`: the site's saved part of
/// that theme and slug, else the part an extension registered.
pub(crate) fn plugin_part(
    theme: &Theme,
    site: &dyn Site,
    theme_name: &[u8],
    slug: &[u8],
) -> Option<Vec<u8>> {
    if !site.registers_parts_of(theme_name) {
        return None;
    }
    if let Some((content, _)) = saved_part(theme, site, theme_name, slug) {
        return Some(content);
    }
    let registered = site.registered_parts();
    let part = part_of(&registered, theme_name, slug)?;
    let text = Text::new(
        part.title.clone(),
        part.description.clone(),
        "publish",
        "plugin",
    );
    let fields = text.fields(theme_name, slug, &part.content, Some(part.area.as_bytes()));
    let context = template_context(&fields);
    Some(in_template_part(
        &part.content,
        None,
        &context,
        Callback::InsertAndSet,
        theme.slug().as_bytes(),
    ))
}

/// `get_page_templates( null, $post_type )` once the extensions' block
/// templates are in `listed`, the theme's own: the templates they registered
/// that name `post_type` (those the theme has a file of, or the site saved,
/// left out), and the site's saved custom templates of no theme file, among
/// them its copies of the extensions', which a template without post types,
/// as a saved one is, lists for every type. Each as its slug and title, by
/// title. None but `listed` for a theme without block templates.
pub fn extension_page_templates(
    theme: &Theme,
    site: &dyn Site,
    listed: Vec<(String, String)>,
    post_type: &str,
) -> Vec<(String, String)> {
    if !theme.has_block_templates() {
        return listed;
    }
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let has_file = |slug: &str| theme.template(&[slug.to_string()]).is_some();
    let meta = |post: &Post, key: &str| site.post_meta(post.id, key);
    let saved: Vec<Post> = theme_posts(site, theme.slug().as_bytes(), "wp_template", &[])
        .into_iter()
        .filter(|post| meta(post, "is_wp_suggestion").is_none_or(|value| is_empty_string(&value)))
        .filter(|post| theme_default_type(theme, &post.name).is_none())
        .filter(|post| !has_file(&text(&post.name)))
        .collect();
    let registered = site.registered_templates();
    let mut list = listed;
    let mut put = |slug: String, title: String| {
        list.retain(|(known, _)| *known != slug);
        list.push((slug, title));
    };
    for template in registered.iter() {
        let named = template.post_types.iter().any(|name| name == post_type);
        let shadowed = has_file(&template.slug)
            || saved
                .iter()
                .any(|post| post.name == template.slug.as_bytes());
        if named && !shadowed {
            put(template.slug.clone(), text(&template.title));
        }
    }
    for post in &saved {
        let slug = text(&post.name);
        let untitled = is_empty_string(&post.title) || post.title == post.name;
        let registered = registered.iter().find(|template| template.slug == slug);
        let title = match registered {
            Some(template) if untitled => &template.title,
            _ => &post.title,
        };
        put(slug, text(title));
    }
    crate::theme::by_title(list)
}

/// `candidates` with the `_wp_page_template` template first of its type's
/// own (after `front-page` and `privacy-policy`), unless they repeat it.
pub fn with_page_template(
    site: &dyn Site,
    request: &Request,
    candidates: &[String],
) -> Vec<String> {
    let mut candidates = candidates.to_vec();
    let at = candidates
        .iter()
        .take_while(|slug| matches!(slug.as_str(), "front-page" | "privacy-policy"))
        .count();
    let own = candidates.get(at..candidates.len().saturating_sub(2));
    if let Some(slug) =
        page_template(site, request).filter(|slug| own.is_some_and(|own| !own.contains(slug)))
    {
        candidates.insert(at, slug);
    }
    candidates
}

/// The template a singular post's `_wp_page_template` names, if
/// `validate_file()` takes it, without its `.php` or `.html` suffix.
fn page_template(site: &dyn Site, request: &Request) -> Option<String> {
    let post = request.posts.first().filter(|_| request.singular)?;
    if post.post_type == "attachment" {
        return None;
    }
    let slug = page_template_slug(site, post.id)?;
    let slug = String::from_utf8_lossy(&slug).into_owned();
    if !valid_file(&slug) {
        return None;
    }
    let stripped = [".php", ".html"]
        .into_iter()
        .find_map(|suffix| slug.strip_suffix(suffix));
    Some(stripped.unwrap_or(&slug).to_string())
}

/// `validate_file( $file ) === 0`: no `../` but one ending the path, which
/// is not `../` alone, and no drive letter.
fn valid_file(file: &str) -> bool {
    let file = file.replace('\\', "/");
    let ups = file.matches("../").count();
    let ups_ok = ups == 0 || (ups == 1 && file.ends_with("../") && file != "../");
    ups_ok && file.get(1..2) != Some(":")
}

#[cfg(test)]
mod tests;
