// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{Post, PostQuery, hooks};
use hyscribe_phpser::{Key, Value, wp_parse_id_list};

use super::{checked, listed, named, text_value};
use crate::archives::{ArchiveArgs, Format};
use crate::pages::{get, list_pages};
use crate::site::Site;
use crate::template::Renderer;

fn only(args: &Value, names: &[&str]) -> bool {
    args.as_array().is_some_and(|entries| {
        entries.iter().all(|(key, _)| {
        matches!(key, Key::String(key) if names.iter().any(|name| name.as_bytes() == key))
    })
    })
}

/// A count an extension asks for: a number of at most 100, or of the
/// instance's own `number` when that is more.
fn limit(value: &Value, instance: &Value) -> Option<u32> {
    let most = i64::try_from(listed(instance)).unwrap_or(i64::MAX).max(100);
    let n = value.to_int();
    (value.is_numeric() && (1..=most).contains(&n))
        .then(|| u32::try_from(n).ok())
        .flatten()
}

fn size(instance: &Value) -> Value {
    Value::Int(i64::try_from(listed(instance)).unwrap_or(i64::MAX))
}

/// The posts of the widget; an answer of `widget_posts_args` it does not
/// serve leaves core's own arguments.
pub(super) fn posts(site: &dyn Site, instance: &Value) -> Vec<Post> {
    let count = u32::try_from(listed(instance)).unwrap_or(u32::MAX);
    changed_posts(site, instance).unwrap_or_else(|| {
        site.query(&PostQuery {
            post_types: vec!["post".into()],
            limit: count,
            ..PostQuery::default()
        })
    })
}

fn changed_posts(site: &dyn Site, instance: &Value) -> Option<Vec<Post>> {
    let mut count = u32::try_from(listed(instance)).unwrap_or(u32::MAX);
    if hooks::has_filter("widget_posts_args") {
        let given = Value::Array(named(vec![
            ("posts_per_page", size(instance)),
            ("no_found_rows", Value::Bool(true)),
            ("post_status", text_value("publish")),
            ("ignore_sticky_posts", Value::Bool(true)),
        ]));
        let args = hooks::apply_filters("widget_posts_args", given, &[instance]);
        count = limit(args.get_str("posts_per_page")?, instance)?;
        if checked(&args, "nopaging") || checked(&args, "showposts") {
            return None;
        }
        // A changed selection uses the same visitor and query limits as a Query Loop.
        if !only(
            &args,
            &[
                "posts_per_page",
                "no_found_rows",
                "post_status",
                "ignore_sticky_posts",
            ],
        ) || args
            .get_str("post_status")
            .is_some_and(|v| v.as_bytes() != Some(b"publish"))
            || args
                .get_str("ignore_sticky_posts")
                .is_some_and(Value::is_empty)
        {
            return Some(site.loop_query(&args).posts);
        }
    }
    Some(site.query(&PostQuery {
        post_types: vec!["post".into()],
        limit: count,
        ..PostQuery::default()
    }))
}

/// The number of comments; an answer of `widget_comments_args` it does not
/// serve leaves core's own arguments.
pub(super) fn comments(instance: &Value) -> u64 {
    changed_comments(instance).unwrap_or_else(|| listed(instance))
}

fn changed_comments(instance: &Value) -> Option<u64> {
    if !hooks::has_filter("widget_comments_args") {
        return Some(listed(instance));
    }
    let given = Value::Array(named(vec![
        ("number", size(instance)),
        ("status", text_value("approve")),
        ("post_status", text_value("publish")),
    ]));
    let args = hooks::apply_filters("widget_comments_args", given, &[instance]);
    if !only(&args, &["number", "status", "post_status"])
        || args
            .get_str("status")
            .is_some_and(|v| v.as_bytes() != Some(b"approve"))
        || args
            .get_str("post_status")
            .is_some_and(|v| v.as_bytes() != Some(b"publish"))
    {
        return None;
    }
    limit(args.get_str("number")?, instance).map(u64::from)
}

