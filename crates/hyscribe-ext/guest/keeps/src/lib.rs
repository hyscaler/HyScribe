// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A small extension that keeps things from visitors, in each state of the
//! option `ext_hooks` as the plugin reference/keeps/keeps.php does. Installed
//! a second time with `keeps_second` set, it is the other plugin that prints
//! on this one's action. Built on `hyscribe-sdk`, without `std`.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use hyscribe_sdk::format::esc_html;
use hyscribe_sdk::{
    Plugin, SdkError, Value, admin, blocks, comments, content, context, headers, hooks, json,
    options, rest, site, superglobals, urls,
};

hyscribe_sdk::callbacks! {
    enum Cb {
        Asked => asked,
        Told => told,
        Prepared => prepared,
        Comments => leave_out,
        Tags => tags,
        ThemeJson => theme_json,
        Cached => cached,
        Styles => styles,
        Unfed => unfed,
        Fonts => fonts,
        Templates => templates,
        Blocks => blocks_out,
        Group => group,
        Slot => slot,
        SlotLast => slot_last,
        Footer => footer,
        Trap => trap,
        Echo => echo,
    }
}

struct Keeps;

type Answer = Result<Value, String>;

const TYPES: [&str; 6] = ["post", "page", "attachment", "category", "comment", "user"];

fn why(error: SdkError) -> String {
    format!("{error:?}")
}

fn state() -> String {
    match options::get("ext_hooks") {
        Ok(Some(Value::Text(state))) => state,
        _ => String::new(),
    }
}

/// The argument at `at` as text, JSON as its text.
fn arg(args: &[Value], at: usize) -> &str {
    match args.get(at) {
        Some(Value::Text(text) | Value::Json(text)) => text,
        _ => "",
    }
}

/// `array_merge( $object, $more )` of two JSON objects.
fn merged(object: &str, more: &str) -> Value {
    let object = object.trim_end_matches('}');
    Value::Json(match more {
        "" => format!("{object}}}"),
        more => format!("{object},{more}}}"),
    })
}

/// What a state adds to a collection's arguments: of posts, terms, comments
/// and users.
fn added(state: &str) -> [&'static str; 4] {
    match state {
        "keep-notin" => [
            r#""post__not_in":[871,874]"#,
            r#""exclude":[870]"#,
            r#""post__not_in":[871]"#,
            r#""exclude":[1]"#,
        ],
        "keep-parent" => [
            r#""post_parent__not_in":[871]"#,
            r#""parent":870"#,
            r#""parent":871"#,
            "",
        ],
        "keep-in" => [
            r#""post__in":[872,875]"#,
            r#""include":[1]"#,
            r#""comment__in":[872,873]"#,
            r#""include":[1]"#,
        ],
        "keep-tax" => [
            r#""tax_query":[{"taxonomy":"category","field":"term_id","terms":[870],"operator":"NOT IN"}]"#,
            "",
            "",
            "",
        ],
        "keep-meta" => [
            r#""meta_query":[{"key":"keep_from","compare":"NOT EXISTS"}]"#,
            "",
            "",
            "",
        ],
        "keep-size" => [
            r#""posts_per_page":1"#,
            r#""number":1"#,
            r#""number":1"#,
            r#""number":1"#,
        ],
        "keep-order" => [
            r#""orderby":"title","order":"ASC""#,
            r#""order":"desc""#,
            r#""order":"asc""#,
            r#""order":"desc""#,
        ],
        // What the host does not serve.
        "keep-unserved" => [
            r#""s":"Kept""#,
            r#""childless":true"#,
            r#""karma":3"#,
            r#""who":"authors""#,
        ],
        "keep-ungranted" => [
            r#""meta_query":[{"key":"_edit_lock","compare":"EXISTS"}]"#,
            "",
            "",
            "",
        ],
        _ => ["", "", "", ""],
    }
}

