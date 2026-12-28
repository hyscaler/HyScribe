// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Block_Template` objects from the active theme's files, from the
//! site's `wp_template` and `wp_template_part` posts and from the templates
//! extensions registered, found as
//! `get_block_templates()`, `get_block_template()` and
//! `resolve_block_template()` find them.

use std::sync::Arc;

use hyscribe_model::Post;
use hyscribe_model::block_templates::{RegisteredPart, RegisteredTemplate, by_slug, part_of};
use hyscribe_model::hooks::has_filter;
use hyscribe_phpser::{Key, Value, absint, is_empty_string};
use hyscribe_render::formatting::sanitize_title_for_query;
use hyscribe_render::site_templates::{FOUND, filter_found, names_term};
use hyscribe_render::template_types::{PART_AREAS, theme_default_type};
use hyscribe_render::theme::Theme;

use super::content::{extension_hooked, hooked};
use crate::Context;
use crate::response::RestError;

/// The slugs of the theme's templates or parts in the order PHP's
/// directory iterator lists them in the oracle's theme folders, a child's
/// own first.
pub(super) fn file_slugs(theme: &Theme, kind: Kind) -> impl Iterator<Item = String> {
    let list = match kind {
        Kind::Template => "template_files",
        Kind::Part => "part_files",
    };
    theme.file_slugs(list).into_iter()
}

/// The template post types.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    Template,
    Part,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Template => "wp_template",
            Kind::Part => "wp_template_part",
        }
    }
}

/// A `WP_Block_Template`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Template {
    pub(crate) id: Vec<u8>,
    pub(crate) theme: Vec<u8>,
    pub(crate) content: Vec<u8>,
    pub(crate) slug: Vec<u8>,
    /// `theme`, `custom` or `plugin`.
    pub(crate) source: &'static str,
    pub(crate) origin: Option<Vec<u8>>,
    pub(crate) kind: Kind,
    pub(crate) description: Vec<u8>,
    pub(crate) title: Vec<u8>,
    pub(crate) status: String,
    pub(crate) wp_id: u64,
    pub(crate) has_theme_file: bool,
    pub(crate) is_custom: bool,
    pub(crate) author: u64,
    pub(crate) post_types: Option<Vec<Value>>,
    pub(crate) area: Option<Vec<u8>>,
    pub(crate) modified: Option<String>,
    pub(crate) date: Option<String>,
    /// The namespace of the extension's template of its slug, if any.
    pub(crate) plugin: Option<Vec<u8>>,
}

impl Template {
    /// The `WP_Block_Template` as a filter is handed it.
    fn object(&self) -> Value {
        let text = |text: &[u8]| Value::String(text.to_vec());
        let maybe = |held: &Option<Vec<u8>>| held.as_deref().map_or(Value::Null, text);
        let time = |held: &Option<String>| {
            let held = held.as_deref();
            held.map_or(Value::Null, |held| text(held.as_bytes()))
        };
        let types = self.post_types.as_ref().map_or(Value::Null, |types| {
            let types = types.iter().cloned().enumerate();
            Value::Array(types.map(|(n, name)| (Key::Int(n as i64), name)).collect())
        });
        let fields = [
            ("type", text(self.kind.name().as_bytes())),
            ("theme", text(&self.theme)),
            ("slug", text(&self.slug)),
            ("id", text(&self.id)),
            ("title", text(&self.title)),
            ("content", text(&self.content)),
            ("description", text(&self.description)),
            ("source", text(self.source.as_bytes())),
            ("origin", maybe(&self.origin)),
            ("wp_id", Value::Int(self.wp_id.cast_signed())),
            ("status", text(self.status.as_bytes())),
            ("has_theme_file", Value::Bool(self.has_theme_file)),
            ("is_custom", Value::Bool(self.is_custom)),
            ("author", Value::Int(self.author.cast_signed())),
            ("plugin", maybe(&self.plugin)),
            ("post_types", types),
            ("area", maybe(&self.area)),
            ("modified", time(&self.modified)),
            ("date", time(&self.date)),
        ];
        let fields = fields.into_iter();
        Value::Array(fields.map(|(name, value)| (named(name), value)).collect())
    }

