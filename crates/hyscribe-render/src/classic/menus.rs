// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page list tags of a classic theme: `wp_list_pages()` and
//! `wp_page_menu()`, over the pages list the pages widget and the menu
//! fallback print.

use hyscribe_model::hooks::{apply_filters_among, has_filter};
use hyscribe_phpser::{Key, Value, absint, parse_str};

use super::{Classic, Scope, Unserved};
use crate::archives::{ArchiveArgs, Format};
use crate::blocks::is_pcre_space;
use crate::pages::{get, list_pages, named, parse_args, text_of, wp_page_menu};
use crate::template::Renderer;
use crate::term_template::{TermArgs, keyed_terms};

/// `wp_parse_args( $args )` of what a tag is given: an array or a query
/// string.
pub(super) fn page_args(given: Option<&Value>) -> Result<Vec<(Key, Value)>, Unserved> {
    match given {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(entries)) => Ok(entries.clone()),
        Some(Value::String(query)) => match parse_str(query) {
            Value::Array(entries) => Ok(entries),
            _ => Err(Unserved),
        },
        Some(_) => Err(Unserved),
    }
}

impl Classic {
    /// `wp_list_pages( $args )`: its markup, and whether it is printed (the
    /// `echo` argument, on by default) rather than returned.
    pub(super) fn list_pages(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Vec<u8>, bool), Unserved> {
        let args = page_args(given)?;
        let echo = get(&args, "echo").is_none_or(|echo| !echo.is_empty());
        let context = Renderer::new(scope.theme, scope.site, scope.request).context;
        let markup = list_pages(&context, &args).ok_or(Unserved)?;
        Ok((markup, echo))
    }

    /// `wp_page_menu( $args )`: its markup, and whether it is printed.
    pub(super) fn page_menu(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Vec<u8>, bool), Unserved> {
        let args = page_args(given)?;
        let echo = get(&args, "echo").is_none_or(|echo| !echo.is_empty());
        let context = Renderer::new(scope.theme, scope.site, scope.request).context;
        let markup = wp_page_menu(&context, &args).ok_or(Unserved)?;
        Ok((markup, echo))
    }

    /// `wp_get_archives( $args )` of posts: its markup, and whether it is
    /// printed. The SQL filters `getarchives_join` and `getarchives_where`
    /// are not offered.
    pub(super) fn archives(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Vec<u8>, bool), Unserved> {
        let request = scope.request;
        let given = match has_filter("wp_get_archives_args") {
            true => {
                let raw = given.cloned().unwrap_or(Value::Array(Vec::new()));
                Some(apply_filters_among(
                    "wp_get_archives_args",
                    raw,
                    &[],
                    Vec::new(),
                ))
            }
            false => given.cloned(),
        };
        let text = |text: &[u8]| Value::String(text.to_vec());
        let var = |name: &str| {
            text(
                &request
                    .vars
                    .get_str(name)
                    .map(Value::to_php_string)
                    .unwrap_or_default(),
            )
        };
        let defaults = named(vec![
            ("type", text(b"monthly")),
            ("limit", text(b"")),
            ("format", text(b"html")),
            ("before", text(b"")),
            ("after", text(b"")),
            ("show_post_count", Value::Bool(false)),
            ("echo", Value::Int(1)),
            ("order", text(b"DESC")),
            ("post_type", text(b"post")),
            ("year", var("year")),
            ("monthnum", var("monthnum")),
            ("day", var("day")),
            ("w", var("w")),
        ]);
        let args = parse_args(defaults, &page_args(given.as_ref())?);
        // The posts of other types are not counted by period.
        if text_of(&args, "post_type") != b"post" {
            return Err(Unserved);
        }
        let echo = get(&args, "echo").is_some_and(|echo| !echo.is_empty());
        let mut kind = text_of(&args, "type");
        if kind.is_empty() {
            kind = b"monthly".to_vec();
        }
        let limit = get(&args, "limit")
            .filter(|limit| !limit.is_empty())
            .map(|limit| usize::try_from(absint(limit)).unwrap_or(usize::MAX));
        let format_name = text_of(&args, "format");
        let archive = ArchiveArgs {
            kind,
            format: Format::of(&format_name),
            format_name,
            before: text_of(&args, "before"),
            after: text_of(&args, "after"),
            show_post_count: get(&args, "show_post_count").is_some_and(|show| !show.is_empty()),
            ascending: text_of(&args, "order").eq_ignore_ascii_case(b"ASC"),
            limit,
            year: text_of(&args, "year"),
            monthnum: text_of(&args, "monthnum"),
            day: text_of(&args, "day"),
            week: text_of(&args, "w"),
            current: self.post(request).map(|post| post.id),
        };
        let renderer = Renderer::new(scope.theme, scope.site, request);
        let links = renderer.archive_links_with(&archive).ok_or(Unserved)?;
        Ok((links, echo))
    }

