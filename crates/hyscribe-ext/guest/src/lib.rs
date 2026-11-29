// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The test extension (ADR 0022): drives every call of SDK 0.1 for the
//! host's tests, each round answering what the host said as text, and
//! misbehaves on purpose (a trap, an endless loop, a memory grab, a stack
//! overflow, an answer that does not decode). Built on `hyscribe-sdk`,
//! without `std`, so the component imports only the SDK's interfaces.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Debug;
use core::hint::black_box;
use core::sync::atomic::{AtomicU32, Ordering};

use hyscribe_sdk::assets::{self, Asset, AssetKind};
use hyscribe_sdk::bindings::hyscribe::sdk::hooks as raw_hooks;
use hyscribe_sdk::bindings::hyscribe::sdk::query as raw_query;
use hyscribe_sdk::bindings::hyscribe::sdk::types::ValueKind;
use hyscribe_sdk::mail::{self, Message};
use hyscribe_sdk::query::{self, Query};
use hyscribe_sdk::{
    ObjectKind, Plugin, SdkError, Value, admin, auth, blocks, content, cron, hooks, http, i18n,
    json, meta, options, rest, rewrite, roles, shortcodes, transients,
};

hyscribe_sdk::callbacks! {
    enum Cb {
        Content => content_filter,
        Trap => trap,
        Spin => spin,
        Grow => grow,
        Late => late,
        OrderB => order_b,
        OrderA => order_a,
        Options => options_round,
        Cron => cron_round,
        Echo => echo,
        Meta => meta_round,
        Query => query_round,
        Mail => mail_round,
        Auth => auth_round,
        Assets => assets_round,
        Fire => fire_round,
        LinkOne => link_one,
        LinkTwo => link_two,
        Remove => remove_round,
        Shortcode => shortcode,
        Route => route,
        Permission => open,
        Render => render,
        Current => current,
        Seen => seen,
        BadJson => bad_json,
        Refuse => refuse,
        Deep => deep,
        Count => count,
        Nest => nest,
        BodyClass => body_class,
        Footer => footer,
        Transients => transients_round,
        Roles => roles_round,
        Http => http_round,
        Slow => slow,
        TopPage => top_page,
        SubPage => sub_page,
        SettingsPage => settings_page,
        Section => section,
        Field => field,
        Sanitize => sanitize,
        More => more,
        AdminPage => admin_page,
        Answers => answers,
        Editor => editor,
        Closed => closed,
        Denied => denied,
        Fail => fail,
        Upper => upper,
        Valid => valid,
        Made => made,
        SitemapsOff => sitemaps_off,
        ParseRequest => parse_request,
        Front => front,
        LateFront => late_front,
        RewriteRound => rewrite_round,
    }
}

struct Guest;

type Answer = Result<Value, String>;

fn text(s: String) -> Answer {
    Ok(Value::Text(s))
}

fn first(args: &[Value]) -> String {
    args.first()
        .and_then(Value::text)
        .unwrap_or_default()
        .to_string()
}

fn content_filter(args: Vec<Value>) -> Answer {
    match args.first() {
        Some(Value::Text(content)) => text(format!("{content}<!-- ext -->")),
        _ => Err("no such callback, or not its argument".into()),
    }
}

fn trap(_: Vec<Value>) -> Answer {
    core::arch::wasm32::unreachable()
}

fn spin(_: Vec<Value>) -> Answer {
    let mut n = 0u64;
    loop {
        n = black_box(n.wrapping_add(1));
    }
}

fn grow(args: Vec<Value>) -> Answer {
    let mib = args.first().and_then(Value::int).unwrap_or_default();
    let len = black_box(vec![1u8; (mib as usize) << 20]).len();
    Ok(Value::Int(len as i64))
}

fn order_b(args: Vec<Value>) -> Answer {
    text(first(&args) + "b")
}

fn order_a(args: Vec<Value>) -> Answer {
    text(first(&args) + "a")
}