    /// The template a filter's answer holds, a field it leaves out as a new
    /// `WP_Block_Template` has it.
    fn of(object: &Value, kind: Kind) -> Template {
        let held = |name: &str| object.get_str(name).filter(|value| **value != Value::Null);
        let text = |name: &str| string(held(name));
        let maybe = |name: &str| held(name).map(Value::to_php_string);
        let time = |name: &str| maybe(name).map(|time| String::from_utf8_lossy(&time).into_owned());
        let flag = |name: &str| held(name).is_some_and(|value| !value.is_empty());
        let types = held("post_types").and_then(Value::as_array);
        Template {
            id: text("id"),
            theme: text("theme"),
            content: text("content"),
            slug: text("slug"),
            source: match text("source").as_slice() {
                b"custom" => "custom",
                b"plugin" => "plugin",
                _ => "theme",
            },
            origin: maybe("origin"),
            kind,
            description: text("description"),
            title: text("title"),
            status: String::from_utf8_lossy(&text("status")).into_owned(),
            wp_id: held("wp_id").map_or(0, absint),
            has_theme_file: flag("has_theme_file"),
            is_custom: held("is_custom").is_none_or(|value| !value.is_empty()),
            author: held("author").map_or(0, absint),
            post_types: types.map(|types| types.iter().map(|(_, name)| name.clone()).collect()),
            area: maybe("area"),
            modified: time("modified"),
            date: time("date"),
            plugin: maybe("plugin"),
        }
    }

    /// A custom template for `post_type`: one without post types is for
    /// every type.
    pub(crate) fn custom_for(&self, post_type: &[u8]) -> bool {
        let listed = self.post_types.as_ref().is_none_or(|types| {
            types
                .iter()
                .any(|listed| listed.as_bytes() == Some(post_type))
        });
        self.is_custom && listed
    }
}

/// What `get_block_templates()` is asked for.
#[derive(Default)]
pub(crate) struct Query {
    pub(crate) slug_in: Vec<Vec<u8>>,
    pub(crate) wp_id: Option<Value>,
    pub(crate) area: Option<Vec<u8>>,
    pub(crate) post_type: Option<Vec<u8>>,
}

/// A theme file: its slug, its title and post types from `theme.json`'s
/// custom templates, or its part's area.
struct File {
    slug: String,
    title: Vec<u8>,
    post_types: Option<Vec<Value>>,
    area: Option<Vec<u8>>,
}

fn string(value: Option<&Value>) -> Vec<u8> {
    value.map(Value::to_php_string).unwrap_or_default()
}

/// The theme's `theme.json` entry named `slug` in its list `list`.
fn theme_entry(theme: &Theme, list: &str, slug: &str) -> Option<Value> {
    let entries = theme.theme_json_list(list);
    entries
        .into_iter()
        .rfind(|entry| entry.get_str("name").map(Value::to_php_string) == Some(slug.into()))
}

