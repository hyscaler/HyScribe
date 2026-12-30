// SPDX-License-Identifier: AGPL-3.0-or-later

//! A theme's `wp_list_comments()` callbacks: the host calls the theme's
//! callback for each comment, with the comment, the arguments and the
//! depth, and takes what it prints. While it runs the comment is the global
//! `$comment` of the comment tags (`comment_author()`, `comment_text()`,
//! `comment_reply_link()` and the rest), and the one before is put back
//! after the list. The comment the theme gets holds only what those tags show.

use std::cell::RefCell;

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::Comment;
use hyscribe_model::hooks::theme_callback;
use hyscribe_phpser::{Key, Value, is_empty_string};

use super::avatar::{Subject, get_avatar};
use super::{
    Context, comment_author, comment_author_link, comment_author_url, comment_link_at,
    comment_text, edit_comment_link, get_comment_date, get_comment_time, reply_link_to,
};
use crate::classic::Unserved;
use crate::comments::get_comment_class;
use crate::date;

/// The arguments core's own items hand on to `comment_reply_link()`, whose
/// texts are core's in English: a theme giving one is not served.
const REPLY_TEXTS: [&str; 5] = [
    "reply_text",
    "reply_to_text",
    "login_text",
    "respond_id",
    "show_reply_to_text",
];

/// The arguments of `wp_list_comments()`: the theme's callbacks, by number,
/// and everything it gave.
pub(crate) struct ListArgs {
    /// `$args['callback']`, which prints each comment's item.
    pub(crate) item: Option<u32>,
    /// `$args['end-callback']`, which prints the end of each.
    pub(crate) end: Option<u32>,
    /// The arguments the theme gave, in order.
    given: Vec<(Key, Value)>,
    /// Whether the theme supports HTML5 comment lists.
    html5: bool,
}

impl ListArgs {
    /// The `given` arguments of a list; a walker, which is an object, and a
    /// value of the wrong type are not served.
    pub(crate) fn of(given: &[(Key, Value)], html5: bool) -> Result<ListArgs, Unserved> {
        let list = ListArgs {
            item: callback(given, "callback")?,
            end: callback(given, "end-callback")?,
            given: given.to_vec(),
            html5,
        };
        for (key, value) in given {
            let Key::String(name) = key else {
                return Err(Unserved);
            };
            let refused = match &name[..] {
                b"walker" => !value.is_empty(),
                b"style" | b"type" => !matches!(value, Value::String(_)),
                b"cpage" => true,
                name => {
                    list.item.is_none() && REPLY_TEXTS.iter().any(|text| text.as_bytes() == name)
                }
            };
            if refused {
                return Err(Unserved);
            }
        }
        Ok(list)
    }

    /// No arguments, for a theme with HTML5 comment lists.
    pub(crate) fn html5() -> ListArgs {
        ListArgs {
            item: None,
            end: None,
            given: Vec::new(),
            html5: true,
        }
    }

    /// The argument `name`, or its default.
    pub(crate) fn field(&self, name: &str) -> Value {
        let found = self.given.iter().find(|(key, _)| *key == key_of(name));
        found.map_or_else(|| self.default(name), |(_, value)| value.clone())
    }

    /// Whether the argument `name` is on.
    pub(crate) fn on(&self, name: &str) -> bool {
        !self.field(name).is_empty()
    }

    fn default(&self, name: &str) -> Value {
        let string = |text: &str| Value::String(text.as_bytes().to_vec());
        match name {
            "style" => string("ul"),
            "type" => string("all"),
            "avatar_size" => Value::Int(32),
            "format" if self.html5 => string("html5"),
            "format" => string("xhtml"),
            "short_ping" => Value::Bool(false),
            "echo" => Value::Bool(true),
            "max_depth" | "page" | "per_page" | "reverse_children" => string(""),
            _ => Value::Null,
        }
    }