fn echo(args: Vec<Value>) -> Answer {
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

/// An answer in place of any value: on the REST hooks around the checks,
/// which the host does not let it change.
fn answers(_: Vec<Value>) -> Answer {
    text("answered by the extension".into())
}

fn count(args: Vec<Value>) -> Answer {
    Ok(Value::Int(args.len() as i64))
}

fn link_one(args: Vec<Value>) -> Answer {
    text(first(&args) + &i18n::translate("1"))
}

fn link_two(args: Vec<Value>) -> Answer {
    text(first(&args) + &i18n::translate("2"))
}

fn seen(args: Vec<Value>) -> Answer {
    i18n::translate("seen");
    text(format!("seen:{}", first(&args)))
}

/// Fires `ext_chain` from inside a chain: run as another extension's step,
/// the extension that fired the outer chain is running and is skipped.
fn nest(args: Vec<Value>) -> Answer {
    Ok(hooks::filter::<Guest>(
        "ext_chain",
        Value::Text(first(&args)),
        &[],
    ))
}

/// The page hooks' calls in this instance: a fresh instance per request
/// starts again at one, whatever other requests ran.
static CALLS: AtomicU32 = AtomicU32::new(0);

/// What the option `ext_hooks` holds: whether the page hooks change the
/// page, and `trap` or `refuse` to misbehave, activation included.
fn switched() -> Option<String> {
    match options::get("ext_hooks") {
        Ok(Some(Value::Text(on))) => Some(on),
        _ => None,
    }
}

/// `body_class`: two classes added to the list, which crosses as JSON.
fn body_class(args: Vec<Value>) -> Answer {
    let classes = args.into_iter().next().unwrap_or(Value::Null);
    match (switched().as_deref(), classes) {
        (Some("trap"), _) => trap(Vec::new()),
        (Some(_), Value::Json(list)) => {
            let calls = CALLS.fetch_add(1, Ordering::Relaxed) + 1;
            let open = list.strip_suffix(']').unwrap_or("[");
            let comma = if open.ends_with('[') { "" } else { "," };
            Ok(Value::Json(format!(
                "{open}{comma}\"ext-body\",\"ext-n{calls}\"]"
            )))
        }
        (_, classes) => Ok(classes),
    }
}

/// `admin_footer_text`: a span added to the text.
fn footer(args: Vec<Value>) -> Answer {
    let footer = args.into_iter().next().unwrap_or(Value::Null);
    match (switched().as_deref(), footer) {
        (Some("trap"), _) => trap(Vec::new()),
        (Some(_), Value::Text(footer)) => {
            let calls = CALLS.fetch_add(1, Ordering::Relaxed) + 1;
            text(format!(
                "{footer}<span id=\"ext-footer\">ext-n{calls}</span>"
            ))
        }
        (_, footer) => Ok(footer),
    }
}

fn bad_json(_: Vec<Value>) -> Answer {
    Ok(Value::Json("{".into()))
}

fn refuse(_: Vec<Value>) -> Answer {
    Err("guest says no".into())
}

fn recurse(n: u64) -> u64 {
    if n == 0 {
        0
    } else {
        black_box(recurse(black_box(n - 1))) + 1
    }
}

fn deep(_: Vec<Value>) -> Answer {
    Ok(Value::Int(recurse(black_box(u64::MAX)) as i64))
}

fn current(_: Vec<Value>) -> Answer {
    text(format!(
        "{:?} {}",
        hooks::current(),
        hooks::did_action("ext_action")
    ))
}

fn shortcode(args: Vec<Value>) -> Answer {
    text(format!("[{args:?}]"))
}

fn route(args: Vec<Value>) -> Answer {
    match args.first() {
        Some(Value::Json(request)) => Ok(Value::Json(format!("{{\"got\":{request}}}"))),
        _ => Err("a request is JSON".into()),
    }
}

/// `__return_true`, the permission callback of a public route.
fn open(_: Vec<Value>) -> Answer {
    Ok(Value::Bool(true))
}

fn editor(_: Vec<Value>) -> Answer {
    Ok(Value::Bool(auth::can("edit_posts", &[])))
}

fn closed(_: Vec<Value>) -> Answer {
    Ok(Value::Bool(false))
}

fn denied(_: Vec<Value>) -> Answer {
    Ok(rest::error("ext_denied", "Not for you.", 403))
}

fn fail(_: Vec<Value>) -> Answer {
    Ok(rest::error("ext_failed", "It failed.", 409))
}

/// A `sanitize_callback`: `strtoupper()`.
fn upper(args: Vec<Value>) -> Answer {
    text(first(&args).to_ascii_uppercase())
}

/// A `validate_callback`: `ok` is valid, `no` is not, anything else an error.
fn valid(args: Vec<Value>) -> Answer {
    Ok(match first(&args).as_str() {
        "ok" => Value::Bool(true),
        "no" => Value::Bool(false),
        _ => rest::error("ext_code", "The code is not ok.", 400),
    })
}

/// The parameter `name` of a request, a string without escapes, as the
/// test's are: the extension reads the host's JSON without a parser.
fn param(request: &str, name: &str) -> String {
    let params = request.split_once("\"params\":").map_or("", |(_, rest)| rest);
    let key = format!("\"{name}\":\"");
    let value = params.split_once(key.as_str()).map_or("", |(_, rest)| rest);
    value.split('"').next().unwrap_or_default().to_string()
}

/// Saves `ext` through the options API and answers it as saved, with a
/// status and headers of its own.
fn made(args: Vec<Value>) -> Answer {
    let request = match args.first() {
        Some(Value::Json(request)) => request.clone(),
        _ => String::new(),
    };
    options::set("ext", &Value::Text(param(&request, "value")), None).map_err(why)?;
    let saved = match options::get("ext").map_err(why)? {
        Some(Value::Text(saved)) => saved,
        _ => String::new(),
    };
    let data = json::object(&[("saved", &json::string(&saved))]);
    let headers = [("Location", "http://example.test/made"), ("X-WP-Total", "2")];
    Ok(rest::response(201, &headers, &data))
}

fn render(args: Vec<Value>) -> Answer {
    text(format!("<div>{args:?}</div>"))
}

/// `wp_sitemaps_enabled`: core's sitemaps off, as Yoast SEO turns them off.
fn sitemaps_off(_: Vec<Value>) -> Answer {
    Ok(Value::Bool(false))
}

/// A query var as `get_query_var()` gives it: `''` when not set.
fn var(name: &str) -> String {
    rewrite::query_var(name).unwrap_or_default()
}

/// PHP's truth of a query var's string.
fn truthy(value: &str) -> bool {
    !value.is_empty() && value != "0"
}

/// `parse_request`: `ext_early` answered as text before the query; for
/// `round`, what `set-404` answers there.
fn parse_request(_: Vec<Value>) -> Answer {
    let Some(early) = rewrite::query_var("ext_early") else {
        return Ok(Value::Null);
    };
    let body = match early.as_str() {
        "round" => format!("{:?}", rewrite::set_404()),
        _ => format!("early {early}"),
    };
    let plain = [("Content-Type", "text/plain; charset=UTF-8")];
    rewrite::respond(200, &plain, body.as_bytes()).map_err(why)?;
    Ok(Value::Null)
}

/// `(int)` of a query var's leading digits.
fn int(value: &str) -> u64 {
    let digits = value.bytes().take_while(u8::is_ascii_digit);
    digits.fold(0, |n, d| n.saturating_mul(10).saturating_add(u64::from(d - b'0')))
}

/// `template_redirect` at 1, before `redirect_canonical()`: the stylesheet,
/// a map of `ext_n` entries, a 301 for page 1, a 410, a redirect off the
/// site, core's rule's stand-in, the checks of a `round`, and the 404 page
/// for any other map.
fn front(_: Vec<Value>) -> Answer {
    if truthy(&var("ext_style")) {
        let headers = [
            ("X-Robots-Tag", "noindex, follow"),
            ("Content-Type", "text/css; charset=UTF-8"),
            ("Pragma", "public"),
            ("Cache-Control", "max-age=2592000"),
        ];
        rewrite::respond(200, &headers, b"body{color:#000}\n").map_err(why)?;
        return Ok(Value::Null);
    }
    let (map, n) = (var("ext_map"), var("ext_n"));
    let answered = match map.as_str() {
        "" => return Ok(Value::Null),
        _ if n == "1" => rewrite::redirect(&format!("/ext-{map}.xml"), 301, "HyScribe Test"),
        "list" => {
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><list n=\"{}\"/>\n",
                int(&n)
            );
            let headers = [
                ("X-Robots-Tag", "noindex, follow"),
                ("Content-Type", "text/xml; charset=UTF-8"),
            ];
            rewrite::respond(200, &headers, xml.as_bytes())
        }
        "gone" => rewrite::respond(410, &[], b""),
        "away" => rewrite::redirect("http://example.test/away", 302, "WordPress"),
        "core" => rewrite::respond(200, &[], b"core"),
        "round" => return front_round(),
        _ => rewrite::set_404(),
    };
    answered.map_err(why)?;
    Ok(Value::Null)
}