/// The theme file of `slug`, as `_get_block_template_file()` finds it.
fn file(context: &Context, kind: Kind, slug: &[u8]) -> Option<File> {
    let theme = context.site.theme();
    let slug = file_slugs(theme, kind).find(|name| name.as_bytes() == slug)?;
    let field =
        |entry: &Option<Value>, name| string(entry.as_ref().and_then(|entry| entry.get_str(name)));
    Some(match kind {
        // `_add_block_template_info()`: a custom template is for pages
        // unless it names its post types.
        Kind::Template => {
            let custom = theme_entry(theme, "customTemplates", &slug);
            let pages = Value::Array(vec![(Key::Int(0), Value::String(b"page".to_vec()))]);
            let post_types = custom.as_ref().map(|custom| {
                let types = custom.get_str("postTypes").unwrap_or(&pages);
                types
                    .as_array()
                    .unwrap_or_default()
                    .iter()
                    .map(|(_, t)| t.clone())
                    .collect()
            });
            File {
                slug,
                title: field(&custom, "title"),
                post_types,
                area: None,
            }
        }
        // `_add_block_template_part_area_info()`: an area not allowed, or
        // none, is `uncategorized`.
        Kind::Part => {
            let part = theme_entry(theme, "templateParts", &slug);
            let area = field(&part, "area");
            let area = PART_AREAS
                .iter()
                .find(|known| known.area.as_bytes() == area)
                .map_or("uncategorized", |known| known.area);
            File {
                slug,
                title: field(&part, "title"),
                post_types: None,
                area: Some(area.as_bytes().to_vec()),
            }
        }
    })
}

pub(super) fn stylesheet(context: &Context) -> Vec<u8> {
    context.option("stylesheet").unwrap_or_default()
}

/// `_build_block_template_result_from_file()`.
fn from_file(context: &Context, file: File, kind: Kind) -> Template {
    let theme = context.site.theme();
    let content = match kind {
        Kind::Template => theme
            .template(std::slice::from_ref(&file.slug))
            .map(|(_, content)| content),
        Kind::Part => theme.part(file.slug.as_bytes()).map(|(content, _)| content),
    };
    let theme = stylesheet(context);
    let slug = file.slug.clone().into_bytes();
    let mut template = Template {
        id: [&theme[..], b"//", &slug].concat(),
        content: content.unwrap_or_default().to_vec(),
        theme,
        title: if is_empty_string(&file.title) {
            slug.clone()
        } else {
            file.title
        },
        slug,
        source: "theme",
        origin: None,
        kind,
        description: Vec::new(),
        status: "publish".into(),
        wp_id: 0,
        has_theme_file: true,
        is_custom: true,
        author: 0,
        post_types: None,
        area: file.area,
        modified: None,
        date: None,
        plugin: None,
    };
    if kind == Kind::Template {
        if let Some(registered) = by_slug(&registered(context), &template.slug) {
            take_registered(&mut template, registered);
        }
        if let Some((title, description)) = theme_default_type(context.site.theme(), &template.slug)
        {
            template.title = title;
            template.description = description;
            template.is_custom = false;
        }
        template.post_types = file.post_types;
    }
    // Wrapping a part in a template part block, as PHP does, changes none
    // of the theme's (`tests::theme_parts_need_no_wrapper`).
    template.content = extension_hooked(&template, &stylesheet(context), None)
        .unwrap_or_else(|| hooked(&template.content, false, &template.theme));
    template
}

/// The templates the active extensions registered.
fn registered(context: &Context) -> Arc<Vec<RegisteredTemplate>> {
    context.site.reads().registered_templates()
}

/// What a theme file's or a saved template's `WP_Block_Template` takes
/// from the extension's template of its slug: its namespace, its title
/// when it has none but its slug, its description when it has none.
fn take_registered(template: &mut Template, registered: &RegisteredTemplate) {
    template.plugin = Some(registered.plugin.clone().into_bytes());
    if is_empty_string(&template.title) || template.title == template.slug {
        template.title.clone_from(&registered.title);
    }
    if is_empty_string(&template.description) {
        template.description.clone_from(&registered.description);
    }
}