    /// `$args` as `wp_list_comments()` hands them on, with what it `made`
    /// of some of them.
    pub(crate) fn parsed(&self, made: Vec<(&str, Value)>) -> Vec<(Key, Value)> {
        const KNOWN: [&str; 14] = [
            "walker",
            "max_depth",
            "style",
            "callback",
            "end-callback",
            "type",
            "page",
            "per_page",
            "avatar_size",
            "reverse_top_level",
            "reverse_children",
            "format",
            "short_ping",
            "echo",
        ];
        let known = KNOWN.map(|name| (key_of(name), self.field(name)));
        let mut args = known.to_vec();
        let own = |key: &Key| KNOWN.iter().any(|name| *key == key_of(name));
        args.extend(self.given.iter().filter(|(key, _)| !own(key)).cloned());
        for (name, value) in made {
            match args.iter_mut().find(|(key, _)| *key == key_of(name)) {
                Some(found) => found.1 = value,
                None => args.push((key_of(name), value)),
            }
        }
        args
    }

    /// Calls `number` for `comment`: what it prints, `None` when it did not
    /// run or did not answer text.
    pub(crate) fn call(
        number: u32,
        (comment, held, has_children): (&Comment, bool, bool),
        (args, depth): (&[(Key, Value)], i64),
    ) -> Option<String> {
        let mut args = args.to_vec();
        args.push((key_of("has_children"), Value::Bool(has_children)));
        let given = [
            comment_value(comment, held),
            Value::Array(args),
            Value::Int(depth),
        ];
        let answer = theme_callback(number, "wp_list_comments", &given)?;
        let printed = answer.as_bytes()?;
        Some(String::from_utf8_lossy(printed).into_owned())
    }
}

/// The number of the callback `name` among the `given` arguments, none for
/// an empty one.
fn callback(given: &[(Key, Value)], name: &str) -> Result<Option<u32>, Unserved> {
    match given.iter().find(|(key, _)| *key == key_of(name)) {
        Some((_, Value::Int(number))) => u32::try_from(*number).map(Some).map_err(|_| Unserved),
        Some((_, value)) if !value.is_empty() => Err(Unserved),
        _ => Ok(None),
    }
}

/// The page `get_comment_link( $comment, $args )` names inside a list, 0
/// for none; `listed` is the one it names without arguments.
pub(crate) fn link_page(context: &Context<'_>, args: &[(Key, Value)], listed: i64) -> i64 {
    let option = |name| context.site.option(name).unwrap_or_default();
    let field = |name: &str| {
        let found = args.iter().find(|(key, _)| *key == key_of(name));
        found.map(|(_, value)| value)
    };
    let none = Value::String(Vec::new());
    if is_empty_string(&option("page_comments")) {
        return 0;
    }
    if let Some(page) = field("cpage").filter(|page| **page != Value::Null) {
        return page.to_int();
    }
    let unpaged = match field("per_page").unwrap_or(&none) {
        given if *given == none => is_empty_string(&option("comments_per_page")),
        given => given.is_empty(),
    };
    match field("page").unwrap_or(&none) {
        _ if unpaged => 0,
        page if *page == none => listed,
        // The first page of the oldest comments is the post's own.
        Value::Int(1) if option("default_comments_page") == b"oldest" => 0,
        page => page.to_int(),
    }
}