/// What the host refuses on `template_redirect`, answered as text, and
/// what a second answer gets, kept in the option `ext`.
fn front_round() -> Answer {
    let long = "x".repeat(1024);
    let refused = rounds(&[
        &rewrite::set_404(),
        &rewrite::set_404(),
        &rewrite::respond(302, &[], b""),
        &rewrite::respond(200, &[("X-Long", long.as_str())], b""),
        &rewrite::redirect("/x", 200, "by"),
        &rewrite::query_var("ext_map"),
        &rewrite::query_var("ext_none"),
    ])?;
    let Value::Text(refused) = refused else {
        return Err("no round".into());
    };
    rewrite::respond(200, &[], refused.as_bytes()).map_err(why)?;
    let again = format!("{:?}", rewrite::redirect("/x", 301, "by"));
    options::set("ext", &Value::Text(again), None).map_err(why)?;
    Ok(Value::Null)
}

/// `template_redirect` at 20, after `redirect_canonical()`: `ext_late`.
fn late_front(_: Vec<Value>) -> Answer {
    if truthy(&var("ext_late")) {
        let plain = [("Content-Type", "text/plain; charset=UTF-8")];
        rewrite::respond(200, &plain, b"late").map_err(why)?;
    }
    Ok(Value::Null)
}

/// What the host refuses off the front end's hooks, and once `init` is over.
fn rewrite_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &rewrite::add_rule("x$", "index.php?x=1", true),
        &rewrite::add_query_var("x"),
        &rewrite::respond(200, &[], b""),
        &rewrite::redirect("/x", 301, "by"),
        &rewrite::set_404(),
    ])
}

/// The front end URLs the plugin it stands in for answers: its rules,
/// core's own coming first, and its query vars.
fn front_routes() -> Result<(), SdkError> {
    let rules = [
        ("ext-([a-z]+?)([0-9]+)?\\.xml$", "index.php?ext_map=$matches[1]&ext_n=$matches[2]", true),
        ("ext\\.css$", "index.php?ext_style=1", true),
        ("ext-late/?$", "index.php?ext_late=1", true),
        ("ext-early$", "index.php?ext_early=1", true),
        ("wp-sitemap\\.xml$", "index.php?ext_map=core", true),
        ("([^/]+)-ext$", "index.php?ext_map=$matches[1]", false),
    ];
    for (regex, query, top) in rules {
        rewrite::add_rule(regex, query, top)?;
    }
    for name in ["ext_map", "ext_n", "ext_style", "ext_late", "ext_early"] {
        rewrite::add_query_var(name)?;
    }
    Ok(())
}

fn rounds(steps: &[&dyn Debug]) -> Answer {
    let all: Vec<String> = steps.iter().map(|step| format!("{step:?}")).collect();
    text(all.join(" "))
}

/// The top level admin page, which prints its own markup only.
fn top_page(_: Vec<Value>) -> Answer {
    text("<div class=\"wrap\"><h1>HyScribe Test</h1><p id=\"ext-top\">ext-top</p></div>".into())
}

/// Its submenu page.
fn sub_page(_: Vec<Value>) -> Answer {
    text("<div class=\"wrap\"><h1>HyScribe Test Tools</h1><p id=\"ext-sub\">ext-sub</p></div>".into())
}

/// The settings page under Settings: a form of the settings API, as the
/// PHP plugin prints it.
fn settings_page(_: Vec<Value>) -> Answer {
    let fields = admin::settings_fields("hyscribe_test").map_err(why)?;
    let sections = admin::do_settings_sections::<Guest>("hyscribe-test");
    let mut page = String::from(
        "<div class=\"wrap\"><h1>HyScribe Test Settings</h1><form action=\"options.php\" method=\"post\">",
    );
    page.push_str(&String::from_utf8_lossy(&fields));
    page.push_str(&String::from_utf8_lossy(&sections));
    page.push_str(admin::SUBMIT_BUTTON);
    page.push_str("</form></div>");
    text(page)
}

/// The settings section's introduction.
fn section(_: Vec<Value>) -> Answer {
    text("<p id=\"ext-section\">ext-section</p>".into())
}

/// The field of `ext_title`: its value, which its sanitize callback keeps
/// to letters, digits and spaces, so it needs no escaping.
fn field(_: Vec<Value>) -> Answer {
    let value = match options::get("ext_title") {
        Ok(Some(Value::Text(value))) => value,
        _ => String::new(),
    };
    text(format!(
        "<input name=\"ext_title\" type=\"text\" id=\"ext_title\" value=\"{value}\" class=\"regular-text\" />"
    ))
}