/// The `WP_Block_Template` `WP_Block_Templates_Registry::register()` made
/// of `registered`, its blocks hooked as `get_block_templates()` and
/// `get_block_file_template()` hook them.
fn from_registry(context: &Context, registered: &RegisteredTemplate) -> Template {
    let theme = stylesheet(context);
    let slug = registered.slug.clone().into_bytes();
    let post_types = registered.post_types.iter();
    let post_types = post_types.map(|name| Value::String(name.clone().into_bytes()));
    let mut template = Template {
        id: [&theme[..], b"//", &slug].concat(),
        theme: theme.clone(),
        content: registered.content.clone(),
        slug,
        source: "plugin",
        origin: Some(b"plugin".to_vec()),
        kind: Kind::Template,
        description: registered.description.clone(),
        title: registered.title.clone(),
        status: "publish".into(),
        wp_id: 0,
        has_theme_file: false,
        // `get_default_block_template_types()` is keyed by slug, never by
        // the `namespace//slug` PHP looks up.
        is_custom: true,
        author: 0,
        post_types: Some(post_types.collect()),
        area: None,
        modified: None,
        date: None,
        plugin: Some(registered.plugin.clone().into_bytes()),
    };
    template.content = extension_hooked(&template, &theme, None)
        .unwrap_or_else(|| hooked(&template.content, false, &theme));
    template
}

/// The template parts the active extensions registered.
fn registered_parts(context: &Context) -> Vec<RegisteredPart> {
    context.site.reads().registered_parts()
}

/// The `WP_Block_Template` a plugin's filters build of `registered`, as a
/// store plugin builds one from its own file: of the plugin's theme,
/// `namespace/namespace`, sourced and originated `plugin`, with a theme
/// file of its own, its blocks hooked as for a template.
fn from_registered_part(context: &Context, registered: &RegisteredPart) -> Template {
    let theme = registered.theme().into_bytes();
    let slug = registered.slug.clone().into_bytes();
    let mut template = Template {
        id: [&theme[..], b"//", &slug].concat(),
        content: registered.content.clone(),
        theme,
        slug,
        source: "plugin",
        origin: Some(b"plugin".to_vec()),
        kind: Kind::Part,
        description: registered.description.clone(),
        title: registered.title.clone(),
        status: "publish".into(),
        wp_id: 0,
        has_theme_file: true,
        is_custom: false,
        author: 0,
        post_types: None,
        area: Some(registered.area.clone().into_bytes()),
        modified: None,
        date: None,
        plugin: None,
    };
    let stylesheet = stylesheet(context);
    template.content = extension_hooked(&template, &stylesheet, None)
        .unwrap_or_else(|| hooked(&template.content, false, &stylesheet));
    template
}

/// `preg_match( '/(author|page|single|tag|category|taxonomy)-(.+)/' )`.
pub(super) fn names_an_entity(slug: &[u8]) -> bool {
    (0..slug.len()).any(|at| {
        let rest = slug.get(at..).unwrap_or_default();
        ["author", "page", "single", "tag", "category", "taxonomy"]
            .iter()
            .any(|word| {
                rest.strip_prefix(word.as_bytes())
                    .and_then(|rest| rest.strip_prefix(b"-"))
                    .and_then(|rest| rest.first())
                    .is_some_and(|first| *first != b'\n')
            })
    })
}

/// What `^word-(.+)$` captures after `word-`: one or more characters but a
/// new line, before an optional final one.
fn after<'a>(slug: &'a [u8], word: &str) -> Option<&'a [u8]> {
    let rest = slug.strip_prefix(word.as_bytes())?.strip_prefix(b"-")?;
    let rest = rest.strip_suffix(b"\n").unwrap_or(rest);
    (!rest.is_empty() && !rest.contains(&b'\n')).then_some(rest)
}

