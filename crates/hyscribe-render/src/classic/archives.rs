// SPDX-License-Identifier: AGPL-3.0-or-later

//! The archive, term, author and link tags of a classic theme's templates
//! beyond the page's own titles: `single_post_title()`,
//! `single_term_title()`, `term_description()`, the date archive links, the
//! links of the main query's pages, `get_the_author_posts_link()`,
//! `comments_number()` and `the_privacy_policy_link()`. Their filters cross
//! as the tags' own do.

use hyscribe_kses::{esc_html, esc_url, strip_tags};
use hyscribe_model::hooks::apply_filters;
use hyscribe_model::{Term, TermQuery};
use hyscribe_phpser::Value;

use super::tags::paged;
use super::{Classic, Scope, Unserved};
use crate::autop::wpautop;
use crate::core_blocks::number_format;
use crate::formatting::{
    CORE_SHORTCODE_TAGS, convert_chars, encode_ampersands, sanitize_title, wptexturize,
};
use crate::navigation::privacy_policy_url;
use crate::permalinks::{author_posts_url, date_archive_link};
use crate::post::the_title;
use crate::query_pagination::{is_single, link, pagenum};
use crate::site::{Archive, Request, Site, Taxonomy};

/// A term's description through the `term_description` display filters, as
/// `get_term_field()` gives it.
pub(super) fn term_description(term: &Term) -> Vec<u8> {
    let text = wptexturize(&term.description, &CORE_SHORTCODE_TAGS);
    wpautop(&convert_chars(&text), true)
}

/// The queried object's term, of a category, tag or taxonomy archive.
fn queried_term(request: &Request) -> Option<&Term> {
    request
        .archive
        .as_ref()?
        .queried_term()
        .map(|(_, term)| term)
}

/// A text argument, empty for none.
fn text(args: &[Value], at: usize) -> Vec<u8> {
    args.get(at).map(Value::to_php_string).unwrap_or_default()
}

impl Classic {
    /// `get_queried_object()->post_title` of a post shown on its own, or of
    /// the page for posts.
    fn queried_title(&self, site: &dyn Site, request: &Request) -> Option<Vec<u8>> {
        let post = match (request.singular, request.home) {
            (true, _) => request.posts.first().cloned(),
            (false, true) if request.queried_object_id != 0 => site.post(request.queried_object_id),
            _ => None,
        }?;
        // The `single_post_title` filter's core callbacks.
        let title = strip_tags(&wptexturize(&post.title, &CORE_SHORTCODE_TAGS));
        let args: [&dyn std::any::Any; 1] = [&(post.id as i64)];
        Some(apply_filters("single_post_title", title, &args))
    }

    /// `single_post_title( $prefix, false )`: the queried post's title after
    /// the prefix, none without one.
    pub(super) fn single_post_title(&self, scope: &Scope<'_>, args: &[Value]) -> Value {
        match self.queried_title(scope.site, scope.request) {
            Some(title) => Value::String([text(args, 0), title].concat()),
            None => Value::Null,
        }
    }

    /// `single_term_title( $prefix, false )`: a category's, tag's or term's
    /// name after the prefix, none for another page or an empty name.
    pub(super) fn single_term_title(&self, scope: &Scope<'_>, args: &[Value]) -> Value {
        let (hook, name) = match scope.request.archive.as_ref() {
            Some(Archive::Term(Taxonomy::Category, Some(term))) => ("single_cat_title", term),
            Some(Archive::Term(Taxonomy::Tag, Some(term))) => ("single_tag_title", term),
            Some(Archive::Term(Taxonomy::Format, Some(term))) => ("single_term_title", term),
            Some(Archive::Custom(_, _, Some(term))) => ("single_term_title", term),
            _ => return Value::Null,
        };
        let title = match hook {
            "single_term_title" => name.name.clone(),
            _ => strip_tags(&wptexturize(&name.name, &CORE_SHORTCODE_TAGS)),
        };
        let title = apply_filters(hook, title, &[]);
        match title.is_empty() {
            true => Value::Null,
            false => Value::String([text(args, 0), title].concat()),
        }
    }