/// A field without a label.
fn more(_: Vec<Value>) -> Answer {
    text("<span id=\"ext-more\">ext-more</span>".into())
}

/// The administrators' top level page: the settings group of another is
/// refused it.
fn admin_page(_: Vec<Value>) -> Answer {
    let refused = admin::settings_fields("ext_other").is_err();
    text(format!("<div class=\"wrap\"><h1>HyScribe Test Admin</h1><p id=\"ext-admin\">{refused}</p></div>"))
}

/// `ext_title`'s sanitize callback: letters, digits and spaces only.
fn sanitize(args: Vec<Value>) -> Answer {
    let given = first(&args);
    let kept = given.chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ');
    text(kept.collect())
}

/// Every registration, after `init`: each refused.
fn late(_: Vec<Value>) -> Answer {
    rounds(&[
        &hooks::on_filter("the_content", Cb::Content, 10, 1),
        &content::register_post_type("ext_item", "{}"),
        &content::register_taxonomy("ext_kind", &["ext_item".into()], "{}"),
        &meta::register(ObjectKind::Post, "ext_item", "_ext", "{}"),
        &rest::route("ext/v1", "/late", &["GET"], Cb::Route, Cb::Permission, "{}"),
        &shortcodes::register("ext", Cb::Shortcode),
        &blocks::register("blocks/late", None),
        &admin::add_menu_page("T", "T", "read", "ext-late", Cb::TopPage, "", None),
        &admin::register_setting("hyscribe_test", "ext_title", "{}", None),
        &admin::add_settings_section("x", "X", None, "ext"),
        &admin::add_settings_field("x", "X", Cb::Field, "ext", "x", "{}"),
    ])
}

fn options_round(_: Vec<Value>) -> Answer {
    let one = Value::Int(1);
    rounds(&[
        &options::add("ext", &one, None),
        &options::add("ext", &one, Some(true)),
        &options::set("ext", &one, None),
        &options::set("ext", &Value::Int(2), Some(false)),
        &options::get("ext"),
        &options::delete("ext"),
        &options::delete("ext"),
        &options::get("ext"),
        &options::get("siteurl"),
        &options::set("siteurl", &one, None),
        &options::add("siteurl", &one, None),
        &options::delete("siteurl"),
        &options::get("ext_fail"),
        &options::set("ext_fail", &one, None),
        &options::add("ext_fail", &one, None),
        &options::delete("ext_fail"),
        &options::set("ext", &Value::Json("{".into()), None),
        &options::get("ext_bytes"),
        &options::set("ext", &Value::Json("[1,{\"a\":1.5}]".into()), None),
        &options::get("ext"),
    ])
}

fn meta_round(_: Vec<Value>) -> Answer {
    let post = ObjectKind::Post;
    let bad = Value::Json("{".into());
    rounds(&[
        &meta::add(post, 1, "_ext", &"a".into(), false),
        &meta::add(post, 1, "_ext", &"b".into(), true),
        &meta::get(post, 1, "_ext"),
        &meta::update(post, 1, "_ext", &"c".into(), Some(&"a".into())),
        &meta::update(post, 1, "_ext_title", &"t".into(), None),
        &meta::get(ObjectKind::User, 1, "_ext_title"),
        &meta::delete(post, 1, "_ext", Some(&"x".into())),
        &meta::delete(post, 1, "_ext", None),
        &meta::get(post, 1, "_ext"),
        &meta::get(ObjectKind::Term, 1, "_wp_secret"),
        &meta::add(ObjectKind::Comment, 1, "_wp_secret", &"a".into(), false),
        &meta::update(post, 1, "_wp_secret", &"a".into(), None),
        &meta::delete(post, 1, "_wp_secret", None),
        &meta::get(post, 1, "_ext_fail"),
        &meta::add(post, 1, "_ext_fail", &"a".into(), false),
        &meta::update(post, 1, "_ext_fail", &"a".into(), None),
        &meta::delete(post, 1, "_ext_fail", None),
        &meta::add(post, 1, "_ext", &bad, false),
        &meta::update(post, 1, "_ext", &bad, None),
        &meta::update(post, 1, "_ext", &"a".into(), Some(&bad)),
        &meta::delete(post, 1, "_ext", Some(&bad)),
        &meta::get(post, 2, "_ext_bytes"),
    ])
}

/// A name of `len` characters starting with `prefix`.
fn long(prefix: &str, len: usize) -> String {
    let mut name = String::from(prefix);
    name.extend(core::iter::repeat_n('x', len - prefix.len()));
    name
}

fn transients_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &transients::set("ext_cache", &"a".into(), 60),
        &transients::get("ext_cache"),
        &transients::set_site("ext_site", &"s".into(), 0),
        &transients::get_site("ext_site"),
        &transients::get_site("ext_cache"),
        &transients::set("ext_site", &"x".into(), 0),
        &transients::delete("ext_tmp_1"),
        &transients::delete("ext_cache"),
        &transients::get("ext_cache"),
        &transients::delete(&long("ext_tmp_", 172)),
        &transients::delete(&long("ext_tmp_", 173)),
        &transients::delete_site(&long("ext_site", 167)),
        &transients::delete_site(&long("ext_site", 168)),
        &transients::get("ext_tmp_fail"),
        &transients::set("ext_tmp_fail", &"a".into(), 0),
        &transients::delete_site("ext_site_fail"),
        &transients::set("ext_cache", &Value::Json("{".into()), 0),
        &transients::get("ext_tmp_bytes"),
    ])
}