/// `_build_block_template_result_from_post()` of a post with a theme. A
/// template titled by its slug or not at all, and without a description,
/// would be titled after the post, term or author its slug names, and one
/// a plugin added is the plugin's: neither is ported.
fn from_post(context: &Context, post: &Post) -> Result<Template, RestError> {
    let site = context.site;
    let themes = site.post_terms(post.id, "wp_theme");
    let theme = themes.into_iter().next().unwrap_or_default();
    let kind = if post.post_type == "wp_template" {
        Kind::Template
    } else {
        Kind::Part
    };
    let file = (theme.name == stylesheet(context))
        .then(|| file(context, kind, &post.name))
        .flatten();
    let meta = |key| {
        site.post_meta(post.id, key)
            .filter(|value| !is_empty_string(value))
    };
    let mut template = Template {
        id: [&theme.name[..], b"//", &post.name].concat(),
        content: post.content.clone(),
        theme: theme.name,
        slug: post.name.clone(),
        source: "custom",
        origin: meta("origin"),
        kind,
        description: post.excerpt.clone(),
        title: post.title.clone(),
        status: post.status.clone(),
        wp_id: post.id,
        has_theme_file: file.is_some(),
        is_custom: meta("is_wp_suggestion").is_none(),
        author: post.author,
        post_types: None,
        area: None,
        modified: Some(post.modified.clone()),
        date: Some(post.date.clone()),
        plugin: None,
    };
    match kind {
        Kind::Template => {
            template.post_types = file.and_then(|file| file.post_types);
            if theme_default_type(context.site.theme(), &template.slug).is_some() {
                template.is_custom = false;
            }
            let untitled = is_empty_string(&template.title) || template.title == template.slug;
            let titled_by_slug = is_empty_string(&template.description)
                && untitled
                && names_an_entity(&template.slug);
            if titled_by_slug {
                return Err(RestError::not_ported());
            }
            if let Some(registered) = by_slug(&registered(context), &template.slug) {
                take_registered(&mut template, registered);
                // A theme's own origin stays; any other is the plugin's.
                let theme = template.origin.take().filter(|origin| origin == b"theme");
                template.origin = theme.or_else(|| Some(b"plugin".to_vec()));
            }
        }
        Kind::Part => {
            let areas = site.post_terms(post.id, "wp_template_part_area");
            template.area = areas.into_iter().next().map(|area| area.name);
        }
    }
    let part = kind == Kind::Part;
    let ignored = meta("_wp_ignored_hooked_blocks");
    let ignored = hyscribe_render::block_hooks::ignored_meta(ignored.as_deref());
    let ignored = ignored.filter(|_| part);
    let theme = stylesheet(context);
    template.content = extension_hooked(&template, &theme, ignored.as_ref())
        .unwrap_or_else(|| hooked(&template.content, part, &theme));
    Ok(template)
}

/// Whether `post` has a term of `taxonomy` named `name`, compared as the
/// database collation compares names.
fn has_term(context: &Context, post: &Post, taxonomy: &str, name: &[u8]) -> bool {
    names_term(&context.site.post_terms(post.id, taxonomy), name)
}

/// The posts of `kind` with the theme term `theme`, newest first.
fn theme_posts<'a>(
    context: &'a Context,
    kind: Kind,
    theme: &'a [u8],
) -> impl Iterator<Item = Post> + 'a {
    let posts = context.site.posts_of_type(kind.name()).into_iter();
    posts.filter(move |post| has_term(context, post, "wp_theme", theme))
}

/// `get_block_templates( $query, $template_type )`.
pub(crate) fn templates(
    context: &Context,
    query: &Query,
    kind: Kind,
) -> Result<Vec<Template>, RestError> {
    let names: Vec<Vec<u8>> = query
        .slug_in
        .iter()
        .map(|slug| sanitize_title_for_query(slug))
        .collect();
    let mut unique = names.clone();
    unique.sort();
    unique.dedup();
    let limit = if names.is_empty() {
        usize::MAX
    } else {
        unique.len()
    };
    let id = query.wp_id.as_ref().map(absint);
    let statuses: &[&str] = if id.is_some() {
        &["auto-draft", "draft", "publish"]
    } else {
        &["publish"]
    };
    let theme = stylesheet(context);
    // A query of one post (`p`) is singular, which `WP_Query` gives no
    // taxonomy query.
    let single = id.is_some_and(|id| id != 0);
    let posts = context.site.posts_of_type(kind.name()).into_iter();
    let posts = posts
        .filter(|post| single || has_term(context, post, "wp_theme", &theme))
        .filter(|post| statuses.contains(&post.status.as_str()))
        .filter(|post| names.is_empty() || names.contains(&post.name))
        .filter(|post| !single || id == Some(post.id))
        .filter(|post| match (&query.area, kind) {
            (Some(area), Kind::Part) if !single => {
                has_term(context, post, "wp_template_part_area", area)
            }
            _ => true,
        })
        .take(limit);
    let post_type = query
        .post_type
        .clone()
        .filter(|post_type| !is_empty_string(post_type));
    let built: Result<Vec<Template>, RestError> =
        posts.map(|post| from_post(context, &post)).collect();
    built.map(|built| {
        let found = files_after(context, query, kind, built, post_type.as_ref());
        filtered(query, kind, found)
    })
}