/// `keep-args {...}`: tells the arguments in a header and puts those of the
/// object on them.
fn told(args: Vec<Value>) -> Answer {
    let state = state();
    let more = state.split_once('{').map_or("", |(_, more)| more);
    let given = arg(&args, 0);
    headers::header("X-Keep-args", given).map_err(why)?;
    Ok(merged(given, more.strip_suffix('}').unwrap_or(more)))
}

fn asked(args: Vec<Value>) -> Answer {
    let hook = hooks::current().unwrap_or_default();
    let at = match hook.as_str() {
        "rest_category_query" => 1,
        "rest_comment_query" => 2,
        "rest_user_query" => 3,
        _ => 0,
    };
    let state = state();
    match state.as_str() {
        "keep-nothing" => return Ok(Value::Null),
        "keep-fail" => return Err("private reason".into()),
        "keep-rest-error" => return Ok(rest::error("kept", "private reason", 403)),
        "keep-timeout" => loop {
            core::hint::spin_loop();
        },
        "keep-query-error" => {
            let error = r#"{"errors":{"kept":["private reason"]},"error_data":{"kept":403}}"#;
            return Ok(Value::Json(error.into()));
        }
        _ => {}
    }
    let more = added(&state).get(at).copied().unwrap_or_default();
    Ok(merged(arg(&args, 0), more))
}