fn http_round(_: Vec<Value>) -> Answer {
    let get = |url: &str| http::send("GET", url, &[], &[], 5);
    let with =
        |name: &str, value: &str| http::send("GET", "https://api.test/", &[(name, value)], &[], 5);
    rounds(&[
        &http::send(
            "POST",
            "https://api.test/verify",
            &[("X-Key", "k")],
            b"a=b",
            5,
        ),
        &get("https://API.test/"),
        &http::send("HEAD", "http://api.test/", &[], &[], 5),
        &http::send("OPTIONS", "http://api.test/", &[], &[], 5),
        &get("https://other.test/"),
        &get("ftp://api.test/"),
        &get("https:///x"),
        &get("//api.test/x"),
        &http::send("TRACE", "https://api.test/", &[], &[], 5),
        &with("Host", "x"),
        &with("X-A", "a\r\nX-B: b"),
        &with("", "x"),
        &with("a b", "x"),
        &get("https://api.test/fail"),
    ])
}

/// Three host calls of 40 ms each, past its budget were they the call's.
fn slow(_: Vec<Value>) -> Answer {
    let sent = (0..3).filter(|_| http::send("GET", "https://api.test/slow", &[], &[], 5).is_ok());
    Ok(Value::Int(sent.count() as i64))
}

fn roles_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &roles::add(
            "ext_manager",
            "Ext Manager",
            &[("read", true), ("ext_cap", true)],
        ),
        &roles::add("ext_manager", "Again", &[]),
        &roles::get("ext_manager"),
        &roles::add("ext_other", "Other", &[]),
        &roles::add("ext_manager", "Ext Manager", &[("manage_options", true)]),
        &roles::add_cap("administrator", "ext_cap", false),
        &roles::get("administrator"),
        &roles::add_cap("administrator", "manage_options", false),
        &roles::remove_cap("administrator", "ext_cap"),
        &roles::get("administrator"),
        &roles::remove_cap("nobody", "read"),
        &roles::get("nobody"),
        &roles::remove("ext_manager"),
        &roles::remove("administrator"),
        &roles::get("ext_fail"),
        &roles::add("ext_fail", "fail", &[]),
        &roles::remove("ext_fail"),
        &roles::add_cap("ext_fail", "read", true),
    ])
}

fn ids(found: Result<query::Found, SdkError>) -> Result<(Vec<u64>, u64, u32), SdkError> {
    found.map(|found| {
        (
            found.posts.iter().map(|post| post.id).collect(),
            found.total,
            found.max_pages,
        )
    })
}

fn query_round(_: Vec<Value>) -> Answer {
    let typed = |json: &str| ids(Query::new().var("post_type", json).posts());
    let post =
        |id| query::get_post(id).map(|post| post.map(|post| (post.id, post.post_type, post.title)));
    rounds(&[
        &ids(Query::new().posts()),
        &typed("\"ext_item\""),
        &typed("[\"post\",\"ext_item\"]"),
        &typed("\"secret\""),
        &typed("\"any\""),
        &typed("[\"post\",\"any\"]"),
        &typed("5"),
        &ids(Query::new().var("fail", "1").posts()),
        &ids(raw_query::posts("5")),
        &ids(raw_query::posts("{")),
        &post(1),
        &post(3),
        &post(9),
        &post(99),
    ])
}

fn cron_round(_: Vec<Value>) -> Answer {
    let one = [Value::Int(1)];
    let bad = [Value::Json("{".into())];
    rounds(&[
        &cron::schedule(100, None, "ext_event", &one),
        &cron::schedule(50, Some("hourly"), "ext_event", &one),
        &cron::schedule(70, None, "ext_event", &[]),
        &cron::next("ext_event", &one),
        &cron::next("ext_event", &[]),
        &cron::unschedule("ext_event", &one),
        &cron::next("ext_event", &one),
        &cron::next("ext_event", &[]),
        &cron::schedule(1, None, "wp_version_check", &one),
        &cron::unschedule("wp_version_check", &[]),
        &cron::next("wp_version_check", &[]),
        &cron::schedule(1, Some("fail"), "ext_event", &[]),
        &cron::unschedule("ext_event", &["fail".into()]),
        &cron::schedule(1, None, "ext_event", &bad),
        &cron::unschedule("ext_event", &bad),
        &cron::next("ext_event", &bad),
    ])
}

fn message(subject: &str, attachments: &[&str]) -> Message {
    Message {
        to: vec!["a@example.com".into()],
        subject: subject.into(),
        body: "Hi".into(),
        headers: vec!["Reply-To: b@example.com".into()],
        attachments: attachments.iter().map(|path| String::from(*path)).collect(),
    }
}

fn mail_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &mail::send(&message("Hello", &["uploads/ext/a.pdf"])),
        &mail::send(&message("Hello", &["uploads/other/a.pdf"])),
        &mail::send(&message("fail", &[])),
    ])
}

fn auth_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &auth::current_user(),
        &auth::can("edit_posts", &[]),
        &auth::can("manage_options", &[]),
        &auth::can("edit_post", &[Value::Json("{".into())]),
        &auth::create_nonce("ext"),
        &auth::verify_nonce("nonce-ext", "ext"),
        &auth::verify_nonce("bad", "ext"),
        &i18n::translate("Hello"),
        &i18n::translate_with_context("Post", "noun"),
        &i18n::plural("item", "items", 2),
        &i18n::plural_with_context("item", "items", 1, "ctx"),
    ])
}

fn asset(handle: &str, src: &str) -> Asset {
    Asset {
        kind: AssetKind::Script,
        handle: handle.into(),
        src: src.into(),
        deps: vec!["jquery".into()],
        version: Some("1.0".into()),
        placement: "true".into(),
    }
}

fn assets_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &assets::register(&asset("ext-app", "js/app.js")),
        &assets::register(&Asset {
            kind: AssetKind::Style,
            version: None,
            ..asset("ext-inline", "")
        }),
        &assets::register(&asset("", "js/app.js")),
        &assets::register(&asset("ext-up", "../wp-config.php")),
        &assets::register(&asset("fail", "js/app.js")),
        &assets::enqueue(AssetKind::Script, "ext-app"),
        &assets::enqueue(AssetKind::Style, "fail"),
        &assets::add_inline(AssetKind::Script, "ext-app", "var x = 1;", true),
        &assets::add_inline(AssetKind::Style, "fail", "", false),
    ])
}