fn named(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// `found` as `get_block_templates` leaves it.
pub(super) fn filtered(query: &Query, kind: Kind, found: Vec<Template>) -> Vec<Template> {
    if !has_filter(FOUND) {
        return found;
    }
    let text = |text: &[u8]| Value::String(text.to_vec());
    let slugs = query.slug_in.iter().map(|slug| text(slug)).enumerate();
    let slugs: Vec<(Key, Value)> = slugs.map(|(n, slug)| (Key::Int(n as i64), slug)).collect();
    let asked = [
        (
            "slug__in",
            (!slugs.is_empty()).then_some(Value::Array(slugs)),
        ),
        ("wp_id", query.wp_id.clone()),
        ("area", query.area.as_deref().map(text)),
        ("post_type", query.post_type.as_deref().map(text)),
    ];
    let asked = asked.into_iter();
    let asked = asked.filter_map(|(name, value)| Some((named(name), value?)));
    let saved = found.iter().filter(|template| template.source == "custom");
    let saved = saved.map(|template| template.slug.clone()).collect();
    let saved = query.wp_id.is_none().then_some(saved);
    let handed: Vec<Value> = found.iter().map(Template::object).collect();
    let kept = filter_found(handed.clone(), asked.collect(), saved, kind.name());
    kept.into_iter()
        .map(|template| {
            // One left as it was keeps what did not cross.
            let same = handed.iter().position(|held| *held == template);
            let held = same.and_then(|at| found.get(at)).cloned();
            held.unwrap_or_else(|| Template::of(&template, kind))
        })
        .collect()
}

/// The templates of posts `built` for a post type if asked, and the theme
/// files they do not replace unless one post was asked for, then the
/// templates extensions registered that neither replaces.
fn files_after(
    context: &Context,
    query: &Query,
    kind: Kind,
    built: Vec<Template>,
    post_type: Option<&Vec<u8>>,
) -> Vec<Template> {
    let for_type =
        |template: &Template| post_type.is_none_or(|post_type| template.custom_for(post_type));
    let mut found: Vec<Template> = built.into_iter().filter(for_type).collect();
    if query.wp_id.is_some() {
        return found;
    }
    let skipped: Vec<Vec<u8>> = found.iter().map(|template| template.slug.clone()).collect();
    let asked = |slug: &[u8]| {
        let listed = query.slug_in.is_empty() || query.slug_in.iter().any(|name| name == slug);
        listed && !skipped.iter().any(|name| name == slug)
    };
    let files: Vec<File> = file_slugs(context.site.theme(), kind)
        .filter(|name| asked(name.as_bytes()))
        .filter_map(|name| file(context, kind, name.as_bytes()))
        .filter(|file| query.area.is_none() || kind == Kind::Template || file.area == query.area)
        .collect();
    // `get_by_query()`, less the slugs of the theme's files.
    let plugins: Vec<Template> = match kind {
        Kind::Template => registered(context)
            .iter()
            .filter(|registered| asked(registered.slug.as_bytes()))
            .filter(|registered| {
                query.post_type.as_ref().is_none_or(|post_type| {
                    is_empty_string(post_type)
                        || registered
                            .post_types
                            .iter()
                            .any(|t| t.as_bytes() == post_type.as_slice())
                })
            })
            .filter(|registered| !files.iter().any(|file| file.slug == registered.slug))
            .map(|registered| from_registry(context, registered))
            .collect(),
        Kind::Part => Vec::new(),
    };
    // A part a plugin registered is added unless the theme's file or the
    // site's saved part of its slug is there, of the asked area.
    let parts: Vec<Template> = match kind {
        Kind::Part => registered_parts(context)
            .iter()
            .filter(|registered| asked(registered.slug.as_bytes()))
            .filter(|registered| {
                query
                    .area
                    .as_ref()
                    .is_none_or(|area| area == registered.area.as_bytes())
            })
            .filter(|registered| !files.iter().any(|file| file.slug == registered.slug))
            .map(|registered| from_registered_part(context, registered))
            .collect(),
        Kind::Template => Vec::new(),
    };
    for file in files {
        let listed = match (&query.post_type, &file.post_types) {
            (None, _) => true,
            (Some(post_type), Some(types)) => types
                .iter()
                .any(|listed| listed.as_bytes() == Some(post_type.as_slice())),
            (Some(_), None) => {
                theme_default_type(context.site.theme(), file.slug.as_bytes()).is_none()
            }
        };
        if listed {
            found.push(from_file(context, file, kind));
        }
    }
    found.extend(plugins);
    found.extend(parts);
    found
}

/// `get_block_template( $id, $template_type )`.
pub(crate) fn template(
    context: &Context,
    id: &[u8],
    kind: Kind,
) -> Result<Option<Template>, RestError> {
    let Some((theme, slug)) = split_id(id) else {
        return Ok(None);
    };
    let name = sanitize_title_for_query(slug);
    let statuses = ["auto-draft", "draft", "publish", "trash"];
    let post = theme_posts(context, kind, theme)
        .find(|post| post.name == name && statuses.contains(&post.status.as_str()));
    if let Some(post) = post {
        return from_post(context, &post).map(Some);
    }
    file_template(context, id, kind)
}

/// `explode( '//', $id, 2 )`, when it gives two parts.
fn split_id(id: &[u8]) -> Option<(&[u8], &[u8])> {
    let at = id.windows(2).position(|pair| pair == b"//")?;
    let (theme, slug) = id.split_at(at);
    Some((theme, slug.get(2..).unwrap_or_default()))
}

/// `get_block_file_template( $id, $template_type )`. A slug that is not a
/// plain file name is resolved by `realpath()`, which is not ported.
pub(crate) fn file_template(
    context: &Context,
    id: &[u8],
    kind: Kind,
) -> Result<Option<Template>, RestError> {
    let Some((theme, slug)) = split_id(id) else {
        return Ok(None);
    };
    if theme == stylesheet(context) {
        if slug.iter().any(|b| matches!(b, b'/' | b'.' | b'\\' | 0)) {
            return Err(RestError::not_ported());
        }
        if let Some(file) = file(context, kind, slug) {
            return Ok(Some(from_file(context, file, kind)));
        }
    }
    // A part of the plugin's theme the ID names, as a plugin's filter
    // short-circuits `get_block_file_template()`.
    if kind == Kind::Part {
        let parts = registered_parts(context);
        if let Some(part) = part_of(&parts, theme, slug) {
            return Ok(Some(from_registered_part(context, part)));
        }
    }
    // The registry's template of the slug, whatever theme the ID names and
    // for either type, as PHP looks it up: the template-parts route answers
    // a template of the slug.
    let registered = registered(context);
    Ok(by_slug(&registered, slug).map(|registered| from_registry(context, registered)))
}

/// The registered `post_types` and `taxonomies` lists, in that order.
type Lists<'a> = (&'a [(Key, Value)], &'a [(Key, Value)]);

/// `get_template_hierarchy( $slug, $is_custom, $template_prefix )`, over the
/// registered `post_types` and `taxonomies`.
pub(crate) fn hierarchy(
    slug: &[u8],
    is_custom: bool,
    prefix: &[u8],
    (post_types, taxonomies): Lists<'_>,
) -> Vec<Vec<u8>> {
    let owned = |items: &[&[u8]]| items.iter().map(|item| item.to_vec()).collect();
    if slug == b"index" {
        return owned(&[b"index"]);
    }
    if is_custom {
        return owned(&[b"page", b"singular", b"index"]);
    }
    if slug == b"front-page" {
        return owned(&[b"front-page", b"home", b"index"]);
    }
    let first = |text: &[u8]| {
        text.split(|&b| b == b'-')
            .next()
            .unwrap_or_default()
            .to_vec()
    };
    let mut hierarchy = vec![slug.to_vec()];
    let prefixed = |word: &str| after(slug, word);
    if !is_empty_string(prefix) {
        let kind = first(prefix);
        if prefix != slug && prefix != kind.as_slice() {
            hierarchy.push(prefix.to_vec());
        }
        if slug != kind.as_slice() {
            hierarchy.push(kind);
        }
    } else if let Some(word) = ["author", "category", "archive", "tag", "page"]
        .into_iter()
        .find(|word| prefixed(word).is_some())
    {
        hierarchy.push(word.as_bytes().to_vec());
    } else if let Some((kind, rest)) = ["taxonomy", "single"]
        .into_iter()
        .find_map(|word| prefixed(word).map(|rest| (word, rest)))
    {
        let items = if kind == "single" {
            post_types
        } else {
            taxonomies
        };
        for (item, _) in items {
            let item = item.to_php_string();
            if !rest.starts_with(&item) {
                continue;
            }
            if rest == item {
                hierarchy.push(kind.as_bytes().to_vec());
                break;
            }
            if rest.len() > item.len() + 1 {
                hierarchy.push([kind.as_bytes(), b"-", &item].concat());
                hierarchy.push(kind.as_bytes().to_vec());
                break;
            }
        }
    }
    let starts = |word: &str| slug.starts_with(word.as_bytes());
    if ["author", "taxonomy", "category", "tag"]
        .into_iter()
        .any(starts)
        || slug == b"date"
    {
        hierarchy.push(b"archive".to_vec());
    }
    if slug == b"attachment" {
        hierarchy.push(b"single".to_vec());
    }
    if starts("single") || starts("page") || slug == b"attachment" {
        hierarchy.push(b"singular".to_vec());
    }
    hierarchy.push(b"index".to_vec());
    hierarchy
}

/// `resolve_block_template( $slug, $hierarchy, '' )`.
pub(crate) fn resolve(
    context: &Context,
    slug: &[u8],
    hierarchy: &[Vec<u8>],
) -> Result<Option<Template>, RestError> {
    if Value::String(slug.to_vec()).is_empty() {
        return Ok(None);
    }
    // `_strip_template_file_suffix()`.
    let slugs: Vec<Vec<u8>> = hierarchy
        .iter()
        .map(|slug| {
            let stripped = slug
                .strip_suffix(b".php")
                .or_else(|| slug.strip_suffix(b".html"));
            stripped.unwrap_or(slug).to_vec()
        })
        .collect();
    let query = Query {
        slug_in: slugs.clone(),
        ..Query::default()
    };
    let found = templates(context, &query, Kind::Template);
    // `array_flip()` keeps a slug's last place; a slug not in it sorts as 0.
    let priority = |template: &Template| {
        slugs
            .iter()
            .rposition(|slug| *slug == template.slug)
            .unwrap_or(0)
    };
    found.map(|mut found| {
        found.sort_by_key(priority);
        found.into_iter().next()
    })
}