fn key_of(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// The comment as a theme's callback gets it: the fields its comment tags
/// show, never the address, the IP or the agent.
fn comment_value(comment: &Comment, held: bool) -> Value {
    let text = |bytes: &[u8]| Value::String(bytes.to_vec());
    let approved: &[u8] = if held { b"0" } else { b"1" };
    let number = |value: u64| Value::Int(i64::try_from(value).unwrap_or(i64::MAX));
    Value::Array(vec![
        (key_of("comment_ID"), number(comment.id)),
        (key_of("comment_post_ID"), number(comment.post_id)),
        (key_of("comment_author"), text(&comment.author)),
        (key_of("comment_author_url"), text(&comment.author_url)),
        (key_of("comment_date"), text(comment.date.as_bytes())),
        (
            key_of("comment_date_gmt"),
            text(comment.date_gmt.as_bytes()),
        ),
        (key_of("comment_content"), text(&comment.content)),
        (key_of("comment_approved"), text(approved)),
        (key_of("comment_type"), text(&comment.comment_type)),
        (key_of("comment_parent"), number(comment.parent)),
        (key_of("user_id"), number(comment.user_id)),
    ])
}

/// The global `$comment` of the list being walked, as the comment tags read it.
#[derive(Clone)]
pub(crate) struct Current {
    comment: Comment,
    /// `$comment_depth`: 1 for a top-level comment.
    depth: usize,
    /// The page `get_comment_link()` names without arguments, 0 for none.
    link_page: i64,
}

/// The state of the list being walked: the comment tags' globals.
#[derive(Default)]
struct State {
    current: Option<Current>,
    /// `$comment_alt` and `$comment_thread_alt`.
    alternation: (u64, u64),
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Puts the state of the list before back, also when a callback panics.
pub(crate) struct Listing(State);

impl Drop for Listing {
    fn drop(&mut self) {
        STATE.with(|state| *state.borrow_mut() = std::mem::take(&mut self.0));
    }
}

/// Starts a list: its counts start over and no comment is the global yet,
/// which the tags need to be served.
pub(crate) fn open() -> Listing {
    Listing(STATE.with(|state| state.replace(State::default())))
}

/// `$GLOBALS['comment']` and `$comment_depth` as `Walker_Comment::start_el()`
/// sets them.
pub(crate) fn start(comment: &Comment, depth: usize, link_page: i64) {
    let current = Current {
        comment: comment.clone(),
        depth,
        link_page,
    };
    STATE.with(|state| state.borrow_mut().current = Some(current));
}

/// `$comment_depth` where `Walker_Comment::end_el()` runs: the element's,
/// which `end_lvl()` set; the global comment is the last one started.
pub(crate) fn ending(depth: usize) {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state
            .current
            .iter_mut()
            .for_each(|current| current.depth = depth);
    });
}

/// Whether `given` names the current comment: nothing, its ID or itself.
fn names(given: Option<&Value>, current: &Current) -> bool {
    let id = i64::try_from(current.comment.id).unwrap_or(i64::MAX);
    match given {
        None | Some(Value::Null | Value::Int(0)) => true,
        Some(Value::Int(given)) => *given == id,
        Some(Value::Array(fields)) => fields
            .iter()
            .any(|(key, value)| *key == key_of("comment_ID") && value.to_int() == id),
        Some(_) => false,
    }
}

/// The texts of `get_comment_reply_link()`'s arguments in English, which
/// the host does not translate or change.
const CORE_TEXTS: [(&str, &[u8]); 4] = [
    ("reply_text", b"Reply"),
    ("reply_to_text", b"Reply to %s"),
    ("login_text", b"Log in to Reply"),
    ("respond_id", b"respond"),
];

/// The tags that print.
const PRINTS: [&str; 11] = [
    "comment_ID",
    "comment_author",
    "comment_author_link",
    "comment_author_url",
    "comment_date",
    "comment_time",
    "comment_text",
    "comment_excerpt",
    "comment_class",
    "edit_comment_link",
    "comment_reply_link",
];

/// The tags that answer a value.
const GETS: [&str; 12] = [
    "get_comment_ID",
    "get_comment_author",
    "get_comment_author_link",
    "get_comment_author_url",
    "get_comment_date",
    "get_comment_time",
    "get_comment_text",
    "get_comment_excerpt",
    "get_comment_link",
    "get_comment_type",
    "get_comment_reply_link",
    "get_avatar",
];

/// The comment a list's callback is printing, which the comment tags are
/// served for; outside one they are the page's own.
fn current() -> Option<Current> {
    STATE.with(|state| state.borrow().current.clone())
}

/// The current comment, if `name` is a tag of it that prints.
pub(crate) fn printing(name: &str) -> Option<Current> {
    current().filter(|_| PRINTS.contains(&name))
}

/// The current comment, if `name` with `args` is a tag of it that answers a
/// value; `get_avatar()` of a user or an address is the page's own.
pub(crate) fn answering(name: &str, args: &[Value]) -> Option<Current> {
    let of_comment = name != "get_avatar" || matches!(args.first(), Some(Value::Array(_)));
    current().filter(|_| of_comment && GETS.contains(&name))
}