/// `apply_filters()` and `do_action()` fired by the extension itself.
fn fire_round(_: Vec<Value>) -> Answer {
    let chained = hooks::filter::<Guest>("ext_chain", "x".into(), &[]);
    hooks::fire::<Guest>("ext_action", &["fired".into(), Value::Int(2)]);
    let stepped = hooks::filter::<Guest>("ext_action", "v".into(), &[]);
    let sensitive = hooks::filter::<Guest>("user_has_cap", "v".into(), &[]);
    let granted = hooks::filter::<Guest>("map_meta_cap", "m".into(), &[]);
    let none = hooks::filter::<Guest>("ext_nothing", "n".into(), &[]);
    let nested = hooks::filter::<Guest>("ext_nest", "z".into(), &[]);
    let stale = raw_hooks::run_step(u64::MAX, 0, &[]);
    let steps = raw_hooks::chain("ext_chain").map(|(token, links)| {
        let bad = (ValueKind::Json, 0, 0.0, String::from("{"));
        (
            links.len(),
            raw_hooks::run_step(token, 99, &[]),
            raw_hooks::run_step(token, 0, &[bad]),
        )
    });
    rounds(&[
        &chained,
        &stepped,
        &sensitive,
        &granted,
        &none,
        &nested,
        &hooks::current(),
        &stale,
        &steps,
    ])
}

/// Removing its own callbacks and shortcodes for the request.
fn remove_round(_: Vec<Value>) -> Answer {
    let removed = [
        hooks::remove("ext_chain", Cb::LinkOne, 10),
        hooks::remove("ext_chain", Cb::LinkOne, 10),
        hooks::remove("ext_chain", Cb::LinkOne, 99),
        shortcodes::remove("ext"),
        shortcodes::remove("ext"),
        shortcodes::remove("gallery"),
    ];
    let chained = hooks::filter::<Guest>("ext_chain", "x".into(), &[]);
    rounds(&[&removed, &chained])
}

/// What `init` is answered, beside its registrations.
fn in_init() -> String {
    let chained = hooks::filter::<Guest>("ext_chain", "x".into(), &[]);
    let removable = [
        hooks::on_filter("ext_gone", Cb::Echo, 10, 1).is_ok(),
        hooks::remove("ext_gone", Cb::Echo, 10),
        hooks::remove("ext_gone", Cb::Echo, 10),
        shortcodes::register("ext_gone", Cb::Shortcode).is_ok(),
        shortcodes::remove("ext_gone"),
        shortcodes::remove("ext_gone"),
    ];
    let one = Value::Int(1);
    let post = ObjectKind::Post;
    let long_type = "ext_item_named_too_long";
    let long_taxonomy = "ext_kind_named_far_too_long_for_wp";
    let page = |slug, parent| {
        admin::add_submenu_page(parent, "T", "T", "read", slug, Cb::TopPage, None)
    };
    let steps: [&dyn Debug; 72] = [
        &options::get("ext"),
        &transients::get("ext_cache"),
        &transients::set("ext_cache", &one, 0),
        &transients::delete("ext_cache"),
        &roles::get("ext_manager"),
        &roles::add("ext_manager", "Ext Manager", &[]),
        &roles::remove("ext_manager"),
        &roles::add_cap("ext_manager", "read", true),
        &http::send("GET", "https://api.test/", &[], &[], 5),
        &options::set("ext", &one, None),
        &options::add("ext", &one, None),
        &options::delete("ext"),
        &meta::get(post, 1, "_ext"),
        &meta::add(post, 1, "_ext", &one, false),
        &meta::update(post, 1, "_ext", &one, None),
        &meta::delete(post, 1, "_ext", None),
        &ids(Query::new().posts()),
        &assets::register(&asset("ext-init", "")),
        &cron::schedule(1, None, "ext_event", &[]),
        &cron::unschedule("ext_event", &[]),
        &mail::send(&message("Hello", &[])),
        &raw_hooks::run_step(1, 0, &[]),
        &content::register_post_type(long_type, "{}"),
        &content::register_taxonomy(long_taxonomy, &[], "{}"),
        &assets::add_inline(AssetKind::Script, "x", "", false),
        &options::get("siteurl"),
        &query::get_post(1),
        &auth::current_user(),
        &auth::can("read", &[]),
        &auth::create_nonce("x"),
        &auth::verify_nonce("x", "x"),
        &i18n::translate("x"),
        &i18n::plural("one", "many", 1),
        &i18n::plural("one", "many", 2),
        &hooks::current(),
        &hooks::did_action("x"),
        &cron::next("ext_event", &[]),
        &chained,
        &assets::enqueue(AssetKind::Script, "x"),
        &removable,
        &rest::route("ext/v1", "items", &["GET"], Cb::Route, Cb::Permission, "{}"),
        &rest::route("ext/v1", "/x", &[], Cb::Route, Cb::Permission, "{}"),
        &rest::route("ext/v1", "/x", &["TRACE"], Cb::Route, Cb::Permission, "{}"),
        &rest::route("wp/v2", "/x", &["GET"], Cb::Route, Cb::Permission, "{}"),
        &rest::route("ext/v1", "/x", &["GET"], Cb::Route, Cb::Permission, "{"),
        &content::register_post_type("page", "{}"),
        &content::register_post_type("ext_item", "{"),
        &content::register_taxonomy("category", &[], "{}"),
        &content::register_taxonomy("ext_kind", &["page".into()], "{}"),
        &content::register_taxonomy("ext_kind", &["ext_item".into()], "{"),
        &meta::register(ObjectKind::Post, "ext_item", "_wp_x", "{}"),
        &meta::register(ObjectKind::Post, "ext_item", "_ext", "{"),
        &shortcodes::register("gallery", Cb::Shortcode),
        &blocks::register("../x", None),
        &hooks::on_filter("user_has_cap", Cb::Echo, 10, 1),
        &hooks::on_action("the_content", Cb::Echo, 10, 1),
        &page("Bad Slug", "tools.php"),
        &page("ext_x2", "profile.php"),
        &page("hyscribe-test", "tools.php"),
        &admin::add_menu_page("T", "T", "", "ext-x", Cb::TopPage, "", Some(5)),
        &admin::add_menu_page("T", "T", "read", "ext-x", Cb::TopPage, "x.svg", None),
        &admin::register_setting("hyscribe_test", "siteurl", "{}", None),
        &admin::register_setting("general", "ext", "{}", None),
        &admin::register_setting("hyscribe_test", "ext", "{\"default\":1}", None),
        &admin::register_setting("hyscribe_test", "ext", "[", None),
        &admin::register_setting("hyscribe_test", "ext", "[1]", None),
        &admin::register_setting("hyscribe_test", "ext", "1", None),
        &admin::add_settings_section("x", "X", None, "reading"),
        &admin::add_settings_field("x", "X", Cb::Field, "", "x", "{}"),
        &admin::add_settings_field("x", "X", Cb::Field, "ext", "x", "1"),
        &admin::settings_fields("hyscribe_test"),
        &admin::do_settings_sections::<Guest>("hyscribe-test"),
    ];
    let all: Vec<String> = steps.iter().map(|step| format!("{step:?}")).collect();
    all.join("\n")
}