fn prepared(args: Vec<Value>) -> Answer {
    let given = arg(&args, 0);
    let state = state();
    if state == "keep-strip" {
        return Ok(Value::Json(given.replace("Kept", "Held")));
    }
    if state == "keep-asked" {
        headers::header("X-Keep-asked", arg(&args, 2)).map_err(why)?;
    }
    if !given.contains("Kept") || state == "keep-asked" {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    }
    Ok(Value::Json(match state.as_str() {
        "keep-status" => {
            let links = given.rfind(r#","headers":"#).and_then(|at| given.get(at..));
            let rest = links
                .unwrap_or_default()
                .replace(r#""status":200"#, r#""status":404"#);
            format!(r#"{{"data":{{"code":"kept"}}{rest}"#)
        }
        "keep-fresh" => r#"{"kept":true}"#.into(),
        _ => r#"{"errors":{"kept":["Not on show."]},"error_data":{"kept":{"status":403}}}"#.into(),
    }))
}

fn leave_out(args: Vec<Value>) -> Answer {
    let of_kept = ["\"p\":871,", "\"post_id\":871}"]
        .iter()
        .any(|of| arg(&args, 1).contains(of));
    let clauses = hooks::current().as_deref() == Some("comments_clauses");
    if clauses && !arg(&args, 0).contains("\"where\":\"\"") {
        return Err("no clauses".into());
    }
    let left = match state().as_str() {
        "keep-comments-one" if !of_kept => Ok(()),
        "keep-comments-one" => comments::add_where("comment_ID", "=", &0.into()),
        "keep-comments" | "keep-comments-nested" => comments::add_where(
            "comment_type",
            "NOT IN",
            &Value::Json(r#"["review"]"#.into()),
        ),
        "keep-comments-pages" => comments::add_where("post_type", "!=", &"page".into()),
        "keep-comments-regexp" => comments::add_where("comment_type", "REGEXP", &"x".into()),
        "keep-comments-list" => comments::add_where("comment_type", "IN", &"x".into()),
        _ => comments::add_where("comment_author_email", "=", &"x".into()),
    };
    left.map_err(why)?;
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

const TAGS: [&str; 14] = [
    "is_singular",
    "is_single",
    "is_page",
    "is_attachment",
    "is_archive",
    "is_category",
    "is_date",
    "is_home",
    "is_front_page",
    "is_search",
    "is_feed",
    "is_paged",
    "is_404",
    "is_comment_feed",
];

fn tags(_: Vec<Value>) -> Answer {
    let hook = hooks::current().unwrap_or_default();
    let object = context::get("get_queried_object_id", &[]).map_err(why)?;
    let mut told = format!("{}", object.int().unwrap_or_default());
    for tag in TAGS {
        if context::is(tag, &[]).map_err(why)? {
            told = format!("{told} {tag}");
        }
    }
    let name = hook.replace("template_", "");
    headers::header(&format!("X-Keep-{name}"), &told).map_err(why)?;
    Ok(Value::Null)
}

/// The addresses a plugin asks for before any request is read.
fn addresses() -> Result<String, SdkError> {
    let all = [
        urls::home_url("/a", None)?,
        urls::site_url("/b", None)?,
        urls::admin_url("c.php", None)?,
        urls::plugins_url("d.css")?,
        urls::includes_url("e.js", None)?,
        urls::content_url("f")?,
        urls::rest_url("g/v1")?,
        urls::wp_login_url("", false)?,
    ];
    Ok(all.join(" "))
}

fn theme_json(args: Vec<Value>) -> Answer {
    let at = json::string(&addresses().map_err(why)?);
    let own = format!(r#""settings":{{"custom":{{"keep":{at}}},"#);
    Ok(Value::Json(arg(&args, 0).replacen(
        r#""settings":{"#,
        &own,
        1,
    )))
}

/// A page's own time to live, after asking who visits.
fn cached(_: Vec<Value>) -> Answer {
    let state = state();
    if state != "keep-cache-anyone" {
        let _ = superglobals::cookie("keep_pref");
    }
    let kept = match state.as_str() {
        "keep-cache-shared" => "public, s-maxage=600, max-age=300",
        "keep-cache-none" => "no-store",
        _ => "max-age=300",
    };
    headers::header("Cache-Control", kept).map_err(why)?;
    Ok(Value::Null)
}

/// `wp_get_global_styles()` of a few paths, as JSON.
fn styles(_: Vec<Value>) -> Answer {
    let asked: [(&[&str], Option<&str>, bool); 7] = [
        (&["color"], None, false),
        (&["elements", "button"], None, false),
        (&["elements", "button"], None, true),
        (&["typography"], None, true),
        (&["spacing", "padding"], None, true),
        (&["color"], Some("core/code"), true),
        (&["elements", "button", "color", "text"], None, true),
    ];
    let mut told = Vec::new();
    for (path, block, resolved) in asked {
        let held = match resolved {
            true => site::wp_get_global_styles_resolved(path, block),
            false => site::wp_get_global_styles(path, block),
        }
        .map_err(why)?;
        told.push(match held {
            Value::Text(text) => json::string(&text),
            held => String::from(arg(&[held], 0)),
        });
    }
    Ok(Value::Text(format!("<!-- keep:[{}] -->", told.join(","))))
}

fn unfed(_: Vec<Value>) -> Answer {
    let removed = hooks::remove_core("wp_head", "feed_links_extra", 3).map_err(why)?;
    Ok(Value::Text(format!("<!-- keep:{removed} -->")))
}

/// Fonts for a theme that has none of them: the first an address, the other
/// a file of the theme.
fn fonts(_: Vec<Value>) -> Answer {
    Ok(Value::Json(r#"{"version":3,"settings":{"typography":{"fontFamilies":[{"name":"Keep","slug":"keep","fontFamily":"Keep, serif","fontFace":[{"fontFamily":"Keep","fontWeight":"400","fontStyle":"normal","src":["https://keep.test/keep.woff2"]},{"fontFamily":"Keep","fontWeight":"700","fontStyle":"normal","src":["file:./assets/keep.woff2"]}]}]}}}"#.into()))
}

/// Another text for the template of a single post, none for a page's, and
/// one of its own for an archive.
fn templates(args: Vec<Value>) -> Answer {
    let query = arg(&args, 1);
    let kind = arg(&args, 2);
    if kind != "wp_template" || !query.contains(r#""slug__in""#) {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    }
    let kept = |slug: &str, theme: &str| {
        let text = json::string(&format!(
            "<!-- wp:html --><!-- keep:{slug} {} --><!-- /wp:html --><!-- wp:post-title /-->",
            json::string(query)
                .replace('-', "_")
                .replace(['<', '>'], "")
        ));
        format!(
            r#"{{"type":"wp_template","theme":"{theme}","slug":"{slug}","id":"{theme}//{slug}","title":"Kept","content":{text},"source":"theme","status":"publish","has_theme_file":true,"is_custom":false}}"#
        )
    };
    if query.contains(r#""single""#) {
        return Ok(Value::Json(format!(
            "[{}]",
            kept("single", "twentytwentyfive")
        )));
    }
    if query.contains(r#""category""#) {
        let own = kept("category", "hyscribe-keeps");
        return Ok(Value::Json(format!("[{own}]")));
    }
    if query.contains(r#""page""#) {
        return Ok(Value::Json("[]".into()));
    }
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

/// `render_block_core/group`: a mark after the one group that asks for it.
fn group(args: Vec<Value>) -> Answer {
    let asked = arg(&args, 1).contains(r#""keepMark":true"#);
    match args.into_iter().next() {
        Some(Value::Text(html)) if asked => Ok(Value::Text(html + "<!-- keep:mark -->")),
        html => Ok(html.unwrap_or(Value::Null)),
    }
}

/// `do_blocks()` in the footer, outside any block.
fn blocks_out(_: Vec<Value>) -> Answer {
    if state() == "keep-comments-nested" {
        let html = blocks::do_blocks("<!-- wp:latest-comments /-->").map_err(why)?;
        return Ok(Value::Text(String::from_utf8_lossy(&html).into_owned()));
    }
    let text = "<!-- wp:paragraph --><p>a &amp; b</p><!-- /wp:paragraph --><!-- wp:site-title {\"level\":0} /--><!-- wp:group {\"layout\":{\"type\":\"constrained\"}} --><div class=\"wp-block-group\"><!-- wp:post-title /--><!-- wp:shortcode -->[no]<!-- /wp:shortcode --></div><!-- /wp:group -->";
    let html = blocks::do_blocks(text).map_err(why)?;
    let html = String::from_utf8_lossy(&html).replace('\n', " ");
    Ok(Value::Text(format!("<!-- keep:{html} -->")))
}

fn second() -> bool {
    matches!(options::get("keeps_second"), Ok(Some(_)))
}

fn said(who: &str, args: &[Value]) -> Answer {
    Ok(Value::Text(format!("[{who} {}]", esc_html(arg(args, 0)))))
}

fn slot(args: Vec<Value>) -> Answer {
    said(if second() { "other" } else { "own first" }, &args)
}

fn slot_last(args: Vec<Value>) -> Answer {
    said(if second() { "other last" } else { "own last" }, &args)
}

fn footer(_: Vec<Value>) -> Answer {
    let heard = hooks::print::<Keeps>("keep_slot", &["a&b".into()]);
    let unheard = hooks::print::<Keeps>("keep_slot_unheard", &["a".into()]);
    Ok(Value::Text(format!("<!-- keep:{heard}:{unheard} -->")))
}

fn trap(_: Vec<Value>) -> Answer {
    core::arch::wasm32::unreachable()
}

fn echo(args: Vec<Value>) -> Answer {
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

impl Plugin for Keeps {
    fn init() -> Result<(), String> {
        start(&state()).map_err(why)
    }

    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn deactivate() -> Result<(), String> {
        Ok(())
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Cb::invoke(callback, args)
    }
}

fn start(state: &str) -> Result<(), SdkError> {
    if second() {
        if state.starts_with("keep-fire") {
            hooks::on_action("keep_slot", Cb::Slot, 10, 1)?;
            hooks::on_action("keep_slot", Cb::SlotLast, 30, 1)?;
            // A filter's answer is not printed.
            hooks::on_filter("keep_slot_unheard", Cb::Echo, 10, 1)?;
        }
        return Ok(());
    }
    if state.starts_with("keep-comments") {
        let limits = match state {
            "keep-comments-trap" => Cb::Trap,
            _ => Cb::Comments,
        };
        for hook in ["comments_clauses", "comment_feed_where"] {
            hooks::on_filter(hook, limits, 10, 2)?;
        }
    }
    if state.starts_with("keep-cache") {
        hooks::on_action("template_redirect", Cb::Cached, 10, 0)?;
    }
    if state.starts_with("keep-args") {
        for name in TYPES.into_iter().chain(["post_tag"]) {
            hooks::on_filter(&format!("rest_{name}_query"), Cb::Told, 10, 2)?;
        }
    }
    match state {
        "keep-notin" | "keep-parent" | "keep-in" | "keep-tax" | "keep-meta" | "keep-size"
        | "keep-order" | "keep-unserved" | "keep-ungranted" | "keep-nothing" | "keep-timeout"
        | "keep-fail" | "keep-query-error" | "keep-rest-error" => {
            if state == "keep-fail" {
                hooks::on_filter("rest_wp_navigation_query", Cb::Asked, 10, 2)?;
            }
            for name in TYPES {
                hooks::on_filter(&format!("rest_{name}_query"), Cb::Asked, 10, 2)?;
            }
        }
        "keep-asked" | "keep-strip" | "keep-status" | "keep-fresh" | "keep-error" => {
            for name in TYPES {
                hooks::on_filter(&format!("rest_prepare_{name}"), Cb::Prepared, 10, 3)?;
            }
        }
        "keep-trap" => {
            for name in TYPES {
                hooks::on_filter(&format!("rest_{name}_query"), Cb::Trap, 10, 2)?;
            }
        }
        "keep-trap-prepare" => {
            for name in TYPES {
                hooks::on_filter(&format!("rest_prepare_{name}"), Cb::Trap, 10, 3)?;
            }
        }
        "keep-same" => {
            for name in TYPES {
                hooks::on_filter(&format!("rest_{name}_query"), Cb::Echo, 10, 2)?;
                hooks::on_filter(&format!("rest_prepare_{name}"), Cb::Echo, 10, 3)?;
            }
        }
        "keep-redirect" => {
            hooks::on_action("wp", Cb::Tags, 10, 0)?;
            hooks::on_action("template_redirect", Cb::Tags, 1, 0)?;
        }
        "keep-address" => {
            let description = json::string(&addresses()?);
            let args = format!(
                r#"{{"label":"Items","public":true,"show_in_rest":true,"description":{description}}}"#
            );
            content::register_post_type("keep_item", &args)?;
            hooks::on_filter("wp_theme_json_data_theme", Cb::ThemeJson, 10, 1)?;
        }
        "keep-bar" => {
            let item = ("keep-item", "");
            admin::add_admin_bar_node(item, ("Closed", "/k/"), "read", ("both", 50))?;
            admin::set_admin_bar_node_class("keep-item", "keep-open")?;
        }
        "keep-styles" => hooks::on_action("wp_footer", Cb::Styles, 10, 0)?,
        "keep-unfed" => hooks::on_action("wp_head", Cb::Unfed, 1, 0)?,
        "keep-fonts" => hooks::on_filter("wp_theme_json_data_theme", Cb::Fonts, 10, 1)?,
        "keep-templates" => hooks::on_filter("get_block_templates", Cb::Templates, 10, 3)?,
        "keep-blocks" | "keep-comments-nested" => hooks::on_action("wp_footer", Cb::Blocks, 10, 0)?,
        "keep-group" => hooks::on_filter("render_block_core/group", Cb::Group, 10, 2)?,
        "keep-fire" => {
            hooks::on_action("keep_slot", Cb::Slot, 5, 1)?;
            hooks::on_action("keep_slot", Cb::SlotLast, 20, 1)?;
            hooks::on_action("wp_footer", Cb::Footer, 10, 0)?;
        }
        _ => {}
    }
    Ok(())
}

hyscribe_sdk::plugin!(Keeps);