/// The comment tag `name` that prints, over the comment `current`.
pub(crate) fn print(
    context: &Context<'_>,
    current: &Current,
    (name, args): (&str, &[Value]),
) -> Result<Vec<u8>, Unserved> {
    let comment = &current.comment;
    Ok(match name {
        "comment_ID" if args.is_empty() => comment.id.to_string().into_bytes(),
        "comment_author" if args.len() <= 1 && names(args.first(), current) => {
            comment_author(context, comment)
        }
        "comment_author_link" if args.len() <= 1 && names(args.first(), current) => {
            comment_author_link(context, comment)
        }
        "comment_author_url" if args.len() <= 1 && names(args.first(), current) => {
            esc_url(&comment_author_url(comment))
        }
        "comment_date" if args.len() <= 2 && names(args.get(1), current) => {
            when(context, comment, (false, args.first()))
        }
        "comment_time" if args.len() <= 1 => when(context, comment, (true, args.first())),
        "comment_text" if args.len() <= 1 && names(args.first(), current) => {
            comment_text(context.site, &comment.content)
        }
        "comment_excerpt" if args.len() <= 1 && names(args.first(), current) => {
            let excerpt = super::latest_comments::comment_excerpt(context, comment);
            let convert = |value: Value| {
                Value::String(crate::formatting::convert_chars(&value.to_php_string()))
            };
            hyscribe_model::hooks::apply_filters_among_with(
                "comment_excerpt",
                Value::String(excerpt),
                || vec![Value::String(comment.id.to_string().into_bytes())],
                vec![(10, Box::new(convert))],
            )
            .to_php_string()
        }
        "comment_class" if args.len() <= 4 => class(context, current, args)?,
        "edit_comment_link" if args.len() <= 3 => {
            let text = |at: usize, default: &str| {
                let given = args.get(at).filter(|given| **given != Value::Null);
                given.map_or_else(
                    || default.to_string(),
                    |given| String::from_utf8_lossy(&given.to_php_string()).into_owned(),
                )
            };
            let (text, before, after) = (text(0, "Edit This"), text(1, ""), text(2, ""));
            edit_comment_link(context, comment, (&text, &before, &after))
        }
        "comment_reply_link" => reply(context, current, args)?.unwrap_or_default(),
        _ => return Err(Unserved),
    })
}

/// The comment tag `name` that answers a value, over the comment `current`.
pub(crate) fn get(
    context: &Context<'_>,
    current: &Current,
    (name, args): (&str, &[Value]),
) -> Result<Value, Unserved> {
    let comment = &current.comment;
    let text = Value::String;
    Ok(match name {
        "get_comment_ID" if args.is_empty() => text(comment.id.to_string().into_bytes()),
        "get_comment_author" if args.len() <= 1 && names(args.first(), current) => {
            text(comment_author(context, comment))
        }
        "get_comment_author_link" if args.len() <= 1 && names(args.first(), current) => {
            text(comment_author_link(context, comment))
        }
        "get_comment_author_url" if args.len() <= 1 && names(args.first(), current) => {
            text(comment_author_url(comment))
        }
        "get_comment_date" if args.len() <= 2 && names(args.get(1), current) => {
            text(when(context, comment, (false, args.first())))
        }
        // Its GMT, translation and comment arguments are not ported.
        "get_comment_time" if args.len() <= 1 => text(when(context, comment, (true, args.first()))),
        "get_comment_excerpt" if args.len() <= 1 && names(args.first(), current) => {
            text(super::latest_comments::comment_excerpt(context, comment))
        }
        "get_comment_text" if args.len() <= 1 && names(args.first(), current) => {
            text(comment.content.clone())
        }
        "get_comment_link" if args.len() <= 2 && names(args.first(), current) => {
            // `$args` that are no array are the page.
            let page = match args.get(1) {
                None => current.link_page,
                Some(Value::Array(args)) => link_page(context, args, current.link_page),
                Some(page) => {
                    let args = [(key_of("page"), page.clone())];
                    link_page(context, &args, current.link_page)
                }
            };
            text(comment_link_at(context, comment, page))
        }
        "get_comment_type" if args.len() <= 1 && names(args.first(), current) => {
            let kind = if comment.comment_type.is_empty() {
                b"comment".to_vec()
            } else {
                comment.comment_type.clone()
            };
            text(kind)
        }
        "get_comment_reply_link" => reply(context, current, args)?.map_or(Value::Null, text),
        "get_avatar" if args.len() <= 2 => match args.first() {
            Some(who @ Value::Array(_)) if names(Some(who), current) => {
                let size = args.get(1).map_or(96, Value::to_int);
                let subject = Subject::Comment(comment);
                text(get_avatar(context, &subject, size, b"", "", ""))
            }
            _ => return Err(Unserved),
        },
        _ => return Err(Unserved),
    })
}

