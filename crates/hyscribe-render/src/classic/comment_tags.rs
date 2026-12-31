// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comment links and pagination tags of a classic theme's templates,
//! over the comments `comments_template()` set up: `get_comment_pages_count()`,
//! the previous and next comments links, `paginate_comments_links()`, the
//! comments navigation and pagination, `comments_popup_link()` and
//! `comments_number()`.

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::Post;
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Value, add_query_arg};

use super::navigation::{
    Paging, arg, first_page, labelled, navigation_markup, own_paging, paginate_defaults,
    paginate_links, paginated, parsed,
};
use super::{Classic, Scope, Unserved};
use crate::core_blocks::{next_link, number_format, previous_link, request_cpage};
use crate::discussion::{comments_number, comments_open, pings_open};
use crate::formatting::expand;
use crate::permalinks::{Permalinks, permalink};
use crate::post::the_title;

/// A label given or, for none, the default.
fn label_or(given: Option<&Value>, default: &str) -> String {
    match given {
        Some(label) if !label.is_empty() => String::from_utf8_lossy(&label.to_php_string()).into(),
        _ => default.to_string(),
    }
}

/// The `$page` of a comments link, `(int)` of it; none for `null`, which
/// takes the `cpage` query var.
fn given_page(page: Option<&Value>) -> Option<i64> {
    page.filter(|page| **page != Value::Null).map(Value::to_int)
}