    /// `term_description()` of the queried term: none to describe is empty.
    pub(super) fn queried_term_description(&self, request: &Request) -> Vec<u8> {
        queried_term(request).map_or_else(Vec::new, term_description)
    }

    /// `get_year_link()`, `get_month_link()` and `get_day_link()` of the
    /// year, month and day given, the current time's for none is not ported.
    pub(super) fn date_link(
        &self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Value, Unserved> {
        let number = |at: usize| match args.get(at).map(Value::to_int) {
            Some(n) if n > 0 => u64::try_from(n).map_err(|_| Unserved),
            _ => Err(Unserved),
        };
        let year = number(0)?;
        let (link, hook, given) = match (name, args.len()) {
            ("get_year_link", 1) => (date_archive_link(scope.site, year, None), "year_link", 1),
            ("get_month_link", 2) => {
                let month = number(1)?;
                let link = date_archive_link(scope.site, year, Some((month, None)));
                (link, "month_link", 2)
            }
            ("get_day_link", 3) => {
                let (month, day) = (number(1)?, number(2)?);
                let link = date_archive_link(scope.site, year, Some((month, Some(day))));
                (link, "day_link", 3)
            }
            _ => return Err(Unserved),
        };
        let numbers: Vec<i64> = args.iter().take(given).map(Value::to_int).collect();
        let filtered = match numbers.as_slice() {
            [y] => apply_filters(hook, link, &[y]),
            [y, m] => apply_filters(hook, link, &[y, m]),
            [y, m, d] => apply_filters(hook, link, &[y, m, d]),
            _ => link,
        };
        Ok(Value::String(filtered))
    }

    /// `get_pagenum_link( $page )`, escaped: the link of a page of the
    /// request's own address.
    pub(super) fn pagenum_link(
        &self,
        scope: &Scope<'_>,
        args: &[Value],
    ) -> Result<Value, Unserved> {
        let page = match args.first().map(Value::to_int) {
            Some(page) if page >= 1 => u64::try_from(page).map_err(|_| Unserved)?,
            _ => return Err(Unserved),
        };
        // Not escaped for an `$escape` that is false.
        if args.get(1).is_some_and(Value::is_empty) {
            return Err(Unserved);
        }
        let link = pagenum(scope.site, scope.request, page);
        let page = page as i64;
        Ok(Value::String(apply_filters(
            "get_pagenum_link",
            link,
            &[&page],
        )))
    }

    /// `get_previous_posts_link()` or `get_next_posts_link()`: the link to
    /// the page before or after, none where there is not one.
    pub(super) fn posts_link(
        &self,
        scope: &Scope<'_>,
        args: &[Value],
        next: bool,
    ) -> Option<Vec<u8>> {
        let (site, request) = (scope.site, scope.request);
        let paged = paged(request);
        let (target, hook, default) = if next {
            let max = args.get(1).map_or(0, Value::to_int);
            let max = if max == 0 {
                request.max_pages as i64
            } else {
                max
            };
            let target = paged.max(1) + 1;
            if is_single(request) || target as i64 > max {
                return None;
            }
            (
                target,
                "next_posts_link_attributes",
                &b"Next Page &raquo;"[..],
            )
        } else {
            if is_single(request) || paged <= 1 {
                return None;
            }
            (
                paged - 1,
                "previous_posts_link_attributes",
                &b"&laquo; Previous Page"[..],
            )
        };
        let label = match args.first() {
            None | Some(Value::Null) => default.to_vec(),
            Some(label) => label.to_php_string(),
        };
        let href = pagenum(site, request, target);
        let attributes = apply_filters(hook, Vec::new(), &[]);
        Some(link(&href, &attributes, &encode_ampersands(&label, false)))
    }

    /// `get_the_author_posts_link()`: `$authordata`'s name linked to their
    /// archive, empty without one.
    pub(super) fn author_posts_link(&self, scope: &Scope<'_>) -> Vec<u8> {
        let (site, request) = (scope.site, scope.request);
        let Some(user) = self.author(site, request) else {
            return Vec::new();
        };
        let name = apply_filters("the_author", user.display_name.clone(), &[]);
        let id = user.id as i64;
        let args: [&dyn std::any::Any; 2] = [&id, &user.nicename];
        let href = apply_filters("author_link", author_posts_url(site, id), &args);
        let link = [
            &b"<a href=\""[..],
            &esc_url(&href),
            b"\" rel=\"author\">",
            &name,
            b"</a>",
        ]
        .concat();
        let title = [&b"Posts by "[..], &name].concat();
        let args: [&dyn std::any::Any; 2] = [&name, &title];
        apply_filters("the_author_posts_link", link, &args)
    }

    /// `comments_number( $zero, $one, $more )` of the global post: the
    /// count in words, `%` in `$more` standing for it.
    pub(super) fn comments_number(
        &self,
        scope: &Scope<'_>,
        args: &[Value],
    ) -> Result<Vec<u8>, Unserved> {
        let post = self.needs_post(scope.request)?;
        let count = post.comment_count.to_string().into_bytes();
        let count = apply_filters("get_comments_number", count, &[&(post.id as i64)]);
        let number = Value::String(count).to_int();
        let given = |at: usize| {
            args.get(at)
                .filter(|text| !matches!(text, Value::Bool(false)))
        };
        let words = match number {
            n if n > 1 => match given(2) {
                None => [number_format(n).as_bytes(), b" Comments"].concat(),
                Some(more) => replace_percent(&more.to_php_string(), &number_format(n)),
            },
            0 => given(0).map_or_else(|| b"No Comments".to_vec(), Value::to_php_string),
            _ => given(1).map_or_else(|| b"1 Comment".to_vec(), Value::to_php_string),
        };
        let args: [&dyn std::any::Any; 2] = [&words, &number];
        Ok(apply_filters("comments_number", words.clone(), &args))
    }

    /// `get_the_privacy_policy_link( $before, $after )`.
    pub(super) fn privacy_policy_link(&self, scope: &Scope<'_>, args: &[Value]) -> Vec<u8> {
        let site = scope.site;
        let url = privacy_policy_url(site);
        let option = site
            .option("wp_page_for_privacy_policy")
            .unwrap_or_default();
        let id = u64::try_from(Value::String(option).to_int()).unwrap_or_default();
        let title = site
            .post(id)
            .map(|page| the_title(&page))
            .unwrap_or_default();
        let mut link = Vec::new();
        if !url.is_empty() && !title.is_empty() {
            link = [
                &b"<a class=\"privacy-policy-link\" href=\""[..],
                &esc_url(&url),
                b"\" rel=\"privacy-policy\">",
                esc_html(&title).as_bytes(),
                b"</a>",
            ]
            .concat();
        }
        let args_filter: [&dyn std::any::Any; 1] = [&url];
        let link = apply_filters("the_privacy_policy_link", link, &args_filter);
        match link.is_empty() {
            true => Vec::new(),
            false => [text(args, 0), link, text(args, 1)].concat(),
        }
    }
}

/// `str_replace( '%', $number, $more )`.
fn replace_percent(more: &[u8], number: &str) -> Vec<u8> {
    crate::template::replace(more, b"%", number.as_bytes())
}

/// `is_nav_menu( $menu )`: whether the ID, slug or name names a menu, as
/// `wp_get_nav_menu_object()` finds it.
pub(super) fn is_nav_menu(site: &dyn Site, menu: &Value) -> bool {
    if menu.is_empty() {
        return false;
    }
    let by_id = u64::try_from(menu.to_int()).ok().filter(|&id| id != 0);
    if by_id.is_some_and(|id| site.term(id, "nav_menu").is_some()) {
        return true;
    }
    let name = menu.to_php_string();
    let query = |slugs: Vec<Vec<u8>>, names: Vec<Vec<u8>>| TermQuery {
        taxonomy: "nav_menu".into(),
        slugs,
        names,
        ..TermQuery::default()
    };
    let by_slug = query(vec![sanitize_title(&name)], Vec::new());
    let by_name = query(Vec::new(), vec![name]);
    [by_slug, by_name]
        .iter()
        .any(|query| !site.term_query(query).is_empty())
}