    /// `get_categories( $args )`: `get_terms()` of the categories, each
    /// term with the aliases `_make_cat_compat()` adds. A term has no
    /// `term_group` or `term_taxonomy_id`, which the host does not read.
    pub(super) fn categories(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<Value, Unserved> {
        let text = |text: &[u8]| Value::String(text.to_vec());
        let defaults = named(vec![("taxonomy", text(b"category"))]);
        let mut args = parse_args(defaults, &page_args(given)?);
        const SERVED: [&str; 12] = [
            "taxonomy",
            "type",
            "hide_empty",
            "orderby",
            "order",
            "number",
            "offset",
            "parent",
            "child_of",
            "include",
            "exclude",
            "search",
        ];
        for (key, _) in &args {
            let name = key.to_php_string();
            if name != b"fields" && !SERVED.iter().any(|served| served.as_bytes() == name) {
                return Err(Unserved);
            }
        }
        if get(&args, "type").is_some_and(|kind| kind.to_php_string() == b"link") {
            return Err(Unserved);
        }
        let handed = Value::Array(args.clone());
        let taxonomy = match get(&args, "taxonomy") {
            Some(Value::Array(names)) => match &names[..] {
                [(_, name)] => name.to_php_string(),
                _ => return Err(Unserved),
            },
            _ => text_of(&args, "taxonomy"),
        };
        let taxonomy =
            hyscribe_model::hooks::apply_filters("get_categories_taxonomy", taxonomy, &[&handed]);
        let taxonomy = String::from_utf8_lossy(&taxonomy).into_owned();
        let fields = get(&args, "fields").map(Value::to_php_string);
        let fields = match fields.as_deref() {
            None | Some(b"all") => 0,
            Some(b"ids") => 1,
            Some(b"names") => 2,
            Some(_) => return Err(Unserved),
        };
        // `wp_parse_id_list()` of a list that is not `empty()`.
        let ids = |name: &str| -> Result<Vec<u64>, Unserved> {
            match get(&args, name) {
                None => Ok(Vec::new()),
                Some(Value::Object { .. }) => Err(Unserved),
                Some(list) if list.is_empty() => Ok(Vec::new()),
                Some(Value::Array(ids)) => Ok(ids.iter().map(|(_, id)| absint(id)).collect()),
                Some(list) => Ok(list
                    .to_php_string()
                    .split(|&b| b == b',' || is_pcre_space(b))
                    .map(|id| absint(&Value::String(id.to_vec())))
                    .collect()),
            }
        };
        let parent = match get(&args, "parent") {
            None => None,
            Some(Value::String(parent)) if parent.is_empty() => None,
            Some(parent) => Some(parent.to_int()),
        };
        let found = keyed_terms(
            scope.site,
            &TermArgs {
                taxonomy: taxonomy.clone(),
                number: absint(get(&args, "number").unwrap_or(&Value::Int(0))),
                offset: absint(get(&args, "offset").unwrap_or(&Value::Int(0))),
                order: get(&args, "order").cloned().unwrap_or(text(b"ASC")),
                orderby: get(&args, "orderby").map_or(b"name".to_vec(), Value::to_php_string),
                hide_empty: get(&args, "hide_empty").is_none_or(|hide| !hide.is_empty()),
                parent,
                child_of: get(&args, "child_of").map_or(0, Value::to_int),
                include: ids("include")?,
                exclude: ids("exclude")?,
                search: get(&args, "search")
                    .filter(|search| !search.is_empty())
                    .map(|search| String::from_utf8_lossy(&search.to_php_string()).into_owned()),
                slugs: Vec::new(),
                names: Vec::new(),
            },
        );
        args.clear();
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let int = |n: u64| Value::Int(n.cast_signed());
        let terms = found.iter().enumerate().map(|(at, (kept, term))| {
            // Whole terms keep the gaps of the ones dropped.
            let at = if fields == 0 { *kept } else { at };
            let entry = match fields {
                1 => int(term.id),
                2 => text(&term.name),
                _ => {
                    let parts = [
                        ("term_id", int(term.id)),
                        ("name", text(&term.name)),
                        ("slug", text(&term.slug)),
                        ("taxonomy", text(taxonomy.as_bytes())),
                        ("description", text(&term.description)),
                        ("parent", int(term.parent)),
                        ("count", int(term.count)),
                        ("filter", text(b"raw")),
                        ("cat_ID", int(term.id)),
                        ("category_count", int(term.count)),
                        ("category_description", text(&term.description)),
                        ("cat_name", text(&term.name)),
                        ("category_nicename", text(&term.slug)),
                        ("category_parent", int(term.parent)),
                    ];
                    Value::Object {
                        class: b"WP_Term".to_vec(),
                        properties: parts.map(|(name, value)| (key(name), value)).into(),
                    }
                }
            };
            (Key::Int(at as i64), entry)
        });
        Ok(Value::Array(terms.collect()))
    }
}