/// `get_comment_date()` or `get_comment_time()` in `format`, the site's
/// where it is empty.
fn when(
    context: &Context<'_>,
    comment: &Comment,
    (time, format): (bool, Option<&Value>),
) -> Vec<u8> {
    let given = format.map(Value::to_php_string).unwrap_or_default();
    let used = if is_empty_string(&given) {
        let option = if time { "time_format" } else { "date_format" };
        context.site.option(option).unwrap_or_default()
    } else {
        given.clone()
    };
    let used = String::from_utf8_lossy(&used);
    let shown = date::format(&used, &comment.date, context.zone()).into_bytes();
    // Through the extensions' filters, as the comment blocks and lists are.
    if time {
        get_comment_time(comment, &given, shown)
    } else {
        get_comment_date(comment, &given, shown)
    }
}

/// `comment_class( $css_class, $comment )` as it prints, counting on the
/// list's alternation.
fn class(context: &Context<'_>, current: &Current, args: &[Value]) -> Result<Vec<u8>, Unserved> {
    let [class, who, post, display] = [0, 1, 2, 3].map(|at| args.get(at));
    // Another post is not ported.
    if !names(who, current) || post.is_some_and(|post| !post.is_empty()) {
        return Err(Unserved);
    }
    let extra = match class {
        Some(Value::Array(classes)) => {
            let classes = classes.iter().map(|(_, class)| class.to_php_string());
            String::from_utf8_lossy(&classes.collect::<Vec<_>>().join(&b' ')).into_owned()
        }
        Some(class) => String::from_utf8_lossy(&class.to_php_string()).into_owned(),
        None => String::new(),
    };
    let (mut alt, mut thread_alt) = STATE.with(|state| state.borrow().alternation);
    let depth = current.depth as u64;
    let classes = get_comment_class(
        context.site,
        &current.comment,
        (&mut alt, &mut thread_alt),
        depth,
        &extra,
    );
    STATE.with(|state| state.borrow_mut().alternation = (alt, thread_alt));
    if display.is_some_and(Value::is_empty) {
        return Ok(Vec::new());
    }
    Ok(format!("class=\"{}\"", esc_attr(classes.as_bytes())).into_bytes())
}

/// `get_comment_reply_link( $args, $comment )`: the link, wrapped in the
/// arguments' `before` and `after`; none where the thread cannot go deeper,
/// or comments are closed.
fn reply(
    context: &Context<'_>,
    current: &Current,
    args: &[Value],
) -> Result<Option<Vec<u8>>, Unserved> {
    // Another post is not ported.
    let other = args.get(2).is_some_and(|post| !post.is_empty());
    if args.len() > 3 || other || !names(args.get(1), current) {
        return Err(Unserved);
    }
    let given = args.first().and_then(Value::as_array).unwrap_or_default();
    let field = |name: &str| {
        let found = given.iter().find(|(key, _)| *key == key_of(name));
        found.map(|(_, value)| value)
    };
    let core = CORE_TEXTS
        .iter()
        .all(|(name, text)| field(name).is_none_or(|value| value.to_php_string() == *text));
    if !core {
        return Err(Unserved);
    }
    let number = |name: &str| field(name).map_or(0, Value::to_int);
    let text = |name: &str| field(name).map(Value::to_php_string).unwrap_or_default();
    let below = field("add_below").map_or("comment".into(), |below| {
        String::from_utf8_lossy(&below.to_php_string()).into_owned()
    });
    let (depth, max_depth) = (number("depth"), number("max_depth"));
    let (before, after) = (text("before"), text("after"));
    if depth == 0 || max_depth <= depth {
        return Ok(None);
    }
    let comment = &current.comment;
    let url = || comment_link_at(context, comment, current.link_page);
    let depth = usize::try_from(depth).unwrap_or(usize::MAX);
    let named = field("show_reply_to_text").is_some_and(|named| !named.is_empty());
    let link = reply_link_to(context, comment, (&below, depth, max_depth, named), &url);
    Ok(link.map(|link| [&before[..], &link, &after].concat()))
}

#[cfg(test)]
mod tests;