impl Renderer<'_> {
    /// The list and whether `echo` prints it. Core's own arguments are always
    /// served, so an answer that is not leaves the widget with no list.
    pub(super) fn widget_pages(&self, instance: &Value) -> (Vec<u8>, bool) {
        let setting = |name| instance.get_str(name).filter(|v| !v.is_empty()).cloned();
        let sort = setting("sortby")
            .filter(|v| v.as_bytes() != Some(b"menu_order"))
            .unwrap_or_else(|| text_value("menu_order, post_title"));
        let given = Value::Array(named(vec![
            ("title_li", text_value("")),
            ("echo", Value::Int(0)),
            ("sort_column", sort),
            (
                "exclude",
                setting("exclude").unwrap_or_else(|| text_value("")),
            ),
        ]));
        let core = given.clone();
        let args = hooks::apply_filters("widget_pages_args", given, &[instance]);
        let served = self.pages_list(&args).or_else(|| self.pages_list(&core));
        served.unwrap_or_default()
    }

    fn pages_list(&self, args: &Value) -> Option<(Vec<u8>, bool)> {
        let entries = args.as_array()?;
        if !only(
            args,
            &[
                "title_li",
                "echo",
                "sort_column",
                "sort_order",
                "exclude",
                "include",
                "exclude_tree",
                "depth",
                "child_of",
                "parent",
                "authors",
                "show_date",
                "date_format",
                "item_spacing",
                "number",
                "offset",
                "post_type",
                "post_status",
                "link_before",
                "link_after",
            ],
        ) || ["number", "offset", "depth"]
            .iter()
            .filter_map(|name| args.get_str(name))
            .any(|v| v.to_int().unsigned_abs() > 100)
            || ["include", "exclude", "exclude_tree", "authors", "parent"]
                .iter()
                .filter_map(|name| args.get_str(name))
                .any(|v| wp_parse_id_list(v).len() > 100)
        {
            return None;
        }
        let echo = get(entries, "echo").is_none_or(|v| !v.is_empty());
        Some((list_pages(&self.context, entries)?, echo))
    }

    /// The arguments of `wp_get_archives()` for the Archives widget or block
    /// after `widget_archives_args` or `widget_archives_dropdown_args`, and
    /// whether the call echoes; core's for an answer it does not serve. The
    /// block has no instance and a boolean `show_post_count`.
    pub(crate) fn filtered_archives(
        &self,
        kind: &[u8],
        count: bool,
        dropdown: bool,
        instance: Option<&Value>,
    ) -> (ArchiveArgs, bool) {
        let format = if dropdown {
            Format::Option
        } else {
            Format::Html
        };
        let archive = self.archive_arguments(kind, format, count);
        let hook = if dropdown {
            "widget_archives_dropdown_args"
        } else {
            "widget_archives_args"
        };
        if !hooks::has_filter(hook) {
            return (archive, true);
        }
        let shown = match instance {
            Some(_) => text_value(if count { "1" } else { "0" }),
            None => Value::Bool(count),
        };
        let mut given = vec![("type", Value::String(kind.to_vec()))];
        if dropdown {
            given.push(("format", text_value("option")));
        }
        given.push(("show_post_count", shown));
        let value = Value::Array(named(given));
        let args = match instance {
            Some(instance) => hooks::apply_filters(hook, value, &[instance]),
            None => hooks::apply_filters(hook, value, &[]),
        };
        self.archive_answer(archive, &args).unwrap_or_else(|| {
            let core = self.archive_arguments(kind, format, count);
            (core, true)
        })
    }

    /// An answer's arguments over core's; `None` for one not served.
    fn archive_answer(
        &self,
        mut archive: ArchiveArgs,
        args: &Value,
    ) -> Option<(ArchiveArgs, bool)> {
        if !only(
            args,
            &[
                "type",
                "format",
                "show_post_count",
                "order",
                "limit",
                "post_type",
                "before",
                "after",
                "echo",
            ],
        ) || args
            .get_str("post_type")
            .is_some_and(|v| v.as_bytes() != Some(b"post"))
        {
            return None;
        }
        let text = |name| {
            args.get_str(name)
                .map(Value::to_php_string)
                .unwrap_or_default()
        };
        archive.kind = text("type");
        archive.format_name = args
            .get_str("format")
            .map_or_else(|| b"html".to_vec(), Value::to_php_string);
        archive.format = Format::of(&archive.format_name);
        archive.show_post_count = checked(args, "show_post_count");
        archive.ascending = text("order").eq_ignore_ascii_case(b"asc");
        archive.before = text("before");
        archive.after = text("after");
        if let Some(n) = args.get_str("limit").filter(|v| !v.is_empty()) {
            archive.limit = Some(limit(n, &Value::Null)? as usize);
        }
        let echo = args.get_str("echo").is_none_or(|v| !v.is_empty());
        Some((archive, echo))
    }
}

pub(super) fn category_args(instance: &Value, id: Option<&Value>) -> Value {
    let mut args = vec![
        ("orderby", text_value("name")),
        ("show_count", Value::Bool(checked(instance, "count"))),
        (
            "hierarchical",
            Value::Bool(checked(instance, "hierarchical")),
        ),
    ];
    if let Some(id) = id {
        args.push(("show_option_none", text_value("Select Category")));
        args.push(("id", id.clone()));
    } else {
        args.push(("title_li", text_value("")));
    }
    Value::Array(named(args))
}

pub(super) fn categories(instance: &Value, id: Option<&Value>) -> Value {
    let (hook, names): (_, &[&str]) = if id.is_some() {
        (
            "widget_categories_dropdown_args",
            &[
                "orderby",
                "show_count",
                "hierarchical",
                "hide_empty",
                "show_option_none",
                "id",
                "name",
                "selected",
                "taxonomy",
            ],
        )
    } else {
        (
            "widget_categories_args",
            &[
                "orderby",
                "show_count",
                "hierarchical",
                "hide_empty",
                "title_li",
                "taxonomy",
            ],
        )
    };
    if !hooks::has_filter(hook) {
        return Value::Null;
    }
    let args = hooks::apply_filters(hook, category_args(instance, id), &[instance]);
    // An answer it does not serve leaves core's own arguments.
    if !only(&args, names)
        || args
            .get_str("orderby")
            .is_some_and(|v| v.as_bytes() != Some(b"name"))
        || args
            .get_str("taxonomy")
            .is_some_and(|v| v.as_bytes() != Some(b"category"))
        || checked(&args, "title_li")
    {
        return Value::Null;
    }
    args
}