const IN_INIT: &str = r#"Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Invalid("Post type names must be between 1 and 20 characters in length."))
Err(SdkError::Invalid("Taxonomy names must be between 1 and 32 characters in length."))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Denied("option siteurl is not in the manifest"))
Err(SdkError::Failed("runs in a request, not in init"))
0
false
""
0
"x"
"one"
"many"
None
0
None
Text("x")
Err(SdkError::Failed("runs in a request, not in init"))
[true, true, false, true, true, false]
Err(SdkError::Invalid("a route starts with /"))
Err(SdkError::Invalid("methods are GET, POST, PUT, PATCH or DELETE"))
Err(SdkError::Invalid("methods are GET, POST, PUT, PATCH or DELETE"))
Err(SdkError::Denied("REST namespace wp/v2 is not in the manifest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Denied("post type page is not in the manifest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Denied("taxonomy category is not in the manifest"))
Err(SdkError::Denied("post type page is not in the manifest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Denied("meta key _wp_x is not in the manifest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Denied("shortcode gallery is not in the manifest"))
Err(SdkError::Invalid("../x is not a folder inside the package"))
Err(SdkError::Denied("user_has_cap is not in the manifest"))
Err(SdkError::Denied("the_content is not in the manifest"))
Err(SdkError::Invalid("Bad Slug is not a page slug"))
Err(SdkError::Invalid("profile.php is not a menu"))
Err(SdkError::Invalid("page hyscribe-test is added"))
Err(SdkError::Invalid("a page has a capability"))
Err(SdkError::Invalid("an icon is a dashicons class, or none"))
Err(SdkError::Denied("option siteurl is not in the manifest"))
Err(SdkError::Invalid("general is not a settings group of its own"))
Err(SdkError::Invalid("a setting's arguments are its type, label and description"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Invalid("a setting's arguments are its type, label and description"))
Err(SdkError::Invalid("a setting's arguments are its type, label and description"))
Err(SdkError::Invalid("reading is not a settings page of its own"))
Err(SdkError::Invalid(" is not a settings page of its own"))
Err(SdkError::Invalid("a field's arguments are an object"))
Err(SdkError::Failed("runs in a request, not in init"))
[]"#;

const FILTERS: [(&str, Cb, i32, u32); 36] = [
    ("the_content", Cb::Content, 10, 1),
    ("ext_trap", Cb::Trap, 10, 1),
    ("ext_loop", Cb::Spin, 10, 1),
    ("ext_grow", Cb::Grow, 10, 1),
    ("ext_late", Cb::Late, 10, 1),
    ("ext_order", Cb::OrderB, 10, 1),
    ("ext_order", Cb::OrderA, 9, 1),
    ("ext_options", Cb::Options, 10, 1),
    ("ext_cron", Cb::Cron, 10, 1),
    ("ext_echo", Cb::Echo, 10, 1),
    ("ext_meta", Cb::Meta, 10, 1),
    ("ext_query", Cb::Query, 10, 1),
    ("ext_mail", Cb::Mail, 10, 1),
    ("ext_auth", Cb::Auth, 10, 1),
    ("ext_assets", Cb::Assets, 10, 1),
    ("ext_fire", Cb::Fire, 10, 1),
    ("ext_chain", Cb::LinkOne, 10, 1),
    ("ext_chain", Cb::LinkTwo, 20, 1),
    ("ext_remove", Cb::Remove, 10, 1),
    ("ext_current", Cb::Current, 10, 1),
    ("ext_bad_json", Cb::BadJson, 10, 1),
    ("ext_error", Cb::Refuse, 10, 1),
    ("ext_stack", Cb::Deep, 10, 1),
    ("ext_count", Cb::Count, 10, 2),
    ("map_meta_cap", Cb::Echo, 10, 1),
    ("rest_pre_dispatch", Cb::Answers, 10, 3),
    ("rest_pre_insert_post", Cb::Answers, 10, 2),
    ("ext_nest", Cb::Nest, 10, 1),
    ("body_class", Cb::BodyClass, 10, 1),
    ("admin_footer_text", Cb::Footer, 10, 1),
    ("ext_transients", Cb::Transients, 10, 1),
    ("ext_roles", Cb::Roles, 10, 1),
    ("ext_http", Cb::Http, 10, 1),
    ("ext_slow", Cb::Slow, 10, 1),
    ("wp_sitemaps_enabled", Cb::SitemapsOff, 10, 1),
    ("ext_rewrite", Cb::RewriteRound, 10, 1),
];

/// The admin pages and settings, as the PHP plugin adds them.
/// The REST routes (SDK 0.5), as the plugin it stands in for registers
/// them, in its order.
fn routes() -> Result<(), SdkError> {
    let id = r#"{"id":{"type":"integer"}}"#;
    let items = r#"{"count":{"type":"integer","minimum":1,"maximum":10,"default":3},"kind":{"type":"string","enum":["a","b"]},"flag":{"type":"boolean"}}"#;
    let (upper, valid) = (u32::from(Cb::Upper), u32::from(Cb::Valid));
    let need = format!(
        r#"{{"name":{{"type":"string","required":true}},"title":{{"type":"string","sanitize_callback":{upper}}},"code":{{"validate_callback":{valid}}}}}"#
    );
    let value = r#"{"value":{"type":"string"}}"#;
    let (open, echo) = (Cb::Permission, Cb::Route);
    let each: [(&str, &[&str], Cb, Cb, &str); 9] = [
        ("/items", &["GET", "POST"], open, echo, items),
        ("/items/(?P<id>\\d+)", &["GET"], open, echo, id),
        ("/items/(?P<id>\\d+)", &["DELETE"], Cb::Editor, echo, id),
        ("/need", &["POST"], open, echo, &need),
        ("/closed", &["GET"], Cb::Closed, echo, "{}"),
        ("/denied", &["GET"], Cb::Denied, echo, "{}"),
        ("/fail", &["GET"], open, Cb::Fail, "{}"),
        ("/made", &["POST"], open, Cb::Made, value),
        ("/trap", &["GET", "POST"], open, Cb::Trap, "{}"),
    ];
    for (path, methods, permission, callback, args) in each {
        rest::route("ext/v1", path, methods, callback, permission, args)?;
    }
    Ok(())
}

fn admin_pages() -> Result<(), SdkError> {
    let top = "hyscribe-test-top";
    admin::add_menu_page("HyScribe Test", "HyScribe Test", "read", top, Cb::TopPage, "", None)?;
    let tools = "HyScribe Test Tools";
    admin::add_submenu_page(top, tools, "Tools", "manage_options", "hyscribe-test-sub", Cb::SubPage, None)?;
    let settings = "HyScribe Test Settings";
    admin::add_options_page(settings, "HyScribe Test", "manage_options", "hyscribe-test", Cb::SettingsPage)?;
    let title = "HyScribe Test Admin";
    admin::add_menu_page(title, title, "manage_options", "hyscribe-test-admin", Cb::AdminPage, "", None)?;
    let string = "{\"type\":\"string\"}";
    admin::register_setting("hyscribe_test", "ext_title", string, Some(Cb::Sanitize.into()))?;
    let (main, page) = ("hyscribe_test_main", "hyscribe-test");
    // Each added twice: the second takes the first one's place.
    for _ in 0..2 {
        admin::add_settings_section(main, "Main", Some(Cb::Section.into()), page)?;
        let label = "{\"label_for\":\"ext_title\"}";
        admin::add_settings_field("ext_title", "Title", Cb::Field, page, main, label)?;
    }
    admin::add_settings_section("hyscribe_test_more", "", None, page)?;
    let class = "{\"class\":\"ext-row\"}";
    admin::add_settings_field("ext_more", "More", Cb::More, page, "hyscribe_test_more", class)?;
    admin::add_settings_section("hyscribe_test_empty", "Empty", None, page)
}

fn why(e: SdkError) -> String {
    match e {
        SdkError::Denied(why) | SdkError::Invalid(why) | SdkError::Failed(why) => why,
    }
}

impl Plugin for Guest {
    fn init() -> Result<(), String> {
        for (hook, callback, priority, accepted) in FILTERS {
            hooks::on_filter(hook, callback, priority, accepted).map_err(why)?;
        }
        hooks::on_action("ext_action", Cb::Seen, 10, 2).map_err(why)?;
        content::register_post_type("ext_item", &json::object(&[("public", "true")]))
            .map_err(why)?;
        content::register_taxonomy("ext_kind", &["ext_item".into()], "{}").map_err(why)?;
        meta::register(ObjectKind::Post, "ext_item", "_ext", "{\"single\":true}").map_err(why)?;
        routes().map_err(why)?;
        front_routes().map_err(why)?;
        hooks::on_action("parse_request", Cb::ParseRequest, 10, 1).map_err(why)?;
        hooks::on_action("template_redirect", Cb::Front, 1, 0).map_err(why)?;
        hooks::on_action("template_redirect", Cb::LateFront, 20, 0).map_err(why)?;
        shortcodes::register("ext", Cb::Shortcode).map_err(why)?;
        blocks::register("blocks/card", Some(Cb::Render.into())).map_err(why)?;
        blocks::register("blocks/static", None).map_err(why)?;
        admin_pages().map_err(why)?;
        let answered = in_init();
        if answered == IN_INIT {
            Ok(())
        } else {
            Err(answered)
        }
    }

    fn activate() -> Result<(), String> {
        match switched().as_deref() {
            Some("trap") => trap(Vec::new()).map(|_| ()),
            Some("refuse") => Err("refused".into()),
            _ => options::add("ext_active", &Value::Bool(true), None)
                .map(|_| ())
                .map_err(why),
        }
    }

    fn deactivate() -> Result<(), String> {
        if switched().as_deref() == Some("trap") {
            return trap(Vec::new()).map(|_| ());
        }
        match options::delete("ext_active").map_err(why)? {
            true => Ok(()),
            false => Err("not active".into()),
        }
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Cb::invoke(callback, args)
    }
}

hyscribe_sdk::plugin!(Guest);