impl Classic {
    /// The post the comment tags read, when the request is a singular one.
    fn comment_post<'r>(&self, scope: &Scope<'r>) -> Option<&'r Post> {
        self.post(scope.request).filter(|_| scope.request.singular)
    }

    /// `get_comment_pages_count()`.
    pub(super) fn comment_pages_count(&self) -> i64 {
        self.comments
            .as_ref()
            .map_or(0, |thread| thread.comment_pages())
    }

    /// `get_previous_comments_link( $label, $page )`: `page` is the one the
    /// call gave, none for `null`.
    pub(super) fn previous_comments_link(
        &self,
        scope: &Scope<'_>,
        args: &[Value],
        page: Option<&Value>,
    ) -> Option<String> {
        let post = self.comment_post(scope)?;
        let context = &self.renderer(scope, post).context;
        let label = label_or(args.first(), "&laquo; Older Comments");
        let page = given_page(page);
        match &self.comments {
            Some(thread) => thread.older(context, &label, page),
            None => previous_link(
                context,
                page.unwrap_or_else(|| request_cpage(context)),
                &label,
            ),
        }
    }

    /// `get_next_comments_link( $label, $max_page, $page )`, which links
    /// before `comments_template()` too, up to a `$max_page` given.
    pub(super) fn next_comments_link(
        &self,
        scope: &Scope<'_>,
        args: &[Value],
        page: Option<&Value>,
    ) -> Option<String> {
        let post = self.comment_post(scope)?;
        let context = &self.renderer(scope, post).context;
        let label = label_or(args.first(), "Newer Comments &raquo;");
        let max = args.get(1).map_or(0, Value::to_int);
        // `if ( ! $page )`: a page given as 0 is the first.
        let page = given_page(page).map(|page| if page == 0 { 1 } else { page });
        match &self.comments {
            Some(thread) => thread.newer(context, &label, max, page),
            // No comments are counted yet: the page count is the given one.
            None => next_link(context, page, max, &label),
        }
    }

    /// `paginate_comments_links( $args )`: the links of the comment pages,
    /// none away from a post shown on its own.
    pub(super) fn paginate_comments_links(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Value, bool), Unserved> {
        let Some(post) = self.comment_post(scope) else {
            return Ok((Value::Null, false));
        };
        let site = scope.site;
        let text = |text: &str| Value::String(text.as_bytes().to_vec());
        let mut defaults = paginate_defaults("&laquo; Previous", "Next &raquo;");
        defaults.retain(|(name, _)| *name != "add_fragment");
        defaults.push(("add_fragment", text("#comments")));
        defaults.push(("echo", Value::Bool(true)));
        let args = parsed(given, &defaults)?;
        let page = self.comments.as_ref().map_or_else(
            || request_cpage(&self.renderer(scope, post).context),
            |thread| thread.cpage_or_first(),
        );
        let links = Permalinks::of(site);
        let link = permalink(site, post);
        let base = if links.pretty() {
            links
                .under(&String::from_utf8_lossy(&link), "comment-page-%#%")
                .into_bytes()
        } else {
            add_query_arg(&[(b"cpage", Some(b"%#%"))], &scope.request.uri)
        };
        let (_, query) = first_page(scope);
        let paging: Paging = own_paging(
            &args,
            query,
            (base, Vec::new(), self.comment_pages_count(), page),
        )?;
        if paging.total < 2 {
            return Ok((Value::Null, false));
        }
        let kind = arg(&args, "type").to_php_string();
        let echo = !arg(&args, "echo").is_empty() && kind != b"array";
        let list = paginate_links(&args, &paging)?;
        Ok((paginated(list, &kind), echo))
    }

    /// `get_the_comments_navigation( $args )`.
    pub(super) fn comments_navigation(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<Vec<u8>, Unserved> {
        if self.comment_pages_count() <= 1 {
            return Ok(Vec::new());
        }
        let text = |text: &str| Value::String(text.as_bytes().to_vec());
        let defaults = [
            ("prev_text", text("Older comments")),
            ("next_text", text("Newer comments")),
            ("screen_reader_text", text("Comments navigation")),
            ("aria_label", text("Comments")),
            ("class", text("comment-navigation")),
        ];
        let args = parsed(labelled(given).as_ref(), &defaults)?;
        let text = |name| arg(&args, name).to_php_string();
        let one = |label: &[u8]| Value::String(label.to_vec());
        let previous = self.previous_comments_link(scope, &[one(&text("prev_text"))], None);
        let next = self.next_comments_link(scope, &[one(&text("next_text"))], None);
        let mut links = String::new();
        if let Some(previous) = previous {
            links.push_str(&format!("<div class=\"nav-previous\">{previous}</div>"));
        }
        if let Some(next) = next {
            links.push_str(&format!("<div class=\"nav-next\">{next}</div>"));
        }
        navigation_markup(
            links.as_bytes(),
            &text("class"),
            &text("screen_reader_text"),
            &text("aria_label"),
        )
    }

    /// `get_the_comments_pagination( $args )`.
    pub(super) fn comments_pagination(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<Vec<u8>, Unserved> {
        let given = labelled(given);
        let mut entries = match &given {
            Some(Value::Array(entries)) => entries.clone(),
            None => Vec::new(),
            Some(_) => return Err(Unserved),
        };
        let own = |entries: &[(Key, Value)], name: &str| {
            entries
                .iter()
                .find(|(key, _)| super::tags::key_name(key) == name.as_bytes())
                .map(|(_, value)| value.to_php_string())
        };
        let named = |name: &str, default: &str, entries: &[(Key, Value)]| {
            own(entries, name).unwrap_or_else(|| default.as_bytes().to_vec())
        };
        let screen = named("screen_reader_text", "Comments pagination", &entries);
        let label = named("aria_label", "Comments pagination", &entries);
        let class = named("class", "comments-pagination", &entries);
        for name in ["screen_reader_text", "aria_label", "class"] {
            entries.retain(|(key, _)| super::tags::key_name(key) != name.as_bytes());
        }
        // A string comes back whatever the type: plain is the next best.
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let array = own(&entries, "type").is_some_and(|kind| kind == b"array");
        entries.retain(|(known, _)| *known != key("echo") && !(array && *known == key("type")));
        entries.push((key("echo"), Value::Bool(false)));
        let (links, _) = self.paginate_comments_links(scope, Some(&Value::Array(entries)))?;
        let links = links.to_php_string();
        if links.is_empty() {
            return Ok(Vec::new());
        }
        navigation_markup(&links, &class, &screen, &label)
    }

    /// `get_comments_number_text( $zero, $one, $more )` of the global post.
    pub(super) fn comments_number_text(
        &self,
        scope: &Scope<'_>,
        (zero, one, more): (Option<&Value>, Option<&Value>, Option<&Value>),
    ) -> Result<Vec<u8>, Unserved> {
        let post = self.needs_post(scope.request)?;
        let number = comments_number(post).to_int();
        fn given(value: Option<&Value>) -> Option<&Value> {
            value.filter(|v| !matches!(v, Value::Bool(false)))
        }
        let words = match number {
            n if n > 1 => match given(more) {
                None => [number_format(n).as_bytes(), b" Comments"].concat(),
                Some(more) => {
                    let number = number_format(n);
                    expand(&more.to_php_string(), b"%", number.as_bytes()).ok_or(Unserved)?
                }
            },
            0 => given(zero).map_or_else(|| b"No Comments".to_vec(), Value::to_php_string),
            _ => given(one).map_or_else(|| b"1 Comment".to_vec(), Value::to_php_string),
        };
        let args: [&dyn std::any::Any; 2] = [&words, &number];
        Ok(apply_filters("comments_number", words.clone(), &args))
    }

    /// `comments_popup_link( $zero, $one, $more, $css_class, $none )` of the
    /// global post.
    pub(super) fn comments_popup_link(
        &self,
        scope: &Scope<'_>,
        args: &[Value],
    ) -> Result<Vec<u8>, Unserved> {
        let (site, request) = (scope.site, scope.request);
        let post = self.needs_post(request)?;
        let title = the_title(post);
        let number = comments_number(post).to_int();
        let span = |text: &[u8]| {
            [
                text,
                b"<span class=\"screen-reader-text\"> on ",
                &title,
                b"</span>",
            ]
            .concat()
        };
        let given = |at: usize| args.get(at).filter(|v| !matches!(v, Value::Bool(false)));
        let text = |at: usize, default: Vec<u8>| given(at).map_or(default, Value::to_php_string);
        let zero = text(0, span(b"No Comments"));
        let one = text(1, span(b"1 Comment"));
        let more_default = match number {
            1 => span(b"1 Comment"),
            n => span(format!("{} Comments", number_format(n)).as_bytes()),
        };
        let more = text(2, more_default);
        let none = text(4, span(b"Comments Off"));
        let class = args.get(3).map(Value::to_php_string).unwrap_or_default();
        if number == 0
            && !comments_open(site, request.now, post)
            && !pings_open(site, request.now, post)
        {
            let class = match class.is_empty() {
                true => Vec::new(),
                false => [&b" class=\""[..], esc_attr(&class).as_bytes(), b"\""].concat(),
            };
            return Ok([&b"<span"[..], &class, b">", &none, b"</span>"].concat());
        }
        let context = &self.renderer(scope, post).context;
        if context.password_required(post) {
            return Ok(b"Enter your password to view comments.".to_vec());
        }
        let link = permalink(site, post);
        let href = if number == 0 {
            let respond = [&link[..], b"#respond"].concat();
            apply_filters("respond_link", respond, &[&(post.id as i64)])
        } else {
            let hash: &[u8] = b"#comments";
            let link = [&link[..], hash].concat();
            apply_filters("get_comments_link", link, &[&(post.id as i64)])
        };
        let attributes = apply_filters("comments_popup_link_attributes", Vec::new(), &[]);
        let class = match class.is_empty() {
            true => Vec::new(),
            false => [&b" class=\""[..], &class, b"\" "].concat(),
        };
        let text = self.comments_number_text(
            scope,
            (
                Some(&Value::String(zero)),
                Some(&Value::String(one)),
                Some(&Value::String(more)),
            ),
        )?;
        Ok([
            &b"<a href=\""[..],
            &esc_url(&href),
            b"\"",
            &class,
            &attributes,
            b">",
            &text,
            b"</a>",
        ]
        .concat())
    }
}
