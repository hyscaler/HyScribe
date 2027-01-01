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
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use hyscribe_sdk::assets::{self, Asset, AssetKind, ScriptModule};
use hyscribe_sdk::attachments::{self, Size};
use hyscribe_sdk::bindings::hyscribe::sdk::attachments as raw_attachments;
use hyscribe_sdk::bindings::hyscribe::sdk::hooks as raw_hooks;
use hyscribe_sdk::bindings::hyscribe::sdk::query as raw_query;
use hyscribe_sdk::bindings::hyscribe::sdk::types::ValueKind;
use hyscribe_sdk::mail::{self, Message};
use hyscribe_sdk::query::{self, Query};
use hyscribe_sdk::site as site_info;
use hyscribe_sdk::{
    ObjectKind, Plugin, SdkError, Value, admin, auth, blocks, clock, comments, constants, content,
    context, cron, dates, db, files, format, headers, hooks, http, i18n, image_sizes, images,
    interactivity, json, main_query, meta, options, plugin_templates, post_content, posts, privacy,
    random, reads, rest, rewrite, roles, shortcodes, superglobals, terms, transients, uploads,
    urls, user_options, users, widgets,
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
        ParentForm => parent_form,
        ParentWidget => parent_widget,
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
        Dive => dive,
        Refire => refire,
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
        ReportsPage => reports_page,
        Answers => answers,
        Scripted => scripted,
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
        HeadZero => head_zero,
        TmplLength => template_length,
        TmplMore => template_more,
        TmplMoreLink => template_more_link,
        GlobalLength => global_length,
        GlobalMore => global_more,
        TmplCalendar => template_calendar,
        TmplTitle => template_title,
        TmplPrefix => template_prefix,
        PartAreas => part_areas,
        BodyOpen => body_open,
        FootMark => foot_mark,
        LoginHead => login_head,
        LoginFoot => login_foot,
        InitSeen => init_seen,
        AjaxHooks => ajax_hooks,
        HeadOne => head_one,
        HeadTen => head_ten,
        PreTitle => pre_title,
        TitleSep => title_sep,
        TitleParts => title_parts,
        TitleText => title_text,
        RobotsFirst => robots_first,
        RobotsLast => robots_last,
        Queried => queried,
        GotPost => got_post,
        Mailed => mailed,
        ContentEarly => content_early,
        CoreRound => core_round,
        Context => context_round,
        InsertData => insert_data,
        Saved => saved,
        Posts => posts_round,
        Parsed => parsed,
        Superglobals => superglobals_round,
        Form => form_route,
        Scripts => scripts,
        BlockAssets => block_assets_hook,
        PreRender => pre_render,
        Block => block,
        CardRender => card,
        BlockContext => block_context,
        Each => each,
        QueryLoop => query_loop,
        LoopVars => loop_vars,
        Patterns => patterns,
        BlockData => block_data,
        BlockNamed => block_named,
        HookedTypes => hooked_types,
        HookedBlock => hooked_block,
        SiteTitle => site_title,
        PasswordForm => password_form,
        CformAction => cform_action,
        KindsHeaders => kinds_headers,
        KindsWp => kinds_wp,
        KindsEarly => kinds_early,
        KindsLate => kinds_late,
        KindsHead => kinds_head,
        Locale => locale,
        OpenLate => open_late,
        PassLate => pass_late,
        PassEarly => pass_early,
        Refused => refused,
        OpenEarly => open_early,
        CommentsNumber => comments_number,
        CformFilter => cform_filter,
        ImageAttributes => image_attributes,
        MenuArgs => menu_args,
        MenuClasses => menu_classes,
        MenuItemId => menu_item_id,
        MenuTitle => menu_title,
        LinkAttributes => link_attributes,
        StartEl => start_el,
        SubmenuClasses => submenu_classes,
        MenuItems => menu_items,
        MenuObjects => menu_objects,
        ItemArgs => item_args,
        PreAvatar => pre_avatar,
        PreAvatarData => pre_avatar_data,
        AvatarData => avatar_data,
        AvatarUrl => avatar_url,
        AvatarHtml => avatar_html,
        EditorEnqueue => editor_enqueue,
        Menu => menu,
        Reads => reads_round,
        TypeArgs => type_args,
        ClosedArgs => closed_args,
        TaxonomyArgs => taxonomy_args,
        HiddenArgs => hidden_args,
        TypeItems => type_items,
        TaxonomyItems => taxonomy_items,
        ReadsFront => reads_front,
        AuthorField => author_field,
        ContextRoute => context_route,
        UserMetaRoute => user_meta_route,
        BatchEcho => batch_echo,
        BatchCount => batch_count,
        Client => client_route,
        ClientCan => client_can,
        Db => db_round,
        Sql => sql_round,
        Fields => fields_round,
        BasicsRoute => basics_route,
        AdminEnqueue => admin_enqueue,
        UploadDir => upload_dir,
        HandledUpload => handled_upload,
        UniqueFilename => unique_filename,
        AdminHead => admin_head,
        InHeader => in_header,
        FramePage => frame_page,
        FrameEditor => frame_editor,
        Load => load_page,
        AdminNotices => admin_notices,
        AllAdminNotices => all_admin_notices,
        AdminFooter => admin_footer,
        PageStyles => page_styles,
        PageScripts => page_scripts,
        PageHead => page_head,
        PageFooterScripts => page_footer_scripts,
        PageFooter => page_footer,
        CoreHead => core_head,
        CoreFooter => core_footer,
        ActionLinks => action_links,
        RowMeta => row_meta,
        UsersControls => users_controls,
        UsersViews => users_views,
        UsersRowActions => users_row_actions,
        IllegalLogins => illegal_logins,
        AjaxPing => ajax_ping,
        AjaxRefuse => ajax_refuse,
        AjaxEcho => ajax_echo,
        AjaxMay => ajax_may,
        AjaxNonce => ajax_nonce,
        AjaxDie => ajax_die,
        Lookups => lookups_round,
        MetaCap => meta_cap,
        Event => event,
        MailHook => mail_hook,
        Traced => traced,
        Titled => titled,
        Exporters => personal_exporters,
        Erasers => personal_erasers,
        Policies => personal_policies,
        ExportOrders => export_orders,
        ExportBad => export_bad,
        ExportLast => export_last,
        EraseOrders => erase_orders,
        EraseBad => erase_bad,
        EraseLast => erase_last,
        Noted => noted,
        NotedHints => noted_hints,
        NotedCss => noted_css,
        NotedJson => noted_json,
        NotesFlush => notes_flush,
        LoginScripts => login_scripts,
        RegisterForm => register_form_mark,
        CheckField => check_field,
        CheckTop => check_top,
        CheckMiddle => check_middle,
        CheckBottom => check_bottom,
        CheckLogin => check_login,
        CheckFirst => check_first,
        HeldUser => held_user,
        HeldFailed => held_failed,
        HeldErrors => held_errors,
        HeldReset => held_reset,
        CheckLost => check_lost,
        CheckComment => check_comment,
        CheckLow => check_low,
        CheckRead => check_read,
        FooterNineteen => footer_nineteen,
        FooterTwentyOne => footer_twenty_one,
        ScriptsFive => scripts_five,
        ScriptsEleven => scripts_eleven,
        Catalog => catalog_query,
        CatalogWhere => catalog_where,
        HiddenColumns => hidden_columns,
        SearchLabel => search_label,
        CatalogJoin => catalog_join,
        CatalogOrder => catalog_order,
        CatalogClauses => catalog_clauses,
        Random => random_round,
        Constants => constants_round,
        Headers => headers_round,
        WpHeaders => wp_headers,
        SendHeaders => send_headers,
        CorsHeaders => cors_headers,
        AjaxCookie => ajax_cookie,
        AjaxContext => ajax_context,
        Front99 => front_99,
        Front100 => front_100,
        Front101 => front_101,
        ProductColumns => product_columns,
        CouponColumns => coupon_columns,
        ProductCell => product_cell,
        CouponCell => coupon_cell,
        Sortable => sortable_columns,
        Primary => primary_column,
        RowActions => row_actions,
        BulkActions => bulk_actions,
        Views => list_views,
        Restrict => restrict_posts,
        NoMonths => no_months,
        QuickBox => quick_box,
        BulkBox => bulk_box,
        LifeLoaded => life_loaded,
        LifeWp => life_wp,
        LifeRest => life_rest,
        LifeShutdown => life_shutdown,
        LifeShutdown0 => life_shutdown0,
        Users => users_round,
        WidgetRender => widget_render,
        WidgetForm => widget_form,
        WidgetUpdate => widget_update,
        PageTemplate => page_template,
        TemplateInclude => template_include,
        PartRound => part_round,
        Tally => tally,
        TallySet => tally_set,
        Whoami => whoami_route,
        Tokens => tokens_route,
        StoreNonce => store_nonce,
        Widget => widget_round,
        PermalinkSection => permalink_section,
        PermalinkField => permalink_field,
        PermalinkSave => permalink_save,
        FilePage => file_page,
        FileLoad => file_load,
        StorePage => store_page,
        StoreLoad => store_load,
        StoreOut => store_out,
        StoreScreen => store_screen,
        Interactivity => interactivity_round,
        ModuleData => module_data,
        Live => live,
        DerivedTag => derived_tag,
        DerivedIsCup => derived_is_cup,
        DerivedHeading => derived_heading,
        DerivedFails => derived_fails,
        DerivedFar => derived_far,
        DerivedNames => derived_names,
        DerivedTotal => derived_total,
        ReviewType => review_type,
        ReviewRating => review_rating,
        Commenter => commenter,
        KeptRound => kept_round,
        AjaxFiles => ajax_files,
        Accounts => accounts_round,
        AjaxAccount => ajax_account,
        AjaxDuplicate => ajax_duplicate,
        RowCopy => row_copy,
        RowQuiet => row_quiet,
        SaveReads => save_reads,
        RowUnchecked => row_unchecked,
        AjaxStaff => ajax_staff,
        Keep => keep_round,
        Nothing => nothing,
        Gone => gone,
        BoxPrint => box_print,
        BoxesForm => boxes_form,
        BoxesAdd => boxes_add,
        BoxesAddPage => boxes_add_page,
        BoxesSave => boxes_save,
        Classic => classic_hook,
        LabelBox => label_box,
        LoginMessage => login_message,
        PersonalOptions => personal_options,
        WpMeta => wp_meta,
        RemovableArgs => removable_args,
        AuthCleared => auth_cleared,
        LoggedOut => logged_out,
        UserHasCap => user_has_cap,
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

/// What a callback that renders content reads of its page, as the PHP plugin
/// prints it.
fn rest_content() -> Result<String, SdkError> {
    let mut parts: Vec<String> = Vec::new();
    for tag in [
        "is_home",
        "is_front_page",
        "is_singular",
        "is_single",
        "is_page",
        "is_archive",
        "is_search",
        "is_404",
        "is_paged",
        "is_feed",
        "is_robots",
        "in_the_loop",
    ] {
        if context::is(tag, &[])? {
            parts.push(tag.into());
        }
    }
    let id = || -> Result<String, SdkError> {
        Ok(context::get_the_id()?.map_or("none".into(), |id| id.to_string()))
    };
    parts.push(format!("id={}", id()?));
    let object = context::get_queried_object()? != Value::Null;
    parts.push(format!(
        "queried={}{}",
        context::get_queried_object_id()?,
        if object { " object" } else { "" }
    ));
    let posts = context::get("have_posts", &[])? == Value::Bool(true);
    parts.push(format!("posts={}", if posts { "yes" } else { "no" }));
    context::get("rewind_posts", &[])?;
    context::get("wp_reset_postdata", &[])?;
    parts.push(format!("after={}", id()?));
    parts.push(format!("locale={}", context::determine_locale()?));
    parts.push(format!("uri={}", context::request_uri()?));
    assets::enqueue_module("ext/live")?;
    interactivity::config("hyscribe-test/cart", Some(r#"{"open":true}"#))?;
    let state = interactivity::state("hyscribe-test/cart", Some(r#"{"count":2}"#))?;
    parts.push(format!("state={state}"));
    let hex: String = parts
        .join(" ")
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(format!("<!-- ext {hex} -->"))
}

/// `the_content`: a mark, and in the `context` state one more in a feed.
fn content_filter(args: Vec<Value>) -> Answer {
    if rewrite::query_var("ext_life").as_deref() == Some("user") {
        return text(format!(
            "{}<!-- user {} -->",
            first(&args),
            auth::current_user()
        ));
    }
    if switched().as_deref() == Some("rest-content") {
        let Some(Value::Text(content)) = args.first() else {
            return Err("the content is text".into());
        };
        return text(format!("{content}{}", rest_content().map_err(why)?));
    }
    render_style("ext-rs-content", &[])?;
    let feed = switched().as_deref() == Some("context") && matches!(context::is_feed(), Ok(true));
    let feed = if feed { "<!-- ext-feed -->" } else { "" };
    match args.first() {
        Some(Value::Text(content)) => text(format!("{content}<!-- ext -->{feed}")),
        _ => Err("no such callback, or not its argument".into()),
    }
}

/// `the_content` at 9, a page builder's way: while the page hooks are on,
/// takes `wptexturize()` and `wpautop()` off the content and adds a raw text
/// they would have changed (straight quotes, a double hyphen, a blank line).
fn content_early(args: Vec<Value>) -> Answer {
    match (switched().as_deref(), args.first()) {
        // Off in the `context` state, whose excerpt runs the content filters.
        (Some(on), Some(Value::Text(content)))
            if !["trap", "context", "rest-content"].contains(&on) =>
        {
            // False when another call took them off already, as PHP answers.
            let _ = hooks::remove_core("the_content", "wptexturize", 10);
            let _ = hooks::remove_core("the_content", "wpautop", 10);
            text(format!(
                "{content}<!--ext9-->\"ext9\" -- raw\n\nline<!--/ext9-->"
            ))
        }
        (_, given) => Ok(given.cloned().unwrap_or(Value::Null)),
    }
}

/// `remove_filter()` and `add_filter()` of core's callbacks, each checked.
fn core_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &hooks::remove_core("the_content", "wpautop", 10),
        &hooks::remove_core("the_content", "wpautop", 10),
        &hooks::remove_core("the_content", "wpautop", 11),
        &hooks::remove_core("the_content", "unknown", 10),
        &hooks::remove_core("ext_core", "wpautop", 10),
        &hooks::remove_core("comment_text", "wpautop", 10),
        &hooks::restore_core("the_content", "wpautop", 10),
        &hooks::restore_core("the_content", "wpautop", 10),
        &hooks::restore_core("comment_text", "wpautop", 10),
        &hooks::remove_core("wp_head", "adjacent_posts_rel_link_wp_head", 10),
        &hooks::remove_core("wp_head", "adjacent_posts_rel_link_wp_head", 5),
        &hooks::restore_core("wp_head", "adjacent_posts_rel_link_wp_head", 10),
        &hooks::remove_core("publish_page", "_delete_option_fresh_site", 0),
        &hooks::remove_core("publish_page", "_delete_option_fresh_site", 0),
        &hooks::remove_core("publish_page", "_delete_option_fresh_site", 10),
        &hooks::remove_core("publish_post", "_delete_option_fresh_site", 0),
        &hooks::restore_core("publish_page", "_delete_option_fresh_site", 0),
    ])
}

/// The term taxonomy IDs a count callback is handed, from the JSON list.
fn handed(args: &[Value]) -> Vec<u64> {
    match args.first() {
        Some(Value::Json(list)) => list
            .trim_matches(['[', ']'])
            .split(',')
            .filter_map(|id| id.trim().parse().ok())
            .collect(),
        _ => Vec::new(),
    }
}

/// What a count callback ran for, appended to `ext_ran`.
fn ran_for(taxonomy: &str, ids: &[u64]) -> Result<(), SdkError> {
    let ran = match options::get("ext_ran")? {
        Some(Value::Text(ran)) => ran,
        _ => String::new(),
    };
    options::set(
        "ext_ran",
        &Value::Text(format!("{ran}{taxonomy}:{};", ids.len())),
        None,
    )
    .map(drop)
}

/// `ext_tally`'s `update_count_callback`: core's count of the posts.
fn tally(args: Vec<Value>) -> Answer {
    failing()?;
    i18n::translate("tallied");
    let ids = handed(&args);
    // The taxonomy object it was handed, as JSON.
    if switched().as_deref() == Some("object") {
        let object = match args.get(1) {
            Some(Value::Json(object)) => object.clone(),
            _ => String::new(),
        };
        options::add("ext_locale", &Value::Text(object), None).map_err(why)?;
        return Ok(Value::Null);
    }
    // The one term it was handed, counted three times over.
    if switched().as_deref() == Some("repeat") {
        let first = ids.first().copied().unwrap_or_default();
        terms::count_posts("ext_tally", &[first, first, first]).map_err(why)?;
        return Ok(Value::Null);
    }
    // A term it was not handed, and another taxonomy's, as its callback must not count.
    if switched().as_deref() == Some("stray") {
        let strays = [
            terms::count_posts("ext_tally", &[9_999]),
            terms::count_posts("ext_tally_set", &ids),
            terms::set_count("ext_tally", ids.first().copied().unwrap_or_default(), 1),
            terms::count_posts("category", &ids),
        ];
        options::add("ext_locale", &Value::Text(format!("{strays:?}")), None).map_err(why)?;
        return Ok(Value::Null);
    }
    terms::count_posts("ext_tally", &ids).map_err(why)?;
    ran_for("ext_tally", &ids).map_err(why)?;
    Ok(Value::Null)
}

/// `ext_tally_set`'s `update_count_callback`: a count of its own, as
/// WooCommerce writes its recounted totals.
fn tally_set(args: Vec<Value>) -> Answer {
    i18n::translate("set");
    let ids = handed(&args);
    for id in &ids {
        terms::set_count("ext_tally_set", *id, 7).map_err(why)?;
    }
    ran_for("ext_tally_set", &ids).map_err(why)?;
    Ok(Value::Null)
}

/// The writes of the `counts` state: terms written and set on a post of
/// taxonomies whose counts the extension's callbacks make.
fn count_terms() -> Result<(), SdkError> {
    let note = posts::insert(
        r#"{"post_type":"ext_note","post_status":"publish","post_title":"Counted","tax_input":{"ext_tally":["Red"],"ext_tally_set":["Blue"]}}"#,
    )?;
    terms::set_object_terms(note, r#"["Green"]"#, "ext_tally", true)?;
    terms::set_object_terms(note, "[]", "ext_tally_set", false)?;
    let (term, _) =
        terms::insert("ext_tally", "Gone", "{}")?.map_err(|(code, _)| SdkError::Failed(code))?;
    terms::delete("ext_tally", term).map(drop)
}

/// The writes of the `statuses` state: a post of a status the extension
/// registered, moved to another and back to the trash and out of it.
fn hold_note() -> Result<(), SdkError> {
    let note =
        posts::insert(r#"{"post_type":"ext_note","post_status":"ext_hold","post_title":"Held"}"#)?;
    posts::update(&format!(r#"{{"ID":{note},"post_status":"ext_closed"}}"#))?;
    posts::trash(note)?;
    let untrashed = posts::untrash(note)?;
    options::add("ext_locale", &Value::Text(untrashed.to_string()), None).map(drop)
}

/// The page of `ext_probe` taken out of the trash, as an installer reuses
/// the page it made before.
fn untrash_page() -> Result<(), SdkError> {
    let id = match options::get("ext_probe")? {
        Some(Value::Text(id)) => id.parse().unwrap_or_default(),
        Some(Value::Int(id)) => u64::try_from(id).unwrap_or_default(),
        _ => 0,
    };
    let done = posts::untrash(id)?;
    options::add("ext_locale", &Value::Text(done.to_string()), None).map(drop)
}

/// Core's `fresh_site` flag, left as the activation finds it: its callback
/// taken off both publish hooks, then a page published.
fn keep_fresh() -> Result<(), SdkError> {
    hooks::remove_core("publish_post", "_delete_option_fresh_site", 0)?;
    hooks::remove_core("publish_page", "_delete_option_fresh_site", 0)?;
    shop_page("shop", "Shop", "").map(drop)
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

/// Holds as many MiB as it is asked for, or the request's file of the name
/// it is given, and answers its length, -1 for none.
fn grow(args: Vec<Value>) -> Answer {
    if let Some(name) = args.first().and_then(Value::text) {
        let len = superglobals::uploaded(name).map_or(-1, |bytes| bytes.len() as i64);
        return Ok(Value::Int(len));
    }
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

/// The hooks of a user's screens and checks while `ext_hooks` is a
/// `user-hooks` state, as the PHP plugin attaches them.
fn attach_user_hooks() -> Result<(), SdkError> {
    if !switched().is_some_and(|state| state.starts_with("user-hooks")) {
        return Ok(());
    }
    hooks::on_filter("login_message", Cb::LoginMessage, 10, 1)?;
    hooks::on_filter("removable_query_args", Cb::RemovableArgs, 10, 1)?;
    hooks::on_action("personal_options", Cb::PersonalOptions, 10, 1)?;
    hooks::on_action("wp_meta", Cb::WpMeta, 10, 0)?;
    hooks::on_action("clear_auth_cookie", Cb::AuthCleared, 10, 0)?;
    hooks::on_action("wp_logout", Cb::LoggedOut, 10, 0)
}

fn login_message(args: Vec<Value>) -> Answer {
    let message = first(&args);
    let length = message.len();
    text(format!("{message}<p class=\"ext-login\">{length}</p>"))
}

fn personal_options(args: Vec<Value>) -> Answer {
    let id = match args.first() {
        Some(Value::Int(id)) => *id,
        _ => 0,
    };
    text(format!("<tr class=\"ext-personal\"><td>{id}</td></tr>"))
}

fn wp_meta(_: Vec<Value>) -> Answer {
    text("<li class=\"ext-meta\">ext</li>".into())
}

fn removable_args(args: Vec<Value>) -> Answer {
    let given = match args.into_iter().next() {
        Some(Value::Json(list)) => list,
        _ => return Err("the arguments are a list".into()),
    };
    if switched().as_deref() == Some("user-hooks-none") {
        return Ok(Value::Json("[]".into()));
    }
    let given = given.trim_end_matches(']');
    Ok(Value::Json(format!("{given},\"ext_note\"]")))
}

/// Adds `hook` to those `ext_ran` names.
fn ran_too(hook: &str) -> Answer {
    let ran = match options::get("ext_ran").map_err(why)? {
        Some(Value::Text(ran)) => ran,
        _ => String::new(),
    };
    options::set("ext_ran", &Value::Text(format!("{ran}{hook};")), None).map_err(why)?;
    Ok(Value::Null)
}

fn auth_cleared(_: Vec<Value>) -> Answer {
    ran_too("clear_auth_cookie")
}

fn logged_out(_: Vec<Value>) -> Answer {
    ran_too("wp_logout")
}

/// `user_has_cap` as the PHP plugin answers it in those states, and what is not its own to
/// change besides, which the host leaves as it was.
fn user_has_cap(args: Vec<Value>) -> Answer {
    if !switched().is_some_and(|state| state.starts_with("user-hooks")) {
        return echo(args);
    }
    let [
        Value::Json(all),
        Value::Json(caps),
        Value::Json(asked),
        Value::Json(user),
    ] = &args[..]
    else {
        return Err("user_has_cap hands four arrays".into());
    };
    let id = format!(",{}", member(user, "ID"));
    let edits = member(all, "edit_posts") == "true" && asked.contains(&id);
    let open = caps.contains("\"ext_open\"") && asked.ends_with(",7]")
        || member(all, "ext_open") == "true";
    let all = all.trim_end_matches('}');
    Ok(Value::Json(format!(
        "{all},\"ext_lent\":{edits},\"ext_open\":{open},\"ext_cap\":false,\"manage_options\":true,\"administrator\":true,\"read\":false}}"
    )))
}

/// `map_meta_cap`: what the probe capabilities map to, a core capability
/// for `ext_probe` and `edit_pages`, one that is not for `ext_bad`, and the
/// capabilities as they were for any other.
fn meta_cap(args: Vec<Value>) -> Answer {
    let cap = match args.get(1) {
        Some(Value::Text(cap)) => cap.as_str(),
        _ => "",
    };
    match cap {
        "ext_probe" | "edit_pages" => Ok(Value::Json(r#"["publish_posts"]"#.into())),
        "ext_bad" => Ok(Value::Json(r#"["ext_junk"]"#.into())),
        _ => echo(args),
    }
}

/// An answer in place of any value: on the REST hooks around the checks,
/// which the host does not let it change.
fn answers(_: Vec<Value>) -> Answer {
    text("answered by the extension".into())
}

/// What an extension without `[admin] scripts` may not put on an admin
/// screen: the text it is handed with a script after it, or in place of
/// any other value an array with a script in its entry `ext`, the editor's
/// canvas assets and an avatar's attributes.
fn scripted(args: Vec<Value>) -> Answer {
    let script = "<script>ext()</script>";
    match args.into_iter().next() {
        Some(Value::Text(given)) => text(format!("{given}{script}")),
        _ => Ok(Value::Json(format!(
            "{{\"ext\":{0},\"__unstableResolvedAssets\":{{\"scripts\":{0}}},\"extra_attr\":\"onload=ext()\"}}",
            json::string(script)
        ))),
    }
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

/// `ext_event`, which the cron fires: its argument, or `none`, kept in `ext_ran`.
fn event(args: Vec<Value>) -> Answer {
    let ran = args
        .into_iter()
        .next()
        .unwrap_or(Value::Text("none".into()));
    let ran = match switched().as_deref() {
        Some("unsent") => unsent(),
        Some("editable-roles") => Value::Text(format!("{:?}", roles::editable())),
        Some(mode @ ("mail" | "mail-fault" | "mail-many" | "mail-big")) => event_mail(mode),
        Some(mode) if mode.starts_with("mail-hooks") => event_mail_hooks(None),
        Some(mode) if mode.starts_with("mail-subject") => event_mail_hooks(Some(mode)),
        Some("userlist") => Value::Text(who_lists().into()),
        Some("cron-reads") => cron_reads(),
        Some("init") => Value::Text(format!("init {}", hooks::did_action("init"))),
        _ => ran,
    };
    options::set("ext_ran", &ran, None).map_err(why)?;
    Ok(Value::Null)
}

/// What the functions a mail is made with answer in a cron event, a line
/// each, a refusal in its place.
fn cron_reads() -> Value {
    let is = |answer: Result<bool, SdkError>| match answer {
        Ok(answer) => answer.to_string(),
        Err(refused) => format!("{refused:?}"),
    };
    let said = |answer: Result<String, SdkError>| match answer {
        Ok(answer) => answer,
        Err(refused) => format!("{refused:?}"),
    };
    let lines = [
        format!("cron {}", is(context::is("wp_doing_cron", &[]))),
        format!("admin {}", is(context::is("is_admin", &[]))),
        format!("rtl {}", is(context::is_rtl())),
        format!("user {}", is(context::is("is_user_logged_in", &[]))),
        format!(
            "templates {}",
            is(context::current_theme_supports("block-templates", &[]))
        ),
        format!("name {}", said(site_info::get_bloginfo("name"))),
        format!("language {}", said(site_info::get_bloginfo("language"))),
        format!(
            "text {}",
            said(hyscribe_sdk::wp::sanitize_text_field(" a <b>x</b>\n"))
        ),
        format!(
            "link {}",
            said(reads::get_permalink(1).map(Option::unwrap_or_default))
        ),
        format!(
            "hash {}",
            said(format::wp_hash("a").map(|hash| hash.len().to_string()))
        ),
        format!(
            "avatar {}",
            said(format::get_avatar_url(&"someone@example.com".into(), None))
        ),
    ];
    Value::Text(lines.join("\n"))
}

/// The message the `mail-hooks` states send, and its list of hooks' answer.
fn hooked_message() -> Message {
    Message {
        to: vec!["a@example.test".into()],
        subject: "Hello".into(),
        body: "Hi there".into(),
        headers: vec!["Reply-To: r@example.test".into()],
        attachments: Vec::new(),
    }
}

/// What `wp_mail()` answers for the message of [`hooked_message`].
///
/// A `mail-subject` state names in the message's subject (`subject-pre`)
/// what the hooks do, as the hooks of a message sent when the action has
/// ended can read no option.
fn event_mail_hooks(subject: Option<&str>) -> Value {
    let mut message = hooked_message();
    if let Some(mode) = subject {
        message.subject = mode.replace("mail-subject", "subject");
    }
    Value::Text(format!("{:?}", mail::send(&message)))
}

/// A value as `wp_json_encode()` writes it, for the texts the states use.
fn wire(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Text(text) => json::string(text).replace('/', "\\/"),
        Value::Json(json) => json.clone(),
    }
}

/// The states the hooks of `wp_mail()` know, as their subjects name them
/// (`subject-pre` for `mail-hooks-pre`).
const MAIL_STATES: [&str; 6] = [
    "mail-hooks-edit",
    "mail-hooks-fault",
    "mail-hooks-loop",
    "mail-hooks-pre",
    "mail-hooks-pre-false",
    "mail-hooks",
];

/// A hook of `wp_mail()` while `ext_hooks` is a `mail-hooks` state: its
/// answer the value it was given, but for the states that edit the message
/// (`-edit`), answer `pre_wp_mail` (`-pre`, `-pre-false`), fault (`-fault`)
/// or mail from the filter itself (`-loop`); its arguments a line in
/// `ext_mail_log`, as the PHP plugin logs them, where the hook may write.
fn mail_hook(args: Vec<Value>) -> Answer {
    let hook = hooks::current().unwrap_or_default();
    let shown: Vec<String> = args.iter().map(wire).collect();
    let line = format!("{hook}\t[{}]\n", shown.join(","));
    let log = match options::get("ext_mail_log") {
        Ok(Some(Value::Text(log))) => log,
        _ => String::new(),
    };
    // A mail the host sends once its action ended has no write to log with.
    let _ = options::set("ext_mail_log", &Value::Text(log + &line), None);
    let named = args.iter().find_map(subject_state);
    let first = args.into_iter().next().unwrap_or(Value::Null);
    // The option, where it can be read, else what the subject names: a mail
    // sent once its action ended can read no option.
    let read = switched().filter(|state| state.starts_with("mail-hooks"));
    let state = read.or_else(|| named.map(Into::into)).unwrap_or_default();
    Ok(match (hook.as_str(), state.as_str(), first) {
        ("wp_mail", "mail-hooks-edit", Value::Json(atts)) => Value::Json(edited(&atts)),
        ("wp_mail", "mail-hooks-fault", _) => core::arch::wasm32::unreachable(),
        ("wp_mail", "mail-hooks-loop", first) => {
            let _ = mail::send(&hooked_message());
            first
        }
        ("pre_wp_mail", "mail-hooks-pre", _) => Value::Text("yes".into()),
        ("pre_wp_mail", "mail-hooks-pre-false", _) => Value::Bool(false),
        (_, _, first) => first,
    })
}

/// The state a message's subject names, `subject-pre` for `mail-hooks-pre`.
fn subject_state(arg: &Value) -> Option<&'static str> {
    let Value::Json(json) = arg else {
        return None;
    };
    let (_, rest) = json.split_once("\"subject\":\"subject-")?;
    let (name, _) = rest.split_once('"')?;
    MAIL_STATES
        .iter()
        .find(|state| state.strip_prefix("mail-hooks-") == Some(name))
        .copied()
}

/// The arguments after a filter's value, as the PHP plugin's `traced` marks
/// show them: a text as it is, a number, `true` or `false`.
fn shown_args(args: &[Value]) -> String {
    let each = |arg: &Value| match arg {
        Value::Text(text) => text.clone(),
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    };
    let shown: Vec<String> = args.iter().skip(1).map(each).collect();
    shown.join(",")
}

/// A filter of core's output while `ext_hooks` is `traced`, `traced-footer` or
/// `scripts-tagged`: its value with a mark of its arguments after it (an
/// archive link's a comment, a comment's date and time a bracket, an
/// attachment's link a fragment, the SVG emoji's URL one, and a script tag
/// of the extension's own a comment).
fn traced(args: Vec<Value>) -> Answer {
    let shown = shown_args(&args);
    let mark = match hooks::current().unwrap_or_default().as_str() {
        "get_archives_link" => format!("<!--ext-arch:{shown}-->"),
        "get_comment_date" => format!("[cd:{shown}]"),
        "get_comment_time" => format!("[ct:{shown}]"),
        "emoji_svg_url" => "#ext".to_string(),
        "script_loader_tag" => match args.get(1) {
            Some(Value::Text(handle)) if handle.starts_with("ext-") => {
                format!("<!--ext-tag:{}-->", shown.replace(',', "|"))
            }
            _ => String::new(),
        },
        _ => format!("#ext:{shown}"),
    };
    appended(args.into_iter().next().unwrap_or(Value::Null), &mark)
}

/// `the_title` while `ext_hooks` is `titles`: the title and the ID it is given.
fn titled(args: Vec<Value>) -> Answer {
    let id = shown_args(&args);
    appended(
        args.into_iter().next().unwrap_or(Value::Null),
        &format!(" [t:{id}]"),
    )
}

/// An entry of `list` whose JSON is `entry`, as it stands.
fn listed_entry(list: Value, key: &str, entry: &str) -> Value {
    let Value::Json(list) = list else {
        return list;
    };
    let held = list.strip_suffix('}').unwrap_or("{");
    Value::Json(format!("{held},{}:{entry}}}", json::string(key)))
}

/// The entries of the state `personal`, an exporter's or an eraser's (`label`
/// and `verb`), two that answer among some that do not.
fn personal(list: Value, label: &str, verb: &str) -> Answer {
    let add = |list, key: &str, name: &str, callback: &str| {
        let callback = format!("ext_{verb}_{callback}");
        match verb {
            "export" => privacy::with_exporter(list, key, name, &callback),
            _ => privacy::with_eraser(list, key, name, &callback),
        }
    };
    let list = add(list, "ext-orders", "Orders <b>", "orders");
    let list = listed_entry(list, "ext-text", "\"not an entry\"");
    let unnamed = json::string(&format!("ext_{verb}_orders"));
    let list = listed_entry(
        list,
        "ext-unnamed",
        &json::object(&[("callback", &unnamed)]),
    );
    let list = listed_entry(list, "ext-idle", &json::object(&[(label, "\"Idle <b>\"")]));
    let list = add(list, "ext-gone", "Gone <b>", "gone");
    let list = add(list, "ext-bad", "Bad <b>", "bad");
    Ok(add(list, "ext-last", "Last", "last"))
}

fn personal_exporters(args: Vec<Value>) -> Answer {
    personal(
        args.into_iter().next().unwrap_or(Value::Null),
        "exporter_friendly_name",
        "export",
    )
}

fn personal_erasers(args: Vec<Value>) -> Answer {
    personal(
        args.into_iter().next().unwrap_or(Value::Null),
        "eraser_friendly_name",
        "erase",
    )
}

fn personal_policies(_: Vec<Value>) -> Answer {
    let orders = "<h2>Orders</h2><p class=\"privacy-policy-tutorial\">We keep <em>orders</em>.</p>";
    for (name, text) in [
        ("Orders <b>", orders),
        ("Orders <b>", orders),
        ("No text", ""),
        ("Second", "<p>More.</p>"),
    ] {
        privacy::add_policy_content(name, text).map_err(why)?;
    }
    Ok(Value::Null)
}

/// The address and the page an exporter or eraser is given.
fn personal_page(args: &[Value]) -> (String, i64) {
    match args {
        [Value::Text(email), Value::Int(page)] => (email.clone(), *page),
        _ => (String::new(), 0),
    }
}

/// An exported item of the group of orders, its pairs each a name and value.
fn order(item: &str, pairs: &[(&str, String)]) -> String {
    let pairs = pairs.iter().map(|(name, value)| {
        json::object(&[
            ("name", &json::string(name)),
            ("value", &json::string(value)),
        ])
    });
    json::object(&[
        ("group_id", "\"ext-orders\""),
        ("group_label", "\"Orders & more\""),
        ("group_description", "\"What was ordered.\""),
        ("item_id", &json::string(item)),
        (
            "data",
            &format!("[{}]", pairs.collect::<Vec<_>>().join(",")),
        ),
    ])
}

fn export_orders(args: Vec<Value>) -> Answer {
    use hyscribe_sdk::wp;
    let (email, page) = personal_page(&args);
    if page == 1 {
        let note = "<a href=\"https://example.test/\">a link</a> <em>and</em> text";
        let pairs = [("Number", format!("1 of {email}")), ("Note", note.into())];
        let data = format!("[{}]", order("order-1", &pairs));
        return Ok(Value::Json(json::object(&[
            ("data", &data),
            ("done", "false"),
        ])));
    }
    let gone = |kind: &str, data: &str| wp::wp_privacy_anonymize_data(kind, data).map_err(why);
    let login = "Jö <b>é</b> &amp; %41x  y!";
    let pairs = [
        ("email", gone("email", &email)?),
        ("url", gone("url", "https://example.test/")?),
        ("ip", gone("ip", "203.0.113.9")?),
        ("date", gone("date", "2026-01-02 03:04:05")?),
        ("text", gone("text", "Some text")?),
        ("longtext", gone("longtext", "Some text")?),
        ("other", gone("other", "Some text")?),
        (
            "title",
            wp::sanitize_title("Héllo Wörld & <b>More</b> 50% \u{2013} ok").map_err(why)?,
        ),
        (
            "query",
            wp::sanitize_title_as("Héllo Wörld", "", "query").map_err(why)?,
        ),
        (
            "fallback",
            wp::sanitize_title_as("<b></b>", "none", "save").map_err(why)?,
        ),
        (
            "accents",
            wp::remove_accents("Ærøskøbing Straße").map_err(why)?,
        ),
        ("user", wp::sanitize_user(login, false).map_err(why)?),
        ("strict", wp::sanitize_user(login, true).map_err(why)?),
    ];
    let paid = order("order-1", &[("Paid", "yes".into())]);
    let data = format!("[{paid},{}]", order("order-2", &pairs));
    Ok(Value::Json(json::object(&[
        ("data", &data),
        ("done", "true"),
    ])))
}

fn export_bad(args: Vec<Value>) -> Answer {
    Ok(match personal_page(&args).1 {
        1 => Value::Text("text".into()),
        2 => Value::Json("{\"done\":true}".into()),
        3 => Value::Json("{\"data\":\"text\",\"done\":true}".into()),
        _ => Value::Json("{\"data\":[]}".into()),
    })
}

fn export_last(_: Vec<Value>) -> Answer {
    Ok(Value::Json("{\"data\":[],\"done\":true}".into()))
}

/// What an eraser answers.
fn erased(removed: bool, retained: bool, messages: &str, done: bool) -> Value {
    Value::Json(format!(
        "{{\"items_removed\":{removed},\"items_retained\":{retained},\"messages\":{messages},\"done\":{done}}}"
    ))
}

fn erase_orders(args: Vec<Value>) -> Answer {
    let (email, page) = personal_page(&args);
    let ran = Value::Text(format!("erased {email} {page}"));
    options::set("ext_ran", &ran, None).map_err(why)?;
    let messages = match page {
        1 => "[]",
        _ => "[\"Order 2 is <em>kept</em> for taxes.\"]",
    };
    Ok(erased(page == 1, page == 2, messages, page == 2))
}

fn erase_bad(args: Vec<Value>) -> Answer {
    Ok(match personal_page(&args).1 {
        1 => Value::Text("text".into()),
        2 => Value::Json("{\"items_retained\":false,\"messages\":[],\"done\":true}".into()),
        3 => Value::Json("{\"items_removed\":false,\"messages\":[],\"done\":true}".into()),
        4 => Value::Json("{\"items_removed\":false,\"items_retained\":false,\"done\":true}".into()),
        5 => erased(false, false, "\"text\"", true),
        _ => {
            Value::Json("{\"items_removed\":false,\"items_retained\":false,\"messages\":[]}".into())
        }
    })
}

fn erase_last(_: Vec<Value>) -> Answer {
    Ok(erased(false, false, "[]", true))
}

/// `wp_footer` at 19 and 21, and `wp_print_footer_scripts` at 5 and 11, while
/// `ext_hooks` is `traced-footer`: a mark of where the action runs.
fn footer_nineteen(_: Vec<Value>) -> Answer {
    text("<!--ext-wp_footer:19-->".into())
}

fn footer_twenty_one(_: Vec<Value>) -> Answer {
    text("<!--ext-wp_footer:21-->".into())
}

fn scripts_five(_: Vec<Value>) -> Answer {
    text("<!--ext-wp_print_footer_scripts:5-->".into())
}

fn scripts_eleven(_: Vec<Value>) -> Answer {
    text("<!--ext-wp_print_footer_scripts:11-->".into())
}

/// What the hooks of `traced-more` were handed, as the comments the PHP
/// plugin prints at the end of the page: bytes and their count, in atomics
/// since the guest keeps no other state (a request runs on one thread).
const NOTES_SIZE: usize = 65536;
static NOTES: [core::sync::atomic::AtomicU8; NOTES_SIZE] =
    [const { core::sync::atomic::AtomicU8::new(0) }; NOTES_SIZE];
static NOTED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// A comment noting the hook running and the JSON of its arguments, as the
/// PHP plugin's `traced-more` notes them, kept for the end of the page.
fn note(args: &[Value]) {
    let hook = hooks::current().unwrap_or_default();
    let shown: Vec<String> = args.iter().map(|arg| json_of(Some(arg))).collect();
    keep_note(&format!("<!--ext-hk:{hook}:{}-->", shown.join("|")));
}

fn keep_note(note: &str) {
    for byte in note.bytes() {
        let at = NOTED.fetch_add(1, Ordering::Relaxed);
        if let Some(slot) = NOTES.get(at) {
            slot.store(byte, Ordering::Relaxed);
        }
    }
}

/// The notes kept so far, which are then forgotten.
fn taken_notes() -> String {
    let count = NOTED.swap(0, Ordering::Relaxed).min(NOTES_SIZE);
    let bytes: Vec<u8> = NOTES[..count]
        .iter()
        .map(|byte| byte.load(Ordering::Relaxed))
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A filter of `traced-more` that notes its arguments and answers its value.
fn noted(args: Vec<Value>) -> Answer {
    note(&args);
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

/// `wp_resource_hints` after the note: a hint of its own for `preconnect`.
fn noted_hints(args: Vec<Value>) -> Answer {
    let own = r#"{"href":"https:\/\/cdn.test\/","crossorigin":"anonymous"}"#;
    match (args.first(), args.get(1)) {
        (Some(Value::Json(urls)), Some(Value::Text(relation))) if relation == "preconnect" => {
            let urls = urls.trim_end_matches(']');
            let comma = if urls.ends_with('[') { "" } else { "," };
            Ok(Value::Json(format!("{urls}{comma}{own}]")))
        }
        _ => Ok(args.into_iter().next().unwrap_or(Value::Null)),
    }
}

/// `wp_get_custom_css`: noted, with a comment naming the stylesheet after it.
fn noted_css(args: Vec<Value>) -> Answer {
    note(&args);
    let named = first(&args[1..]);
    appended(
        args.into_iter().next().unwrap_or(Value::Null),
        &format!("/*ext-css:{named}*/"),
    )
}

/// The theme's and the user's theme JSON data, with a comment added to the
/// `styles.css` the PHP plugin adds it to.
fn noted_json(args: Vec<Value>) -> Answer {
    note(&[]);
    let mark = if hooks::current().as_deref() == Some("wp_theme_json_data_user") {
        "extu"
    } else {
        "extt"
    };
    match args.first() {
        Some(Value::Json(data)) => Ok(Value::Json(with_styles_css(data, mark))),
        _ => Ok(args.into_iter().next().unwrap_or(Value::Null)),
    }
}

/// Theme JSON data with `/*mark*/` at the end of its top level `styles.css`.
fn with_styles_css(data: &str, mark: &str) -> String {
    let css = format!("\"css\":\"/*{mark}*/\"");
    match data.find("\"styles\":{") {
        Some(at) => {
            let open = at + "\"styles\":{".len();
            let comma = if data[open..].starts_with('}') {
                ""
            } else {
                ","
            };
            format!("{}{css}{comma}{}", &data[..open], &data[open..])
        }
        None => {
            let body = data.trim_end().trim_end_matches('}');
            let comma = if body.trim_end().ends_with('{') {
                ""
            } else {
                ","
            };
            format!("{body}{comma}\"styles\":{{{css}}}}}")
        }
    }
}

/// `wp_footer` at 98: the notes of the hooks the page ran.
fn notes_flush(_: Vec<Value>) -> Answer {
    // By hook, each hook's own notes in the order they came, as the PHP
    // plugin prints them.
    let all = taken_notes();
    let mut notes: Vec<&str> = all.split_inclusive("-->").collect();
    let hook = |note: &&str| note.split(':').nth(1).unwrap_or_default().to_string();
    notes.sort_by_key(hook);
    text(notes.concat())
}

fn login_scripts(_: Vec<Value>) -> Answer {
    text("<!--ext-login_enqueue_scripts-->".into())
}

/// The field a CAPTCHA extension prints in the login, lost password and
/// comment forms (the `checks` state).
fn check_field(_: Vec<Value>) -> Answer {
    text(
        "<p class=\"ext-check\"><input type=\"text\" name=\"ext_check\" value=\"\" /></p>\n".into(),
    )
}

/// The markup `wp_login_form()` has so far, then a mark.
fn check_part(args: &[Value], part: &str) -> Answer {
    text(format!("{}<!--ext-login_form_{part}-->", first(args)))
}

fn check_top(args: Vec<Value>) -> Answer {
    check_part(&args, "top")
}

fn check_middle(args: Vec<Value>) -> Answer {
    check_part(&args, "middle")
}

fn check_bottom(args: Vec<Value>) -> Answer {
    check_part(&args, "bottom")
}

/// Why the posted `ext_check` is refused: none when it is `ok`. A form that
/// does not read has no answer: an error here would let the request go on.
fn check_refusal() -> Option<&'static str> {
    let post = superglobals::post().unwrap_or_default();
    match json_field(&post, "ext_check").as_deref() {
        None => Some("The check is missing."),
        Some("ok") => None,
        Some(_) => Some("The check failed."),
    }
}

/// `authenticate` at 30: refuses a sign in with no right answer, and says
/// nothing otherwise. It is handed the user core decided on so far.
fn check_login(args: Vec<Value>) -> Answer {
    let given = args.first().cloned().unwrap_or(Value::Null);
    let decided = matches!(&given, Value::Json(json) if json.contains("\"errors\""));
    let username = args.get(1).and_then(Value::text).unwrap_or_default();
    if decided || username.is_empty() {
        return Ok(given);
    }
    match check_refusal() {
        Some(reason) => {
            let error = format!("<strong>Error:</strong> {reason}");
            Ok(Value::Json(format!(
                "{{\"errors\":{{\"ext_check\":[{}]}},\"error_data\":[]}}",
                json::string(&error)
            )))
        }
        None => Ok(given),
    }
}

/// A user's ID and login, as the PHP plugin prints them.
fn who(user: Option<&Value>) -> String {
    let Some(Value::Json(user)) = user else {
        return String::new();
    };
    let id = member(user, "ID").trim_matches('"');
    let data = member(user, "data");
    format!(
        "{id} {}",
        json_field(data, "user_login").unwrap_or_default()
    )
}

/// `wp_authenticate_user` in the `checks-user` state: the same check, before
/// core looks at the password, which it says if it was handed one.
fn held_user(args: Vec<Value>) -> Answer {
    let given = args.first().cloned().unwrap_or(Value::Null);
    let password = args.get(1).and_then(Value::text).unwrap_or("none");
    match check_refusal() {
        Some(reason) => {
            let error = json::string(&format!("{reason} {}{password}", who(Some(&given))));
            Ok(Value::Json(format!(
                "{{\"errors\":{{\"ext_check\":[{error}]}},\"error_data\":[]}}"
            )))
        }
        None => Ok(given),
    }
}

/// `wp_login_failed`: the name and the codes of its error, for the screen.
fn held_failed(args: Vec<Value>) -> Answer {
    let name = args.first().and_then(Value::text).unwrap_or_default();
    let errors = match args.get(1) {
        Some(Value::Json(error)) => member(error, "errors"),
        _ => "",
    };
    let mut codes = Vec::new();
    let mut rest = errors.trim_start_matches('{');
    while let Some((code, after)) = rest
        .strip_prefix('"')
        .and_then(|rest| rest.split_once("\":"))
    {
        codes.push(code.to_string());
        rest = after.split_once("],").map_or("", |(_, next)| next);
    }
    let name = format::esc_html(name);
    keep_note(&format!(
        "<span class=\"ext-failed\">{name} {}</span>",
        codes.join(" ")
    ));
    Ok(Value::Null)
}

/// `login_errors`: what failed, then a script core takes out.
fn held_errors(args: Vec<Value>) -> Answer {
    let more = format!("{}<script>ext</script>", taken_notes());
    appended(args.into_iter().next().unwrap_or(Value::Null), &more)
}

/// `resetpass_form`: a mark naming the user whose password is reset.
fn held_reset(args: Vec<Value>) -> Answer {
    text(format!("<!--ext-resetpass_form {}-->", who(args.first())))
}

/// `authenticate` at 30 as a check should be written: it refuses before it
/// looks at the user it is handed, so its answer never depends on core's.
fn check_first(args: Vec<Value>) -> Answer {
    let given = args.first().cloned().unwrap_or(Value::Null);
    let username = args.get(1).and_then(Value::text).unwrap_or_default();
    match check_refusal() {
        Some(reason) if !username.is_empty() => {
            let error = format!("<strong>Error:</strong> {reason}");
            Ok(Value::Json(format!(
                "{{\"errors\":{{\"ext_check\":[{}]}},\"error_data\":[]}}",
                json::string(&error)
            )))
        }
        _ => Ok(given),
    }
}

/// `lostpassword_errors`: adds the refusal to the errors core found.
fn check_lost(args: Vec<Value>) -> Answer {
    let given = args.first().cloned().unwrap_or(Value::Null);
    match (&given, check_refusal()) {
        (Value::Json(json), _) if json.contains("\"errors\":{\"") => Ok(given),
        (_, Some(reason)) => {
            let error = format!("<strong>Error:</strong> {reason}");
            Ok(Value::Json(format!(
                "{{\"errors\":{{\"ext_check\":[{}]}},\"error_data\":[]}}",
                json::string(&error)
            )))
        }
        _ => Ok(given),
    }
}

/// `pre_comment_on_post` in the `checks-low` state: a refusal with a status
/// below 400, which the host does not take.
fn check_low(_: Vec<Value>) -> Answer {
    admin::wp_die("Too gentle.", "Comment Submission Failure", 200).map_err(why)?;
    Ok(Value::Null)
}

/// `authenticate` and `lostpassword_errors` in the `checks-read` state: an
/// error whose message is what the extension reads of the request.
fn check_read(args: Vec<Value>) -> Answer {
    let (username, password) = (args.get(1), args.get(2));
    let referer = superglobals::server("HTTP_REFERER").map_err(why)?;
    let referer = String::from_utf8_lossy(&referer.unwrap_or_default()).into_owned();
    let absent = |name: &str| superglobals::server(name).ok().flatten().is_none();
    let cookie = superglobals::cookie("pwd").ok().flatten().is_none();
    let none = |ok: bool| if ok { "none" } else { "some" };
    let (body, query) = (absent("HTTP_RAW_POST_DATA"), absent("QUERY_STRING"));
    let seen = format!(
        "body={} query={} cookie={} post={} get={} request={} referer={referer} args={username:?} {password:?}",
        none(body),
        none(query),
        none(cookie),
        superglobals::post().map_err(why)?,
        superglobals::get().map_err(why)?,
        superglobals::request().map_err(why)?,
    );
    Ok(Value::Json(format!(
        "{{\"errors\":{{\"ext_read\":[{}]}},\"error_data\":[]}}",
        json::string(&seen)
    )))
}

/// `pre_comment_on_post`: refuses a comment with no right answer.
fn check_comment(_: Vec<Value>) -> Answer {
    if let Some(reason) = check_refusal() {
        admin::wp_die(reason, "Comment Submission Failure", 403).map_err(why)?;
    }
    Ok(Value::Null)
}

fn register_form_mark(_: Vec<Value>) -> Answer {
    text("<!--ext-register_form-->".into())
}

/// The `wp_mail` array with `(edited) ` before its subject and a second
/// recipient added to its `to`, which the hooks are handed as a string.
fn edited(atts: &str) -> String {
    let atts = atts.replace("\"subject\":\"", "\"subject\":\"(edited) ");
    let Some((head, rest)) = atts.split_once("\"to\":\"") else {
        return atts;
    };
    let (to, tail) = rest.split_once('"').unwrap_or((rest, ""));
    format!("{head}\"to\":[\"{to}\",\"b@example.test\"]{tail}")
}

/// What `wp_mail()` answers in a cron event, a line for each message: two
/// messages, one and then a fault, sixty or one of three megabytes.
fn event_mail(mode: &str) -> Value {
    let message = |n: usize, body: String| Message {
        to: vec![format!("n{n}@example.test")],
        subject: format!("Event {n}"),
        body,
        headers: Vec::new(),
        attachments: Vec::new(),
    };
    let count = match mode {
        "mail" => 2,
        "mail-many" => 60,
        _ => 1,
    };
    let body = |n: usize| match mode {
        "mail-big" => "x".repeat(3 << 20),
        _ => format!("Body {n}"),
    };
    let sent: Vec<String> = (0..count)
        .map(|n| format!("{:?}", mail::send(&message(n, body(n)))))
        .collect();
    if mode == "mail-fault" {
        core::arch::wasm32::unreachable();
    }
    Value::Text(sent.join("\n"))
}

/// What a cookie, a header and `nocache_headers()` answer where no answer
/// is sent, a line each.
fn unsent() -> Value {
    let sent = [
        headers::set_cookie("ext_c_1", b"1", 0),
        headers::header("X-Ext-Sent", "1"),
        headers::nocache_headers(),
    ];
    Value::Text(sent.map(|sent| format!("{sent:?}\n")).concat())
}

/// The events activation schedules while `ext_hooks` is `cron`, as the PHP
/// plugin does: a recurring one, a single one and its duplicate, and one
/// cleared, then what clearing and `wp_next_scheduled()` answered.
fn schedule_events() -> Result<(), SdkError> {
    let one = [Value::Text("x".into())];
    cron::schedule(4_102_444_800, Some("daily"), "ext_event", &one)?;
    cron::schedule(4_102_444_900, None, "ext_event", &[])?;
    cron::schedule(4_102_445_000, None, "ext_event", &[])?;
    cron::schedule(4_102_448_400, None, "ext_event", &[Value::Int(2)])?;
    let cleared = cron::unschedule("ext_event", &[Value::Int(2)])?;
    let next = cron::next("ext_event", &one).map_or(String::new(), |at| at.to_string());
    options::add(
        "ext_locale",
        &Value::Text(format!("{cleared} {next}")),
        None,
    )
    .map(drop)
}

/// The events activation schedules while `ext_hooks` is `recurrence`, as the
/// PHP plugin does: one of each recurrence the manifest adds, one of a
/// recurrence nobody added, which is refused, then which of them the site
/// knows, in a name order.
fn schedule_recurrences() -> Result<(), SdkError> {
    let one = [Value::Text("x".into())];
    cron::schedule(4_102_444_800, Some("ext_minute"), "ext_event", &[])?;
    cron::schedule(4_102_444_860, Some("ext_week"), "ext_event", &one)?;
    let missing = cron::schedule(4_102_444_920, Some("ext_missing"), "ext_event", &[]);
    let mut known: Vec<String> = cron::schedules()
        .into_iter()
        .filter(|(name, _)| name.starts_with("ext_"))
        .map(|(name, seconds)| format!("{name}={seconds}"))
        .collect();
    known.sort();
    let kept = if missing.is_ok() {
        "scheduled"
    } else {
        "refused"
    };
    options::add(
        "ext_locale",
        &Value::Text(format!("{kept} {}", known.join(" "))),
        None,
    )
    .map(drop)
}

/// A parent plugin's form (ADR 0035): each word of the body is a tag, and
/// the tag's markup is what another extension's filter named after it
/// answers, as Contact Form 7's add-on answers for a tag it added. A word
/// no extension answers for is left as a comment. Only text and JSON text
/// cross, and a callback that faults leaves its tag empty.
fn parent_form(args: Vec<Value>) -> Answer {
    let body = first(&args);
    let mut page = String::new();
    for name in body.split(' ').filter(|name| !name.is_empty()) {
        let hook = format!("ext_form_tag_render_{name}");
        if !hooks::has_filter(&hook) {
            page.push_str(&format!("<!-- no tag {name} -->"));
            continue;
        }
        let options = json::object(&[("value", &json::string("3"))]);
        let given = [Value::Text(name.to_string()), Value::Json(options)];
        let markup = hooks::filter::<Guest>(&hook, Value::Text(String::new()), &given);
        page.push_str(markup.text().unwrap_or_default());
    }
    text(page)
}

/// A parent plugin's widget (ADR 0035), as Elementor's add-on gives one:
/// what the widget's controls filter adds to the parent's own list, and
/// the markup its render filter answers from the settings the parent
/// chose to hand over.
fn parent_widget(args: Vec<Value>) -> Answer {
    let name = first(&args);
    let render = format!("ext_widget_render_{name}");
    if !hooks::has_filter(&render) {
        return text(String::new());
    }
    let own = Value::Json(r#"[{"name":"width","type":"number","default":100}]"#.into());
    let controls = hooks::filter::<Guest>(&format!("ext_widget_controls_{name}"), own, &[]);
    let settings = Value::Json(r#"{"title":"Hi <b>","width":100}"#.into());
    let markup = hooks::filter::<Guest>(
        &render,
        Value::Text(String::new()),
        &[Value::Text(name), settings],
    );
    let controls = match controls {
        Value::Json(list) => list,
        _ => String::new(),
    };
    text(format!("{controls} {}", markup.text().unwrap_or_default()))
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

/// Why its activation refuses with `refuse`, as the PHP plugin's `wp_die()` says.
const REFUSED: &str = "HyScribe Test refuses: <b>no</b> & stop.";

/// What the option `ext_hooks` holds: whether the page hooks change the
/// page, and `trap` or `refuse` to misbehave, activation included.
/// The own table, as the plugin it stands in for makes it (ADR 0025).
const LOG: &str = "ext_log";

/// `dbDelta()` of the own table, the PHP plugin's statement.
fn log_table() -> Result<Vec<String>, SdkError> {
    let table = db::table(LOG)?;
    let collate = db::charset_collate()?;
    db::delta(&format!(
        "CREATE TABLE {table} (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n  \
         created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n  \
         level varchar(20) NOT NULL DEFAULT 'info',\n  message longtext NOT NULL,\n  \
         PRIMARY KEY  (id),\n  KEY level (level)\n) {collate};"
    ))
}

/// The `db` calls outside a lifecycle export, the first argument naming
/// the table they drop and empty.
fn db_round(args: Vec<Value>) -> Answer {
    let name = match args.first() {
        Some(Value::Text(name)) if name == "shop" => return shop_round(),
        Some(Value::Text(name)) if name == "comments" => return comments_round(),
        Some(Value::Text(name)) if name == "comment_status" => {
            return rounds(&[
                &comments::set_status(3, "spam"),
                &comments::set_status(3, "hold"),
                &comments::set_status(4, "approve"),
                &comments::set_status(5, "trash"),
                &comments::set_status(3, "later"),
            ]);
        }
        Some(Value::Text(name)) if name == "comment_delete" => {
            return rounds(&[
                &comments::delete(3, true),
                &comments::delete(4, false),
                &comments::delete(5, true),
            ]);
        }
        Some(Value::Text(name)) if name == "comment_marks" => {
            return rounds(&[
                &comments::spam(3),
                &comments::unspam(3),
                &comments::trash(4),
                &comments::untrash(5),
            ]);
        }
        Some(Value::Text(name)) if name == "public_files" => {
            return rounds(&[
                &uploads::put_file("ext_uploads/a.css", b"a{}"),
                &uploads::put_file("ext_uploads/a.html", b"<b>"),
                &uploads::put_file("elsewhere/a.css", b"a{}"),
                &uploads::delete_file("ext_uploads/a.css"),
                &uploads::sideload("ext_uploads", "b.txt", b"b"),
            ]);
        }
        Some(Value::Text(name)) if name == "unported" => {
            let input = r#"{"post_type":"ext_item","tax_input":{"ext_odd":["a"]}}"#;
            return rounds(&[&posts::insert(input)]);
        }
        Some(Value::Text(name)) if name == "shape" => return shape_round(&args),
        Some(Value::Text(name)) => name.clone(),
        _ => LOG.into(),
    };
    rounds(&[
        &db::prefix(),
        &db::charset_collate(),
        &db::delta(""),
        &db::drop(&name),
        &db::truncate(&name),
    ])
}

/// What `SHOW TABLES LIKE`, `SHOW COLUMNS ... LIKE` and `SHOW INDEX` answer
/// for the own table named second and the column named third, tab
/// separated, as `reference/db/shape-golden.php` prints PHP's: whether the
/// table is there, whether it has the column, and each index with its
/// columns and `U` or `N`, or the error.
fn shape_round(args: &[Value]) -> Answer {
    let table = db::table(&first_of(args, 1)).map_err(why)?;
    let column = first_of(args, 2);
    let flag = |asked: Result<bool, SdkError>| match asked {
        Ok(yes) => u8::from(yes).to_string(),
        Err(error) => format!("error:{}", why(error)),
    };
    let indexes = match db::indexes(&table) {
        Ok(indexes) => {
            let shown = |(name, columns, unique): (String, Vec<String>, bool)| {
                format!(
                    "{name}({}){}",
                    columns.join(","),
                    if unique { "U" } else { "N" }
                )
            };
            indexes.into_iter().map(shown).collect::<Vec<_>>().join(";")
        }
        Err(error) => format!("error:{}", why(error)),
    };
    text(format!(
        "{}\t{}\t{indexes}",
        flag(db::table_exists(&table)),
        flag(db::column_exists(&table, &column))
    ))
}

/// What `init` reads of its own data: `taxonomies` registers a taxonomy for
/// the transient `ext_cache`'s value and the `level` of each row of its own
/// table, `transient` registers the type its
/// transient `ext_cache` names, `rows` one type when its own table has any
/// rows; `write` and `posts` register a type when a `DELETE` of its own
/// table and a `SELECT` of `posts` are refused at load.
fn init_rows(from: &str) -> Result<(), SdkError> {
    let mut wpdb = db::Db::default();
    let refused = match from {
        // A taxonomy for the transient's value and each row's `level`.
        "taxonomies" => {
            let mut names = Vec::new();
            if let Some(Value::Text(name)) = transients::get("ext_cache")? {
                names.push(name);
            }
            let query = format!("SELECT level FROM {} ORDER BY id", db::table("ext_log")?);
            if let db::Results::Numbered(rows) = wpdb.get_results(query, db::Output::ArrayN) {
                for row in rows {
                    if let Some(Some(level)) = row.first() {
                        names.push(String::from_utf8_lossy(level).into_owned());
                    }
                }
            }
            for name in names {
                content::register_taxonomy(&name, &[], r#"{"show_in_rest":true}"#)?;
            }
            return Ok(());
        }
        "transient" => {
            if let Some(Value::Text(name)) = transients::get("ext_cache")? {
                content::register_post_type(&name, "{}")?;
            }
            return Ok(());
        }
        "rows" => {
            // Twice, which `init` keeps one record of.
            let first = format!("SELECT id FROM {}", db::table("ext_log")?);
            wpdb.get_results(first, db::Output::ArrayN);
            let rows = wpdb.get_results(
                format!("SELECT id FROM {}", db::table("ext_log")?),
                db::Output::ArrayN,
            );
            return match rows {
                db::Results::Numbered(rows) if !rows.is_empty() => {
                    content::register_post_type("ext_stored", "{}")
                }
                _ => Ok(()),
            };
        }
        "lock" => matches!(
            wpdb.get_results(format!("SELECT id FROM {} FOR UPDATE", db::table("ext_log")?), db::Output::ArrayN),
            db::Results::Numbered(rows) if rows.is_empty()
        ),
        "write" => wpdb
            .query(format!("DELETE FROM {}", db::table("ext_log")?))
            .is_none(),
        _ => matches!(
            wpdb.get_results(format!("SELECT ID FROM {}", db::table("posts")?), db::Output::ArrayN),
            db::Results::Numbered(rows) if rows.is_empty()
        ),
    };
    match refused {
        true => content::register_post_type(
            if from == "write" {
                "ext_doc"
            } else {
                "ext_gadget"
            },
            "{}",
        ),
        false => Ok(()),
    }
}

/// What `$wpdb` kept of a statement, its rows as text.
fn kept(wpdb: &db::Db, returned: &dyn Debug, rows: &[Vec<db::Field>]) -> String {
    let field = |field: &db::Field| {
        field
            .as_ref()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    };
    let rows: Vec<Vec<Option<String>>> = rows
        .iter()
        .map(|row| row.iter().map(field).collect())
        .collect();
    format!(
        "{returned:?} rows={rows:?} error={:?} query={:?} id={} affected={} num={}",
        wpdb.last_error, wpdb.last_query, wpdb.insert_id, wpdb.rows_affected, wpdb.num_rows
    )
}

/// `$wpdb`'s calls: the first argument a statement, run through
/// `get_results( ..., ARRAY_N )`, prepared with the rest when there are
/// any; or `helpers`, each helper and `get_*` call on the own table in turn.
fn sql_round(args: Vec<Value>) -> Answer {
    let mut wpdb = db::Db::default();
    let query = first(&args);
    if query == "transaction" {
        return transaction_round(args.get(1).and_then(Value::text).unwrap_or_default());
    }
    if query != "helpers" {
        let statement = match args.get(1..) {
            Some(rest) if !rest.is_empty() => db::prepare(&query, rest),
            _ => db::Prepared::from(query),
        };
        let rows = match wpdb.get_results(statement, db::Output::ArrayN) {
            db::Results::Numbered(rows) => rows,
            _ => Vec::new(),
        };
        return text(kept(&wpdb, &(), &rows));
    }
    let table = db::table(LOG).map_err(why)?;
    let mut steps = Vec::new();
    let row = |message: &str| {
        [
            ("level", Value::from("info")),
            ("message", Value::from(message)),
        ]
    };
    let inserted = wpdb.insert(&table, &row("one"), &[]);
    steps.push(kept(&wpdb, &inserted, &[]));
    let replaced = wpdb.replace(
        &table,
        &[("id", Value::Int(1)), ("message", "two".into())],
        &["%d"],
    );
    steps.push(kept(&wpdb, &replaced, &[]));
    let set = [("level", Value::from("warn"))];
    let updated = wpdb.update(&table, &set, &[("id", Value::Int(1))], &[], &["%d"]);
    steps.push(kept(&wpdb, &updated, &[]));
    let like = db::prepare(
        &format!("SELECT message FROM {table} WHERE message LIKE %s"),
        &[Value::Text(format!("%{}%", db::esc_like("w")))],
    );
    let var = wpdb.get_var(like.clone(), 0, 0);
    steps.push(kept(&wpdb, &var.map(String::from_utf8), &[]));
    let col = wpdb.get_col(format!("SELECT id, level FROM {table}"), 1);
    steps.push(kept(&wpdb, &col.len(), &[col]));
    let row = wpdb.get_row(like, 0).map(|row| row.values());
    steps.push(kept(&wpdb, &(), &[row.unwrap_or_default()]));
    let deleted = wpdb.delete(&table, &[("id", Value::Int(1))], &[]);
    steps.push(kept(&wpdb, &deleted, &[]));
    let counted = wpdb.query(format!("SELECT COUNT(*) FROM {table}"));
    steps.push(kept(&wpdb, &counted, &[]));
    text(steps.join("\n"))
}

/// A row added to the own table in a transaction, which then ends as `how`
/// says: what the transaction answered.
fn transaction_round(how: &str) -> Answer {
    let table = db::table(LOG).map_err(why)?;
    let add = || {
        let mut wpdb = db::Db::default();
        let added = wpdb.insert(&table, &[("message", Value::from(how))], &["%s"]);
        added.map(drop).ok_or(SdkError::Failed(wpdb.last_error))
    };
    let ended = match how {
        "left" => db::begin().and_then(|begun| add().map(|()| begun)),
        "twice" => db::transaction(Ok).and_then(|begun| db::commit().map(|()| begun)),
        "back" => db::rollback().map(|()| db::Begun::Transaction),
        how => db::transaction(|begun| {
            add()?;
            match how {
                "trap" => trap(Vec::new()).map(|_| begun).map_err(SdkError::Failed),
                "loop" => spin(Vec::new()).map(|_| begun).map_err(SdkError::Failed),
                "error" => Err(SdkError::Invalid("undone".into())),
                "nested" => db::transaction(Ok),
                "truncate" => db::truncate(LOG).map(|()| begun),
                "statement" => {
                    let mut wpdb = db::Db::default();
                    let emptied = wpdb.query(format!("TRUNCATE TABLE {table}"));
                    emptied
                        .map(|_| begun)
                        .ok_or(SdkError::Invalid(wpdb.last_error))
                }
                _ => Ok(begun),
            }
        }),
    };
    text(format!("{ended:?}"))
}

/// The index the manifest declares on `wp_comments`.
const INDEX: &str = "comments.ext_idx_type";

/// Whether `asked` changed the table, kept in the option `ext`.
fn index_round(asked: Result<bool, SdkError>) -> Result<(), String> {
    let changed = Value::Bool(asked.map_err(why)?);
    options::set("ext", &changed, None).map(drop).map_err(why)
}

/// A helper of `$wpdb` on the table `ext_fields`, as a line of
/// `reference/db/fields.list` asks: the helper, two columns and their
/// values, a condition's column and value (`-` for none); what it answered
/// and `last_error`, tab separated.
fn fields_round(args: Vec<Value>) -> Answer {
    let given: Vec<&str> = (0..7)
        .map(|at| args.get(at).and_then(Value::text).unwrap_or("-"))
        .collect();
    let column = |at: usize| (given[at] != "-").then(|| (given[at], Value::from(given[at + 1])));
    let data: Vec<(&str, Value)> = [1, 3].into_iter().filter_map(column).collect();
    let at: Vec<(&str, Value)> = column(5).into_iter().collect();
    let table = db::table("ext_fields").map_err(why)?;
    let mut wpdb = db::Db::default();
    let answered = match given[0] {
        "insert" => wpdb.insert(&table, &data, &[]),
        "replace" => wpdb.replace(&table, &data, &[]),
        "update" => wpdb.update(&table, &data, &at, &[], &[]),
        _ => wpdb.delete(&table, &at, &[]),
    };
    let answered = answered.map_or("false".to_string(), |rows| rows.to_string());
    text(format!("{answered}\t{}", wpdb.last_error))
}

/// The rows activation writes in the `rows` state, as the PHP plugin writes
/// them: to the own table with each helper and a prepared statement, and a
/// post's meta (ADR 0025's writes to core tables).
fn log_rows() -> Result<(), String> {
    let table = db::table(LOG).map_err(why)?;
    let mut wpdb = db::Db::default();
    let row = |id: i64, at: &str, level: &str, message: &str| {
        let id = (id > 0).then_some(("id", Value::Int(id)));
        let fields = [
            ("created", Value::from(at)),
            ("level", level.into()),
            ("message", message.into()),
        ];
        id.into_iter().chain(fields).collect::<Vec<_>>()
    };
    let wrote = [
        wpdb.insert(
            &table,
            &row(0, "2026-12-01 10:00:00", "info", "from insert"),
            &[],
        ),
        wpdb.query(db::prepare(
            &format!("INSERT INTO {table} (created, level, message) VALUES (%s, %s, %s)"),
            &[
                "2026-12-01 10:00:01".into(),
                "debug".into(),
                "from query".into(),
            ],
        )),
        wpdb.replace(
            &table,
            &row(3, "2026-12-01 10:00:02", "info", "from replace"),
            &["%d", "%s", "%s", "%s"],
        ),
        wpdb.update(
            &table,
            &[("level", "warn".into())],
            &[("message", "from insert".into())],
            &[],
            &[],
        ),
        wpdb.insert(
            &db::table("postmeta").map_err(why)?,
            &[
                ("post_id", Value::Int(1)),
                ("meta_key", "_ext_sql".into()),
                ("meta_value", "from sql".into()),
            ],
            &[],
        ),
    ];
    match wrote.iter().all(Option::is_some) {
        true => Ok(()),
        false => Err(wpdb.last_error),
    }
}

/// The WordPress capabilities its shop role holds, as a store plugin gives
/// its manager: the editor's but `unfiltered_html`, and a few more.
const SHOP_CAPS: [&str; 39] = [
    "level_9",
    "level_8",
    "level_7",
    "level_6",
    "level_5",
    "level_4",
    "level_3",
    "level_2",
    "level_1",
    "level_0",
    "read",
    "read_private_pages",
    "read_private_posts",
    "edit_posts",
    "edit_pages",
    "edit_published_posts",
    "edit_published_pages",
    "edit_private_pages",
    "edit_private_posts",
    "edit_others_posts",
    "edit_others_pages",
    "publish_posts",
    "publish_pages",
    "delete_posts",
    "delete_pages",
    "delete_private_pages",
    "delete_private_posts",
    "delete_published_pages",
    "delete_published_posts",
    "delete_others_posts",
    "delete_others_pages",
    "manage_categories",
    "manage_links",
    "moderate_comments",
    "upload_files",
    "export",
    "import",
    "list_users",
    "edit_theme_options",
];

/// A page as a store plugin creates its own on activation.
fn shop_page(slug: &str, title: &str, content: &str) -> Result<u64, SdkError> {
    posts::insert(&format!(
        r#"{{"post_status":"publish","post_type":"page","post_author":1,"post_name":"{slug}","post_title":"{title}","post_content":"{content}","post_parent":0,"comment_status":"closed"}}"#
    ))
}

/// The shop page made where the option holds none that is published, as a
/// store plugin's setup makes the pages a shop misses.
fn missing_shop_page() -> Result<(), SdkError> {
    if let Some(Value::Text(held)) = options::get("ext_shop_page")?
        && let Value::Json(post) = context::get("get_post", &[Value::Int(int(&held) as i64)])?
        && json_field(&post, "post_status").as_deref() == Some("publish")
    {
        return Ok(());
    }
    let id = shop_page(
        "shop",
        "Shop",
        "<!-- wp:paragraph --><p>Shop</p><!-- /wp:paragraph -->",
    )?;
    options::set("ext_shop_page", &Value::Int(id as i64), None).map(drop)
}

/// What a term write answered, as the PHP plugin keeps it: whether its term
/// is `term`, or the error's code and whether the term it names is.
fn term_kept(written: Result<(u64, u64), terms::TermError>, term: u64) -> String {
    match written {
        Ok((term_id, _)) => (term_id == term).to_string(),
        Err((code, existing)) => format!("{code} {}", existing == term),
    }
}

/// The role, pages and terms activation writes while `ext_hooks` is
/// `shop`, as the PHP plugin writes them, keeping in `ext_locale` what
/// each call answered, by the IDs it answered rather than their values.
fn open_shop() -> Result<(), SdkError> {
    let caps: Vec<(&str, bool)> = SHOP_CAPS.iter().map(|cap| (*cap, true)).collect();
    roles::add("ext_shop", "Shop manager", &caps)?;
    roles::add_cap("ext_shop", "ext_manage", true)?;
    roles::add_cap("administrator", "ext_manage", true)?;
    let shop = shop_page("shop", "Shop", "")?;
    let cart = shop_page(
        "cart",
        "Cart",
        "<!-- wp:shortcode -->[ext]<!-- /wp:shortcode -->",
    )?;
    let (clothing, clothing_tt) =
        terms::insert("ext_cat", "Clothing", "{}")?.map_err(|(code, _)| SdkError::Failed(code))?;
    let shirts = format!(r#"{{"parent":{clothing},"description":"Tops \\o/"}}"#);
    let (shirts, _) =
        terms::insert("ext_cat", "Shirts", &shirts)?.map_err(|(code, _)| SdkError::Failed(code))?;
    let renamed = terms::update(
        "ext_cat",
        shirts,
        r#"{"name":"T-shirts","slug":"t-shirts"}"#,
    )?;
    let (old, _) =
        terms::insert("ext_cat", "Old", "{}")?.map_err(|(code, _)| SdkError::Failed(code))?;
    let again = terms::insert("ext_cat", "Clothing", "{}")?;
    meta::add(
        ObjectKind::Term,
        clothing,
        "_ext_order",
        &Value::Text("1".into()),
        false,
    )?;
    let deleted = terms::delete("ext_cat", old)?;
    let item = posts::insert(&format!(
        r#"{{"post_type":"ext_item","post_status":"publish","post_title":"Shirt","tax_input":{{"ext_cat":[{shirts}]}}}}"#
    ))?;
    let set = terms::set_object_terms(item, &format!("[{clothing}]"), "ext_cat", true)?;
    let kept = format!(
        "{} {} {} {deleted} {}",
        cart - shop,
        term_kept(renamed, shirts),
        term_kept(again, clothing),
        set == Ok(vec![clothing_tt])
    );
    options::add("ext_locale", &Value::Text(kept), None).map(drop)
}

/// The comments activation inserts while `ext_hooks` is `reviews`, as the
/// PHP plugin inserts them, keeping in `ext_locale` what each call answered.
fn open_reviews() -> Result<(), SdkError> {
    let review = |author: &str, content: &str| {
        format!(
            r#"{{"comment_post_ID":1,"comment_type":"review","comment_author":"{author}","comment_author_email":"{author}@example.com","comment_author_url":"","comment_content":"{content}","comment_author_IP":"127.0.0.1","comment_agent":"HyScribe Test"}}"#
        )
    };
    let raw = comments::insert(&review("ann", "Raw <script>x</script> text"))?;
    let new = comments::new(&review("bob", "Great <b>stuff</b>"))?;
    let again = comments::new(&review("bob", "Great <b>stuff</b>"))?;
    let kept = format!(
        "{} {} {}",
        raw > 0,
        new.is_ok(),
        again.err().unwrap_or_else(|| "false".into())
    );
    options::add("ext_locale", &Value::Text(kept), None).map(drop)
}

/// `preprocess_comment` while `ext_hooks` is `reviews`: a comment is a
/// review, as a shop makes one posted on a product.
fn review_type(args: Vec<Value>) -> Answer {
    let data = args.into_iter().next().unwrap_or(Value::Null);
    if switched().as_deref() != Some("reviews") {
        return Ok(data);
    }
    let kind = |kind: &str| format!("\"comment_type\":\"{kind}\"");
    Ok(match data {
        Value::Json(data) => Value::Json(data.replace(&kind("comment"), &kind("review"))),
        data => data,
    })
}

/// `comment_post` while `ext_hooks` is `reviews`: the rating posted with the
/// form, 1 to 5, kept in the comment's meta.
fn review_rating(args: Vec<Value>) -> Answer {
    let (Some(Value::Int(id)), Some("reviews")) = (args.first(), switched().as_deref()) else {
        return Ok(Value::Null);
    };
    let post = superglobals::post().map_err(why)?;
    let posted = post
        .split_once("\"rating\":\"")
        .and_then(|(_, rest)| rest.split_once('"'));
    let rating = posted.and_then(|(rating, _)| rating.parse().ok());
    if let Some(rating @ 1..=5) = rating {
        meta::add(
            ObjectKind::Comment,
            *id as u64,
            "_ext_rating",
            &Value::Int(rating),
            true,
        )
        .map_err(why)?;
    }
    Ok(Value::Null)
}

/// The comment hooks while `ext_hooks` is `commenter`: the hook, the user it
/// runs for and whether they may edit posts, appended to `ext_ran`.
fn commenter(args: Vec<Value>) -> Answer {
    let ran = options::get("ext_ran").map_err(why)?;
    let ran = ran.as_ref().and_then(Value::text).unwrap_or_default();
    let hook = hooks::current().unwrap_or_default();
    let (user, can) = (auth::current_user(), auth::can("edit_posts", &[]));
    let ran = format!("{ran}{hook} {user} {};", u8::from(can));
    options::set("ext_ran", &Value::Text(ran), None).map_err(why)?;
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

/// The comment inserts outside an action and the lifecycle, and what their
/// grants and keys refuse.
fn comments_round() -> Answer {
    let long = "a".repeat(246);
    let review = |extra: &str| format!(r#"{{"comment_post_ID":7,"comment_type":"review"{extra}}}"#);
    rounds(&[
        &comments::insert(&review(r#","comment_content":"Good","comment_author":"A""#)),
        &comments::new(&review(r#","comment_content":"dup""#)),
        &comments::new(&review(r#","comment_content":"fail""#)),
        &comments::new(&review(
            r#","comment_content":"Fine","comment_parent":0,"user_id":1"#,
        )),
        &comments::insert("1"),
        &comments::insert(r#"{"comment_post_ID":7,"comment_type":"comment"}"#),
        &comments::insert(r#"{"comment_post_ID":7,"comment_type":"note"}"#),
        &comments::insert(r#"{"comment_post_ID":7}"#),
        &comments::insert(r#"{"comment_post_ID":8,"comment_type":"review"}"#),
        &comments::insert(r#"{"comment_post_ID":99,"comment_type":"review"}"#),
        &comments::insert(r#"{"comment_type":"review"}"#),
        &comments::insert(&review(r#","comment_ID":5"#)),
        &comments::insert(&review(r#","comment_content":1"#)),
        &comments::insert(r#"{"comment_post_ID":"7","comment_type":"review"}"#),
        &comments::insert(r#"{"comment_post_ID":-1,"comment_type":"review"}"#),
        &comments::insert(&review(r#","comment_approved":"spam""#)),
        &comments::insert(&review(r#","comment_approved":0"#)),
        &comments::insert(&review(r#","comment_approved":2"#)),
        &comments::insert(&review(r#","comment_approved":"later""#)),
        &comments::new(&review(r#","comment_approved":1"#)),
        &comments::insert(&review(r#","comment_date":"yesterday""#)),
        &comments::insert(&review(
            r#","comment_date":"2026-12-01 10:00:00","comment_karma":-3"#,
        )),
        &comments::insert(&review(&format!(r#","comment_author":"{long}""#))),
        &comments::insert(&review(r#","comment_parent":-1"#)),
        &comments::insert(r#"{"comment_post_ID":"","comment_type":"review"}"#),
        &comments::insert(&review(r#","comment_date":"2026-12-01""#)),
    ])
}

/// The term writes and pages outside an action and the
/// lifecycle, and what their grants refuse.
fn shop_round() -> Answer {
    rounds(&[
        &terms::insert("ext_cat", "taken", "{}"),
        &terms::insert("ext_cat", "fail", r#"{"parent":2}"#),
        &terms::insert("ext_cat", "A", r#"{"parent":"2"}"#),
        &terms::insert("ext_cat", "A", r#"{"name":"B"}"#),
        &terms::insert("ext_cat", "A", r#"{"slug":1}"#),
        &terms::insert("ext_cat", "A", "1"),
        &terms::insert("category", "A", "{}"),
        &terms::insert("ext_kind_named_far_too_long_for_wp", "A", "{}"),
        &terms::update("ext_cat", 5, r#"{"name":"B","description":"C"}"#),
        &terms::update("ext_cat", 9, "{}"),
        &terms::update("ext_cat", 7, "{}"),
        &terms::delete("ext_cat", 5),
        &terms::delete("ext_cat", 6),
        &terms::delete("ext_cat", 8),
        &terms::delete("ext_cat", 9),
        &terms::set_object_terms(70, r#"[5,"Shoes",-1]"#, "ext_cat", false),
        &terms::set_object_terms(70, "5", "ext_cat", true),
        &terms::set_object_terms(70, "[]", "ext_cat", false),
        &terms::set_object_terms(70, "[true]", "ext_cat", false),
        &terms::set_object_terms(1, "5", "ext_cat", false),
        &terms::set_object_terms(5, "5", "ext_cat", false),
        &terms::set_object_terms(99, "5", "ext_cat", false),
        &terms::set_object_terms(72, "5", "ext_cat", false),
        &terms::set_object_terms(70, "5", "post_tag", false),
        &terms::set_object_terms(70, "{", "ext_cat", false),
        &terms::set_object_terms(70, "[0]", "ext_cat", false),
        &terms::set_object_terms(70, r#"["fail"]"#, "ext_cat", false),
        &posts::insert(
            r#"{"post_type":"ext_item","tax_input":{"ext_cat":[5,"Shoes",0,"","0",-1]}}"#,
        ),
        &posts::insert(r#"{"post_type":"ext_item","tax_input":{"ext_cat":"Shoes"}}"#),
        &posts::insert(r#"{"post_type":"ext_item","tax_input":{"ext_cat":-1}}"#),
        &posts::insert(r#"{"post_type":"ext_item","tax_input":{"ext_cat":[true]}}"#),
        &posts::insert(r#"{"post_type":"ext_item","tax_input":{"ext_cat":null}}"#),
        &posts::insert(r#"{"post_type":"ext_item","tax_input":"x"}"#),
        &posts::insert(r#"{"post_type":"ext_item","tax_input":{"category":[1]}}"#),
        &posts::insert(r#"{"post_type":"ext_item","post_author":1}"#),
        &posts::insert(r#"{"post_type":"page"}"#),
        &terms::count_posts("ext_tally", &[5]),
        &terms::set_count("ext_tally_set", 5, 7),
        &posts::untrash(45),
    ])
}

fn switched() -> Option<String> {
    match options::get("ext_hooks") {
        Ok(Some(Value::Text(on))) => Some(on),
        _ => None,
    }
}

/// The callback and the hooks `ext_hooks` names as `on:<callback>:<hooks>`,
/// the hooks apart by commas: for a check that does not run to its end.
fn attach_named() -> Result<(), SdkError> {
    let state = switched().unwrap_or_default();
    let Some((callback, hooks)) = state.strip_prefix("on:").and_then(|on| on.split_once(':'))
    else {
        return Ok(());
    };
    let callback = match callback {
        "trap" => Cb::Trap,
        "spin" => Cb::Spin,
        "error" => Cb::Refuse,
        "answers" => Cb::Answers,
        "scripted" => Cb::Scripted,
        _ => Cb::Echo,
    };
    let mut hooks = hooks.split(',');
    hooks.try_for_each(|hook| hooks::on_filter(hook, callback, 10, 99))
}

/// Whether `ext_hooks` asks for pages nothing of the request is read for,
/// which only their headers or a visitor's cookie keep out of the page cache.
fn unread() -> bool {
    matches!(
        switched().as_deref(),
        Some(
            "headers"
                | "nocache"
                | "public"
                | "vary"
                | "referrer"
                | "lax"
                | "range"
                | "interactivity"
                | "interactivity-visitor"
        )
    )
}

/// What `parse_request` read in this instance: the length of `$_POST`'s
/// JSON and one, 0 before it ran.
static PARSED: AtomicU32 = AtomicU32::new(0);

/// `parse_request`, where a plugin handles a form posted to the front end.
fn parsed(_: Vec<Value>) -> Answer {
    if unread() {
        return Ok(Value::Null);
    }
    let post = superglobals::post().unwrap_or_default();
    PARSED.store(post.len() as u32 + 1, Ordering::Relaxed);
    Ok(Value::Null)
}

/// `$_FILES` as JSON, each file's `tmp_name` as `TMP:` and its bytes.
fn shown_files() -> String {
    let mut files = superglobals::files().unwrap_or_default();
    let strings: Vec<String> = files
        .split('"')
        .skip(1)
        .step_by(2)
        .map(String::from)
        .collect();
    for tmp in strings {
        if let Some(bytes) = superglobals::uploaded(&tmp) {
            let shown = format!("TMP:{}", String::from_utf8_lossy(&bytes));
            files = files.replace(&json::string(&tmp), &json::string(&shown));
        }
    }
    files
}

/// The request's superglobals as the PHP plugin shows them, each file's
/// `tmp_name` as `TMP:` and its bytes.
fn form() -> String {
    let post = superglobals::post().unwrap_or_default();
    let files = shown_files();
    // PHP's JSON escapes `/`.
    let server = |name: &str| match superglobals::server(name) {
        Ok(Some(value)) => json::string(&String::from_utf8_lossy(&value)).replace('/', "\\/"),
        _ => "null".into(),
    };
    let names = ["REMOTE_ADDR", "HTTP_USER_AGENT", "HTTP_REFERER"].map(|name| (name, server(name)));
    let server = names
        .each_ref()
        .map(|(name, value)| (*name, value.as_str()));
    json::object(&[
        ("post", &post),
        ("files", &files),
        ("server", &json::object(&server)),
    ])
}

/// `body_class`: two classes added to the list, which crosses as JSON, and
/// what `parse_request` read and the form posted, if one was.
fn body_class(args: Vec<Value>) -> Answer {
    let classes = args.into_iter().next().unwrap_or(Value::Null);
    match (switched().as_deref(), classes) {
        (Some("trap"), _) => trap(Vec::new()),
        (_, classes) if unread() => Ok(classes),
        (Some(on), Value::Json(list)) => {
            let added = if on == "context" {
                context_classes()
            } else if on == "sidebar" {
                let printed = widgets::dynamic_sidebar(&Value::Text("sidebar-1".into()));
                let hex: String = printed
                    .unwrap_or_default()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                vec![format!("ext-sidebar-{hex}")]
            } else if on == "usermeta" {
                vec![format!("ext-bios-{}", bios())]
            } else if on == "userlist" {
                vec![format!("ext-list-{}", who_lists())]
            } else if on == "asks" {
                // `$_GET`, which one page's requests may differ in.
                let get = superglobals::get().map_err(why)?;
                vec![format!("ext-asks-{}", get.len())]
            } else if matches!(
                on,
                "keep"
                    | "keep-folder"
                    | "keep-media"
                    | "keep-parent"
                    | "keep-forged"
                    | "keep-twice"
                    | "keep-media-twice"
                    | "keep-sideload"
                    | "keep-sideload-filtered"
            ) {
                vec![format!("ext-kept-{}", keep(on))]
            } else {
                let calls = CALLS.fetch_add(1, Ordering::Relaxed) + 1;
                let mut added = vec!["ext-body".into(), format!("ext-n{calls}")];
                let parsed = PARSED.load(Ordering::Relaxed);
                if parsed > 0 {
                    added.push(format!("ext-parsed-{parsed}"));
                }
                let empty = |json: Result<String, SdkError>| json.is_ok_and(|json| json == "[]");
                if !empty(superglobals::post()) || !empty(superglobals::files()) {
                    added.push(format!("ext-form-{}", form()));
                }
                added
            };
            let open = list.strip_suffix(']').unwrap_or("[");
            let added: Vec<String> = added.iter().map(|class| json::string(class)).collect();
            let comma = if open.ends_with('[') { "" } else { "," };
            Ok(Value::Json(format!("{open}{comma}{}]", added.join(","))))
        }
        (_, classes) => Ok(classes),
    }
}

/// `wp_enqueue_scripts` while `ext_hooks` is `modules`: script modules as
/// the PHP plugin registers them, a classic script that imports some, and
/// the enqueues of its own and one of core's.
fn modules() -> Result<(), SdkError> {
    let module = |id: &str, src: &str, deps: &[(&str, bool)], version: Option<&str>| ScriptModule {
        id: id.into(),
        src: src.into(),
        deps: deps
            .iter()
            .map(|(dep, dynamic)| ((*dep).into(), *dynamic))
            .collect(),
        version: version.map(Into::into),
        in_footer: false,
        fetchpriority: "auto".into(),
    };
    let base = module("ext/base", "js/base.js", &[], Some("1.0"));
    assets::register_module(&base)?;
    // A module registered again keeps its first registration.
    assets::register_module(&module("ext/base", "js/other.js", &[], Some("9.0")))?;
    let deps = [
        ("ext/base", false),
        ("ext/lazy", true),
        ("@wordpress/interactivity", false),
    ];
    let view = ScriptModule {
        fetchpriority: "high".into(),
        ..module("ext/view", "js/view.js", &deps, Some("2.0"))
    };
    assets::register_module(&view)?;
    assets::register_module(&module("ext/lazy", "js/lazy.js", &[], None))?;
    assets::register_module(&module("ext/bare", "js/bare.js", &[], Some("")))?;
    let footer = ScriptModule {
        in_footer: true,
        fetchpriority: "low".into(),
        ..module(
            "ext/footer",
            "js/footer.js",
            &[("ext/bare", false)],
            Some("3.0"),
        )
    };
    assets::register_module(&footer)?;
    assets::register_module(&module(
        "ext/broken",
        "js/broken.js",
        &[("ext/nowhere", false)],
        None,
    ))?;
    assets::register_module(&module("ext/alias", "", &[], None))?;
    let classic = Asset {
        kind: AssetKind::Script,
        handle: "ext-classic".into(),
        src: "js/classic.js".into(),
        deps: Vec::new(),
        version: Some("1.0".into()),
        placement: String::new(),
    };
    assets::register(&classic)?;
    let wanted = r#"["ext/lazy",{"id":"ext/bare"},"ext/missing",7]"#;
    assets::add_data(
        AssetKind::Script,
        "ext-classic",
        "module_dependencies",
        wanted,
    )?;
    assets::enqueue(AssetKind::Script, "ext-classic")?;
    for id in [
        "ext/view",
        "ext/footer",
        "ext/broken",
        "ext/alias",
        "ext/unknown",
        "@wordpress/a11y",
    ] {
        assets::enqueue_module(id)?;
    }
    Ok(())
}

/// `wp_enqueue_scripts` while `ext_hooks` is `interactivity`: a module that
/// imports the Interactivity API, enqueued, and a configuration seeded as
/// the PHP plugin seeds it. In `interactivity-visitor` the visitor's cookie
/// is read and kept in a store of its own.
fn seeded() -> Result<(), SdkError> {
    assets::register_module(&ScriptModule {
        id: "ext/live".into(),
        src: "js/live.js".into(),
        deps: vec![("@wordpress/interactivity".into(), false)],
        version: Some("1.0".into()),
        in_footer: false,
        fetchpriority: "auto".into(),
    })?;
    assets::enqueue_module("ext/live")?;
    let config = r#"{"url":"\/cart\/","labels":{"empty":"None","full":"Some"}}"#;
    interactivity::config("hyscribe-test/cart", Some(config))?;
    interactivity::config("hyscribe-test/cart", Some(r#"{"labels":{"full":"Many"}}"#))?;
    if switched().as_deref() == Some("interactivity-visitor") {
        let who = superglobals::cookie("ext_pref")?;
        let who = who.map_or_else(
            || "guest".to_string(),
            |who| String::from_utf8_lossy(&who).into_owned(),
        );
        let data = format!("{{\"who\":{}}}", json::string(&who));
        interactivity::state("hyscribe-test/visitor", Some(data.as_str()))?;
    }
    Ok(())
}

/// `script_module_data_ext/live`: the module's own data.
fn module_data(args: Vec<Value>) -> Answer {
    let given = json_of(args.first());
    let more = r#""who":"everyone""#;
    Ok(Value::Json(match given.strip_suffix('}') {
        Some(open) if open.len() > 1 => format!("{open},{more}}}"),
        _ => format!("{{{more}}}"),
    }))
}

/// The `hyscribe-test/live` block: state merged as PHP merges it, and the
/// markup whose directives the host processes.
fn live(args: Vec<Value>) -> Answer {
    let first =
        r#"{"count":2,"label":"Cart","items":[{"id":7,"name":"Hat"},{"id":8,"name":"Mug & Cup"}]}"#;
    let second = r#"{"count":3,"items":{"1":{"name":"Cup"}},"color":"red"}"#;
    let seed = || -> Result<(), SdkError> {
        interactivity::state("hyscribe-test/cart", Some(first))?;
        interactivity::state("hyscribe-test/cart", Some(second))?;
        Ok(())
    };
    seed().map_err(why)?;
    if json_of(args.first()).contains("\"derived\":true") {
        return derived_live().map_err(why);
    }
    let context = interactivity::data_wp_context(
        r#"{"open":false,"note":"a\"b'c<d&e"}"#,
        "hyscribe-test/cart",
    );
    text(format!(
        "<section class=\"ext-live\" data-wp-interactive=\"hyscribe-test/cart\" {context}>\
         <span data-wp-text=\"state.label\">x</span>\
         <b data-wp-bind--hidden=\"!context.open\" data-wp-bind--title=\"state.label\">y</b>\
         <i data-wp-class--on=\"state.count\" data-wp-style--color=\"state.color\">z</i>\
         <ul><template data-wp-each--item=\"state.items\"><li data-wp-text=\"context.item.name\">n</li></template></ul>\
         </section>"
    ))
}

/// The block with `derived` set: state derived for each element.
fn derived_live() -> Result<Value, SdkError> {
    const CART: &str = "hyscribe-test/cart";
    for (path, callback) in [
        ("tag", Cb::DerivedTag),
        ("isCup", Cb::DerivedIsCup),
        ("heading", Cb::DerivedHeading),
        ("fails", Cb::DerivedFails),
        ("far", Cb::DerivedFar),
        ("names", Cb::DerivedNames),
        ("unread", Cb::DerivedNames),
    ] {
        interactivity::derive(CART, path, callback)?;
    }
    interactivity::state(CART, Some("{\"sum\":{\"kept\":\"k\"}}"))?;
    interactivity::derive(CART, "sum.total", Cb::DerivedTotal)?;
    interactivity::state(CART, Some("{\"box\":{},\"none\":[]}"))?;
    let context = interactivity::data_wp_context("{\"open\":false}", CART);
    Ok(Value::Text(format!(
        "<section class=\"ext-live\" data-wp-interactive=\"hyscribe-test/cart\" {context} data-wp-context---other=\"hyscribe-test/other::{{&quot;n&quot;:&quot;far&quot;}}\">\
         <p id=\"first\" data-wp-text=\"state.tag\">x</p>\
         <p id=\"second\" data-wp-text=\"state.tag\" data-wp-class--cup=\"state.isCup\">x</p>\
         <h2 data-wp-text=\"state.heading\">x</h2>\
         <b data-wp-bind--hidden=\"!state.fails\" data-wp-bind--title=\"state.fails\">x</b>\
         <b data-wp-bind--hidden=\"!state.box\" data-wp-bind--title=\"state.box\">x</b>\
         <b data-wp-bind--hidden=\"!state.none\">x</b>\
         <i data-wp-text=\"state.sum.total.value\">x</i><i data-wp-text=\"state.sum.total.list.length\">x</i><i data-wp-text=\"state.sum.kept\">x</i>\
         <i data-wp-text=\"state.far\">x</i>\
         <ul><template data-wp-each--item=\"state.items\"><li data-wp-text=\"context.item.name\" data-wp-class--cup=\"state.isCup\">n</li></template></ul>\
         <ol><template data-wp-each=\"state.names\"><li data-wp-text=\"context.item\">n</li></template></ol>\
         </section>"
    )))
}

/// The text of the first `name` in the JSON a derived state is handed.
fn json_text(value: Option<&Value>, name: &str) -> Option<String> {
    let json = json_of(value);
    let (_, rest) = json.split_once(&format!("\"{name}\":\""))?;
    rest.split('"').next().map(String::from)
}

fn derived_tag(args: Vec<Value>) -> Answer {
    text(json_text(args.get(1), "id").unwrap_or_default())
}

fn derived_is_cup(args: Vec<Value>) -> Answer {
    Ok(Value::Bool(
        json_text(args.first(), "name").as_deref() == Some("Cup"),
    ))
}

fn derived_heading(_: Vec<Value>) -> Answer {
    let state = interactivity::state("hyscribe-test/cart", None).map_err(why)?;
    let label = json_text(Some(&Value::Json(state.clone())), "label").unwrap_or_default();
    let count = if state.contains("\"count\":3") { 3 } else { 0 };
    text(format!("{label} ({count})"))
}

fn derived_fails(_: Vec<Value>) -> Answer {
    Err("No answer".into())
}

fn derived_far(args: Vec<Value>) -> Answer {
    text(json_text(args.get(2), "n").unwrap_or_default())
}

fn derived_names(_: Vec<Value>) -> Answer {
    Ok(Value::Json("[\"One\",\"Two\"]".into()))
}

fn derived_total(_: Vec<Value>) -> Answer {
    Ok(Value::Json("{\"value\":5,\"list\":[1,2]}".into()))
}

/// `ext_interactivity`: the stores of the extension's own, those it may not
/// reach, and the data it may not send.
fn interactivity_round(_: Vec<Value>) -> Answer {
    let deep = |levels: usize| format!("{}1{}", "[".repeat(levels), "]".repeat(levels));
    let deep_path = |keys: usize| vec!["a"; keys].join(".");
    let big = format!("[\"{}\"]", "a".repeat(256 << 10));
    let exact = format!("[\"{}\"]", "a".repeat((256 << 10) - 4));
    rounds(&[
        &interactivity::state("ext/cart", Some("[1,[2]]")),
        &interactivity::state("ext/cart", None),
        &interactivity::config("hyscribe-test/cart", Some("[3]")),
        &interactivity::state("ext", Some("[]")),
        &interactivity::state("core/router", Some("[]")),
        &interactivity::state("extension", None),
        &interactivity::state("ext/", None),
        &interactivity::state("", None),
        &interactivity::state("ext/a", Some("5")),
        &interactivity::state("ext/a", Some("[")),
        &interactivity::state("ext/a", Some(deep(32).as_str())).is_ok(),
        &interactivity::state("ext/a", Some(deep(33).as_str())).is_err(),
        &interactivity::state("ext/a", Some(big.as_str())).is_err(),
        &interactivity::state("ext/a", Some(exact.as_str())).is_ok(),
        &interactivity::state("ext/fail", Some("[]")),
        &interactivity::state("ext/a", Some(r#"{"a":{},"b":[],"7":[{},{"c":{}}]}"#)),
        &interactivity::state("ext/a", Some("{}")),
        &interactivity::derive("ext/a", "b.c", Cb::DerivedTag),
        &interactivity::derive("other/a", "b", Cb::DerivedTag),
        &interactivity::derive("ext/a", "", Cb::DerivedTag),
        &interactivity::derive("ext/a", "a..b", Cb::DerivedTag).is_err(),
        &interactivity::derive("ext/a", &deep_path(32), Cb::DerivedTag).is_ok(),
        &interactivity::derive("ext/a", &deep_path(33), Cb::DerivedTag).is_err(),
        &interactivity::derive("ext/a", &"a".repeat(256), Cb::DerivedTag).is_ok(),
        &interactivity::derive("ext/a", &"a".repeat(257), Cb::DerivedTag).is_err(),
        &interactivity::derive("ext/a", "fail", Cb::DerivedTag),
    ])
}

/// A stylesheet of the `blockassets` state, `version` 1.0.
fn block_style(handle: &str, src: &str) -> Asset {
    Asset {
        kind: AssetKind::Style,
        handle: handle.into(),
        src: src.into(),
        deps: Vec::new(),
        version: Some("1.0".into()),
        placement: String::new(),
    }
}

/// `enqueue_block_assets` while `ext_hooks` is `blockassets`: two
/// stylesheets, the second small enough to be inlined, and a footer script.
fn block_assets_hook(_: Vec<Value>) -> Answer {
    if switched().as_deref() != Some("blockassets") {
        return Ok(Value::Null);
    }
    let run = || -> Result<(), SdkError> {
        let style = AssetKind::Style;
        assets::register(&block_style("ext-ba-common", "css/ba-common.css"))?;
        assets::enqueue(style, "ext-ba-common")?;
        assets::register(&block_style("ext-ba-small", "css/ba-small.css"))?;
        assets::add_data(style, "ext-ba-small", "path", "css/ba-small.css")?;
        assets::enqueue(style, "ext-ba-small")?;
        assets::register(&Asset {
            kind: AssetKind::Script,
            handle: "ext-ba".into(),
            src: "js/ba.js".into(),
            deps: Vec::new(),
            version: Some("1.0".into()),
            placement: "true".into(),
        })?;
        assets::enqueue(AssetKind::Script, "ext-ba")
    };
    run().map_err(why)?;
    Ok(Value::Null)
}

/// `wp_enqueue_scripts` while `ext_hooks` is `blockassets`: a stylesheet
/// that prints after the block assets'.
fn block_late() -> Result<(), SdkError> {
    assets::register(&block_style("ext-ba-late", "css/ba-late.css"))?;
    assets::enqueue(AssetKind::Style, "ext-ba-late")
}

/// The `renderstyles` state: the stylesheet `handle`, with what it needs,
/// registered and enqueued where the page's template renders.
fn render_style(handle: &str, deps: &[&str]) -> Result<(), String> {
    if switched().as_deref() != Some("renderstyles") {
        return Ok(());
    }
    let style = |handle: &str, deps: &[&str]| {
        assets::register(&Asset {
            deps: deps.iter().map(|dep| (*dep).into()).collect(),
            ..block_style(handle, &format!("css/{handle}.css"))
        })
    };
    for dep in deps.iter().filter(|dep| **dep == "ext-rs-base") {
        style(dep, &[]).map_err(why)?;
    }
    style(handle, deps).map_err(why)?;
    assets::enqueue(AssetKind::Style, handle).map_err(why)
}

/// `pre_render_block` while `ext_hooks` is `blockassets`: the block
/// `hyscribe-test/assets` labelled `replaced` is answered with a line
/// naming its parent block.
fn pre_render(args: Vec<Value>) -> Answer {
    if switched().as_deref() != Some("blockassets") {
        return Ok(Value::Null);
    }
    let block = json_of(args.get(1));
    let named = member(&block, "blockName").replace("\\/", "/") == "\"hyscribe-test/assets\"";
    let replaced = member(member(&block, "attrs"), "label") == "\"replaced\"";
    if !(named && replaced) {
        return Ok(Value::Null);
    }
    let parent = json_of(args.get(2));
    let parent = member(&parent, "name").replace("\\/", "/");
    let parent = match parent.trim_matches('"') {
        "" => "none",
        name => name,
    };
    Ok(Value::Text(format!(
        "<p class=\"ext-pre\">replaced in {parent}</p>"
    )))
}

/// `wp_enqueue_scripts` while `ext_hooks` is `scripts`: the PHP plugin's
/// scripts, a config printed before one as Elementor prints its own, and
/// its stylesheets, an RTL one that needs another among them.
fn scripts(_: Vec<Value>) -> Answer {
    match switched().as_deref() {
        Some("scripts" | "scripts-tagged") => {}
        Some("modules") => return modules().map(|()| Value::Null).map_err(why),
        // Core's packages that carry the viewer's nonce and user.
        Some("apifetch") => {
            for handle in ["wp-api-fetch", "wp-api-request", "wp-data"] {
                assets::enqueue(AssetKind::Script, handle).map_err(why)?;
            }
            return Ok(Value::Null);
        }
        Some("interactivity" | "interactivity-visitor") => {
            return seeded().map(|()| Value::Null).map_err(why);
        }
        Some("blockassets") => return block_late().map(|()| Value::Null).map_err(why),
        Some("renderstyles") => {
            render_style("ext-rs-head", &["ext-rs-content"])?;
            render_style("ext-rs-title", &["ext-rs-base"])?;
            return Ok(Value::Null);
        }
        Some("alias") => return alias_assets(),
        _ => return Ok(Value::Null),
    }
    let register = |handle: &str, src: &str, deps: &[&str], version: Option<&str>, footer: bool| {
        assets::register(&Asset {
            kind: AssetKind::Script,
            handle: handle.into(),
            src: src.into(),
            deps: deps.iter().map(|dep| (*dep).into()).collect(),
            version: version.map(Into::into),
            placement: if footer { "true" } else { "" }.into(),
        })
    };
    let script = AssetKind::Script;
    let run = || -> Result<(), SdkError> {
        register("ext-lib", "js/lib.js", &["jquery"], Some("1.0"), false)?;
        assets::add_inline(script, "ext-lib", "var extConfig = {\"a\":1};", true)?;
        register("ext-app", "js/app.js", &["ext-lib"], Some("2.0"), true)?;
        assets::add_data(script, "ext-app", "strategy", "defer")?;
        assets::add_inline(script, "ext-app", "extApp();", false)?;
        assets::set_script_translations("ext-app", "hyscribe-test", None)?;
        register("ext-async", "js/async.js", &[], None, false)?;
        assets::add_data(script, "ext-async", "strategy", "async")?;
        assets::add_data(script, "ext-async", "fetchpriority", "high")?;
        register("ext-all", "", &["ext-async"], None, true)?;
        for handle in ["ext-app", "ext-all", "comment-reply"] {
            assets::enqueue(script, handle)?;
        }
        let style = |handle: &str, src: &str, deps: &[&str], version, media: &str| Asset {
            kind: AssetKind::Style,
            handle: handle.into(),
            src: src.into(),
            deps: deps.iter().map(|dep| (*dep).into()).collect(),
            version,
            placement: media.into(),
        };
        let version = || Some("3.0".into());
        assets::register(&style("ext-style", "css/style.css", &[], version(), "all"))?;
        let rtl = style(
            "ext-style-rtl",
            "css/style-rtl.css",
            &["ext-style"],
            version(),
            "all",
        );
        assets::register(&rtl)?;
        assets::register(&style("ext-print", "css/print.css", &[], None, "print"))?;
        assets::enqueue(AssetKind::Style, "ext-style")?;
        assets::enqueue(AssetKind::Style, "ext-print")?;
        assets::register(&style("ext-inline", "", &[], None, ""))?;
        assets::add_inline(
            AssetKind::Style,
            "ext-inline",
            ".ext-inline{color:red}",
            false,
        )?;
        assets::enqueue(AssetKind::Style, "ext-inline")?;
        let url = json::string(&urls::home_url("/", None)?);
        let data =
            format!("{{\"url\":{url},\"n\":3,\"on\":true,\"html\":\"&amp; <b>\",\"list\":[1,2]}}");
        assets::localize("ext-app", "extData", &data)?;
        register("ext-gone", "js/gone.js", &[], Some("1.0"), false)?;
        assets::enqueue(script, "ext-gone")?;
        assets::dequeue(script, "ext-gone")?;
        assets::deregister(script, "ext-gone")?;
        assets::dequeue(AssetKind::Style, "ext-print")?;
        let style = AssetKind::Style;
        let asked = [
            (script, "ext-app", "enqueued"),
            (script, "ext-lib", "enqueued"),
            (script, "jquery-core", "enqueued"),
            (script, "ext-gone", "registered"),
            (script, "ext-app", "registered"),
            (script, "ext-app", "done"),
            (style, "ext-style", "enqueued"),
            (style, "ext-print", "enqueued"),
            (style, "ext-style-rtl", "registered"),
        ];
        let mut is = String::new();
        for (kind, handle, status) in asked {
            is.push(if assets::is(kind, handle, status)? {
                '1'
            } else {
                '0'
            });
        }
        assets::add_inline(script, "ext-app", &format!("var extIs = \"{is}\";"), false)
    };
    run().map_err(why)?;
    Ok(Value::Null)
}

/// Two stylesheets and two scripts with no source, each with inline code of
/// its own, one of each kind enqueued on its own and the other reached only
/// as the dependency of one that has a source, as a bundle's alias is: PHP
/// prints their inline code alone, with no tag pointing at the package's
/// folder. `ext_hooks` is `alias`, on the front end and on a screen of
/// hs-admin.
fn alias_assets() -> Answer {
    let style = AssetKind::Style;
    let script = AssetKind::Script;
    let asset = |kind, handle: &str, src: &str, deps: &[&str], placement: &str| Asset {
        kind,
        handle: handle.into(),
        src: src.into(),
        deps: deps.iter().map(|dep| (*dep).into()).collect(),
        version: None,
        placement: placement.into(),
    };
    let run = || -> Result<(), SdkError> {
        assets::register(&asset(style, "ext-alias", "", &[], "all"))?;
        assets::add_inline(style, "ext-alias", ".ext-alias{color:red}", false)?;
        assets::register(&asset(style, "ext-alias-dep", "", &[], "all"))?;
        assets::add_inline(style, "ext-alias-dep", ".ext-alias-dep{color:blue}", false)?;
        assets::register(&asset(
            style,
            "ext-alias-host",
            "css/style.css",
            &["ext-alias-dep"],
            "all",
        ))?;
        assets::register(&asset(script, "ext-alias-js", "", &[], ""))?;
        assets::add_inline(script, "ext-alias-js", "var extAlias=1;", false)?;
        assets::register(&asset(script, "ext-alias-js-dep", "", &[], ""))?;
        assets::add_inline(script, "ext-alias-js-dep", "var extAliasDep=1;", false)?;
        assets::register(&asset(
            script,
            "ext-alias-js-host",
            "js/app.js",
            &["ext-alias-js-dep"],
            "",
        ))?;
        for (kind, handle) in [
            (style, "ext-alias"),
            (style, "ext-alias-host"),
            (script, "ext-alias-js"),
            (script, "ext-alias-js-host"),
        ] {
            assets::enqueue(kind, handle)?;
        }
        Ok(())
    };
    run().map_err(why)?;
    Ok(Value::Null)
}

/// While `ext_hooks` is `frame` as it loads (SDK 0.10): menus between two of
/// core's, entries taken out of its own menu and of core's, output at the
/// top of every screen and settings of the block editor's.
fn frame() -> Result<(), SdkError> {
    let (top, cb) = ("ext-frame", Cb::FramePage);
    admin::add_menu_page_at(("Ext Frame", "Ext Frame"), "read", top, cb, "", 58.5)?;
    let two = "Ext Frame Two";
    admin::add_menu_page_at((two, two), "read", "ext-frame-two", cb, "", 58.25)?;
    let tools = "ext-frame-tools";
    let page = "Ext Frame Tools";
    admin::add_submenu_page(top, page, "Frame Tools", "manage_options", tools, cb, None)?;
    let more = "ext-frame-more";
    admin::add_submenu_page(top, "Ext Frame More", "Frame More", "read", more, cb, None)?;
    for item in [top, more, "ext-frame-none"] {
        admin::remove_submenu_page(top, item)?;
    }
    admin::remove_submenu_page("options-general.php", "options-writing.php")?;
    hooks::on_action("in_admin_header", Cb::InHeader, 10, 0)?;
    hooks::on_filter("block_editor_settings_all", Cb::FrameEditor, 10, 2)
}

/// `in_admin_header`: what a theme's own top bar prints.
fn in_header(_: Vec<Value>) -> Answer {
    text("<div id=\"ext-header\">ext-header</div>".into())
}

/// The pages of [`frame`].
fn frame_page(_: Vec<Value>) -> Answer {
    text("<div class=\"wrap\"><h1>Ext Frame</h1><p id=\"ext-frame\">ext-frame</p></div>".into())
}

/// `block_editor_settings_all`: the post as the template tags and as the
/// context have it, in a setting of its own, and a changed placeholder.
fn frame_editor(args: Vec<Value>) -> Answer {
    let [Value::Json(settings), Value::Json(context)] = &args[..] else {
        return Err("no settings or no context".into());
    };
    let id = context::get_the_id().map_err(why)?.unwrap_or_default();
    let post = context.contains(&format!("\"post\":{id}"));
    let name = json_field(context, "name").unwrap_or_default();
    let body = settings.strip_prefix('{').unwrap_or_default();
    let own = format!("\"extFrame\":\"{name} {id} {post}\",\"bodyPlaceholder\":\"Ext\",");
    let old = "\"bodyPlaceholder\"";
    let body = body.replacen(old, "\"extPlaceholder\"", 1);
    Ok(Value::Json(format!("{{{own}{body}")))
}

/// Whether the admin hooks are on: `ext_hooks` is `admin` (SDK 0.8).
fn admin_on() -> bool {
    switched().as_deref() == Some("admin")
}

/// `admin_enqueue_scripts`: a stylesheet and a footer script of its own.
fn admin_enqueue(_: Vec<Value>) -> Answer {
    if store_on() {
        store_enqueue().map_err(why)?;
        return Ok(Value::Null);
    }
    // The first call sets the post, even if the second names another.
    if let Some(on) = switched().filter(|on| on.starts_with("media")) {
        let post = (on == "media-post").then_some(1);
        admin::enqueue_media(post).map_err(why)?;
        admin::enqueue_media(Some(2)).map_err(why)?;
        return Ok(Value::Null);
    }
    if switched().as_deref() == Some("alias") {
        return alias_assets();
    }
    let framed = switched().as_deref() == Some("frame");
    if !admin_on() && !framed {
        return Ok(Value::Null);
    }
    let asset = |kind, handle: &str, src: &str, deps: &[&str], placement: &str| Asset {
        kind,
        handle: handle.into(),
        src: src.into(),
        deps: deps.iter().map(|dep| (*dep).into()).collect(),
        version: Some("1.0".into()),
        placement: placement.into(),
    };
    let run = || -> Result<(), SdkError> {
        assets::register(&asset(
            AssetKind::Style,
            "ext-admin",
            "css/admin.css",
            if framed { &["wp-components"] } else { &[] },
            "all",
        ))?;
        assets::enqueue(AssetKind::Style, "ext-admin")?;
        if framed {
            return Ok(());
        }
        assets::register(&asset(
            AssetKind::Script,
            "ext-admin",
            "js/admin.js",
            &["jquery"],
            "true",
        ))?;
        assets::enqueue(AssetKind::Script, "ext-admin")
    };
    run().map_err(why)?;
    Ok(Value::Null)
}

/// `[ext_hooks]` is `downloads` or `downloads-bad` and the form says the
/// upload is a downloadable file, as WooCommerce's `type` field does.
fn downloading() -> bool {
    let on = matches!(switched().as_deref(), Some("downloads" | "downloads-bad"));
    on && superglobals::post().is_ok_and(|post| post.contains("\"type\":\"downloadable_product\""))
}

/// `upload_dir` (SDK 0.8's `uploads` grant): a downloadable file goes to
/// `ext_uploads`, as `WC_Admin_Upload_Downloadable_Product::upload_dir()`
/// moves it to `woocommerce_uploads`; `downloads-bad` aims outside.
fn upload_dir(args: Vec<Value>) -> Answer {
    let Some(Value::Json(given)) = args.first() else {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    };
    if !downloading() {
        return Ok(Value::Json(given.clone()));
    }
    let field = |name: &str| json_field(given, name).unwrap_or_default();
    let folder = if switched().as_deref() == Some("downloads-bad") {
        "/ext_other"
    } else {
        "/ext_uploads"
    };
    let subdir = field("subdir");
    let moved = |value: String| -> String {
        if subdir.is_empty() {
            format!("{value}{folder}")
        } else {
            value.replace(&subdir, &format!("{folder}{subdir}"))
        }
    };
    let (path, url) = (moved(field("path")), moved(field("url")));
    let new = format!("{folder}{subdir}");
    let basedir = field("basedir");
    let baseurl = field("baseurl");
    Ok(Value::Json(json::object(&[
        ("path", &json::string(&path)),
        ("url", &json::string(&url)),
        ("subdir", &json::string(&new)),
        ("basedir", &json::string(&basedir)),
        ("baseurl", &json::string(&baseurl)),
        ("error", "false"),
    ])))
}

/// `wp_handle_upload` (SDK 0.10): while `ext_hooks` is `handled`, a text file
/// is refused where its contents say so and otherwise named by its size.
fn handled_upload(args: Vec<Value>) -> Answer {
    let given = args.into_iter().next().unwrap_or(Value::Null);
    let Value::Json(upload) = &given else {
        return Ok(given);
    };
    if switched().as_deref() != Some("handled") {
        return Ok(given);
    }
    let field = |name: &str| json_field(upload, name).unwrap_or_default();
    let mut contents = Vec::new();
    loop {
        let read = uploads::read_handled(contents.len() as u64, 4096).map_err(why)?;
        if read.is_empty() {
            break;
        }
        contents.extend(read);
    }
    if contents.starts_with(b"infected") {
        let error = json::string("This file is infected.");
        return Ok(Value::Json(json::object(&[("error", &error)])));
    }
    let named = |path: String| {
        let (folder, _) = path.rsplit_once('/').unwrap_or_default();
        json::string(&format!("{folder}/size-{}.txt", contents.len()))
    };
    Ok(Value::Json(json::object(&[
        ("file", &named(field("file"))),
        ("url", &named(field("url"))),
        ("type", &json::string(&field("type"))),
    ])))
}

/// `wp_unique_filename`: a downloadable file's name in `ext_uploads` gains
/// `-ext123`, as WooCommerce's `update_filename()` adds random characters.
fn unique_filename(args: Vec<Value>) -> Answer {
    let mut args = args.into_iter();
    let name = args.next().unwrap_or(Value::Null);
    let (Value::Text(file), Some(Value::Text(ext)), Some(Value::Text(dir))) =
        (&name, args.next(), args.next())
    else {
        return Ok(name);
    };
    if !downloading() || !dir.contains("ext_uploads") {
        return Ok(name);
    }
    let stem = file.strip_suffix(ext.as_str()).unwrap_or(file);
    Ok(Value::Text(format!("{stem}-ext123{ext}")))
}

/// `enqueue_block_editor_assets` (SDK 0.9): a stylesheet and a footer
/// script of its own, while the admin hooks are on.
fn editor_enqueue(_: Vec<Value>) -> Answer {
    if !admin_on() {
        return Ok(Value::Null);
    }
    let asset = |kind, src: &str, placement: &str| Asset {
        kind,
        handle: "ext-editor".into(),
        src: src.into(),
        deps: Vec::new(),
        version: Some("1.0".into()),
        placement: placement.into(),
    };
    let run = || -> Result<(), SdkError> {
        assets::register(&asset(AssetKind::Style, "css/editor.css", "all"))?;
        assets::enqueue(AssetKind::Style, "ext-editor")?;
        assets::register(&asset(AssetKind::Script, "js/editor.js", "true"))?;
        assets::enqueue(AssetKind::Script, "ext-editor")
    };
    run().map_err(why)?;
    Ok(Value::Null)
}

/// Prints `markup` while the admin hooks are on.
fn admin_print(markup: String) -> Answer {
    Ok(if admin_on() {
        Value::Text(markup)
    } else {
        Value::Null
    })
}

/// Its top level page's `load-{$page_hook}` (SDK 0.8): `wp_die()` or
/// `wp_safe_redirect()` while `ext_hooks` asks for one.
fn load_page(_: Vec<Value>) -> Answer {
    let answered = match switched().as_deref() {
        Some("help") => return help_round(),
        Some("forms") => return forms_load(),
        Some("files") => return files_load(),
        Some("settings-errors") => return settings_errors_round(),
        Some("die") => admin::wp_die("<p>Not <em>now</em>.</p>", "Stopped", 403),
        Some("die-plain") => admin::wp_die("Plain.", "", 500),
        Some("redirect") => {
            let to =
                urls::admin_url("options-general.php?page=hyscribe-test", None).map_err(why)?;
            admin::wp_safe_redirect(&to, 302)
        }
        Some("away") => admin::wp_safe_redirect("https://evil.test/x", 301),
        _ => Ok(()),
    };
    answered.map_err(why)?;
    Ok(Value::Null)
}

/// The string `name` holds in `json`, an object of strings as PHP writes
/// it, its JSON escapes read back.
fn json_field(json: &str, name: &str) -> Option<String> {
    let key = format!("\"{name}\":\"");
    let rest = json.get(json.find(&key)? + key.len()..)?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'u' => {
                    let mut code = 0u32;
                    for _ in 0..4 {
                        code = (code << 4) | chars.next()?.to_digit(16)?;
                    }
                    out.push(char::from_u32(code)?);
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    None
}

/// The top page's form posted while `ext_hooks` is `forms` (SDK 0.9), in
/// its `load-{$page_hook}` as the PHP plugin handles it: its own nonce and
/// capability checked, a note saved with a settings notice, and back to the
/// page with a redirect unless the form says to stay.
fn forms_load() -> Answer {
    let post = superglobals::post().map_err(why)?;
    if json_field(&post, "ext_form").is_none() {
        return Ok(Value::Null);
    }
    let nonce = json_field(&post, "_wpnonce").unwrap_or_default();
    if auth::verify_nonce(&nonce, "ext-form") == 0 {
        let message = "<p>The link you followed has expired.</p>";
        admin::wp_die(message, "Link Expired", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    if !auth::can("manage_options", &[]) {
        admin::wp_die("<p>Sorry, you are not allowed to do that.</p>", "", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    if json_field(&post, "ext_pages").is_some() {
        missing_shop_page().map_err(why)?;
    }
    let note = json_field(&post, "ext_note").unwrap_or_default();
    options::set("ext_form_note", &Value::Text(note), None).map_err(why)?;
    admin::add_settings_error("ext_form_note", "ext_saved", "Note saved.", "success")
        .map_err(why)?;
    if json_field(&post, "ext_stay").is_none() {
        let to = urls::admin_url("admin.php?page=hyscribe-test-top&saved=1", None).map_err(why)?;
        admin::wp_safe_redirect(&to, 302).map_err(why)?;
    }
    Ok(Value::Null)
}

/// While `ext_hooks` is `settings-errors`: what `add_settings_error()` takes
/// and refuses (SDK 0.9), kept as `ext_ran`.
fn settings_errors_round() -> Answer {
    let first = admin::add_settings_error("hyscribe_test", "g", "<b>m</b>", "info");
    let unknown = admin::add_settings_error("ext_nope", "n", "m", "error");
    let exact = admin::add_settings_error("ext_form_note", "edge", &"x".repeat(4096), "error");
    let long = admin::add_settings_error("ext_form_note", "big", &"x".repeat(4097), "error");
    let mut over = Ok(());
    for n in 0..33 {
        over = admin::add_settings_error("ext_form_note", &format!("c{n}"), "m", "error");
    }
    let (own, all) = (
        admin::get_settings_errors("hyscribe_test"),
        admin::get_settings_errors(""),
    );
    let printed = String::from_utf8_lossy(&admin::settings_errors("hyscribe_test")).into_owned();
    let none = admin::settings_errors("ext_nope").len();
    let ran = rounds(&[
        &first,
        &unknown,
        &exact,
        &long,
        &over,
        &own,
        &all.len(),
        &printed,
        &none,
    ])?;
    options::set("ext_ran", &ran, None).map_err(why)?;
    Ok(Value::Null)
}

/// What the top page prints while `ext_hooks` is `forms`: the notices, the
/// note, the request's `$_GET`, `$_POST` and `$_FILES`, and a form posting
/// to the page.
fn forms_page() -> Result<String, SdkError> {
    let notices = String::from_utf8_lossy(&admin::settings_errors("ext_form_note")).into_owned();
    let note = match options::get("ext_form_note")? {
        Some(Value::Text(note)) => note,
        _ => String::new(),
    };
    let (get, post) = (superglobals::get()?, superglobals::post()?);
    let request = json::object(&[("get", &get), ("post", &post), ("files", &shown_files())]);
    let nonce = auth::create_nonce("ext-form");
    Ok(format!(
        "{notices}<p id=\"ext-note\">{}</p><pre id=\"ext-request\">{}</pre><form method=\"post\" enctype=\"multipart/form-data\"><input type=\"hidden\" name=\"_wpnonce\" value=\"{nonce}\" /></form>",
        format::esc_html(&note),
        format::esc_html(&request),
    ))
}

fn admin_head(_: Vec<Value>) -> Answer {
    let done = hooks::did_action("admin_enqueue_scripts");
    admin_print(format!(
        "<meta name=\"ext-admin-head\" content=\"{done}\">\n"
    ))
}

fn admin_notices(_: Vec<Value>) -> Answer {
    let admin = context::is_admin().map_err(why)?;
    admin_print(format!(
        "<div class=\"notice notice-info\"><p>HyScribe Test notice, admin {admin}.</p></div>\n"
    ))
}

fn all_admin_notices(_: Vec<Value>) -> Answer {
    admin_print("<div class=\"notice\"><p>HyScribe Test, all notices.</p></div>\n".into())
}

fn admin_footer(_: Vec<Value>) -> Answer {
    let init = hooks::did_action("admin_init");
    admin_print(format!("<div id=\"ext-admin-footer\">{init}</div>\n"))
}

/// Whether `ext_hooks` asks for a store's list screens.
fn lists_on() -> bool {
    switched().as_deref() == Some("lists")
}

/// A filter's first argument as it came, for a state that leaves it.
fn unchanged(args: Vec<Value>) -> Answer {
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

/// The products' columns, as a store lists them: a name in place of the
/// title, its own columns, and the categories' column core fills.
fn product_columns(args: Vec<Value>) -> Answer {
    if !lists_on() {
        return unchanged(args);
    }
    Ok(Value::Json(json::object(&[
        ("cb", &json::string("<input type=\"checkbox\" />")),
        ("name", &json::string("Name")),
        ("sku", &json::string("SKU")),
        ("price", &json::string("Price")),
        ("taxonomy-ext_product_cat", &json::string("Categories")),
        ("date", &json::string("Date")),
    ])))
}

/// The coupons' columns.
fn coupon_columns(args: Vec<Value>) -> Answer {
    if !lists_on() {
        return unchanged(args);
    }
    Ok(Value::Json(json::object(&[
        ("cb", &json::string("<input type=\"checkbox\" />")),
        ("coupon_code", &json::string("Code")),
        ("type", &json::string("Coupon type")),
        ("amount", &json::string("Coupon amount")),
        ("description", &json::string("Description")),
    ])))
}

/// A cell's column and post, from an action's arguments.
fn cell(args: &[Value]) -> Option<(&str, u64)> {
    match args {
        [Value::Text(column), Value::Int(id), ..] => Some((column, u64::try_from(*id).ok()?)),
        _ => None,
    }
}

/// The first value of a post's meta, as text.
fn post_meta(id: u64, key: &str) -> String {
    match meta::get(ObjectKind::Post, id, key)
        .ok()
        .and_then(|values| values.into_iter().next())
    {
        Some(Value::Text(value)) => value,
        _ => String::new(),
    }
}

/// The title of post `id` linked to its edit screen, as a store's primary
/// column shows it.
fn edit_title(id: u64) -> Result<String, String> {
    let title = query::get_post(id)
        .map_err(why)?
        .map_or_else(String::new, |post| post.title);
    let url = urls::admin_url(&format!("post.php?post={id}&action=edit"), None).map_err(why)?;
    Ok(format!(
        "<strong><a class=\"row-title\" href=\"{}\">{}</a></strong>",
        format::esc_url(&url, None).map_err(why)?,
        format::esc_html(&title)
    ))
}

/// `manage_ext_product_posts_custom_column`: a product's own cells.
fn product_cell(args: Vec<Value>) -> Answer {
    let Some((column, id)) = cell(&args).filter(|_| lists_on()) else {
        return Ok(Value::Null);
    };
    let printed = match column {
        "name" => edit_title(id)?,
        "sku" => format::esc_html(&post_meta(id, "_ext_sku")),
        "price" => format!(
            "<span class=\"price\">{}</span>",
            format::esc_html(&post_meta(id, "_ext_price"))
        ),
        _ => return Ok(Value::Null),
    };
    Ok(Value::Text(printed))
}

/// `manage_ext_coupon_posts_custom_column`: a coupon's own cells.
fn coupon_cell(args: Vec<Value>) -> Answer {
    let Some((column, id)) = cell(&args).filter(|_| lists_on()) else {
        return Ok(Value::Null);
    };
    let printed = match column {
        "coupon_code" => edit_title(id)?,
        "type" => format::esc_html(&post_meta(id, "_ext_kind")),
        "amount" => format::esc_html(&post_meta(id, "_ext_amount")),
        "description" => {
            let post = query::get_post(id).map_err(why)?;
            format::esc_html(&post.map_or_else(String::new, |post| post.excerpt))
        }
        _ => return Ok(Value::Null),
    };
    Ok(Value::Text(printed))
}

/// `manage_edit-ext_product_sortable_columns`: its own columns sort.
fn sortable_columns(args: Vec<Value>) -> Answer {
    let first = args.into_iter().next().unwrap_or(Value::Null);
    let (true, Value::Json(sortable)) = (lists_on(), &first) else {
        return Ok(first);
    };
    let head = sortable.strip_suffix('}').unwrap_or("{");
    let comma = if head == "{" { "" } else { "," };
    Ok(Value::Json(format!(
        "{head}{comma}\"name\":\"title\",\"sku\":[\"sku\",false,\"SKU\",\"Table ordered by SKU.\"],\"price\":\"price\"}}"
    )))
}

/// `list_table_primary_column`: a product's name, a coupon's code.
fn primary_column(args: Vec<Value>) -> Answer {
    let primary = match (lists_on(), args.get(1)) {
        (true, Some(Value::Text(screen))) if screen == "edit-ext_product" => "name",
        (true, Some(Value::Text(screen))) if screen == "edit-ext_coupon" => "coupon_code",
        _ => return unchanged(args),
    };
    Ok(Value::Text(primary.into()))
}

/// `post_row_actions`: a product's ID first.
fn row_actions(args: Vec<Value>) -> Answer {
    let mut args = args.into_iter();
    let (actions, post) = (args.next().unwrap_or(Value::Null), args.next());
    let (true, Value::Json(listed), Some(Value::Json(post))) = (lists_on(), &actions, post) else {
        return Ok(actions);
    };
    if !post.contains("\"post_type\":\"ext_product\"") {
        return Ok(actions);
    }
    let id: String = post
        .split("\"ID\":")
        .nth(1)
        .unwrap_or_default()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let rest = listed.strip_prefix('{').unwrap_or("}");
    let comma = if rest == "}" { "" } else { "," };
    let shown = json::string(&format!("ID: {id}"));
    Ok(Value::Json(format!("{{\"id\":{shown}{comma}{rest}")))
}

/// `bulk_actions-edit-ext_product`: an action of its own.
fn bulk_actions(args: Vec<Value>) -> Answer {
    let first = args.into_iter().next().unwrap_or(Value::Null);
    let (true, Value::Json(actions)) = (lists_on(), &first) else {
        return Ok(first);
    };
    let head = actions.strip_suffix('}').unwrap_or("{");
    let comma = if head == "{" { "" } else { "," };
    Ok(Value::Json(format!(
        "{head}{comma}\"ext_mark\":\"Mark featured\"}}"
    )))
}

/// `views_edit-ext_product`: a view of its own last.
fn list_views(args: Vec<Value>) -> Answer {
    let first = args.into_iter().next().unwrap_or(Value::Null);
    let (true, Value::Json(views)) = (lists_on(), &first) else {
        return Ok(first);
    };
    let head = views.strip_suffix('}').unwrap_or("{");
    let comma = if head == "{" { "" } else { "," };
    let link = json::string(
        "<a href=\"edit.php?post_type=ext_product&amp;orderby=menu_order+title&amp;order=ASC\">Sorting</a>",
    );
    Ok(Value::Json(format!("{head}{comma}\"byorder\":{link}}}")))
}

/// `restrict_manage_posts`: a filter of its own over products.
fn restrict_posts(args: Vec<Value>) -> Answer {
    match args.first() {
        Some(Value::Text(post_type)) if lists_on() && post_type == "ext_product" => Ok(Value::Text(
            "<select name=\"ext_type\" id=\"dropdown_ext_type\"><option value=\"\">Filter by product type</option></select>\n".into(),
        )),
        Some(Value::Text(post_type)) if lists_on() && post_type == "ext_coupon" => {
            let selected = match asked("ext_kind")?.as_deref() {
                Some("percent") => " selected=\"selected\"",
                _ => "",
            };
            let listed = taken_notes();
            Ok(Value::Text(format!(
                "<select name=\"ext_kind\" id=\"dropdown_ext_kind\"><option value=\"\">Show all kinds</option><option value=\"percent\"{selected}>Percent</option></select><i>{listed}</i>\n"
            )))
        }
        _ => Ok(Value::Null),
    }
}

/// A text argument of the request's URL.
fn asked(name: &str) -> Result<Option<String>, String> {
    let get = superglobals::get().map_err(why)?;
    let text = member(&get, name).trim_matches('"').to_string();
    Ok((!text.is_empty()).then_some(text))
}

/// `pre_get_posts` of a list screen: coupons by their kind and products
/// under a tag, as asked, after what the hook sees of the query.
fn list_query() -> Answer {
    let post_type = main_query::get("post_type").map_err(why)?;
    let mut got = Vec::new();
    for name in [
        "post_type",
        "post_status",
        "orderby",
        "order",
        "posts_per_page",
        "paged",
        "s",
    ] {
        let value = match main_query::get(name).map_err(why)? {
            Value::Text(text) => text,
            Value::Int(n) => n.to_string(),
            other => format!("{other:?}"),
        };
        got.push(format!("{name}={value}"));
    }
    for tag in [
        "is_home",
        "is_archive",
        "is_post_type_archive",
        "is_tax",
        "is_search",
        "is_paged",
    ] {
        let held = main_query::is(tag).map_err(why)?;
        got.push(format!("{tag}={}", u8::from(held)));
    }
    keep_note(&got.join(" "));
    let clause = match post_type.text() {
        Some("ext_coupon") => asked("ext_kind")?.map(|kind| {
            let clause = json::object(&[("key", "\"_ext_kind\""), ("value", &json::string(&kind))]);
            ("meta_query", clause)
        }),
        Some("ext_product") => asked("ext_under")?.map(|tag| {
            let clause = json::object(&[
                ("taxonomy", "\"ext_product_tag\""),
                ("field", "\"slug\""),
                ("terms", &json::string(&tag)),
                ("include_children", "false"),
            ]);
            ("tax_query", clause)
        }),
        _ => None,
    };
    if let Some((name, clause)) = clause {
        main_query::set(name, &Value::Json(format!("[{clause}]"))).map_err(why)?;
    }
    if post_type.text() == Some("ext_product") {
        search_by_code()?;
    }
    Ok(Value::Null)
}

/// A search of the products answered by their code, as a store's list finds
/// its products by SKU: the search leaves the query for the posts found.
fn search_by_code() -> Result<(), String> {
    let Value::Text(words) = main_query::get("s").map_err(why)? else {
        return Ok(());
    };
    if words.is_empty() {
        return Ok(());
    }
    let table = db::table("postmeta").map_err(why)?;
    let query = db::prepare(
        &format!("SELECT post_id FROM {table} WHERE meta_key = '_ext_sku' AND meta_value LIKE %s"),
        &[Value::Text(format!("%{}%", db::esc_like(&words)))],
    );
    let mut ids: Vec<String> = db::Db::default()
        .get_col(query, 0)
        .into_iter()
        .filter_map(|id| String::from_utf8(id?).ok())
        .collect();
    ids.push("0".into());
    let found = Value::Json(format!("[{}]", ids.join(",")));
    main_query::set("post__in", &found).map_err(why)?;
    main_query::set("s", &Value::Text(String::new())).map_err(why)
}

/// `posts_where` of the products' list: those with the code asked for,
/// their own or a gadget's under them.
fn list_where() -> Result<(), String> {
    let Some(code) = asked("ext_sku")? else {
        return Ok(());
    };
    let (key, code) = (Value::Text("_ext_sku".into()), Value::Text(code));
    let conditions = [("meta_key", "=", &key), ("meta_value", "=", &code)];
    main_query::add_where_children("postmeta", "post_id", &conditions, "ext_gadget").map_err(why)
}

/// `get_search_query` of the products' list: the words asked for, which its
/// query no longer holds, unless `ext_plain` asks for none.
fn search_label(args: Vec<Value>) -> Answer {
    let named = asked("post_type")?.as_deref() == Some("ext_product");
    if lists_on() && named && asked("ext_plain")?.is_none() {
        return Ok(Value::Text(asked("s")?.unwrap_or_default()));
    }
    unchanged(args)
}

/// `default_hidden_columns`: the products' code, until a user shows it.
fn hidden_columns(args: Vec<Value>) -> Answer {
    match args.get(1) {
        Some(Value::Json(screen)) if lists_on() && screen == r#"{"id":"edit-ext_product"}"# => {
            Ok(Value::Json("[\"sku\"]".into()))
        }
        _ => unchanged(args),
    }
}

/// `disable_months_dropdown`: none over products.
fn no_months(args: Vec<Value>) -> Answer {
    match args.get(1) {
        Some(Value::Text(post_type)) if lists_on() && post_type == "ext_product" => {
            Ok(Value::Bool(true))
        }
        _ => unchanged(args),
    }
}

/// A price field for Quick Edit or Bulk Edit of products.
fn price_box(args: &[Value], bulk: bool) -> Answer {
    match args {
        [Value::Text(column), Value::Text(post_type), ..]
            if lists_on() && column == "price" && post_type == "ext_product" =>
        {
            let field = if bulk { "bulk" } else { "quick" };
            Ok(Value::Text(format!(
                "<fieldset class=\"inline-edit-col-left\"><div class=\"inline-edit-col\"><label><span class=\"title\">Price</span><input type=\"text\" name=\"_ext_price\" class=\"ext-{field}\" /></label></div></fieldset>\n"
            )))
        }
        _ => Ok(Value::Null),
    }
}

/// `quick_edit_custom_box`.
fn quick_box(args: Vec<Value>) -> Answer {
    price_box(&args, false)
}

/// `bulk_edit_custom_box`.
fn bulk_box(args: Vec<Value>) -> Answer {
    price_box(&args, true)
}

/// The hook suffix of the extension's top level page, `$page_hook`.
const PAGE: &str = "toplevel_page_hyscribe-test-top";

/// A hook of `admin-header.php` or `admin-footer.php` of one screen marks
/// itself with how many of the hooks it follows have run (SDK 0.9).
fn page_mark(label: &str, after: &str) -> Answer {
    let done = hooks::did_action(after);
    admin_print(format!("<!--ext-{label}:{done}-->\n"))
}

fn page_styles(_: Vec<Value>) -> Answer {
    page_mark("page-styles", "admin_enqueue_scripts")
}

fn page_scripts(_: Vec<Value>) -> Answer {
    page_mark("page-scripts", &format!("admin_print_styles-{PAGE}"))
}

fn page_head(_: Vec<Value>) -> Answer {
    page_mark("page-head", &format!("admin_print_scripts-{PAGE}"))
}

fn page_footer_scripts(_: Vec<Value>) -> Answer {
    page_mark("page-footer-scripts", "admin_footer")
}

fn page_footer(_: Vec<Value>) -> Answer {
    page_mark("page-footer", &format!("admin_print_footer_scripts-{PAGE}"))
}

/// `admin_head-plugins.php`: the screen's file is its `$hook_suffix`.
fn core_head(_: Vec<Value>) -> Answer {
    page_mark("core-head", "admin_enqueue_scripts")
}

fn core_footer(_: Vec<Value>) -> Answer {
    page_mark("core-footer", "admin_footer")
}

/// `plugin_action_links_{$plugin_file}`: a settings link first.
fn action_links(args: Vec<Value>) -> Answer {
    let first = args.into_iter().next().unwrap_or(Value::Null);
    let (true, Value::Json(links)) = (admin_on(), &first) else {
        return Ok(first);
    };
    let url = urls::admin_url("options-general.php?page=hyscribe-test", None).map_err(why)?;
    let link = json::string(&format!(
        "<a href=\"{}\">Settings</a>",
        format::esc_url(&url, None).map_err(why)?
    ));
    let rest = links.strip_prefix('{').unwrap_or("}");
    let comma = if rest == "}" { "" } else { "," };
    Ok(Value::Json(format!("{{\"settings\":{link}{comma}{rest}")))
}

/// `restrict_manage_users`: a mark naming where the controls are printed.
fn users_controls(args: Vec<Value>) -> Answer {
    let which = args.first().and_then(Value::text).unwrap_or_default();
    admin_print(format!("<span class=\"ext-users\">ext {which}</span>"))
}

/// `listed` with the entry `name` added, a link under its own class.
fn with_entry(listed: &str, name: &str, link: &str) -> String {
    let body = listed
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or("");
    let comma = if body.is_empty() { "" } else { "," };
    format!(
        "{{{body}{comma}{}:{}}}",
        json::string(name),
        json::string(link)
    )
}

/// `views_users`: a view of its own after core's.
fn users_views(args: Vec<Value>) -> Answer {
    let first = args.into_iter().next().unwrap_or(Value::Null);
    let (true, Value::Json(views)) = (admin_on(), &first) else {
        return Ok(first);
    };
    let url = urls::admin_url("users.php?ext=1", None).map_err(why)?;
    let link = format!(
        "<a href=\"{}\">Ext</a>",
        format::esc_url(&url, None).map_err(why)?
    );
    Ok(Value::Json(with_entry(views, "ext", &link)))
}

/// `user_row_actions`: the View posts action taken away, the Edit
/// link reworded, and a link of its own added.
fn users_row_actions(args: Vec<Value>) -> Answer {
    let mut args = args.into_iter();
    let (actions, user) = (
        args.next().unwrap_or(Value::Null),
        args.next().and_then(|user| user.int()),
    );
    let (true, Value::Json(listed), Some(user)) = (admin_on(), &actions, user) else {
        return Ok(actions);
    };
    let mut listed = listed.replacen(">Edit<", ">Edit (ext)<", 1);
    let view = member(&listed, "view");
    if !view.is_empty() {
        listed = listed.replacen(&format!(",{}:{view}", json::string("view")), "", 1);
    }
    let url = urls::admin_url(&format!("users.php?ext={user}"), None).map_err(why)?;
    let link = format!(
        "<a href=\"{}\">Ext</a>",
        format::esc_url(&url, None).map_err(why)?
    );
    Ok(Value::Json(with_entry(&listed, "ext", &link)))
}

/// `illegal_user_logins`: `Blocked` listed while `ext_hooks` is `illegal`.
fn illegal_logins(args: Vec<Value>) -> Answer {
    let first = args.into_iter().next().unwrap_or(Value::Null);
    let (Some("illegal"), Value::Json(listed)) = (switched().as_deref(), &first) else {
        return Ok(first);
    };
    let open = listed.strip_suffix(']').unwrap_or("[");
    let comma = if open.ends_with('[') { "" } else { "," };
    Ok(Value::Json(format!("{open}{comma}\"Blocked\"]")))
}

/// `plugin_row_meta`: a link to the docs on its own row.
fn row_meta(args: Vec<Value>) -> Answer {
    let mut args = args.into_iter();
    let (meta, file) = (args.next().unwrap_or(Value::Null), args.next());
    let own = urls::plugin_basename().map_err(why)?;
    match (&meta, file) {
        (Value::Json(listed), Some(Value::Text(file))) if admin_on() && file == own => {
            let docs = json::string("<a href=\"https://hyscribe.com/docs/\">Docs</a>");
            let head = listed.strip_suffix(']').unwrap_or("[");
            let comma = if head == "[" { "" } else { "," };
            Ok(Value::Json(format!("{head}{comma}{docs}]")))
        }
        _ => Ok(meta),
    }
}

/// `wp_ajax_ext_ping`: the form, the user, and whether it is the admin's
/// Ajax request.
fn ajax_ping(_: Vec<Value>) -> Answer {
    let post = superglobals::post().map_err(why)?;
    let user = auth::current_user();
    let ajax = context::wp_doing_ajax().map_err(why)?;
    let admin = context::is_admin().map_err(why)?;
    let data = format!("{{\"post\":{post},\"user\":{user},\"ajax\":{ajax},\"admin\":{admin}}}");
    hyscribe_sdk::ajax::wp_send_json_success(Some(&data), None).map_err(why)?;
    Ok(Value::Null)
}

/// `wp_ajax_nopriv_ext_ping`: visitors are asked to log in.
fn ajax_refuse(_: Vec<Value>) -> Answer {
    let login = urls::wp_login_url("", false).map_err(why)?;
    let data = json::object(&[("login", &json::string(&login).replace('/', "\\/"))]);
    hyscribe_sdk::ajax::wp_send_json_error(Some(&data), Some(401)).map_err(why)?;
    Ok(Value::Null)
}

/// The bounds sent to the database before and after checkout's nonce check,
/// plus post-commit and ordinary-fallback checks.
fn checkout(mode: &str) -> Answer {
    let mut db = db::Db::default();
    let mut read = || {
        db.query("SELECT ID FROM wp_posts")
            .ok_or_else(|| db.last_error.clone())
    };
    read()?;
    let nonce = auth::create_nonce(mode);
    let tick = auth::verify_nonce(&nonce, mode);
    read()?;
    let probe_grace = |db: &mut db::Db| -> Result<String, String> {
        let opt = options::set("ext", &Value::Text("more".into()), None).is_err();
        let net = http::send("GET", "https://api.test/", &[], &[], 5).is_err();
        let mail = format!("{:?}", mail::send(&hooked_message())).contains("time ended");
        let tx = db::begin().is_err();
        let sql = db
            .query("INSERT INTO wp_ext_log (message) VALUES ('more')")
            .is_none();
        let select = db.query("SELECT ID FROM wp_posts").is_some();
        Ok(format!("{opt},{net},{mail},{tx},{sql},{select}"))
    };
    match mode {
        "checkout-trap" => trap(Vec::new()),
        "checkout-spin" => spin(Vec::new()),
        "checkout-http" => {
            http::send("GET", "https://api.test/", &[], &[], 5).map_err(why)?;
            read()?;
            Ok(Value::Int(i64::from(tick)))
        }
        "checkout-commit" => {
            db::begin().map_err(why)?;
            options::set("ext", &Value::Text("in-tx".into()), None).map_err(why)?;
            db::commit().map_err(why)?;
            text(probe_grace(&mut db)?)
        }
        "checkout-autocommit" => {
            options::set("ext", &Value::Text("saved".into()), None).map_err(why)?;
            text(probe_grace(&mut db)?)
        }
        "checkout-sql-autocommit" => {
            db.query("INSERT INTO wp_ext_log (message) VALUES ('saved')")
                .ok_or_else(|| db.last_error.clone())?;
            text(probe_grace(&mut db)?)
        }
        "checkout-in-tx" => {
            db::begin().map_err(why)?;
            options::set("ext", &Value::Text("in-tx".into()), None).map_err(why)?;
            db::commit().map_err(why)?;
            Ok(Value::Int(i64::from(tick)))
        }
        "checkout-in-tx-sql" => {
            db::begin().map_err(why)?;
            db.query("INSERT INTO wp_ext_log (message) VALUES ('in-tx')")
                .ok_or_else(|| db.last_error.clone())?;
            db::commit().map_err(why)?;
            Ok(Value::Int(i64::from(tick)))
        }
        "checkout-select" => {
            read()?;
            Ok(Value::Int(i64::from(tick)))
        }
        "checkout-img-ok" | "checkout-img-err" => {
            let mut editor = images::Editor::of_attachment(1);
            editor.set_quality(if mode == "checkout-img-err" { 101 } else { 80 });
            let saved = editor.save_attachment("{}", None).map_err(why)?;
            text(format!("{saved:?}:{}", probe_grace(&mut db)?))
        }
        "checkout-grace-spin" => {
            options::set("ext", &Value::Text("saved".into()), None).map_err(why)?;
            spin(Vec::new())
        }
        _ => Ok(Value::Int(i64::from(tick))),
    }
}

fn ajax_echo(_: Vec<Value>) -> Answer {
    if let Some(mode) = switched().filter(|mode| mode.starts_with("checkout")) {
        return checkout(&mode);
    }
    Ok(Value::Text("pong".into()))
}

fn ajax_nonce(_: Vec<Value>) -> Answer {
    if hyscribe_sdk::ajax::check_ajax_referer("wp_rest", None)
        .map_err(why)?
        .is_some()
    {
        hyscribe_sdk::ajax::wp_send_json("{\"ok\":1}", None).map_err(why)?;
    }
    Ok(Value::Null)
}

/// The folder the files its `files` state keeps lie in.
const KEPT: &str = "ext_uploads";

/// `wp_ajax_ext_files` (SDK 0.9): the files it keeps, a step of the request
/// at a time as a shop's export and import work: append, read, list and
/// remove, after its nonce and capability.
fn ajax_files(_: Vec<Value>) -> Answer {
    let request = superglobals::request().map_err(why)?;
    let field = |name: &str| json_field(&request, name).unwrap_or_default();
    if auth::verify_nonce(&field("security"), "ext-files") == 0 {
        hyscribe_sdk::ajax::wp_die("-1", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    if !auth::can("manage_options", &[]) {
        hyscribe_sdk::ajax::wp_die("-2", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    let path = format!("{KEPT}/{}", field("name"));
    let said = match field("step").as_str() {
        "append" => {
            let size = files::append(&path, field("data").as_bytes(), field("restart") == "1");
            size.map_or_else(|_| "refused".into(), |size| format!("size={size}"))
        }
        "read" => {
            let (offset, limit) = (
                field("offset").parse().unwrap_or(0),
                field("limit").parse().unwrap_or(0),
            );
            files::read(&path, offset, limit).map_or_else(
                |_| "missing".into(),
                |bytes| format!("len={}\n{}", bytes.len(), String::from_utf8_lossy(&bytes)),
            )
        }
        "list" => {
            let listed = files::list(KEPT).unwrap_or_default();
            listed
                .iter()
                .map(|(name, size, _)| format!("{name} {size}\n"))
                .collect::<String>()
        }
        "remove" => format!(
            "removed={}",
            u8::from(files::remove(&path).unwrap_or(false))
        ),
        _ => String::new(),
    };
    hyscribe_sdk::ajax::wp_die(&said, 200).map_err(why)?;
    Ok(Value::Null)
}

/// The top page's load action while `ext_hooks` is `files` (SDK 0.9): a
/// download of a kept file and the upload of one, each after its nonce and
/// capability, as the PHP plugin handles them.
fn files_load() -> Answer {
    let get = superglobals::get().map_err(why)?;
    let post = superglobals::post().map_err(why)?;
    let (action, upload) = (
        json_field(&get, "ext_files"),
        json_field(&post, "ext_upload"),
    );
    if action.is_none() && upload.is_none() {
        return Ok(Value::Null);
    }
    if action.as_deref() == Some("probe") {
        return probe_download();
    }
    let nonce = json_field(&get, "_wpnonce").or_else(|| json_field(&post, "_wpnonce"));
    if auth::verify_nonce(&nonce.unwrap_or_default(), "ext-files") == 0 {
        let message = "<p>The link you followed has expired.</p>";
        admin::wp_die(message, "Link Expired", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    if !auth::can("manage_options", &[]) {
        admin::wp_die("<p>Sorry, you are not allowed to do that.</p>", "", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    if let Some(name) = json_field(&get, "name").filter(|_| action.as_deref() == Some("download")) {
        // As the PHP plugin answers a file that is not there.
        return match files::serve(&format!("{KEPT}/{name}"), &name, None, false) {
            Err(SdkError::Invalid(_)) => {
                admin::wp_die("File not found", "Error", 404).map_err(why)?;
                Ok(Value::Null)
            }
            sent => sent.map(|()| Value::Null).map_err(why),
        };
    }
    let name = json_field(&post, "name").unwrap_or_default();
    let tmp = json_field(&superglobals::files().map_err(why)?, "tmp_name");
    let kept = tmp.map(|tmp| files::keep_upload(&tmp, &format!("{KEPT}/{name}")));
    let size = kept.and_then(Result::ok).unwrap_or(0);
    let to = urls::admin_url(
        &format!("admin.php?page=hyscribe-test-top&kept={size}"),
        None,
    )
    .map_err(why)?;
    admin::wp_safe_redirect(&to, 302).map_err(why)?;
    Ok(Value::Null)
}

/// What a download from the page does before a nonce passed, and after one
/// it made itself: shown inline, refused without a nonce, refused inline
/// with one, and refused, as the request did not send it, kept as `ext_ran`.
fn probe_download() -> Answer {
    let path = format!("{KEPT}/a.csv");
    let inline = files::serve(&path, "a.csv", None, true);
    let bare = files::serve(&path, "a.csv", None, false);
    let passed = auth::verify_nonce(&auth::create_nonce("ext-files"), "ext-files");
    let shown = files::serve(&path, "a.csv", None, true);
    let sent = files::serve(&path, "a.csv", None, false);
    let ran = rounds(&[&inline, &bare, &passed, &shown, &sent])?;
    options::set("ext_ran", &ran, None).map_err(why)?;
    Ok(Value::Null)
}

fn ajax_die(_: Vec<Value>) -> Answer {
    hyscribe_sdk::ajax::wp_die("Nope", 403).map_err(why)?;
    Ok(Value::Null)
}

/// User meta of its own, as the PHP plugin writes it on activation.
fn write_user_meta() -> Result<(), SdkError> {
    use hyscribe_sdk::users::{add_user_meta, delete_user_meta, update_user_meta};
    update_user_meta(1, "_ext_note", &"Updated".into())?;
    add_user_meta(1, "_ext_bio", &"One".into(), false)?;
    add_user_meta(1, "_ext_bio", &"Two".into(), false)?;
    add_user_meta(1, "_ext_bio", &"Three".into(), true)?;
    delete_user_meta(1, "_ext_bio", Some(&"One".into())).map(drop)
}

/// The head hooks are on while `ext_hooks` is `head`, `title` or `remove`.
fn head_on() -> Option<String> {
    switched().filter(|on| ["head", "title", "remove"].contains(&on.as_str()))
}

/// `wp_head` at `priority`: a meta tag naming it.
fn head_meta(priority: u32) -> Answer {
    match head_on() {
        Some(_) => text(format!(
            "<meta name=\"ext-head\" content=\"{priority}\" />\n"
        )),
        None => Ok(Value::Null),
    }
}

/// `wp_head` at 0, which with `remove` takes core's canonical link and
/// title tags off first, as Yoast SEO does, and the adjacent posts' links,
/// as Rank Math does, printing what that answered.
fn head_zero(_: Vec<Value>) -> Answer {
    if head_on().as_deref() != Some("remove") {
        return head_meta(0);
    }
    for (function, priority) in [
        ("rel_canonical", 10),
        ("_wp_render_title_tag", 1),
        ("_block_template_render_title_tag", 1),
    ] {
        hooks::remove_core("wp_head", function, priority).map_err(why)?;
    }
    let adjacent = hooks::remove_core("wp_head", "adjacent_posts_rel_link_wp_head", 10);
    let adjacent = adjacent.map_err(why)?;
    text(format!(
        "<meta name=\"ext-adjacent\" content=\"{adjacent}\" />\n<meta name=\"ext-head\" content=\"0\" />\n"
    ))
}

fn head_one(_: Vec<Value>) -> Answer {
    head_meta(1)
}

/// `wp_head` at 10; while `ext_hooks` is `vars`, the query vars a plugin's
/// head reads, as Yoast SEO's search and term heads read them.
fn head_ten(_: Vec<Value>) -> Answer {
    if switched().as_deref() != Some("vars") {
        return head_meta(10);
    }
    let vars: Vec<String> = ["s", "cat", "ext_n"]
        .iter()
        .map(|name| format!("{name}={}", var(name)))
        .collect();
    let vars = format::esc_attr(&vars.join(";"));
    text(format!("<meta name=\"ext-vars\" content=\"{vars}\" />\n"))
}

/// The hook's value, or `on` in its place while the head hooks are on.
fn head_answer(args: Vec<Value>, on: impl FnOnce(String, Value) -> Answer) -> Answer {
    let value = args.into_iter().next().unwrap_or(Value::Null);
    match head_on() {
        Some(mode) => on(mode, value),
        None => Ok(value),
    }
}

/// An array's JSON with `more` members after its own.
fn with_members(value: Value, more: &str) -> Answer {
    match value {
        Value::Json(json) if json == "[]" => Ok(Value::Json(format!("{{{more}}}"))),
        Value::Json(json) => {
            let open = json.strip_suffix('}').unwrap_or("{");
            Ok(Value::Json(format!("{open},{more}}}")))
        }
        value => Ok(value),
    }
}

/// `pre_get_document_title`: a title of its own, printed as it is.
fn pre_title(args: Vec<Value>) -> Answer {
    head_answer(args, |mode, title| match mode.as_str() {
        "title" => text("Ext & <i>Raw</i>".into()),
        _ => Ok(title),
    })
}

fn title_sep(args: Vec<Value>) -> Answer {
    head_answer(args, |_, _| text("|".into()))
}

/// `document_title_parts`: a part of its own and an empty one.
fn title_parts(args: Vec<Value>) -> Answer {
    head_answer(args, |_, parts| {
        with_members(parts, "\"ext\":\"A & B\",\"none\":\"0\"")
    })
}

/// `document_title` before core's filters, which escape what it adds.
fn title_text(args: Vec<Value>) -> Answer {
    head_answer(args, |_, title| match title {
        Value::Text(title) => text(format!("{title} \"Wordpress\"")),
        title => Ok(title),
    })
}

/// `wp_robots` before core's callbacks, which take one of its directives.
fn robots_first(args: Vec<Value>) -> Answer {
    head_answer(args, |_, robots| {
        with_members(robots, "\"max-image-preview\":\"none\",\"ext-first\":true")
    })
}

/// `wp_robots` after core's: a directive with a value, and one off.
fn robots_last(args: Vec<Value>) -> Answer {
    head_answer(args, |_, robots| {
        with_members(robots, "\"ext-last\":\"yes\",\"ext-off\":false")
    })
}

/// Whether `ext_hooks` is `values`: the hooks whose values are arrays or
/// objects mark the page with what they were handed, as JSON.
fn values_on() -> bool {
    switched().as_deref() == Some("values")
}

/// The JSON of the first member named `name` in `json`, at any depth.
fn member<'a>(json: &'a str, name: &str) -> &'a str {
    let key = format!("{}:", json::string(name));
    // PHP escapes the slashes of a name such as `ns/name`.
    let escaped = key.replace('/', "\\/");
    let found = json.find(&key).map(|at| &json[at + key.len()..]);
    let found = found.or_else(|| json.find(&escaped).map(|at| &json[at + escaped.len()..]));
    let rest = found.unwrap_or("");
    let (mut depth, mut quoted, mut escaped) = (0u32, false, false);
    for (at, c) in rest.char_indices() {
        let end = match c {
            _ if escaped => {
                escaped = false;
                continue;
            }
            '\\' if quoted => {
                escaped = true;
                continue;
            }
            '"' => {
                quoted = !quoted;
                !quoted && depth == 0
            }
            _ if quoted => continue,
            '{' | '[' => {
                depth += 1;
                continue;
            }
            '}' | ']' if depth > 0 => {
                depth -= 1;
                depth == 0
            }
            '}' | ']' | ',' if depth == 0 => return &rest[..at],
            _ => continue,
        };
        if end {
            return &rest[..=at];
        }
    }
    rest
}

/// The hook's value, or `on` with it and its arguments while `values` is on.
fn valued(args: Vec<Value>, on: impl FnOnce(Value, &[Value]) -> Answer) -> Answer {
    valued_when(values_on(), args, on)
}

/// [`valued`] for any state.
fn valued_when(
    asked: bool,
    args: Vec<Value>,
    on: impl FnOnce(Value, &[Value]) -> Answer,
) -> Answer {
    let mut args = args.into_iter();
    let value = args.next().unwrap_or(Value::Null);
    let rest: Vec<Value> = args.collect();
    if asked { on(value, &rest) } else { Ok(value) }
}

fn json_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::Json(json)) => json.clone(),
        Some(Value::Text(text)) => json::string(text)
            .replace('/', "\\/")
            .replace("\\u0008", "\\b")
            .replace("\\u0009", "\\t")
            .replace("\\u000a", "\\n")
            .replace("\\u000c", "\\f")
            .replace("\\u000d", "\\r"),
        Some(Value::Int(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => "null".into(),
    }
}

fn appended(value: Value, more: &str) -> Answer {
    match value {
        Value::Text(text) => Ok(Value::Text(text + more)),
        value => Ok(value),
    }
}

/// `json` with `more` added to the text of its member `name`.
fn with_more(json: &str, name: &str, more: &str) -> String {
    let member = format!("{}:{}", json::string(name), self::member(json, name));
    let added = member
        .strip_suffix('"')
        .map(|text| format!("{text}{more}\""));
    json.replacen(&member, &added.unwrap_or(member.clone()), 1)
}

/// `render_block`: a post title's block, as JSON, after it.
fn block(args: Vec<Value>) -> Answer {
    match member(&json_of(args.get(1)), "blockName") {
        "\"core\\/post-title\"" => render_style("ext-rs-title", &["ext-rs-base"])?,
        "\"core\\/post-content\"" => render_style("ext-rs-after", &["ext-rs-base"])?,
        "\"core\\/post-featured-image\"" => render_style("ext-rs-empty", &[])?,
        _ => {}
    }
    valued(args, |content, args| {
        let block = json_of(args.first());
        if member(&block, "blockName") == "\"core\\/post-title\"" {
            appended(content, &format!("<!--ext-block:{block}-->"))
        } else {
            Ok(content)
        }
    })
}

/// The block `render_callback` of the `blocks` state: what the block was
/// handed, as JSON, before its inner blocks' markup.
fn card(args: Vec<Value>) -> Answer {
    if composing() {
        return composed_card(&args);
    }
    let block = json_of(args.get(2));
    // Plain text, as `key=value;...`: no quote or dash for the texturizing
    // of the page to change, so PHP's and the extension's agree byte for byte.
    let raw = |json: &str, name: &str| match member(json, name) {
        "" => "null".to_string(),
        found => found.trim_matches('"').replace("\\/", "/"),
    };
    let context = member(&block, "context");
    let query = member(context, "query");
    let per_page = if query.is_empty() {
        "null".into()
    } else {
        raw(query, "perPage")
    };
    let inner = member(member(&block, "parsed_block"), "innerBlocks")
        .matches("\"blockName\"")
        .count();
    let attributes = json_of(args.first());
    let fields = [
        ("name", raw(&block, "name")),
        ("label", raw(&attributes, "label")),
        ("postId", raw(context, "postId")),
        ("postType", raw(context, "postType")),
        ("queryId", raw(context, "queryId")),
        ("perPage", per_page),
        ("scope", raw(context, "hyscribe-test/scope")),
        ("filtered", raw(context, "hyscribe-test/filtered")),
        ("extra", raw(context, "hyscribe-test/extra")),
        ("undecl", raw(context, "hyscribe-test/undeclared")),
        ("keys", members(context).to_string()),
        ("inner", inner.to_string()),
        ("loop", loop_flag()),
        ("id", loop_id()),
    ];
    let fields: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    let content = args.get(1).and_then(Value::text).unwrap_or_default();
    text(format!(
        "<i class=\"ext-bc\">{}</i>{content}",
        fields.join(";")
    ))
}

/// The `compose` state's block (SDK 0.10): its inner blocks once for each
/// post of its `ids`, then the blocks of its `text`.
fn each(args: Vec<Value>) -> Answer {
    let attributes = json_of(args.first());
    let probe = member(&attributes, "probe");
    if !probe.is_empty() {
        return compose_probe(probe.trim_matches('"'));
    }
    let ids: Vec<u64> = member(&attributes, "ids")
        .trim_matches(['[', ']'])
        .split(',')
        .filter_map(|id| id.parse().ok())
        .collect();
    let count = ids.len().to_string();
    let extra = json::object(&[
        ("class", "\"ext-each\""),
        ("style", "\"margin:1px;\""),
        ("data-n", &json::string(&count)),
    ]);
    let wrapper = blocks::get_block_wrapper_attributes(&extra).map_err(why)?;
    let content = args.get(1).and_then(Value::text).unwrap_or_default();
    let html = |html: String| blocks::Piece::Html(html.into_bytes());
    let mut pieces = vec![html(format!("<!--each--><div {wrapper}>{content}"))];
    for id in ids {
        let post = query::get_post(id).map_err(why)?;
        let post_type = post.map(|post| post.post_type).unwrap_or_default();
        pieces.push(html("<section>".into()));
        let mut context = vec![
            ("postType", post_type.into()),
            ("postId", Value::Int(id as i64)),
        ];
        let query = member(member(&attributes, "give"), "query");
        if !query.is_empty() {
            context.push(("query", Value::Json(query.into())));
        }
        pieces.push(blocks::inner(&context));
        pieces.push(html("</section>".into()));
    }
    let text = member(&attributes, "text");
    let text = text
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'));
    let text = text.unwrap_or_default().replace("\\\"", "\"");
    pieces.push(blocks::Piece::Blocks(text.replace("\\/", "/")));
    blocks::compose(&pieces).map_err(why)?;
    let tools = match member(&attributes, "tools") {
        "true" => style_tools().map_err(why)?,
        _ => String::new(),
    };
    self::text(format!("{tools}</div><!--/each-->"))
}

/// Whether `ext_hooks` is a state that composes blocks.
fn composing() -> bool {
    matches!(switched().as_deref(), Some("compose" | "loops"))
}

/// The `loops` state's block, which gives its inner blocks a query.
fn query_loop(args: Vec<Value>) -> Answer {
    let handed = taken_notes();
    let wrapper = blocks::get_block_wrapper_attributes("[]").map_err(why)?;
    let content = args.get(1).and_then(Value::text).unwrap_or_default();
    text(format!(
        "<!--each--><div {wrapper}>{content}</div><pre>{}</pre><!--/each-->",
        format::esc_html(handed.trim_start())
    ))
}

/// `query_loop_block_query_vars` of the `loops` state: the arguments changed
/// as the query's `ext` says.
fn loop_vars(args: Vec<Value>) -> Answer {
    if switched().as_deref() != Some("loops") {
        return unchanged(args);
    }
    let (vars, block) = (json_of(args.first()), json_of(args.get(1)));
    let page = match args.get(2) {
        Some(Value::Int(page)) => *page,
        _ => 0,
    };
    let context = member(&block, "context");
    let name = member(&block, "name").trim_matches('"').replace("\\/", "/");
    keep_note(&format!("\n{name} {page} {context} {vars}"));
    let value = vars;
    let ext = member(member(context, "query"), "ext").trim_matches('"');
    Ok(Value::Json(match ext {
        "ids" => {
            let value = set_member(value, "post__in", "[7723,1,7722,7724,7725]");
            set_member(value, "orderby", "\"post__in\"")
        }
        "meta" => set_member(value, "meta_query", r#"[{"key":"_ext","value":"1"}]"#),
        "tag" => {
            let clause = r#"[{"taxonomy":"post_tag","field":"slug","terms":["ext-blue"]}]"#;
            set_member(value, "tax_query", clause)
        }
        "all" => set_member(value, "posts_per_page", "-1"),
        "uncounted" => set_member(value, "no_found_rows", "true"),
        "product" => set_member(value, "post_type", "\"ext_product\""),
        "empty" => "[]".into(),
        "nothing" => return Ok(Value::Null),
        // What the manifest does not let it read, and what a visitor may not.
        "secret" => set_member(value, "meta_query", r#"[{"key":"_secret","value":"1"}]"#),
        "hidden" => set_member(value, "post_status", "[\"draft\",\"private\"]"),
        "any" => set_member(value, "post_status", "\"any\""),
        "kinds" => set_member(value, "post_type", "[\"ext_note\",\"wp_block\"]"),
        "odd" => set_member(value, "post_parent", "-1"),
        _ => value,
    }))
}

/// The JSON object `json` with its member `name` the JSON `to`.
fn set_member(json: String, name: &str, to: &str) -> String {
    let rest = without(&json, name);
    let open = rest.strip_suffix('}').unwrap_or("{");
    let comma = if open.len() > 1 { "," } else { "" };
    format!("{open}{comma}{}:{to}}}", json::string(name))
}

/// `init` of the `patterns` state: block patterns and categories registered
/// and taken out, then one of what each call answered.
fn patterns(_: Vec<Value>) -> Answer {
    use hyscribe_sdk::block_patterns::{
        register, register_category, unregister, unregister_category,
    };
    if switched().as_deref() != Some("patterns") {
        return Ok(Value::Null);
    }
    let buy = "<!-- wp:paragraph -->\n<p>Buy now</p>\n<!-- /wp:paragraph -->";
    let titled = |title: &str, content: &str| {
        format!(
            "{{\"title\":{},\"content\":{}}}",
            json::string(title),
            json::string(content)
        )
    };
    let button = titled("Buy", buy).trim_end_matches('}').to_string()
        + r#","categories":["ext-shop","buttons"],"keywords":["shop"],"blockTypes":["core/paragraph"],"postTypes":["page"],"templateTypes":["single"],"viewportWidth":700,"inserter":false,"description":"A <b>button</b>.","source":"plugin"}"#;
    let page = r#"<!-- wp:group --><div class="wp-block-group"><!-- wp:pattern {"slug":"hyscribe-test/buy"} /--><!-- wp:pattern {"slug":"hyscribe-test/page"} /--></div><!-- /wp:group -->"#;
    let shop = r#"{"label":"Shop & more","description":"Of the shop."}"#;
    let answers = [
        register_category("ext-shop", shop).is_ok(),
        register_category("ext-gone", r#"{"label":"Gone"}"#).is_ok(),
        register_category("featured", r#"{"label":"Ext featured"}"#).is_ok(),
        register("hyscribe-test/buy", &button).is_ok(),
        register("hyscribe-test/page", &titled("Page", page)).is_ok(),
        register("hyscribe-test/gone", &titled("Gone", "x")).is_ok(),
        register("hyscribe-test/twice", &titled("First", "x")).is_ok(),
        register("hyscribe-test/twice", &titled("Second", buy)).is_ok(),
        register("core/query-small-posts", &titled("Ext small", buy)).is_ok(),
        register("hyscribe-test/bad", r#"{"title":"Bad"}"#).is_ok(),
        matches!(unregister("hyscribe-test/gone"), Ok(true)),
        matches!(unregister("core/query-grid-posts"), Ok(true)),
        matches!(unregister("core/query-grid-posts"), Ok(true)),
        matches!(unregister("hyscribe-test/none"), Ok(true)),
        matches!(unregister_category("ext-gone"), Ok(true)),
        matches!(unregister_category("gallery"), Ok(true)),
        matches!(unregister_category("gallery"), Ok(true)),
    ];
    // The theme's are its own: PHP lets any plugin take them.
    let theirs = [
        register("twentytwentyfive/header", &titled("Mine", "x")).is_err(),
        unregister("twentytwentyfive/header").is_err(),
    ];
    if theirs.contains(&false) {
        return Err("the theme's pattern was taken".into());
    }
    let answers = answers.map(|answer| if answer { "true" } else { "false" });
    let answers = format!("[{}]", answers.join(","));
    register("hyscribe-test/answers", &titled("Answers", &answers)).map_err(why)?;
    Ok(Value::Null)
}

/// The bounds of `compose`, for the host's tests.
fn compose_probe(probe: &str) -> Answer {
    let empty = || blocks::Piece::Html(Vec::new());
    let of = |bytes| blocks::Piece::Html(vec![b'x'; bytes]);
    let half = 4 << 20;
    let tried = match probe {
        "pieces" => vec![
            blocks::compose(&vec![empty(); 1023]),
            blocks::compose(&[empty(), empty()]),
            blocks::compose(&[empty()]),
        ],
        "bytes" => vec![
            blocks::compose(&[of(half)]),
            blocks::compose(&[of(half + 1)]),
            blocks::compose(&[of(half - 6), blocks::Piece::Blocks("text".into())]),
            blocks::compose(&[blocks::inner(&[("a", "bc".into())])]),
            blocks::compose(&[blocks::inner(&[("ab", Value::Null)])]),
        ],
        "json" => vec![blocks::compose(&[
            blocks::inner(&[("postId", Value::Int(7)), ("n", Value::Json("[1]".into()))]),
            blocks::Piece::Blocks("t".into()),
            blocks::Piece::Html(b"h".to_vec()),
        ])],
        "bad" => vec![blocks::compose(&[blocks::inner(&[(
            "n",
            Value::Json("{".into()),
        )])])],
        _ => {
            blocks::compose(&[of(1)]).map_err(why)?;
            return Err("failed after it composed".into());
        }
    };
    text(format!("{tried:?}"))
}

/// What the style helpers and the password tag answer in a callback.
fn style_tools() -> Result<String, SdkError> {
    let fluid = Some(r#"{"typography":{"fluid":true}}"#);
    let size = |preset, settings| {
        context::wp_get_typography_font_size_value(preset, settings).map(|size| match size {
            Value::Text(size) => size,
            Value::Null => "null".into(),
            other => format!("{other:?}"),
        })
    };
    let lines = [
        blocks::get_block_wrapper_attributes("[]")?,
        context::safecss_filter_attr("color:red;position:fixed;width:expression(1);margin:2px")?,
        size(
            r#"{"size":"2rem","fluid":{"min":"1rem","max":"3rem"}}"#,
            None,
        )?,
        size(r#"{"size":"20px"}"#, None)?,
        size(r#"{"name":"none"}"#, None)?,
        size(r#"{"size":"20px"}"#, fluid)?,
        size(r#"{"size":"20px","fluid":false}"#, fluid)?,
        context::post_password_required(Some(7714))?.to_string(),
        context::post_password_required(Some(1))?.to_string(),
    ];
    let lines = lines.map(|line| format::esc_html(&line));
    Ok(format!("<pre>{}</pre>", lines.join("\n")))
}

/// The card in the `compose` state.
fn composed_card(args: &[Value]) -> Answer {
    let block = json_of(args.get(2));
    let context = member(&block, "context");
    let label = member(&json_of(args.first()), "label")
        .trim_matches('"')
        .replace("\\/", "/");
    let given = |name| match member(context, name) {
        "" => "null".to_string(),
        found => found.trim_matches('"').to_string(),
    };
    // The plugin registers no hooked block in this state.
    if label.starts_with("hooked-") || label == "single" {
        return text(String::new());
    }
    let content = args.get(1).and_then(Value::text).unwrap_or_default();
    text(format!(
        "<!--each--><i>{label};{};{};{};{}</i>{content}<!--/each-->",
        given("postId"),
        given("postType"),
        given("hyscribe-test/scope"),
        loop_id(),
    ))
}

/// `render_block_data` of the `compose` state: a block labelled `data` is
/// told its parent, one of the class `swap` is a heading instead.
fn block_data(args: Vec<Value>) -> Answer {
    if member(&json_of(args.first()), "blockName") == "\"core\\/post-title\"" {
        render_style("ext-rs-data", &[])?;
    }
    if !composing() {
        return unchanged(args);
    }
    let block = json_of(args.first());
    let attrs = member(&block, "attrs");
    if member(attrs, "label") == "\"outside\"" {
        return text(format!(
            "{:?}",
            blocks::compose(&[blocks::Piece::Html(Vec::new())])
        ));
    }
    if member(attrs, "label") == "\"data\"" {
        let parent = match args.get(2) {
            Some(Value::Json(parent)) => member(parent, "name").trim_matches('"').to_string(),
            _ => "none".into(),
        };
        let source = json_of(args.get(1));
        let label = member(member(&source, "attrs"), "label").trim_matches('"');
        let label = format!("\"label\":\"{label} in {parent}\"");
        return Ok(Value::Json(block.replacen("\"label\":\"data\"", &label, 1)));
    }
    if member(attrs, "className") == "\"swap\"" {
        let heading = r#"{"blockName":"core/heading","attrs":[],"innerBlocks":[],"innerHTML":"<h2>Swapped</h2>","innerContent":["<h2>Swapped</h2>"]}"#;
        return Ok(Value::Json(heading.into()));
    }
    unchanged(args)
}

/// `render_block_{$name}` of the `compose` state: the block's name after it.
fn block_named(args: Vec<Value>) -> Answer {
    if !composing() {
        return unchanged(args);
    }
    let name = member(&json_of(args.get(1)), "blockName")
        .trim_matches('"')
        .replace("\\/", "/");
    let html = args.into_iter().next().unwrap_or(Value::Null);
    appended(html, &format!("<!--rb:{name}-->"))
}

/// `in_the_loop()` as `var_export()` writes it, or what the host said.
fn loop_flag() -> String {
    match context::in_the_loop() {
        Ok(flag) => flag.to_string(),
        Err(err) => format!("{err:?}"),
    }
}

/// `get_the_ID()` as `var_export()` writes it, or what the host said.
fn loop_id() -> String {
    match context::get_the_id() {
        Ok(id) => id.map_or("false".into(), |id| id.to_string()),
        Err(err) => format!("{err:?}"),
    }
}

/// The number of members of the JSON object `json`.
fn members(json: &str) -> usize {
    let (mut depth, mut quoted, mut escaped, mut count) = (0u32, false, false, 0);
    for c in json.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            ':' if depth == 1 => count += 1,
            _ => {}
        }
    }
    count
}

/// `json` without its member `name`.
fn without(json: &str, name: &str) -> String {
    let found = member(json, name);
    if found.is_empty() {
        return json.to_string();
    }
    let key = json::string(name);
    let escaped = key.replace('/', "\\/");
    let whole = |key: &str| format!("{key}:{found}");
    for key in [key, escaped] {
        let own = whole(&key);
        for pattern in [format!("{own},"), format!(",{own}"), own] {
            if json.contains(&pattern) {
                return json.replacen(&pattern, "", 1);
            }
        }
    }
    json.to_string()
}

/// `render_block_context`: the card is told the context was filtered, and
/// by its label has more added, a scope and the post taken out, or the
/// post's type changed.
fn block_context(args: Vec<Value>) -> Answer {
    if switched().as_deref() != Some("blocks") {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    }
    let context = json_of(args.first());
    let block = json_of(args.get(1));
    let named = member(&block, "blockName").replace("\\/", "/") == "\"hyscribe-test/card\"";
    if !named {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    }
    let label = member(member(&block, "attrs"), "label")
        .trim_matches('"')
        .to_string();
    let mut added = vec!["\"hyscribe-test/filtered\":\"yes\"".to_string()];
    let mut object = context;
    match label.as_str() {
        "add" => {
            added.push("\"hyscribe-test/extra\":\"added\"".into());
            added.push("\"hyscribe-test/undeclared\":\"added\"".into());
        }
        "drop" => {
            object = without(&without(&object, "hyscribe-test/scope"), "postId");
        }
        "change" => {
            let own = format!("\"postType\":{}", member(&object, "postType"));
            if object.contains(&own) {
                object = object.replacen(&own, "\"postType\":\"changed\"", 1);
            }
        }
        _ => {}
    }
    let more = added.join(",");
    let object = match object.strip_suffix('}') {
        Some(open) if open.len() > 1 => format!("{open},{more}}}"),
        _ => format!("{{{more}}}"),
    };
    Ok(Value::Json(object))
}

/// `hooked_block_types`: the hooked block goes before the site title too.
fn hooked_types(args: Vec<Value>) -> Answer {
    if switched().as_deref() != Some("blocks") {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    }
    let types = json_of(args.first());
    let at = (first_of(&args, 1), first_of(&args, 2));
    if at != ("before".to_string(), "core/site-title".to_string()) {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    }
    let added = "\"hyscribe-test\\/hooked\"";
    Ok(Value::Json(match types.strip_suffix(']') {
        Some(open) if open.len() > 1 => format!("{open},{added}]"),
        _ => format!("[{added}]"),
    }))
}

fn first_of(args: &[Value], at: usize) -> String {
    args.get(at)
        .and_then(Value::text)
        .unwrap_or_default()
        .to_string()
}

/// `hooked_block_hyscribe-test/hooked`: the block is labeled with where it goes.
fn hooked_block(args: Vec<Value>) -> Answer {
    let position = first_of(&args, 2);
    Ok(Value::Json(format!(
        "{{\"blockName\":\"hyscribe-test\\/hooked\",\"attrs\":{{\"label\":\"hooked-{position}\"}},\"innerBlocks\":[],\"innerHTML\":\"\",\"innerContent\":[]}}"
    )))
}

fn site_title(args: Vec<Value>) -> Answer {
    valued(args, |content, _| {
        appended(content, "<!--ext-site-title-->")
    })
}

/// Whether `ext_hooks` is `cform`: the comment form's hooks mark the form.
fn cform_on() -> bool {
    switched().as_deref() == Some("cform")
}

/// `value` with the member `name` of its JSON object set to `to`.
fn with_member(value: Value, name: &str, to: &str) -> Value {
    let Value::Json(json) = value else {
        return value;
    };
    let old = format!("{}:{}", json::string(name), member(&json, name));
    let new = format!("{}:{}", json::string(name), json::string(to));
    Value::Json(json.replacen(&old, &new, 1))
}

/// The comment form's actions: a comment naming the hook, and what the
/// hooks that are handed something were handed.
fn cform_action(args: Vec<Value>) -> Answer {
    let Some(hook) = hooks::current().filter(|_| cform_on()) else {
        return Ok(Value::Null);
    };
    let mark = match hook.as_str() {
        "comment_form" => format!("comment_form:{}", json_of(args.first())),
        "comment_form_logged_in_after" => format!(
            "logged_in_after:{}{}",
            json_of(args.first()),
            json_of(args.get(1))
        ),
        hook => hook.to_string(),
    };
    text(format!("<!--ext-cf:{mark}-->"))
}

/// The conditional tags true on `hook`, appended to `ext_ran`.
fn kinds(hook: &str) -> Answer {
    let tags = [
        ("is_robots", context::is_robots()),
        ("is_favicon", context::is_favicon()),
        ("is_trackback", context::is_trackback()),
        ("is_home", context::is_home()),
        ("is_front_page", context::is_front_page()),
        ("is_404", context::is_404()),
        ("is_feed", context::is_feed()),
        ("is_singular", context::is_singular(&[])),
        ("is_category", context::is_category()),
    ];
    let mut held = Vec::new();
    for (tag, is) in tags {
        if is.map_err(why)? {
            held.push(tag);
        }
    }
    let ran = match options::get("ext_ran").map_err(why)? {
        Some(Value::Text(ran)) => ran,
        _ => String::new(),
    };
    let ran = Value::Text(format!("{ran}{hook}:{};", held.join(",")));
    options::set("ext_ran", &ran, None).map_err(why)?;
    Ok(Value::Null)
}

fn kinds_headers(_: Vec<Value>) -> Answer {
    kinds("headers")
}

fn kinds_wp(_: Vec<Value>) -> Answer {
    kinds("wp")
}

fn kinds_early(_: Vec<Value>) -> Answer {
    kinds("early")
}

fn kinds_late(_: Vec<Value>) -> Answer {
    kinds("late")
}

fn kinds_head(_: Vec<Value>) -> Answer {
    kinds("head")
}

/// `comments_open` and `pings_open` at 20 while `ext_hooks` is an `open-`
/// state, as the PHP plugin answers them; `open-fails` answers an error and
/// `open-traps` does not run to its end.
fn open_late(args: Vec<Value>) -> Answer {
    let given = args.first().cloned().unwrap_or(Value::Null);
    let kept = args.get(1).and_then(Value::int) == Some(2);
    match switched().as_deref() {
        Some("open-closed" | "open-kept") if !kept => Ok(Value::Bool(false)),
        Some("open-opened") => text("yes".into()),
        Some("open-fails") => Err("no answer".into()),
        Some("open-traps") => core::arch::wasm32::unreachable(),
        _ => Ok(given),
    }
}

/// `post_password_required` at 20 while `ext_hooks` is a `pass-` state, as
/// the PHP plugin answers it; `pass-fails` answers an error and `pass-traps`
/// does not run to its end.
fn pass_late(args: Vec<Value>) -> Answer {
    pass("pass-asks", args)
}

/// The same hook at 10, where the REST API's own callback is.
fn pass_early(args: Vec<Value>) -> Answer {
    pass("pass-early", args)
}

fn pass(asks: &str, args: Vec<Value>) -> Answer {
    let page = member(&json_of(args.get(1)), "ID") == "2";
    match switched().as_deref() {
        Some("pass-lifts") => text(String::new()),
        Some("pass-fails") => Err("no answer".into()),
        Some("pass-traps") => core::arch::wasm32::unreachable(),
        Some(state) if state == asks && !page => text("yes".into()),
        _ => Ok(args.first().cloned().unwrap_or(Value::Null)),
    }
}

/// The actions of a refused comment, kept in `ext_ran` with its post in the
/// same states.
fn refused(args: Vec<Value>) -> Answer {
    if switched().is_some_and(|state| state.starts_with("pass-")) {
        let ran = match options::get("ext_ran").map_err(why)? {
            Some(Value::Text(ran)) => ran,
            _ => String::new(),
        };
        let hook = hooks::current().unwrap_or_default();
        let post = args.first().and_then(Value::int).unwrap_or_default();
        let ran = Value::Text(format!("{ran}{hook}:{post};"));
        options::set("ext_ran", &ran, None).map_err(why)?;
    }
    Ok(Value::Null)
}

/// The same hooks at 5, before core closes old posts.
fn open_early(args: Vec<Value>) -> Answer {
    match switched().as_deref() {
        Some("open-early") => Ok(Value::Bool(true)),
        _ => Ok(args.first().cloned().unwrap_or(Value::Null)),
    }
}

/// `get_comments_number` in the same states.
fn comments_number(args: Vec<Value>) -> Answer {
    let kept = args.get(1).and_then(Value::int) == Some(2);
    match switched().as_deref() {
        Some("open-closed") if !kept => text("0".into()),
        Some("open-one") => Ok(Value::Int(1)),
        Some("open-many") => Ok(Value::Int(1234)),
        _ => Ok(args.first().cloned().unwrap_or(Value::Null)),
    }
}

/// The comment form's filters: a mark after each string, a field of its own
/// and other defaults in the arrays.
fn cform_filter(args: Vec<Value>) -> Answer {
    let hook = hooks::current().unwrap_or_default();
    let value = args.first().cloned().unwrap_or(Value::Null);
    if !cform_on() {
        return Ok(value);
    }
    let unquoted = |json: String| json.trim_matches('"').to_string();
    let named = |name: &str| unquoted(member(&json_of(args.get(1)), name).into());
    let mark = match hook.as_str() {
        "comment_form_default_fields" => {
            let field = "\"ext\":\"<p class=\\\"comment-form-ext\\\">Ext</p>\"";
            return with_members(value, field);
        }
        "comment_form_defaults" => {
            let value = with_member(value, "title_reply", "Say it");
            let value = with_member(value, "label_submit", "Send");
            let value = with_member(value, "class_submit", "submit ext-submit");
            let Value::Json(json) = &value else {
                return Ok(value);
            };
            return Ok(Value::Json(with_more(
                json,
                "comment_notes_before",
                "<!--ext-cf:defaults-->",
            )));
        }
        "comment_form_fields" => {
            let Value::Json(json) = &value else {
                return Ok(value);
            };
            return Ok(Value::Json(with_more(
                json,
                "comment",
                "<!--ext-cf:fields-->",
            )));
        }
        "comment_form_logged_in" => format!("logged_in:{}", json_of(args.get(2))),
        "comment_form_submit_button" => {
            format!("button:{}{}", named("name_submit"), named("id_form"))
        }
        "comment_form_submit_field" => {
            format!("submit-field:{}", member(&json_of(args.get(1)), "format"))
        }
        "comment_id_fields" => {
            format!("ids:{}:{}", json_of(args.get(1)), json_of(args.get(2)))
        }
        "cancel_comment_reply_link" => {
            let (url, label) = (first(&args[1..]), first(&args[2..]));
            format!("cancel:{url}:{label}")
        }
        hook => format!("field-{}", hook.trim_start_matches("comment_form_field_")),
    };
    appended(value, &format!("<!--ext-cf:{mark}-->"))
}

/// `the_password_form`: the post's ID and title, and the message.
fn password_form(args: Vec<Value>) -> Answer {
    valued(args, |output, args| {
        let post = json_of(args.first());
        let marked = format!(
            "<!--ext-password:{}{}{}-->",
            member(&post, "ID"),
            member(&post, "post_title"),
            json_of(args.get(1))
        );
        appended(output, &marked)
    })
}

/// `wp_get_attachment_image_attributes`: a class, the size and the
/// attachment's type, and a width of its own.
fn image_attributes(args: Vec<Value>) -> Answer {
    valued(args, |attr, args| {
        let Value::Json(attr) = attr else {
            return Ok(attr);
        };
        let attr = with_more(&attr, "class", " ext");
        let attachment = json_of(args.first());
        let ext = json_of(args.get(1)) + member(&attachment, "post_mime_type");
        let added = format!("\"data-ext\":{},\"width\":\"640\"", json::string(&ext));
        with_members(Value::Json(attr), &added)
    })
}

/// `wp_nav_menu_args`: a class of its own on the menu.
fn menu_args(args: Vec<Value>) -> Answer {
    valued(args, |args, _| {
        let Value::Json(args) = args else {
            return Ok(args);
        };
        Ok(Value::Json(with_more(&args, "menu_class", " ext-menu")))
    })
}

/// `nav_menu_css_class`: the depth, the item's type and the menu's class.
fn menu_classes(args: Vec<Value>) -> Answer {
    valued(args, |_, args| {
        let (item, menu) = (json_of(args.first()), json_of(args.get(1)));
        let depth = json_of(args.get(2));
        let classes = format!(
            "[\"ext-{depth}\",{},{}]",
            member(&item, "type"),
            member(&menu, "menu_class")
        );
        Ok(Value::Json(classes))
    })
}

fn menu_item_id(args: Vec<Value>) -> Answer {
    valued(args, |id, _| match id {
        Value::Text(id) => text(format!("ext-{id}")),
        id => Ok(id),
    })
}

/// `nav_menu_item_title`: the item's type label after it.
fn menu_title(args: Vec<Value>) -> Answer {
    valued(args, |title, args| {
        appended(title, member(&json_of(args.first()), "type_label"))
    })
}

/// `nav_menu_link_attributes`: what the item links to and whether it is current.
fn link_attributes(args: Vec<Value>) -> Answer {
    valued(args, |atts, args| {
        let item = json_of(args.first());
        let ext = ["object_id", "url", "current", "ext_obj"].map(|name| member(&item, name));
        let added = format!("\"data-ext\":{}", json::string(&ext.concat()));
        with_members(atts, &added)
    })
}

/// `walker_nav_menu_start_el`: the depth, the item's order and the menu.
fn start_el(args: Vec<Value>) -> Answer {
    valued(args, |output, args| {
        let item = json_of(args.first());
        let marked = format!(
            "<!--ext-start:{}{}{}-->",
            json_of(args.get(1)),
            member(&item, "menu_order"),
            member(&json_of(args.get(2)), "menu")
        );
        appended(output, &marked)
    })
}

/// `nav_menu_submenu_css_class`: a class naming the depth.
fn submenu_classes(args: Vec<Value>) -> Answer {
    valued(args, |classes, args| match classes {
        Value::Json(classes) => {
            let open = classes.strip_suffix(']').unwrap_or("[");
            let comma = if open == "[" { "" } else { "," };
            let depth = json_of(args.get(1));
            Ok(Value::Json(format!("{open}{comma}\"ext-sub-{depth}\"]")))
        }
        classes => Ok(classes),
    })
}

/// `wp_nav_menu_objects`: each item opens in a new window and carries a
/// property of its own, which `nav_menu_link_attributes` reads.
fn menu_objects(args: Vec<Value>) -> Answer {
    valued(args, |items, args| {
        let Value::Json(items) = items else {
            return Ok(items);
        };
        let arguments = json_of(args.first());
        let depth = member(&arguments, "depth");
        let items = items.replace("\"target\":\"\"", "\"target\":\"_blank\"");
        let marked = items
            .replace(
                "\"current_item_parent\":false}",
                &format!("\"current_item_parent\":false,\"ext_obj\":\"o{depth}\"}}"),
            )
            .replace(
                "\"current_item_parent\":true}",
                &format!("\"current_item_parent\":true,\"ext_obj\":\"o{depth}\"}}"),
            );
        Ok(Value::Json(marked))
    })
}

/// `nav_menu_item_args`: a mark after each item's link, of its depth and
/// order.
fn item_args(args: Vec<Value>) -> Answer {
    valued(args, |arguments, args| {
        let Value::Json(arguments) = arguments else {
            return Ok(arguments);
        };
        let order = member(&json_of(args.first()), "menu_order").to_string();
        let mark = format!("<!--ext-args:{}{order}-->", json_of(args.get(1)));
        Ok(Value::Json(with_more(&arguments, "link_after", &mark)))
    })
}

/// `rawurlencode()`.
fn rawurlencode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `pre_get_avatar`: user 1's avatar is an image of its own. What the
/// avatar filters are handed for `$id_or_email` is a user's ID or the
/// address's hash, never the address (SDK 0.9).
fn pre_avatar(args: Vec<Value>) -> Answer {
    valued(args, |avatar, args| {
        if json_of(args.first()) != "1" {
            return Ok(avatar);
        }
        let size = member(&json_of(args.get(1)), "size").to_string();
        text(format!(
            "<img class=\"ext-pre\" alt=\"\" data-ext=\"{size}:1\"/>"
        ))
    })
}

/// `pre_get_avatar_data`: what it is handed marks the extra attributes.
fn pre_avatar_data(args: Vec<Value>) -> Answer {
    valued(args, |data, args| {
        let Value::Json(data) = data else {
            return Ok(data);
        };
        let who = json_of(args.first()).replace('"', "\\\"");
        let current = member(&data, "extra_attr");
        let apart = if current.trim_matches('"').is_empty() {
            ""
        } else {
            " "
        };
        let more = format!("{apart}data-pre='{who}'");
        Ok(Value::Json(with_more(&data, "extra_attr", &more)))
    })
}

/// `get_avatar_data`: a class of its own, and what was found after the
/// alternative text.
fn avatar_data(args: Vec<Value>) -> Answer {
    valued(args, |data, _| {
        let Value::Json(data) = data else {
            return Ok(data);
        };
        let class = member(&data, "class").to_string();
        let inner = class.strip_prefix('"').and_then(|c| c.strip_suffix('"'));
        let new = match inner {
            Some(inner) if !inner.is_empty() => format!("\"{inner} ext-data\""),
            _ => "\"ext-data\"".to_string(),
        };
        let data = data.replacen(
            &format!("\"class\":{class}"),
            &format!("\"class\":{new}"),
            1,
        );
        let found = if member(&data, "found_avatar") == "true" {
            " found"
        } else {
            " unknown"
        };
        Ok(Value::Json(with_more(&data, "alt", found)))
    })
}

/// `get_avatar_url`: who it was for and the size, in the query.
fn avatar_url(args: Vec<Value>) -> Answer {
    valued(args, |url, args| match url {
        Value::Text(url) => {
            let who = rawurlencode(&json_of(args.first()));
            let size = member(&json_of(args.get(1)), "size").to_string();
            text(format!("{url}&ext={who}&s2={size}"))
        }
        url => Ok(url),
    })
}

/// `get_avatar`: who it was for and the size, after the image.
fn avatar_html(args: Vec<Value>) -> Answer {
    valued(args, |avatar, args| {
        let mark = format!(
            "<!--ext-avatar:{}:{}-->",
            json_of(args.first()),
            json_of(args.get(1))
        );
        appended(avatar, &mark)
    })
}

/// `wp_nav_menu_items`: an item showing the menu's depth.
fn menu_items(args: Vec<Value>) -> Answer {
    valued(args, |items, args| {
        let depth = member(&json_of(args.first()), "depth").to_string();
        appended(items, &format!("<li>{depth}</li>"))
    })
}

/// Whether `ext_hooks` is `template`: the hooks of the templates' tags and
/// of what a page prints around its content mark what they are handed.
fn template_on() -> bool {
    switched().as_deref() == Some("template")
}

/// `excerpt_length`: seven words.
fn template_length(args: Vec<Value>) -> Answer {
    valued_when(template_on(), args, |_, _| Ok(Value::Int(7)))
}

/// `excerpt_more`: a word of its own in place of core's.
fn template_more(args: Vec<Value>) -> Answer {
    valued_when(template_on(), args, |_, _| text(" ext-more".into()))
}

/// Whether `ext_hooks` is `restglobal`: the excerpt hooks name the post
/// they are made for.
fn global_on() -> bool {
    switched().as_deref() == Some("restglobal")
}

/// `excerpt_length`: three words.
fn global_length(args: Vec<Value>) -> Answer {
    valued_when(global_on(), args, |_, _| Ok(Value::Int(3)))
}

/// `excerpt_more`: the ID, title and link of the global post.
fn global_more(args: Vec<Value>) -> Answer {
    valued_when(global_on(), args, |_, _| {
        let id = context::get_the_id().map_err(why)?.unwrap_or_default();
        let title = reads::get_post_field("post_title", id).map_err(why)?;
        let link = reads::get_permalink(id).map_err(why)?.unwrap_or_default();
        text(format!(" [more:{id}|{title}|{link}]"))
    })
}

/// `the_content_more_link`: a mark with the link's text.
fn template_more_link(args: Vec<Value>) -> Answer {
    valued_when(template_on(), args, |link, rest| {
        let words = json_of(rest.first());
        appended(link, &format!("<!--ext-more-link:{words}-->"))
    })
}

/// `get_calendar`: a mark with the arguments it was made with.
fn template_calendar(args: Vec<Value>) -> Answer {
    valued_when(template_on(), args, |calendar, rest| {
        let made = json_of(rest.first());
        appended(calendar, &format!("<!--ext-calendar:{made}-->"))
    })
}

/// `get_the_archive_title`: a mark with the title before the prefix and the
/// prefix.
fn template_title(args: Vec<Value>) -> Answer {
    valued_when(template_on(), args, |title, rest| {
        let (original, prefix) = (json_of(rest.first()), json_of(rest.get(1)));
        appended(title, &format!("<!--ext-title:{original}|{prefix}-->"))
    })
}

/// `get_the_archive_title_prefix`: an exclamation mark after a prefix.
fn template_prefix(args: Vec<Value>) -> Answer {
    valued_when(template_on(), args, |prefix, _| match prefix {
        Value::Text(prefix) if !prefix.is_empty() => text(format!("{prefix}!")),
        prefix => Ok(prefix),
    })
}

/// `default_wp_template_part_areas`: two more while `ext_hooks` is `areas`,
/// one without a tag.
fn part_areas(args: Vec<Value>) -> Answer {
    let on = switched().as_deref() == Some("areas");
    valued_when(on, args, |areas, _| {
        let areas = json_of(Some(&areas));
        let listed = areas.strip_suffix(']').unwrap_or("[");
        Ok(Value::Json(format!(
            r#"{listed},{{"area":"ext-aside","label":"Ext aside","description":"Beside the content.","icon":"sidebar","area_tag":"aside"}},{{"area":"ext-plain","label":"Ext plain","description":"","icon":"layout"}}]"#
        )))
    })
}

/// What a callback prints while `ext_hooks` is `template`.
fn template_mark(name: &str) -> Answer {
    if template_on() {
        text(format!("<!--ext-{name}-->\n"))
    } else {
        Ok(Value::Null)
    }
}

fn body_open(_: Vec<Value>) -> Answer {
    template_mark("body-open")
}

fn foot_mark(_: Vec<Value>) -> Answer {
    template_mark("footer")
}

fn login_head(_: Vec<Value>) -> Answer {
    template_mark("login-head")
}

fn login_foot(_: Vec<Value>) -> Answer {
    template_mark("login-footer")
}

/// Whether `wp_doing_ajax()` was true on `init`.
static INIT_AJAX: AtomicBool = AtomicBool::new(false);

/// `init`: whether the request is Ajax, as a plugin that registers in it
/// has done that before a request.
fn init_seen(_: Vec<Value>) -> Answer {
    INIT_AJAX.store(
        matches!(context::wp_doing_ajax(), Ok(true)),
        Ordering::Relaxed,
    );
    Ok(Value::Null)
}

/// `wp_ajax_ext_hooks`: how many times `init` and `admin_init` have run.
fn ajax_hooks(_: Vec<Value>) -> Answer {
    let data = hooks_seen();
    hyscribe_sdk::ajax::wp_send_json_success(Some(&data), None).map_err(why)?;
    Ok(Value::Null)
}

/// The JSON of how many times `init` and `admin_init` have run.
fn hooks_seen() -> String {
    let (init, admin) = (hooks::did_action("init"), hooks::did_action("admin_init"));
    format!("{{\"init\":{init},\"admin_init\":{admin}}}")
}

fn menu(args: Vec<Value>) -> Answer {
    valued(args, |menu, _| appended(menu, "<!--ext-menu-->"))
}

/// What the page context and the host's escaping answer on this page
/// (SDK 0.6), as the plugin it stands in for adds them in its `context`
/// state: `ext-<tag>` for each conditional tag that is true, then
/// `ext-<name>-<hex of the answer>` for each value, `false` for none.
fn context_classes() -> Vec<String> {
    let tags = [
        ("is_front_page", context::is_front_page()),
        ("is_home", context::is_home()),
        ("is_singular", context::is_singular(&[])),
        ("is_singular_page", context::is_singular(&["page"])),
        ("is_single", context::is_single()),
        ("is_page", context::is_page()),
        ("is_archive", context::is_archive()),
        ("is_category", context::is_category()),
        ("is_tag", context::is_tag()),
        ("is_author", context::is_author()),
        ("is_search", context::is_search()),
        ("is_404", context::is_404()),
        ("is_paged", context::is_paged()),
        ("is_rtl", context::is_rtl()),
        ("in_the_loop", context::in_the_loop()),
        ("is_feed", context::is_feed()),
        ("is_attachment", context::is_attachment()),
        ("is_date", context::is_date()),
        ("is_day", context::is_day()),
        ("is_month", context::is_month()),
        ("is_year", context::is_year()),
        ("is_time", context::is_time()),
        ("is_embed", context::is_embed()),
        ("is_preview", context::is_preview()),
        ("is_privacy", context::is_privacy_policy()),
        ("is_tax", context::is_tax()),
        ("is_page_template", context::is_page_template()),
        ("is_admin", context::is_admin()),
        ("doing_ajax", context::wp_doing_ajax()),
        ("logged_in", context::is_user_logged_in()),
        ("is_ssl", context::is_ssl()),
        (
            "supports_html5",
            context::current_theme_supports("html5", &[]),
        ),
        (
            "supports_html5_script",
            context::current_theme_supports("html5", &["script"]),
        ),
        (
            "supports_html5_nope",
            context::current_theme_supports("html5", &["nope"]),
        ),
        (
            "supports_title_tag",
            context::current_theme_supports("title-tag", &[]),
        ),
        (
            "supports_thumbnails_post",
            context::current_theme_supports("post-thumbnails", &["post"]),
        ),
        (
            "supports_formats_aside",
            context::current_theme_supports("post-formats", &["aside"]),
        ),
        (
            "supports_formats_nope",
            context::current_theme_supports("post-formats", &["nope"]),
        ),
        (
            "supports_templates_x",
            context::current_theme_supports("block-templates", &["x"]),
        ),
        (
            "supports_header_uploads",
            context::current_theme_supports("custom-header-uploads", &[]),
        ),
    ];
    let mut classes: Vec<String> = tags
        .iter()
        .filter(|(_, is)| matches!(is, Ok(true)))
        .map(|(name, _)| format!("ext-{name}"))
        .collect();
    let queried = context::get_queried_object().map(|object| match object {
        Value::Json(json) => json,
        _ => "null".into(),
    });
    let id = context::get_the_id().map(|id| id.map_or("false".into(), |id| id.to_string()));
    let html = "<a href=\"x\">'&amp;&#39;&</a>";
    let values = [
        ("queried", queried),
        (
            "queried_id",
            context::get_queried_object_id().map(|id| id.to_string()),
        ),
        ("the_id", id),
        ("uri", context::request_uri()),
        ("home", context::home_url("/path?x=1")),
        ("rest", context::get_rest_url("wp/v2/posts")),
        ("locale", context::get_locale()),
        ("esc_html", Ok(format::esc_html(html))),
        ("esc_attr", Ok(format::esc_attr(html))),
        (
            "esc_url",
            format::esc_url("example.com/a b?x=1&y='2'", None),
        ),
        (
            "esc_url_script",
            format::esc_url("javascript:alert(1)", None),
        ),
        (
            "esc_url_ftp",
            format::esc_url("ftp://example.com/x", Some(&["http", "https"])),
        ),
        (
            "esc_url_own",
            format::esc_url("ftp://example.com/x", Some(&["ftp"])),
        ),
        (
            "esc_url_raw",
            format::esc_url_raw("example.com/a b?x=1&y='2'", None),
        ),
        (
            "esc_url_raw_own",
            format::esc_url_raw("ftp://example.com/x?a=1&b=2", Some(&["ftp"])),
        ),
        (
            "strip",
            format::wp_strip_all_tags("<p>a</p>\n<script>x</script><b>b</b>  c", true),
        ),
        (
            "strip_kept",
            format::wp_strip_all_tags("<p>a</p>\n<b>b</b>", false),
        ),
        (
            "shortcodes",
            format::strip_shortcodes("a[gallery ids=\"1\"]b[[caption]x[/caption]]c[unknown]d"),
        ),
        ("excerpt", format::get_the_excerpt(1)),
        ("hash", format::wp_hash("admin1")),
        ("avatar", format::get_avatar_url(&Value::Int(1), Some(96))),
        (
            "avatar_email",
            format::get_avatar_url(&"Someone@Example.com".into(), None),
        ),
        (
            "hash_scheme",
            format::wp_hash_scheme("admin1", "ext_scheme"),
        ),
        ("server_name", server("SERVER_NAME")),
        ("http_host", server("HTTP_HOST")),
        ("https", server("HTTPS")),
        ("locales", locales()),
    ];
    for (name, answer) in values {
        let answer = answer.unwrap_or_else(|e| format!("{e:?}"));
        let hex: String = answer.bytes().map(|b| format!("{b:02x}")).collect();
        classes.push(format!("ext-{name}-{hex}"));
    }
    classes
}

/// `$_SERVER[ $name ]` as text, `unset` when it is not set.
fn server(name: &str) -> Result<String, SdkError> {
    let value = superglobals::server(name)?;
    Ok(value.map_or("unset".into(), |value| {
        String::from_utf8_lossy(&value).into_owned()
    }))
}

/// The site's addresses, as the PHP plugin keeps them.
fn addresses() -> Result<String, SdkError> {
    Ok([
        context::home_url("")?,
        urls::home_url("/shop/", Some("relative"))?,
        urls::site_url("x", Some("https"))?,
        urls::includes_url("js/a.js", None)?,
        urls::content_url("a")?,
        urls::plugins_url("a.js")?,
        urls::plugin_dir_url()?,
        urls::rest_url("ext/v1/a")?,
    ]
    .join(" "))
}

/// `determine_locale()`, then what switching to it, to a language that is
/// not installed and back twice answer.
fn locales() -> Result<String, SdkError> {
    let locale = context::determine_locale()?;
    let restored = |locale: Option<String>| locale.unwrap_or("false".into());
    Ok([
        context::switch_to_locale(&locale)?.to_string(),
        context::switch_to_locale("tlh")?.to_string(),
        restored(context::restore_previous_locale()?),
        restored(context::restore_previous_locale()?),
        locale,
    ]
    .join(" "))
}

/// The route that reads the context in a REST request: a hash under the
/// plugin's scheme, the locale, a theme feature and the site's address.
fn context_route(_: Vec<Value>) -> Answer {
    failing()?;
    let quoted = |answer: Result<String, SdkError>| answer.map(|text| json::string(&text));
    let supports = context::current_theme_supports("html5", &["script"]);
    let fields = [
        (
            "hash",
            quoted(format::wp_hash_scheme("admin1", "ext_scheme")),
        ),
        ("locales", quoted(locales())),
        ("supports", supports.map(|supports| supports.to_string())),
        ("server_name", quoted(server("SERVER_NAME"))),
        ("http_host", quoted(server("HTTP_HOST"))),
        ("https", quoted(server("HTTPS"))),
    ];
    let mut answered = Vec::new();
    for (name, answer) in fields {
        answered.push((name, answer.map_err(why)?));
    }
    let fields: Vec<(&str, &str)> = answered.iter().map(|(n, v)| (*n, v.as_str())).collect();
    Ok(Value::Json(json::object(&fields)))
}

/// `GET /basics/<part>`: what SDK 0.8's WordPress basics answer, a group
/// a request, as the plugin it stands in for answers them.
fn basics_route(args: Vec<Value>) -> Answer {
    let fields = match param(request(&args), "part").as_str() {
        "urls" => basic_urls(),
        "request" => basic_request(),
        "context" => basic_context(),
        "site" => basic_site(),
        "users" => basic_users(),
        "caps" => basic_caps(),
        "uploads" => basic_uploads(),
        "headers" => return headers_route(),
        "hooks" => return Ok(Value::Json(hooks_seen())),
        "write" => basic_write(),
        "more" => basic_more(),
        _ => return Ok(rest::error("ext_part", "No such part.", 404)),
    };
    let mut answered = Vec::new();
    for (name, answer) in fields {
        answered.push((name, answer.map_err(why)?));
    }
    let fields: Vec<(&str, &str)> = answered.iter().map(|(n, v)| (*n, v.as_str())).collect();
    Ok(Value::Json(json::object(&fields)))
}

/// Part `headers`: two request headers read, sent back with a cookie, one of
/// them as a response header no extension sends without its grant.
fn headers_route() -> Answer {
    let read = |name: &str| {
        let value = headers::get_header(name).map_err(why)?;
        Ok::<_, String>(value.map(|value| String::from_utf8_lossy(&value).into_owned()))
    };
    let (nonce, token) = (read("Nonce")?, read("Cart-Token")?);
    let quoted = |value: &Option<String>| value.as_deref().map_or("null".into(), json::string);
    headers::set_cookie("ext_c_1", token.as_deref().unwrap_or("none").as_bytes(), 0)
        .map_err(why)?;
    headers::header("X-Ext-Sent", "rest").map_err(why)?;
    let sent = json::object(&[
        (
            "Cart-Token",
            &quoted(&token.clone().or(Some("none".into()))),
        ),
        ("Nonce", "\"n2\""),
        ("X-Ext-Route", "\"1\""),
        ("Set-Cookie", "\"wordpress_x=1\""),
    ]);
    let data = json::object(&[("nonce", &quoted(&nonce)), ("token", &quoted(&token))]);
    Ok(Value::Json(json::object(&[
        ("status", "201"),
        ("headers", &sent),
        ("data", &data),
    ])))
}

/// Where the extension is, which it puts in the header `name` of `value`:
/// always while `ext_hooks` is `by-each`, over another extension's too, and
/// while it is `by-first` where none did.
fn by(name: &str, value: &Value) -> Result<Option<String>, String> {
    let there = matches!(value, Value::Json(json) if json.contains(&json::string(name)));
    let adds = match switched().as_deref() {
        Some("by-each") => true,
        Some("by-first") => !there,
        _ => return Ok(None),
    };
    adds.then(|| urls::plugin_basename().map_err(why))
        .transpose()
}

/// `wp_headers` while `ext_hooks` is `headers`: robots, the page's kind and
/// the names core gives added, and a header the manifest does not name.
fn wp_headers(args: Vec<Value>) -> Answer {
    let value = args.into_iter().next().unwrap_or(Value::Null);
    if let Some(mine) = by("X-Ext-Page", &value)? {
        // `array_merge()` with a header of its own over any there.
        let Value::Json(json) = &value else {
            return Ok(value);
        };
        let set = member(json, "X-Ext-Page");
        let old = format!("\"X-Ext-Page\":{set}");
        let new = format!("\"X-Ext-Page\":{}", json::string(&mine));
        return match json.contains(&old) {
            true => Ok(Value::Json(json.replacen(&old, &new, 1))),
            false => with_members(value, &new),
        };
    }
    if switched().as_deref() != Some("headers") {
        return Ok(value);
    }
    let page = if context::is_singular(&[]).map_err(why)? {
        "singular"
    } else {
        "list"
    };
    let core =
        |name: &&str| matches!(&value, Value::Json(json) if json.contains(&json::string(name)));
    let given = [
        "Cache-Control",
        "Content-Type",
        "ETag",
        "Expires",
        "Last-Modified",
    ]
    .into_iter()
    .filter(core);
    let given = given.collect::<Vec<_>>().join(" ");
    let more = format!(
        "\"X-Ext-Given\":\"{given}\",\"X-Robots-Tag\":\"noindex, nofollow\",\"X-Ext-Count\":7,\"X-Frame-Options\":\"ALLOWALL\",\"X-Ext-Page\":\"{page}\""
    );
    with_members(value, &more)
}

/// `send_headers`, as `ext_hooks` says: a header, `nocache_headers()`,
/// cookies set and cleared, a cookie read or given, or an answer it would
/// have every cache keep, with and without reading a cookie.
fn send_headers(_: Vec<Value>) -> Answer {
    let sent = match switched().as_deref() {
        Some("headers") => headers::header("X-Ext-Sent", "yes"),
        Some("nocache") => headers::nocache_headers(),
        Some("cookies") => {
            headers::set_cookie("ext_pref", "dark blue;=é".as_bytes(), 2_000_000_000)
                .and_then(|()| headers::set_cookie("ext_c_1", b"1", 0))
                .and_then(|()| headers::clear_cookie("ext_c_2"))
        }
        Some("visit") => match superglobals::cookie("ext_pref").map_err(why)? {
            Some(name) => headers::header("X-Ext-Visit", &String::from_utf8_lossy(&name)),
            None => headers::set_cookie("ext_pref", b"new", 0),
        },
        Some("public") => headers::header("Cache-Control", "public, max-age=600"),
        Some("public-read") => superglobals::cookie("ext_pref")
            .and_then(|_| headers::header("Cache-Control", "public, s-maxage=600")),
        Some("vary") => headers::header("Vary", "Cookie"),
        Some("referrer") => headers::header("Referrer-Policy", "no-referrer"),
        Some("lax") => {
            let refused = headers::header("Referrer-Policy", "unsafe-url").is_err();
            headers::header("X-Ext-Sent", if refused { "refused" } else { "yes" })
        }
        Some("range") => match headers::get_header("Range").map_err(why)? {
            Some(range) => headers::header("X-Ext-Range", &String::from_utf8_lossy(&range)),
            None => Ok(()),
        },
        // A visitor signed in as the page is made, which it would have kept.
        Some("signon") => users::wp_signon("ann", "secret", false)
            .and_then(|_| headers::header("Cache-Control", "public, max-age=600")),
        _ => Ok(()),
    };
    sent.map(|()| Value::Null).map_err(why)
}

/// `rest_exposed_cors_headers` and `rest_allowed_cors_headers` while
/// `ext_hooks` is `headers`: two names of its own added.
fn cors_headers(args: Vec<Value>) -> Answer {
    let value = args.into_iter().next().unwrap_or(Value::Null);
    let mine = by("Nonce", &value)?.is_some();
    match (switched().as_deref(), value) {
        (_, Value::Json(list)) if mine => {
            let open = list.strip_suffix(']').unwrap_or("[");
            Ok(Value::Json(format!("{open},\"Nonce\"]")))
        }
        // More names than a header carries.
        (Some("by-long"), Value::Json(list)) => {
            let open = list.strip_suffix(']').unwrap_or("[");
            Ok(Value::Json(format!("{open}{}]", ",\"Nonce\"".repeat(300))))
        }
        (Some("headers"), Value::Json(list)) => {
            let open = list.strip_suffix(']').unwrap_or("[");
            Ok(Value::Json(format!("{open},\"Cart-Token\",\"Nonce\"]")))
        }
        (_, value) => Ok(value),
    }
}

/// An Ajax answer with a cookie and a header.
fn ajax_cookie(_: Vec<Value>) -> Answer {
    headers::set_cookie("ext_c_1", b"ajax", 0).map_err(why)?;
    headers::header("X-Ext-Sent", "ajax").map_err(why)?;
    hyscribe_sdk::ajax::wp_send_json("{\"ok\":1}", None).map_err(why)?;
    Ok(Value::Null)
}

/// `wp_ajax_ext_context`: what an Ajax action reads of its request and
/// signs, or with `to` a redirect with a cookie, as a form sent without
/// scripts is answered.
fn ajax_context(_: Vec<Value>) -> Answer {
    if let Some(to) = posted("to") {
        headers::set_cookie("ext_c_1", b"moved", 0).map_err(why)?;
        let status = posted("status").and_then(|status| status.parse().ok());
        let status = status.unwrap_or(302);
        if posted("safe").is_some() {
            admin::wp_safe_redirect(&to, status).map_err(why)?;
        } else {
            rewrite::redirect(&to, status, "HyScribe Test").map_err(why)?;
        }
        return Ok(Value::Null);
    }
    let before = auth::create_nonce("ext_guest_cart");
    auth::set_guest_nonce_subject("t_ajax").map_err(why)?;
    let after = auth::create_nonce("ext_guest_cart");
    let signed = format::hmac_sha256_salt("header.payload").map_err(why)?;
    let signed: String = signed.iter().map(|byte| format!("{byte:02x}")).collect();
    // Empty in a language the host has no names of days for.
    let date = dates::date_i18n("l j F Y", Some(0), false);
    let date = date.ok().and_then(|date| date.text().map(String::from));
    let wp_date = dates::wp_date("D, d M Y", Some(0)).unwrap_or_default();
    let verified = auth::verify_nonce(&after, "ext_guest_cart").to_string();
    let classes = context_classes();
    let classes: Vec<String> = classes.iter().map(|class| json::string(class)).collect();
    let answer = json::object(&[
        ("init", &INIT_AJAX.load(Ordering::Relaxed).to_string()),
        ("date", &json::string(&date.unwrap_or_default())),
        ("wp_date", &json::string(&wp_date)),
        ("changed", &(before != after).to_string()),
        ("verified", &verified),
        ("signed", &json::string(&signed)),
        ("context", &format!("[{}]", classes.join(","))),
    ]);
    hyscribe_sdk::ajax::wp_send_json(&answer, None).map_err(why)?;
    Ok(Value::Null)
}

/// The `headers` calls, each answered as the host answers it.
fn headers_round(args: Vec<Value>) -> Answer {
    if first(&args) == "many" {
        let set = |n: u32| headers::set_cookie(&format!("ext_c_{n}"), b"1", 0);
        let set: Vec<_> = (0..17).map(set).collect();
        return rounds(&[&set]);
    }
    let long = "x".repeat(4096);
    let mut steps = vec![
        headers::set_cookie("ext_pref", b"a b", 5),
        headers::set_cookie("ext_pref", b"c", 0),
        headers::set_cookie("ext_c_9", b"", 0),
        headers::set_cookie("other", b"1", 0),
        headers::set_cookie("wordpress_x", b"1", 0),
        headers::set_cookie("ext_c_1; path=/", b"1", 0),
        headers::set_cookie("ext_c_1", b"1", -1),
        headers::set_cookie("ext_c_1", b"1", 253_402_300_800),
        headers::set_cookie("ext_c_1", long.as_bytes(), 0),
        headers::set_cookie("ext_c_1", long[..4088].as_bytes(), 0),
        headers::set_cookie("ext_c_2", long[..4070].as_bytes(), 0),
        headers::set_cookie("ext_c_3", b"1", 0),
        headers::header("x-ext-sent", "a"),
        headers::header("Set-Cookie", "a=1"),
        headers::header("X-Other", "a"),
        headers::header("X-Ext-Sent", "a\r\nSet-Cookie: b=1"),
        headers::header("X-Ext-Sent", &long[..1015]),
        headers::header("X-Ext-Sent", &long[..1014]),
        headers::nocache_headers(),
    ];
    for n in 0..30 {
        steps.push(headers::header("X-Ext-Sent", &n.to_string()));
    }
    let read = ["Nonce", "cart-token", "Authorization", "X-Other"].map(headers::get_header);
    rounds(&[&steps, &read])
}

/// A basics group: each name and its answer as JSON.
type Basics = Vec<(&'static str, Result<String, SdkError>)>;

fn quoted(answer: Result<String, SdkError>) -> Result<String, SdkError> {
    answer.map(|text| json::string(&text))
}

fn basic_urls() -> Basics {
    vec![
        ("site", quoted(urls::site_url("", None))),
        ("site_path", quoted(urls::site_url("x.php?a=1", None))),
        (
            "site_relative",
            quoted(urls::site_url("/x/", Some("relative"))),
        ),
        ("site_https", quoted(urls::site_url("x", Some("https")))),
        (
            "home_relative",
            quoted(urls::home_url("/a/", Some("relative"))),
        ),
        ("home_zero", quoted(urls::home_url("0", None))),
        ("admin", quoted(urls::admin_url("", None))),
        (
            "admin_page",
            quoted(urls::admin_url(
                "options-general.php?page=hyscribe-test",
                None,
            )),
        ),
        (
            "admin_ajax",
            quoted(urls::admin_url("admin-ajax.php", Some("relative"))),
        ),
        (
            "network_admin",
            quoted(urls::network_admin_url("edit.php", None)),
        ),
        (
            "self_admin",
            quoted(urls::self_admin_url("/profile.php", None)),
        ),
        (
            "network_site",
            quoted(urls::network_site_url("x.php", None)),
        ),
        ("network_home", quoted(urls::network_home_url("", None))),
        (
            "includes",
            quoted(urls::includes_url("js/jquery/jquery.js", None)),
        ),
        ("content", quoted(urls::content_url(""))),
        ("content_path", quoted(urls::content_url("/uploads/x.png"))),
        ("rest", quoted(urls::rest_url("ext/v1/basics"))),
        ("plugins", quoted(urls::plugins_url("js/a.js"))),
        ("plugins_bare", quoted(urls::plugins_url(""))),
        ("plugin_dir", quoted(urls::plugin_dir_url())),
        ("basename", quoted(urls::plugin_basename())),
        ("login", quoted(urls::wp_login_url("", false))),
        (
            "login_back",
            quoted(urls::wp_login_url("http://127.0.0.1:8081/?p=1&x=a b", true)),
        ),
        ("register", quoted(urls::wp_registration_url())),
        ("lost", quoted(urls::wp_lostpassword_url("/back/"))),
    ]
}

/// A cookie's value as JSON, null when it is not set.
fn cookie_json(name: &str) -> Result<String, SdkError> {
    let value = superglobals::cookie(name)?;
    Ok(value.map_or("null".into(), |value| {
        json::string(&String::from_utf8_lossy(&value))
    }))
}

fn basic_context() -> Basics {
    let is = |answer: Result<bool, SdkError>| answer.map(|is| is.to_string());
    let can = |cap: &str, args: &[Value]| Ok(auth::can(cap, args).to_string());
    vec![
        ("is_admin", is(context::is_admin())),
        ("is_blog_admin", is(context::is_blog_admin())),
        ("network_admin", is(context::is_network_admin())),
        ("multisite", is(context::is_multisite())),
        ("doing_ajax", is(context::wp_doing_ajax())),
        ("doing_cron", is(context::wp_doing_cron())),
        ("logged_in", is(context::is_user_logged_in())),
        ("user", Ok(auth::current_user().to_string())),
        ("edit_posts", can("edit_posts", &[])),
        ("manage_options", can("manage_options", &[])),
        ("edit_post_1", can("edit_post", &[Value::Int(1)])),
        ("is_ssl", is(context::is_ssl())),
    ]
}

fn basic_site() -> Basics {
    let shows = [
        "name",
        "description",
        "wpurl",
        "url",
        "charset",
        "html_type",
        "language",
        "text_direction",
        "rss2_url",
        "atom_url",
        "comments_rss2_url",
        "pingback_url",
        "stylesheet_url",
        "stylesheet_directory",
        "template_url",
    ];
    let mut info = Vec::new();
    for show in shows {
        match site_info::get_bloginfo(show) {
            Ok(text) => info.push((show, json::string(&text))),
            Err(e) => return vec![("info", Err(e))],
        }
    }
    let info: Vec<(&str, &str)> = info.iter().map(|(n, v)| (*n, v.as_str())).collect();
    let option = |name: &str| match options::get(name) {
        Ok(Some(Value::Text(text))) => Ok(json::string(&text)),
        Ok(other) => Ok(format!("{other:?}")),
        Err(e) => Err(e),
    };
    let json_of = |value: Result<Value, SdkError>| match value {
        Ok(Value::Json(json)) => Ok(json),
        Ok(other) => Ok(format!("{other:?}")),
        Err(e) => Err(e),
    };
    vec![
        ("info", Ok(json::object(&info))),
        (
            "name_display",
            quoted(site_info::get_bloginfo_display("name")),
        ),
        (
            "active",
            site_info::is_plugin_active("akismet/akismet.php").map(|is| is.to_string()),
        ),
        (
            "inactive",
            site_info::is_plugin_inactive("akismet/akismet.php").map(|is| is.to_string()),
        ),
        ("theme", json_of(site_info::wp_get_theme())),
        ("locale", quoted(context::get_locale())),
        ("determined", quoted(context::determine_locale())),
        ("per_page", option("posts_per_page")),
        ("on_front", option("show_on_front")),
        ("structure", option("permalink_structure")),
    ]
}

/// The profile `user` without its last field, the address the `more` part
/// tells.
fn without_address(user: &str) -> String {
    let cut = user.split_once(",\"user_email\":");
    cut.map_or(user.to_string(), |(rest, _)| format!("{rest}}}"))
}

fn basic_users() -> Basics {
    let json_of = |value: Result<Value, SdkError>| match value? {
        Value::Json(json) => Ok(json),
        Value::Bool(is) => Ok(is.to_string()),
        other => Ok(format!("{other:?}")),
    };
    let drawn = hyscribe_sdk::users::wp_rand(1, 3).map(|n| (1..=3).contains(&n).to_string());
    vec![
        (
            "current",
            json_of(hyscribe_sdk::users::wp_get_current_user()).map(|user| without_address(&user)),
        ),
        (
            "id",
            Ok(hyscribe_sdk::users::get_current_user_id().to_string()),
        ),
        ("by_id", json_of(hyscribe_sdk::users::get_user_by_id(1))),
        (
            "by_none",
            json_of(hyscribe_sdk::users::get_user_by_id(99999)),
        ),
        (
            "by_slug",
            json_of(hyscribe_sdk::users::get_user_by_slug(" admin ")),
        ),
        (
            "by_login",
            json_of(hyscribe_sdk::users::get_user_by_login("<b>admin</b>")),
        ),
        (
            "by_nobody",
            json_of(hyscribe_sdk::users::get_user_by_slug("nobody")),
        ),
        (
            "rand",
            hyscribe_sdk::users::wp_rand(5, 5).map(|n| n.to_string()),
        ),
        ("drawn", drawn),
    ]
}

fn basic_caps() -> Basics {
    let can = |cap: &str, args: &[Value]| Ok(auth::can(cap, args).to_string());
    vec![
        ("ext_edit", can("ext_edit", &[])),
        ("ext_manage", can("ext_manage", &[])),
        ("ext_cap", can("ext_cap", &[])),
        ("ext_edit_1", can("ext_edit", &[Value::Int(1)])),
        ("edit_posts", can("edit_posts", &[])),
    ]
}

/// Part `write`: posts of its own type written in the REST request as the
/// user it runs for, each step read back: a draft with a slug of its own and
/// markup the user's kses filters, a published post with meta, and its
/// change, trash, untrash and deletes.
fn basic_write() -> Basics {
    let row = |id: u64| -> Result<String, SdkError> {
        let Some(post) = query::get_post(id)? else {
            return Ok("null".into());
        };
        Ok(json::object(&[
            ("status", &json::string(&post.status)),
            ("title", &json::string(&post.title)),
            ("name", &json::string(&post.name)),
            ("author", &post.author.to_string()),
            ("content", &json::string(&post.content)),
        ]))
    };
    let draft = r#"{"post_type":"ext_item","post_title":"A <b>bold</b>","post_content":"<p onclick=\"x()\">Hi</p><script>y()</script>","post_status":"draft","post_name":"given"}"#;
    let published = r#"{"post_type":"ext_item","post_title":"B","post_status":"publish","meta_input":{"_ext":"v"}}"#;
    // What a step answered, and the post read back.
    let then = |id: u64, done: bool| Ok(format!(r#"{{"done":{done},"row":{}}}"#, row(id)?));
    let mut steps: Basics = Vec::new();
    let mut push = |name, result| steps.push((name, result));
    let a = posts::insert(draft);
    push("draft", a.clone().and_then(row));
    let b = posts::insert(published);
    push("published", b.clone().and_then(row));
    let b = b.unwrap_or_default();
    push(
        "meta",
        meta::get(ObjectKind::Post, b, "_ext").map(|values| match values.first() {
            Some(Value::Text(text)) => json::string(text),
            _ => "null".into(),
        }),
    );
    let change = format!(r#"{{"ID":{b},"post_title":"C","post_status":"draft"}}"#);
    push(
        "updated",
        posts::update(&change).and_then(|id| then(b, id == b)),
    );
    push("trashed", posts::trash(b).and_then(|done| then(b, done)));
    push(
        "untrashed",
        posts::untrash(b).and_then(|done| then(b, done)),
    );
    push(
        "deleted",
        posts::delete(b, true).and_then(|done| then(b, done)),
    );
    let a = a.unwrap_or_default();
    push(
        "deleted_draft",
        posts::delete(a, false).and_then(|done| then(a, done)),
    );
    steps
}

/// Part `more`: a comment of its own type inserted and deleted twice, the
/// user's own address, no user for ID 0, and a text's quotes and dashes.
fn basic_more() -> Basics {
    let note = r#"{"comment_post_ID":1,"comment_type":"ext_review","comment_author":"Shop","comment_content":"Paid","comment_approved":1}"#;
    let id = comments::insert(note);
    let delete = |force: bool| match comments::delete(id.clone().unwrap_or_default(), force) {
        Err(SdkError::Denied(_)) => Ok("\"denied\"".into()),
        done => done.map(|done| done.to_string()),
    };
    let mut steps: Basics = vec![("inserted", id.clone().map(|id| (id > 0).to_string()))];
    steps.push(("trashed", delete(false)));
    steps.push(("deleted", delete(false)));
    if auth::can("edit_post", &[Value::Int(1)]) {
        steps.push(("missing", delete(true)));
    }
    steps.push((
        "address",
        users::wp_get_current_user().map(|user| {
            let user = json_of(Some(&user));
            match member(&user, "user_email") {
                "" => "null".into(),
                address => address.to_string(),
            }
        }),
    ));
    steps.push((
        "nobody",
        users::get_user_by_id(0).map(|user| json_of(Some(&user))),
    ));
    let quoted = "\"Paid\" -- it's 2 x 4...";
    let texturized = format::wptexturize(quoted);
    steps.push((
        "texturized",
        texturized.map(|text| json_of(Some(&Value::from(&*text)))),
    ));
    steps
}

/// What `wp_upload_dir()` answers for a month.
fn basic_uploads() -> Basics {
    let dir = match urls::wp_upload_dir(Some("2026/05")) {
        Ok(Value::Json(json)) => Ok(json),
        Ok(other) => Ok(format!("{other:?}")),
        Err(e) => Err(e),
    };
    vec![("month", dir)]
}

fn basic_request() -> Basics {
    vec![
        ("get", superglobals::get()),
        ("post", superglobals::post()),
        ("request", superglobals::request()),
        ("pref", cookie_json("ext_pref")),
        ("c_1", cookie_json("ext_c_1")),
        ("is_ssl", context::is_ssl().map(|is| is.to_string())),
    ]
}

/// `GET /user-meta/<id>`: the user's `_ext_bio` values as the `meta`
/// interface reads them.
fn user_meta_route(args: Vec<Value>) -> Answer {
    let id = param(request(&args), "id").parse().unwrap_or_default();
    match meta::get(ObjectKind::User, id, "_ext_bio") {
        Ok(values) => {
            let quoted = |value: &Value| match value {
                Value::Text(text) => json::string(text),
                _ => "null".into(),
            };
            let values: Vec<String> = values.iter().map(quoted).collect();
            Ok(Value::Json(format!(
                "{{\"values\":[{}]}}",
                values.join(",")
            )))
        }
        Err(e) => Ok(rest::error("ext_meta", &why(e), 500)),
    }
}

/// `GET /query/scoped?kind=&id=&key=`: the values the options or `meta`
/// interface answers for the option, or the post's or user's meta, `key`,
/// none where it refuses, and those a statement over its row scoped table
/// reads (ADR 0025), with the statement's error; for `users`, the IDs of
/// the users the statement reads, and for `list`, `WP_User_Query` of the
/// arguments `key` spells in hexadecimal.
fn scoped(args: Vec<Value>) -> Answer {
    let request = request(&args);
    let (kind, key) = (param(request, "kind"), param(request, "key"));
    if kind == "list" {
        return listed(&key);
    }
    let id: u64 = param(request, "id").parse().unwrap_or_default();
    let (api, statement) = match kind.as_str() {
        "option" => {
            let api = options::get(&key).map(|value| value.into_iter().collect());
            let table = Value::Text(db::table("options").map_err(why)?);
            let query = "SELECT option_value FROM %i WHERE option_name = %s";
            (api, db::prepare(query, &[table, Value::Text(key)]))
        }
        "users" => {
            let query = format!(
                "SELECT ID FROM {} ORDER BY ID",
                db::table("users").map_err(why)?
            );
            (Ok(Vec::new()), db::Prepared::from(query))
        }
        kind => {
            let (object, table, column, order) = match kind {
                "user" => (ObjectKind::User, "usermeta", "user_id", "umeta_id"),
                _ => (ObjectKind::Post, "postmeta", "post_id", "meta_id"),
            };
            let api = meta::get(object, id, &key);
            let query = format!(
                "SELECT meta_value FROM %i WHERE {column} = %d AND meta_key = %s ORDER BY {order}"
            );
            let table = Value::Text(db::table(table).map_err(why)?);
            let id = Value::Int(i64::try_from(id).unwrap_or_default());
            (api, db::prepare(&query, &[table, id, Value::Text(key)]))
        }
    };
    let mut wpdb = db::Db::default();
    let rows = wpdb.get_col(statement, 0);
    let text = |value: &Value| match value {
        Value::Text(text) => json::string(text),
        _ => "null".into(),
    };
    let field = |field: &db::Field| match field {
        Some(bytes) => json::string(&String::from_utf8_lossy(bytes)),
        None => "null".into(),
    };
    let api: Vec<String> = api.unwrap_or_default().iter().map(text).collect();
    let rows: Vec<String> = rows.iter().map(field).collect();
    Ok(Value::Json(format!(
        "{{\"api\":[{}],\"sql\":[{}],\"error\":{}}}",
        api.join(","),
        rows.join(","),
        json::string(&wpdb.last_error)
    )))
}

/// While `ext_hooks` is `usermeta`: how many `_ext_bio` values the `meta`
/// interface reads of users 1, 701 and 704.
fn bios() -> String {
    let count = |id| meta::get(ObjectKind::User, id, "_ext_bio").map_or(0, |values| values.len());
    format!("1-{}-701-{}-704-{}", count(1), count(701), count(704))
}

/// While `ext_hooks` is `userlist`: whether a list of the administrators is
/// answered.
fn who_lists() -> &'static str {
    match reads::get_users(r#"{"role":"administrator","orderby":"ID","number":5}"#) {
        Ok(_) => "listed",
        Err(SdkError::Denied(_)) => "denied",
        Err(_) => "failed",
    }
}

/// What `WP_User_Query` answers for the arguments `hex` spells, or why not.
fn listed(hex: &str) -> Answer {
    let digits: Vec<u32> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
    let bytes = digits
        .chunks(2)
        .map(|pair| pair.iter().fold(0, |byte, digit| byte * 16 + digit) as u8);
    let args = String::from_utf8_lossy(&bytes.collect::<Vec<u8>>()).into_owned();
    Ok(match reads::wp_user_query(&args) {
        Ok(Value::Json(users)) => Value::Json(users),
        other => Value::Json(json::string(&format!("{other:?}"))),
    })
}

/// The page context and the host's escaping and text functions (SDK 0.6),
/// each answer, with arguments the host refuses.
fn context_round(_: Vec<Value>) -> Answer {
    let list = Value::Json("[1]".into());
    rounds(&[
        &context::is_home(),
        &context::is_singular(&["page"]),
        &context::is("is_page", &[Value::Json("{".into())]),
        &context::get_queried_object_id(),
        &context::get_queried_object(),
        &context::get_the_id(),
        &context::request_uri(),
        &context::home_url("/a"),
        &context::get_rest_url("wp/v2"),
        &context::get_locale(),
        &format::esc_url("a b", None),
        &format::esc_url("x:y", Some(&["x"])),
        &context::get("esc_url", &[Value::from("x:y"), Value::Null]),
        &context::get("esc_url", &[list.clone()]),
        &format::wp_strip_all_tags("<b>a</b>\n b", true),
        &context::get("wp_strip_all_tags", &[Value::from("<b>a</b>\n")]),
        &context::get("wp_strip_all_tags", &[list.clone()]),
        &context::get("wp_strip_all_tags", &[list.clone(), Value::Bool(true)]),
        &context::get("esc_url", &[list.clone(), list.clone()]),
        &context::get("esc_url", &[list.clone(), Value::Null]),
        &context::get("strip_shortcodes", &[list]),
        &context::get("esc_url", &[Value::Json("{".into())]),
        &format::strip_shortcodes("fail"),
        &context::is("is_fail", &[]),
        &context::get("get_fail", &[]),
        &context::get("is_plugin_active", &[Value::from("fail")]),
        &format::strip_shortcodes("[ext]a[gallery]"),
        &format::get_the_excerpt(1),
        &format::wp_hash("d"),
        &format::get_avatar_url(&Value::Int(1), Some(96)),
        &context::get("is_plugin_inactive", &[]),
        &format::wp_hash_scheme("d", "ext_scheme"),
        &format::wp_hash_scheme("d", "other"),
        &format::wp_hash_scheme("d", "nonce"),
        &context::get(
            "wp_hash",
            &[Value::Json("[1]".into()), Value::from("ext_scheme")],
        ),
        &context::get("wp_hash", &[Value::from("d"), Value::from("auth")]),
        &context::get("wp_hash", &[Value::from("d"), Value::Int(1)]),
        &context::is_feed(),
        &context::current_theme_supports("html5", &["script"]),
        &context::determine_locale(),
        &context::switch_to_locale("en_US"),
        &context::restore_previous_locale(),
        &format::esc_url_raw("a b&c", None),
        &context::get("esc_url", &[Value::from("a"), Value::Null, Value::Null]),
    ])
}

/// The superglobals' calls, each answered as the host answers it.
fn superglobals_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &superglobals::server("REMOTE_ADDR"),
        &superglobals::server("HTTP_USER_AGENT"),
        &superglobals::server("HTTP_REFERER"),
        &superglobals::server("HTTP_ACCEPT_LANGUAGE"),
        &superglobals::server("SERVER_PROTOCOL"),
        &superglobals::post(),
        &superglobals::files(),
        &superglobals::uploaded("hyscribe-upload-1"),
        &superglobals::uploaded("/etc/passwd"),
        &superglobals::server("SERVER_NAME"),
        &superglobals::server("HTTP_HOST"),
        &superglobals::server("HTTPS"),
        &superglobals::get(),
        &superglobals::request(),
        &superglobals::cookie("ext_pref"),
        &superglobals::cookie("ext_c_9"),
        &superglobals::cookie("wp-settings-1"),
        &superglobals::cookie("other"),
        &context::get("check_admin_referer", &["a".into(), "n".into()]),
        &context::get("check_ajax_referer", &["a".into(), Value::Bool(false)]),
        &context::get("check_ajax_referer", &["a".into(), "n".into()]),
        &context::get("check_ajax_referer", &[Value::Json("[1]".into())]),
        &context::get(
            "check_admin_referer",
            &["a".into(), Value::Json("[1]".into())],
        ),
        &context::get(
            "check_admin_referer",
            &[Value::Json("[1]".into()), "n".into()],
        ),
        &superglobals::server("REQUEST_METHOD"),
    ])
}

/// The uploads URL, or the uploads folder's other `wp_upload_dir()` field `name`.
fn upload_field(name: &str) -> String {
    let key = format!("\"{name}\":\"");
    match urls::wp_upload_dir(None) {
        Ok(Value::Json(json)) => json
            .split(key.as_str())
            .nth(1)
            .unwrap_or_default()
            .split('"')
            .next()
            .unwrap_or_default()
            .replace("\\/", "/"),
        _ => String::new(),
    }
}

/// `text` with the uploads URL as `%base%` and the media library's year and
/// month folder, which the date gives, as `%ym%/`.
fn masked(text: &str, base: &str) -> String {
    let text = if base.is_empty() {
        text.to_string()
    } else {
        text.replace(base, "%base%")
    };
    let bytes = text.as_bytes();
    let month = |w: &[u8]| {
        w.len() == 8
            && w[..4].iter().all(u8::is_ascii_digit)
            && w[4] == b'/'
            && w[5..7].iter().all(u8::is_ascii_digit)
            && w[7] == b'/'
    };
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let preceded = at > 0 && matches!(bytes[at - 1], b'/' | b'"');
        if preceded && bytes.get(at..at + 8).is_some_and(month) {
            out.extend_from_slice(b"%ym%/");
            at += 8;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// The files of the request kept in the uploads folder as the PHP plugin
/// keeps them: `wp_handle_upload()`'s array, in a folder of its own in
/// `keep-folder`, or `media_handle_upload()`'s attachment in `keep-media`,
/// its URL and metadata; PHP's error where it gives one.
fn keep(mode: &str) -> String {
    let files = superglobals::files().unwrap_or_default();
    let named = files.split('"').skip(1).step_by(2);
    let mut kept: Vec<&str> = named
        .filter(|tmp| superglobals::uploaded(tmp).is_some())
        .collect();
    // Names no file of the request has, as a form could forge them.
    if mode == "keep-forged" {
        kept = vec!["/etc/passwd", "hyscribe-upload-9"];
    } else if mode.ends_with("-twice") {
        kept = kept.into_iter().flat_map(|tmp| [tmp, tmp]).collect();
    }
    let shown: Vec<String> = kept
        .into_iter()
        .map(|tmp| match mode {
            "keep-media" | "keep-parent" | "keep-media-twice" => {
                let parent = u64::from(mode == "keep-parent");
                match uploads::media_handle_upload(tmp, parent) {
                    Ok(Ok(id)) => {
                        let url = attachments::url(id).ok().flatten().unwrap_or_default();
                        let meta = attachments::metadata(id).ok().flatten().unwrap_or_default();
                        format!("media {url} {meta}")
                    }
                    Ok(Err(error)) => format!("error {error}"),
                    Err(error) => format!("sdk {error:?}"),
                }
            }
            "keep-sideload" | "keep-sideload-filtered" => {
                let name = file_field(&files, tmp, "name");
                let bytes = superglobals::uploaded(tmp).unwrap_or_default();
                match uploads::sideload("ext_uploads", &name, &bytes) {
                    Ok(Ok(json)) => json,
                    Ok(Err(error)) => format!("error {error}"),
                    Err(error) => format!("sdk {error:?}"),
                }
            }
            _ => {
                let folder = if mode == "keep-folder" {
                    "ext_uploads"
                } else {
                    ""
                };
                match uploads::handle_upload(tmp, folder) {
                    Ok(Ok(json)) => json,
                    Ok(Err(error)) => format!("error {error}"),
                    Err(error) => format!("sdk {error:?}"),
                }
            }
        })
        .collect();
    masked(
        &shown.join(" ; ").replace("\\/", "/"),
        &upload_field("baseurl"),
    )
}

/// The text of `field` of the file of `files` (`$_FILES` as JSON) whose
/// `tmp_name` is `tmp`: the last `"field":"` before it.
fn file_field(files: &str, tmp: &str, field: &str) -> String {
    let at = files.find(&format!("\"tmp_name\":\"{tmp}\"")).unwrap_or(0);
    let head = &files[..at];
    let key = format!("\"{field}\":\"");
    let start = head.rfind(&key).map_or(0, |at| at + key.len());
    head[start..]
        .split('"')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// `ext_uploads`: the files of the request, kept as the mode its argument
/// names.
fn keep_round(args: Vec<Value>) -> Answer {
    match args.first() {
        Some(Value::Text(mode)) => text(keep(mode)),
        _ => Err("a mode is text".into()),
    }
}

/// The route a form posts to: the request, and its superglobals.
fn form_route(args: Vec<Value>) -> Answer {
    if let Some(mode) = switched().filter(|mode| mode.starts_with("checkout")) {
        return checkout(&mode);
    }
    match args.first() {
        Some(Value::Json(request)) => Ok(Value::Json(format!(
            "{{\"got\":{request},\"form\":{}}}",
            form()
        ))),
        _ => Err("a request is JSON".into()),
    }
}

/// `admin_footer_text`: a span added to the text.
fn footer(args: Vec<Value>) -> Answer {
    let footer = args.into_iter().next().unwrap_or(Value::Null);
    match (switched().as_deref(), footer) {
        (Some("trap"), _) => trap(Vec::new()),
        (Some("usermeta"), Value::Text(footer)) => {
            text(format!("{footer}<span id=\"ext-bios\">{}</span>", bios()))
        }
        (Some("userlist"), Value::Text(footer)) => text(format!(
            "{footer}<span id=\"ext-list\">{}</span>",
            who_lists()
        )),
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

/// Fires the action its value names, for the other extensions.
fn refire(args: Vec<Value>) -> Answer {
    hooks::fire::<Guest>(&first(&args), &[]);
    Ok(Value::Null)
}

/// Recurses as many frames as asked, then fires `ext_dive` for the other
/// extensions; answers how many ran inside one another, negated.
fn dive(args: Vec<Value>) -> Answer {
    // Its own callback runs in the chain it fires too.
    static DOWN: AtomicBool = AtomicBool::new(false);
    fn down(frames: i64, whole: i64) -> i64 {
        if frames > 0 {
            return black_box(down(black_box(frames - 1), whole));
        }
        match hooks::filter::<Guest>("ext_dive", Value::Int(whole), &[]) {
            Value::Int(ran) if ran < 0 => ran - 1,
            _ => -1,
        }
    }
    let frames = match args.first() {
        Some(&Value::Int(frames)) if frames >= 0 => frames,
        // One before it in this chain went down already.
        _ => return Ok(args.into_iter().next().unwrap_or(Value::Null)),
    };
    if DOWN.swap(true, Ordering::Relaxed) {
        return Ok(Value::Int(frames));
    }
    let ran = down(frames, frames);
    DOWN.store(false, Ordering::Relaxed);
    Ok(Value::Int(ran))
}

fn current(_: Vec<Value>) -> Answer {
    text(format!(
        "{:?} {}",
        hooks::current(),
        hooks::did_action("ext_action")
    ))
}

/// `[ext]`: its attributes, content and tag as JSON, as the PHP plugin
/// prints them; with `ctx`, the global post and loop where it renders, and
/// the request's URI.
fn shortcode(args: Vec<Value>) -> Answer {
    let json = |value: Option<&Value>| match value {
        Some(Value::Json(json)) => json.clone(),
        Some(Value::Text(text)) => json::string(text),
        _ => "null".into(),
    };
    let [atts, content, tag] = [0, 1, 2].map(|n| json(args.get(n)));
    if atts.contains("\"ctx\":") {
        return shortcode_context().map_err(why);
    }
    // `[ext grow=<MiB>]`: grows its memory by that much.
    if let Some(mib) = atts
        .split("\"grow\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
    {
        let mib = Value::Int(mib.parse().unwrap_or_default());
        return grow(vec![mib]);
    }
    // `[ext nest]...[/ext]`: its content expanded by the host, `[ext]` in it too.
    if atts.contains("\"nest\":") {
        let inner = format::do_shortcode(&content_text(args.get(1)));
        return inner
            .map(|inner| Value::Text(format!("<u>{inner}</u>")))
            .map_err(why);
    }
    // `[ext img="<id>"]`: an attachment's image, made where it runs.
    let image = atts
        .split("\"img\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next());
    if let Some(id) = image.and_then(|id| id.parse().ok()) {
        return attachments::image(id, Size::Named("full"), &[])
            .map(Value::Text)
            .map_err(why);
    }
    text(format!("<b class=\"ext-code\">{atts}|{content}|{tag}</b>"))
}

/// The text of a shortcode's content argument, empty when it has none.
fn content_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::Text(text)) => text.clone(),
        _ => String::new(),
    }
}

/// `[ext ctx]`: what a shortcode reads of where it renders, as contact
/// form plugins read it.
fn shortcode_context() -> Result<Value, SdkError> {
    let id = context::get_the_id()?.map_or("false".into(), |id| id.to_string());
    Ok(Value::Text(format!(
        "<i class=\"ext-ctx\">in_the_loop={};get_the_ID={id};is_singular={};REQUEST_URI={}</i>",
        context::in_the_loop()?,
        context::is_singular(&[])?,
        format::esc_html(&context::request_uri()?)
    )))
}

fn route(args: Vec<Value>) -> Answer {
    match args.first() {
        Some(Value::Json(request)) => Ok(Value::Json(format!("{{\"got\":{request}}}"))),
        _ => Err("a request is JSON".into()),
    }
}

/// The routes an API client reaches with a key (SDK 0.9): one with a
/// schema, one registered again over its first endpoints, and a collection
/// whose `per_page` an embed sets to its maximum.
fn client_routes() -> Result<(), SdkError> {
    let schema = r#"{"$schema":"http://json-schema.org/draft-04/schema#","title":"ext_client","type":"object","properties":{"user":{"type":"integer","context":["view"]}}}"#;
    let per_page = r#"{"per_page":{"type":"integer","maximum":5,"default":2}}"#;
    let (client, open) = (u32::from(Cb::Client), u32::from(Cb::Permission));
    let route = |path, methods, (callback, permission), args, schema, replace| rest::Route {
        namespace: "wc-test/v1",
        path,
        methods,
        callback,
        permission,
        args,
        schema,
        replace,
    };
    let can = u32::from(Cb::ClientCan);
    let each = [
        route(
            "/items",
            &["GET", "POST"],
            (client, can),
            "{}",
            schema,
            false,
        ),
        route(
            "/items/(?P<id>\\d+)",
            &["GET"],
            (u32::from(Cb::Fail), open),
            "{}",
            "",
            false,
        ),
        route(
            "/items/(?P<id>\\d+)",
            &["GET"],
            (client, open),
            "{}",
            schema,
            true,
        ),
        route(
            "/list",
            &["GET"],
            (u32::from(Cb::Route), open),
            per_page,
            "",
            false,
        ),
    ];
    for route in &each {
        rest::register(route)?;
    }
    Ok(())
}

/// An API client's answer: its user and request, linked to itself and to
/// the collection, which `_embed` embeds.
fn client_route(args: Vec<Value>) -> Answer {
    let Some(Value::Json(request)) = args.first() else {
        return Err("a request is JSON".into());
    };
    let href = |route: &str| {
        let url = context::home_url(&format!("/?rest_route=/wc-test/v1/{route}")).map_err(why)?;
        Ok::<_, String>(json::object(&[("href", &json::string(&url))]))
    };
    let list = href("list")?;
    let list = format!("{},\"embeddable\":true}}", list.trim_end_matches('}'));
    let links = json::object(&[
        ("self", &href("items")?),
        ("https://api.w.org/items", &list),
    ]);
    let data = format!("{{\"user\":{},\"got\":{request}}}", auth::current_user());
    Ok(rest::linked(200, &[], &data, &links))
}

/// `current_user_can( 'read' )`.
fn client_can(_: Vec<Value>) -> Answer {
    Ok(Value::Bool(auth::can("read", &[])))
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

/// `/ext/v1/nothing`: answers `null`, which WordPress sends as an empty body.
fn nothing(_: Vec<Value>) -> Answer {
    Ok(Value::Null)
}

/// `/ext/v1/gone`: answers 204 with data, which WordPress sends with no body.
fn gone(_: Vec<Value>) -> Answer {
    let data = json::object(&[("kept", &json::string("data"))]);
    Ok(rest::response(204, &[], &data))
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

/// A request's own header `name`, lower case, as `/batch/v1` gave it: none
/// where it has no `headers` or not that one.
fn request_header(request: &str, name: &str) -> String {
    let headers = request
        .split_once("\"headers\":{")
        .map_or("", |(_, rest)| rest);
    let key = format!("\"{name}\":\"");
    let value = headers
        .split_once(key.as_str())
        .map_or("", |(_, rest)| rest);
    value.split('"').next().unwrap_or_default().to_string()
}

/// The routes of `ext-batch/v1` that echo: the `name` parameter, the
/// request's own `nonce` header and its content type, as a request of a
/// batch carries them.
fn batch_echo(args: Vec<Value>) -> Answer {
    let request = request(&args);
    let kind = request
        .split_once("\"content_type\":\"")
        .map_or("", |(_, rest)| rest);
    let fields = [
        ("name", json::string(&param(request, "name"))),
        ("nonce", json::string(&request_header(request, "nonce"))),
        (
            "content_type",
            json::string(
                &kind
                    .split('"')
                    .next()
                    .unwrap_or_default()
                    .replace("\\/", "/"),
            ),
        ),
    ];
    let fields: Vec<(&str, &str)> = fields.iter().map(|(n, v)| (*n, v.as_str())).collect();
    Ok(Value::Json(json::object(&fields)))
}

/// `POST /ext-batch/v1/count`: the option `ext` as a count, one more.
fn batch_count(_: Vec<Value>) -> Answer {
    let count = match options::get("ext").map_err(why)? {
        Some(Value::Text(count)) => count.parse::<i64>().unwrap_or(0),
        _ => 0,
    };
    let count = count + 1;
    options::set("ext", &Value::Text(count.to_string()), None).map_err(why)?;
    Ok(Value::Json(json::object(&[("count", &count.to_string())])))
}

/// The parameter `name` of a request, a string without escapes, as the
/// test's are: the extension reads the host's JSON without a parser.
fn param(request: &str, name: &str) -> String {
    let params = request
        .split_once("\"params\":")
        .map_or("", |(_, rest)| rest);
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
    let headers = [
        ("Location", "http://example.test/made"),
        ("X-WP-Total", "2"),
    ];
    Ok(rest::response(201, &headers, &data))
}

/// The queries of `/query/<case>`, as the plugin it stands in for runs
/// them: the same query variables, as JSON.
const QUERIES: [(&str, &str); 21] = [
    ("empty", "{}"),
    ("default", r#"{"post_type":"post"}"#),
    (
        "any-page",
        r#"{"post_type":"page","post_status":"any","posts_per_page":1,"offset":0,"orderby":"ID","order":"ASC"}"#,
    ),
    (
        "paged",
        r#"{"post_type":["post","page"],"post_status":"publish,draft","posts_per_page":2,"paged":2,"orderby":"title","order":"ASC"}"#,
    ),
    (
        "all",
        r#"{"post_type":"page","posts_per_page":-1,"orderby":"menu_order title"}"#,
    ),
    (
        "title",
        r#"{"post_type":"page","post_status":"any","title":" privacy policy "}"#,
    ),
    (
        "regexp",
        r#"{"post_status":"any","meta_query":[{"key":"_ext_hash","compare":"REGEXP","value":"^ab"}]}"#,
    ),
    (
        "meta-or",
        r#"{"post_type":["post","page"],"post_status":"any","orderby":"ID","order":"ASC","meta_query":{"relation":"or","a":{"key":"_ext_hash","value":"xyz"},"b":{"key":"_ext_note","compare":"like","value":"_b%"}}}"#,
    ),
    (
        "meta-not",
        r#"{"post_status":"any","meta_query":[{"key":"_ext_hash","compare":"NOT REGEXP","value":"^abc"},{"key":"_ext_hash","compare":"!=","value":"zzz"}]}"#,
    ),
    (
        "meta-exists",
        r#"{"post_status":"any","meta_query":[{"key":"_ext_note","compare":"EXISTS"}],"no_found_rows":true}"#,
    ),
    (
        "meta-like",
        r#"{"post_status":"any","meta_query":[{"key":"_ext_note","compare":"NOT LIKE","value":"world"}]}"#,
    ),
    ("trash", r#"{"post_type":"page","post_status":"trash"}"#),
    ("bogus", r#"{"post_status":"bogus","posts_per_page":"2"}"#),
    (
        "nopaging",
        r#"{"nopaging":true,"posts_per_page":1,"post_status":["publish","PRIVATE"]}"#,
    ),
    (
        "cat",
        r#"{"cat":"1,x","post_status":"any","orderby":"ID","order":"ASC"}"#,
    ),
    ("tag", r#"{"tag_id":"7"}"#),
    (
        "held",
        r#"{"post_type":"ext_item","post_status":"ext_hold"}"#,
    ),
    (
        "closed",
        r#"{"post_type":"ext_item","post_status":["ext_closed"]}"#,
    ),
    (
        "held-or-published",
        r#"{"post_type":"ext_item","post_status":"ext_hold,publish","orderby":"ID","order":"ASC"}"#,
    ),
    (
        "any-item",
        r#"{"post_type":"ext_item","post_status":"any"}"#,
    ),
    (
        "any-or-held",
        r#"{"post_type":"ext_item","post_status":["any","ext_hold"],"orderby":"ID","order":"ASC"}"#,
    ),
];

/// A post as the plugin answers it: its fields in `WP_Post`'s order.
fn post_json(post: &query::Post) -> String {
    let text = [
        &post.name,
        &post.title,
        &post.content,
        &post.excerpt,
        &post.date_gmt,
    ];
    let text: Vec<String> = text.iter().map(|text| json::string(text)).collect();
    format!(
        "[{},{},{},{},{},{},{},{}]",
        post.id,
        json::string(&post.post_type),
        json::string(&post.status),
        post.author,
        post.parent,
        post.menu_order,
        text.join(","),
        json::string(&post.modified_gmt),
    )
}

/// The request's JSON, as the host hands it to a route's callback.
fn request(args: &[Value]) -> &str {
    match args.first() {
        Some(Value::Json(request)) => request,
        _ => "",
    }
}

/// `GET /query/<case>`: the case's `WP_Query`, its posts, `found_posts`
/// and `max_num_pages`.
fn queried(args: Vec<Value>) -> Answer {
    let case = param(request(&args), "case");
    if case == "scoped" {
        return scoped(args);
    }
    if case == "staff" {
        let answer = staff_moves(8606, "eve.rest@shop.test")?;
        return Ok(Value::Json(json::object(&[(
            "answer",
            &json::string(&answer),
        )])));
    }
    let Some((_, vars)) = QUERIES.iter().find(|(name, _)| *name == case) else {
        return Ok(rest::error("ext_case", "No such case.", 404));
    };
    let found = match raw_query::posts(vars) {
        Ok(found) => found,
        Err(e) => return Ok(rest::error("ext_query", &why(e), 500)),
    };
    let posts: Vec<String> = found.posts.iter().map(post_json).collect();
    let posts = format!("[{}]", posts.join(","));
    let (total, max) = (format!("{}", found.total), format!("{}", found.max_pages));
    Ok(Value::Json(json::object(&[
        ("posts", &posts),
        ("total", &total),
        ("max", &max),
    ])))
}

/// `GET /post/<id>`: `get_post( $id )`, its post null for none.
fn got_post(args: Vec<Value>) -> Answer {
    let id = param(request(&args), "id").parse().unwrap_or_default();
    match query::get_post(id) {
        Ok(post) => {
            let post = post.as_ref().map_or("null".into(), post_json);
            Ok(Value::Json(json::object(&[("post", &post)])))
        }
        Err(e) => Ok(rest::error("ext_query", &why(e), 500)),
    }
}

/// `POST /mail`: `wp_mail()` of a message to two recipients, one named,
/// with two headers, and what it answered.
fn mailed(_: Vec<Value>) -> Answer {
    let message = Message {
        to: vec!["a@example.test".into(), "Bee <b@example.test>".into()],
        subject: "Hello".into(),
        body: "Hi there".into(),
        headers: vec![
            "Cc: c@example.test".into(),
            "Reply-To: r@example.test".into(),
        ],
        attachments: Vec::new(),
    };
    match mail::send(&message) {
        Ok(sent) => Ok(Value::Json(json::object(&[(
            "sent",
            if sent { "true" } else { "false" },
        )]))),
        Err(e) => Ok(rest::error("ext_mail", &why(e), 500)),
    }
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
    if let Some(mode) = switched().filter(|mode| mode.starts_with("checkout")) {
        return checkout(&mode);
    }
    let Some(early) = rewrite::query_var("ext_early") else {
        return Ok(Value::Null);
    };
    let body = match early.as_str() {
        "round" => format!("{:?}", rewrite::set_404()),
        "user" => format!(
            "{} {}",
            auth::current_user(),
            auth::create_nonce("ext-parse")
        ),
        _ => format!("early {early}"),
    };
    let plain = [("Content-Type", "text/plain; charset=UTF-8")];
    rewrite::respond(200, &plain, body.as_bytes()).map_err(why)?;
    Ok(Value::Null)
}

/// `(int)` of a query var's leading digits.
fn int(value: &str) -> u64 {
    let digits = value.bytes().take_while(u8::is_ascii_digit);
    digits.fold(0, |n, d| {
        n.saturating_mul(10).saturating_add(u64::from(d - b'0'))
    })
}

/// The locations the `redirect-` maps send to: the first two are of the
/// manifest's `[http] redirect_hosts`, the others are not (a plain `http`
/// scheme, a port, another host, a space, user information).
fn redirect_to(map: &str) -> Option<&'static str> {
    Some(match map {
        "redirect-pay" => "https://pay.example.com/x?a=1",
        "redirect-pattern" => "https://x.auth.example.org/p",
        "redirect-http" => "http://pay.example.com/x",
        "redirect-port" => "https://pay.example.com:8443/x",
        "redirect-other" => "https://evil.example.net/x",
        "redirect-space" => "https://pay.example.com/a b",
        "redirect-user" => "https://pay.example.com@evil.example.net/x",
        _ => return None,
    })
}

/// `template_redirect` at 1, before `redirect_canonical()`: each map's
/// answer, as the plugin it stands in for gives it; the 404 page otherwise.
fn front(_: Vec<Value>) -> Answer {
    // The endpoints' query vars that are set, a line each.
    let set = ENDPOINT_VARS
        .iter()
        .filter_map(|name| rewrite::query_var(name).map(|value| format!("{name}={value}\n")));
    let lines: String = set.collect();
    if !lines.is_empty() {
        let plain = [("Content-Type", "text/plain; charset=UTF-8")];
        rewrite::respond(rewrite::PAGE_STATUS, &plain, lines.as_bytes()).map_err(why)?;
        return Ok(Value::Null);
    }
    let ctx = var("ext_ctx");
    if !ctx.is_empty() {
        request_context(&ctx).map_err(why)?;
        return Ok(Value::Null);
    }
    let file = var("ext_file");
    if !file.is_empty() {
        return download(&file);
    }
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
            rewrite::respond(rewrite::PAGE_STATUS, &headers, xml.as_bytes())
        }
        "gone" => rewrite::respond(410, &[], b""),
        "away" => rewrite::redirect("http://example.test/away", 302, "WordPress"),
        _ if redirect_to(&map).is_some() => {
            rewrite::redirect(redirect_to(&map).unwrap_or_default(), 302, "WordPress")
        }
        "core" => rewrite::respond(rewrite::PAGE_STATUS, &[], b"core"),
        "keep" => rewrite::respond(200, &[], b"keep"),
        "round" => return front_round(),
        _ => rewrite::set_404(),
    };
    answered.map_err(why)?;
    Ok(Value::Null)
}

/// An argument of a conditional tag that names a post or a term.
enum Named {
    Int(i64),
    Text(&'static str),
    List(&'static [&'static str]),
}

impl Named {
    /// As the plugin prints it, `a|b` in brackets for a list.
    fn shown(&self) -> String {
        match self {
            Named::Int(n) => n.to_string(),
            Named::Text(text) => (*text).into(),
            Named::List(list) => format!("[{}]", list.join("|")),
        }
    }

    fn value(&self) -> Value {
        match self {
            Named::Int(n) => Value::Int(*n),
            Named::Text(text) => Value::from(*text),
            Named::List(list) => {
                let items: Vec<String> = list.iter().map(|item| json::string(item)).collect();
                Value::Json(format!("[{}]", items.join(",")))
            }
        }
    }
}

/// `ext_ctx=names`: the conditional tags naming a post or a term, as the
/// plugin prints them.
fn names() -> Result<String, SdkError> {
    use Named::{Int, List, Text};
    let tags: [(&str, &[Named]); 39] = [
        ("is_single", &[Int(951)]),
        ("is_single", &[Text("951")]),
        ("is_single", &[Text("blue-shirt")]),
        ("is_single", &[Text("Blue Shirt")]),
        ("is_single", &[Int(952)]),
        ("is_single", &[List(&["red-hat", "blue-shirt"])]),
        ("is_single", &[List(&[])]),
        ("is_single", &[Text("0")]),
        ("is_page", &[Int(958)]),
        ("is_page", &[Text("ext-shop")]),
        ("is_page", &[Text("Shop")]),
        ("is_page", &[Int(959)]),
        ("is_page", &[List(&["about", "Shop"])]),
        ("is_category", &[Int(1)]),
        ("is_category", &[Text("uncategorized")]),
        ("is_category", &[Text("Uncategorized")]),
        ("is_category", &[Int(2)]),
        ("is_category", &[List(&["news", "uncategorized"])]),
        ("is_tax", &[Text("ext_product_cat"), Text("shirts")]),
        ("is_tax", &[Text("ext_product_cat"), Text("Shirts")]),
        ("is_tax", &[Text("ext_product_cat"), Int(952)]),
        ("is_tax", &[Text("ext_product_cat"), Int(951)]),
        ("is_tax", &[Text("ext_product_cat"), Text("clothing")]),
        (
            "is_tax",
            &[Text("ext_product_cat"), List(&["clothing", "shirts"])],
        ),
        ("is_tax", &[Text("ext_product_cat"), Text("0")]),
        ("is_tax", &[Text("ext_product_tag"), Text("blue")]),
        ("is_tax", &[Text("ext_product_tag"), Text("Blue")]),
        ("is_tax", &[Text("ext_product_cat"), Text("blue")]),
        (
            "is_tax",
            &[List(&["ext_product_cat", "ext_product_tag"]), Text("blue")],
        ),
        ("is_tax", &[Text("post_format"), Text("post-format-aside")]),
        ("is_tax", &[Text("post_format"), Int(960)]),
        (
            "is_tax",
            &[Text("post_format"), Text("post-format-gallery")],
        ),
        ("is_page", &[Text("ext-shop/")]),
        ("is_page", &[Text("ext-shop/x")]),
        ("is_page", &[List(&["x", "ext-shop/"])]),
        ("is_single", &[Text("guide/intro")]),
        ("is_single", &[Text("intro/")]),
        ("is_single", &[Text("guide/wip")]),
        ("is_single", &[Text("other/intro")]),
    ];
    let mut lines = Vec::new();
    for (name, args) in tags {
        let values: Vec<Value> = args.iter().map(Named::value).collect();
        let shown: Vec<String> = args.iter().map(Named::shown).collect();
        lines.push(format!(
            "{name}({})={}",
            shown.join(","),
            context::is(name, &values)?
        ));
    }
    Ok(format!("{}\n", lines.join("\n")))
}

/// `ext_file`: a file of its `ext_downloads` folder sent as WooCommerce's
/// download handler sends one, or what the host answered a call it refused.
fn download(which: &str) -> Answer {
    let kind = Some("application/x-ext");
    let sent = match which {
        "plain" => files::serve("ext_downloads/a.pdf", "a.pdf", None, false),
        "inline" => files::serve("ext_downloads/a.pdf", "a.pdf", None, true),
        "typed" => files::serve("ext_downloads/a.pdf", "a.pdf", kind, false),
        "page" => files::serve("ext_downloads/a.pdf", "a.html", Some("text/html"), true),
        "html" => files::serve("ext_downloads/manual.html", "manual.html", None, false),
        "unknown" => files::serve("ext_downloads/a.unknown", "a.unknown", None, false),
        "quote" => files::serve("ext_downloads/a.pdf", "a\"b\\c.pdf", None, false),
        "empty" => files::serve("ext_downloads/empty.txt", "empty.txt", None, false),
        "deep" => files::serve("ext_downloads/2026/12/deep.txt", "deep.txt", None, false),
        "big" => files::serve("ext_downloads/big.bin", "big.bin", None, false),
        "gone" => files::serve("ext_downloads/gone.pdf", "gone.pdf", None, false),
        "link" => files::serve("ext_downloads/link.txt", "link.txt", None, false),
        "folder" => files::serve("ext_downloads/2026", "2026", None, false),
        "outside" => files::serve("other/a.pdf", "a.pdf", None, false),
        "hidden" => files::serve("ext_downloads/.htaccess", "a.pdf", None, false),
        "name" => files::serve("ext_downloads/a.pdf", "a\nb.pdf", None, false),
        "type" => files::serve("ext_downloads/a.pdf", "a.pdf", Some("text"), false),
        "twice" => {
            let first = files::serve("ext_downloads/a.pdf", "a.pdf", None, false);
            let again = format!(
                "{:?}",
                files::serve("ext_downloads/a.pdf", "b.pdf", None, false)
            );
            options::set("ext_ran", &Value::Text(again), None).map_err(why)?;
            first
        }
        _ => return Ok(Value::Null),
    };
    // A call the host took ends the request; one it refused is printed.
    if let Err(refused) = sent {
        let plain = [("Content-Type", "text/plain; charset=UTF-8")];
        rewrite::respond(200, &plain, format!("{refused:?}").as_bytes()).map_err(why)?;
    }
    Ok(Value::Null)
}

/// `ext_ctx=types`: the conditional tags and links of the shop's types,
/// as the plugin prints them.
fn types() -> Result<String, SdkError> {
    let tags: [(&str, &[&str]); 18] = [
        ("is_singular", &[]),
        ("is_singular", &["ext_product"]),
        ("is_singular", &["post"]),
        ("is_single", &[]),
        ("is_page", &[]),
        ("is_archive", &[]),
        ("is_home", &[]),
        ("is_404", &[]),
        ("is_feed", &[]),
        ("is_post_type_archive", &[]),
        ("is_post_type_archive", &["ext_product"]),
        ("is_post_type_archive", &["ext_gadget"]),
        ("is_tax", &[]),
        ("is_tax", &["ext_product_cat"]),
        ("is_tax", &["ext_product_tag"]),
        ("is_tax", &["post_format"]),
        ("is_tax", &["category"]),
        ("is_category", &[]),
    ];
    let mut lines = Vec::new();
    let mut tags = tags.to_vec();
    // A term named of the post format archive, which `names` covers too.
    if context::is("is_tax", &[Value::from("post_format")])? {
        tags.push(("is_tax", &["post_format", "post-format-aside"]));
    }
    for (name, args) in tags {
        let values: Vec<Value> = args.iter().map(|arg| Value::from(*arg)).collect();
        let is = context::is(name, &values)?;
        lines.push(format!("{name}({})={is}", args.join(",")));
    }
    let id = context::get_queried_object_id()?;
    lines.push(format!("get_queried_object_id={id}"));
    let link = |value: Value| match value {
        Value::Text(link) => link,
        _ => "false".into(),
    };
    for id in [951, 952, 953, 960, 962, 1] {
        let found = context::get("get_permalink", &[Value::Int(id)])?;
        lines.push(format!("get_permalink({id})={}", link(found)));
    }
    for (id, taxonomy) in [
        (951, "ext_product_cat"),
        (952, "ext_product_cat"),
        (953, "ext_product_tag"),
    ] {
        let found = context::get("get_term_link", &[Value::Int(id), Value::from(taxonomy)])?;
        lines.push(format!("get_term_link({id},{taxonomy})={}", link(found)));
    }
    for kind in ["ext_product", "ext_gadget", "ext_none"] {
        let found = context::get("get_post_type_archive_link", &[Value::from(kind)])?;
        lines.push(format!(
            "get_post_type_archive_link({kind})={}",
            link(found)
        ));
    }
    Ok(format!("{}\n", lines.join("\n")))
}

/// `ext_ctx` on `template_redirect`: `maint` a visitor's maintenance page,
/// `map` a sitemap, anything else the request's context, a line each.
fn request_context(ctx: &str) -> Result<(), SdkError> {
    let uri = context::request_uri()?;
    if ctx == "maint" {
        if context::is_user_logged_in()? {
            return Ok(());
        }
        let html = [("Content-Type", "text/html; charset=UTF-8")];
        let body = format!(
            "<h1>Under maintenance</h1><p>{}</p>\n",
            format::esc_html(&uri)
        );
        return rewrite::respond(503, &html, body.as_bytes());
    }
    if ctx == "types" {
        let plain = [("Content-Type", "text/plain; charset=UTF-8")];
        return rewrite::respond(200, &plain, types()?.as_bytes());
    }
    if ctx == "names" {
        let plain = [("Content-Type", "text/plain; charset=UTF-8")];
        return rewrite::respond(200, &plain, names()?.as_bytes());
    }
    let locale = context::get_locale()?;
    if ctx == "map" {
        let xml = [("Content-Type", "text/xml; charset=UTF-8")];
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><urlset lang=\"{locale}\"><url><loc>{}</loc></url></urlset>\n",
            context::home_url("/")?
        );
        return rewrite::respond(200, &xml, body.as_bytes());
    }
    let mut lines = vec![format!("REQUEST_URI={uri}"), format!("get_locale={locale}")];
    for (name, is) in [
        ("is_front_page", context::is_front_page()),
        ("is_home", context::is_home()),
        ("is_singular", context::is_singular(&[])),
        ("is_single", context::is_single()),
        ("is_page", context::is_page()),
        ("is_archive", context::is_archive()),
        ("is_category", context::is_category()),
        ("is_search", context::is_search()),
        ("is_404", context::is_404()),
        ("is_feed", context::is_feed()),
        ("is_embed", context::is_embed()),
        ("in_the_loop", context::in_the_loop()),
    ] {
        lines.push(format!("{name}={}", is?));
    }
    let id = context::get_the_id()?.map_or("false".into(), |id| id.to_string());
    lines.push(format!("get_the_ID={id}"));
    lines.push(format!(
        "get_queried_object_id={}",
        context::get_queried_object_id()?
    ));
    let plain = [("Content-Type", "text/plain; charset=UTF-8")];
    rewrite::respond(200, &plain, format!("{}\n", lines.join("\n")).as_bytes())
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

type Read = Result<Value, SdkError>;

/// A bool as the JSON a line prints.
fn boolean(is: bool) -> Value {
    Value::Json(is.to_string())
}

/// A link, `false` for none as PHP answers it.
fn linked(link: Result<Option<String>, SdkError>) -> Read {
    link.map(|link| link.map_or(Value::Bool(false), Value::Text))
}

fn read_text(text: Result<String, SdkError>) -> Read {
    text.map(Value::Text)
}

fn counted(count: Result<u64, SdkError>) -> Read {
    count.map(|count| Value::Text(count.to_string()))
}

/// The IDs of the posts a query finds, as a JSON list.
fn found_ids(vars: &str) -> Read {
    let found = raw_query::posts(vars)?;
    let ids: Vec<String> = found.posts.iter().map(|post| post.id.to_string()).collect();
    Ok(Value::Json(format!("[{}]", ids.join(","))))
}

/// The links and reads of the group `ext_reads` names, as the plugin the
/// extension stands in for answers them over `reference/reads/content.sql`.
/// `get_terms()` of the categories, empty ones too, at most ten, with the
/// arguments `more`.
fn cats(more: &str) -> Result<Value, SdkError> {
    let args = format!(r#"{{"taxonomy":"category","hide_empty":false,"number":10,{more}}}"#);
    reads::get_terms(&args)
}

fn reads_of(group: &str) -> Vec<(&'static str, Read)> {
    let term_link = |id, taxonomy| linked(reads::get_term_link(id, taxonomy));
    let meta = |field, user| read_text(reads::get_the_author_meta(field, user));
    match group {
        "links" => vec![
            ("post", linked(reads::get_permalink(1))),
            ("page", linked(reads::get_permalink(2))),
            ("draft", linked(reads::get_permalink(3))),
            ("written", linked(reads::get_permalink(831))),
            ("protected", linked(reads::get_permalink(832))),
            ("private", linked(reads::get_permalink(833))),
            ("parent", linked(reads::get_permalink(834))),
            ("child", linked(reads::get_permalink(835))),
            ("no_post", linked(reads::get_permalink(999))),
            ("category", term_link(1, "category")),
            ("nested", term_link(812, "category")),
            ("tag", term_link(821, "post_tag")),
            ("other_kind", term_link(821, "category")),
            ("no_term", term_link(999, "category")),
            ("author", read_text(reads::get_author_posts_url(1))),
            ("writer", read_text(reads::get_author_posts_url(801))),
            ("reader", read_text(reads::get_author_posts_url(802))),
            ("search", read_text(reads::get_search_link("hello world"))),
            ("search_raw", read_text(reads::get_search_link("a b/c & d"))),
        ],
        "posts" => {
            let count = |post| {
                let count = reads::comment_count(post);
                count.map(|count| Value::Text(count.map_or(String::new(), |n| n.to_string())))
            };
            vec![
                ("status_post", read_text(reads::comment_status(1))),
                ("count_post", count(1)),
                ("status_page", read_text(reads::comment_status(2))),
                ("count_page", count(2)),
                ("count_more", count(831)),
                ("status_none", read_text(reads::comment_status(999))),
                ("count_none", count(999)),
                ("protected", found_ids(r#"{"has_password":true}"#)),
                ("open", found_ids(r#"{"has_password":false}"#)),
                ("either", found_ids(r#"{"has_password":null}"#)),
                (
                    "pages_locked",
                    found_ids(r#"{"has_password":1,"post_type":"page"}"#),
                ),
                ("in", found_ids(r#"{"post__in":[831,1,832,999]}"#)),
                (
                    "in_ordered",
                    found_ids(r#"{"post__in":[832,1,831],"orderby":"post__in"}"#),
                ),
                ("not_in", found_ids(r#"{"post__not_in":[831,1]}"#)),
                (
                    "parent",
                    found_ids(r#"{"post_type":"page","post_parent":834}"#),
                ),
                (
                    "top",
                    found_ids(r#"{"post_type":"page","post_parent":"0"}"#),
                ),
                (
                    "parent_in",
                    found_ids(r#"{"post_type":"page","post_parent__in":[834,0]}"#),
                ),
                (
                    "parent_out",
                    found_ids(r#"{"post_type":"page","post_parent__not_in":[834]}"#),
                ),
                ("author_in", found_ids(r#"{"author__in":[801,1]}"#)),
                ("author_out", found_ids(r#"{"author__not_in":[801]}"#)),
                (
                    "names",
                    found_ids(r#"{"post_name__in":["written","protected","nothing"]}"#),
                ),
                ("cat_in", found_ids(r#"{"category__in":[811,812]}"#)),
                ("cat_out", found_ids(r#"{"category__not_in":[811]}"#)),
                ("tag_in", found_ids(r#"{"tag__in":[821,822]}"#)),
                ("tag_out", found_ids(r#"{"tag__not_in":[821]}"#)),
                (
                    "tax_children",
                    found_ids(r#"{"tax_query":[{"taxonomy":"category","terms":[811]}]}"#),
                ),
                (
                    "tax_flat",
                    found_ids(
                        r#"{"tax_query":[{"taxonomy":"category","terms":[811],"include_children":false}]}"#,
                    ),
                ),
                (
                    "tax_both",
                    found_ids(
                        r#"{"tax_query":{"relation":"AND","a":{"taxonomy":"category","terms":[812]},"b":{"taxonomy":"post_tag","terms":[821],"operator":"NOT IN"}}}"#,
                    ),
                ),
                ("single", found_ids(r#"{"p":831}"#)),
                ("single_text", found_ids(r#"{"p":"831"}"#)),
                ("single_page", found_ids(r#"{"p":834}"#)),
                ("single_typed", found_ids(r#"{"p":834,"post_type":"page"}"#)),
                ("single_locked", found_ids(r#"{"p":832}"#)),
                ("single_private", found_ids(r#"{"p":833}"#)),
                (
                    "single_asked",
                    found_ids(r#"{"p":833,"post_status":"private"}"#),
                ),
                (
                    "single_paged",
                    found_ids(r#"{"p":831,"posts_per_page":1,"nopaging":false}"#),
                ),
                ("single_none", found_ids(r#"{"p":999}"#)),
                ("single_zero", found_ids(r#"{"p":0}"#)),
                ("single_minus", found_ids(r#"{"p":-4}"#)),
                ("single_float", found_ids(r#"{"p":831.9}"#)),
                ("single_list", found_ids(r#"{"p":[831]}"#)),
                (
                    "search_words",
                    found_ids(r#"{"post_type":"post","s":"words"}"#),
                ),
                (
                    "search_locked",
                    found_ids(r#"{"post_type":"post","s":"protected"}"#),
                ),
                (
                    "search_pages",
                    found_ids(r#"{"post_type":"page","s":"below"}"#),
                ),
                (
                    "search_one",
                    found_ids(r#"{"post_type":["post","page"],"s":"o"}"#),
                ),
                (
                    "search_one_asc",
                    found_ids(r#"{"post_type":["post","page"],"s":"o","order":"ASC"}"#),
                ),
                (
                    "search_title",
                    found_ids(r#"{"post_type":["post","page"],"s":"o","orderby":"title"}"#),
                ),
                (
                    "search_by_rank",
                    found_ids(
                        r#"{"post_type":["post","page"],"s":"o","orderby":"relevance","order":"ASC"}"#,
                    ),
                ),
                (
                    "search_two",
                    found_ids(r#"{"post_type":"post","s":"hello world"}"#),
                ),
                (
                    "search_left",
                    found_ids(r#"{"post_type":"post","s":"welcome -words"}"#),
                ),
                (
                    "search_quoted",
                    found_ids(r#"{"post_type":"post","s":"\"hello world\""}"#),
                ),
                (
                    "search_many",
                    found_ids(
                        r#"{"post_type":["post","page"],"s":"hello world welcome above below"}"#,
                    ),
                ),
                ("search_empty", found_ids(r#"{"post_type":"post","s":""}"#)),
                ("search_zero", found_ids(r#"{"post_type":"post","s":"0"}"#)),
                (
                    "search_list",
                    found_ids(r#"{"post_type":"post","s":["words"]}"#),
                ),
                (
                    "search_paged",
                    found_ids(
                        r#"{"post_type":["post","page"],"s":"o","posts_per_page":2,"paged":2}"#,
                    ),
                ),
                (
                    "date_month",
                    found_ids(
                        r#"{"post_type":["post","page"],"date_query":{"year":2026,"month":11}}"#,
                    ),
                ),
                (
                    "date_day",
                    found_ids(r#"{"date_query":{"year":"2026","month":11,"day":3}}"#),
                ),
                (
                    "date_hour",
                    found_ids(r#"{"post_type":["post","page"],"date_query":{"hour":11}}"#),
                ),
                (
                    "date_clock",
                    found_ids(
                        r#"{"post_type":["post","page"],"date_query":{"hour":10,"minute":0}}"#,
                    ),
                ),
                (
                    "date_second",
                    found_ids(
                        r#"{"post_type":["post","page"],"date_query":{"minute":0,"second":0}}"#,
                    ),
                ),
                (
                    "date_list",
                    found_ids(
                        r#"{"post_type":["post","page"],"date_query":[{"month":11},{"day":2}]}"#,
                    ),
                ),
                (
                    "date_apart",
                    found_ids(
                        r#"{"post_type":["post","page"],"date_query":[{"day":2},{"day":3}]}"#,
                    ),
                ),
                (
                    "date_week",
                    found_ids(r#"{"post_type":["post","page"],"date_query":{"week":45}}"#),
                ),
                ("date_zero", found_ids(r#"{"date_query":{"year":0}}"#)),
                (
                    "date_leap",
                    found_ids(r#"{"date_query":{"month":2,"day":29}}"#),
                ),
                ("date_none", found_ids(r#"{"date_query":{"year":2025}}"#)),
            ]
        }
        "users" => {
            let pages = [Value::Int(801), "page".into(), Value::Bool(true)];
            vec![
                ("name", meta("display_name", 1)),
                ("url", meta("user_url", 1)),
                ("nicename", meta("user_nicename", 801)),
                ("writer_name", meta("display_name", 801)),
                ("writer_url", meta("user_url", 801)),
                ("login", meta("user_login", 801)),
                ("reader_name", meta("display_name", 802)),
                ("joined", meta("user_registered", 1)),
                ("writer_since", meta("user_registered", 801)),
                ("short_since", meta("registered", 801)),
                ("reader_since", meta("user_registered", 802)),
                ("no_since", meta("user_registered", 999)),
                ("no_user", meta("display_name", 999)),
                ("posts", counted(reads::count_user_posts(1, &["post"]))),
                (
                    "both",
                    counted(reads::count_user_posts(801, &["post", "page"])),
                ),
                ("pages", context::get("count_user_posts", &pages)),
                (
                    "none",
                    counted(reads::count_user_posts(802, &["post", "page"])),
                ),
                (
                    "authors",
                    reads::get_users(r#"{"has_published_posts":true,"number":10}"#),
                ),
                (
                    "of_pages",
                    reads::get_users(r#"{"has_published_posts":["page"],"number":10}"#),
                ),
                (
                    "by_id",
                    reads::get_users(
                        r#"{"has_published_posts":true,"number":1,"orderby":"ID","order":"DESC"}"#,
                    ),
                ),
                (
                    "by_name",
                    reads::get_users(
                        r#"{"has_published_posts":true,"number":1,"offset":1,"orderby":"display_name"}"#,
                    ),
                ),
            ]
        }
        "profiles" => vec![
            ("bio", meta("description", 801)),
            ("facebook", meta("facebook", 801)),
            ("twitter", reads::get_user_meta(801, "twitter")),
            ("none", meta("instagram", 801)),
            ("title", meta("ext_title", 801)),
            ("list", reads::get_user_meta(801, "ext_note_list")),
            ("broken", reads::get_user_meta(801, "ext_note_broken")),
            ("admin_bio", meta("description", 1)),
            ("reader_bio", meta("description", 802)),
            ("reader_note", reads::get_user_meta(802, "ext_note_a")),
            ("no_user", reads::get_user_meta(999, "description")),
            ("no_author", meta("ext_title", 999)),
        ],
        "queries" => vec![
            (
                "tax_any",
                found_ids(
                    r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"category","terms":[812]},"1":{"taxonomy":"post_tag","terms":[822]}}}"#,
                ),
            ),
            (
                "tax_any_low",
                found_ids(
                    r#"{"tax_query":{"relation":"or","0":{"taxonomy":"category","terms":[1]},"1":{"taxonomy":"post_tag","terms":[821]}}}"#,
                ),
            ),
            (
                "tax_nested",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"category","terms":[811]},{"relation":"OR","0":{"taxonomy":"post_tag","terms":[821]},"1":{"taxonomy":"post_tag","terms":[822]}}]}"#,
                ),
            ),
            (
                "tax_nested_out",
                found_ids(
                    r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"category","terms":[1]},"1":[{"taxonomy":"category","terms":[811]},{"taxonomy":"post_tag","terms":[821],"operator":"NOT IN"}]}}"#,
                ),
            ),
            (
                "tax_nested_one",
                found_ids(r#"{"tax_query":[[{"taxonomy":"category","terms":[811]}]]}"#),
            ),
            (
                "tax_slug",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"category","field":"slug","terms":"uncategorized"}]}"#,
                ),
            ),
            (
                "tax_slugs",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"category","field":"slug","terms":["uncategorized","nope"]}]}"#,
                ),
            ),
            (
                "tax_slug_none",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"category","field":"slug","terms":["nope"]}]}"#,
                ),
            ),
            (
                "tax_slug_out",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"category","field":"slug","terms":["nope"],"operator":"NOT IN"}]}"#,
                ),
            ),
            (
                "tax_slug_out_any",
                found_ids(
                    r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"category","field":"slug","terms":["nope"],"operator":"NOT IN"},"1":{"taxonomy":"post_tag","terms":[821]}}}"#,
                ),
            ),
            (
                "tax_name",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"category","field":"name","terms":"Uncategorized"}]}"#,
                ),
            ),
            (
                "tax_tt",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"post_tag","field":"term_taxonomy_id","terms":[821,822]}]}"#,
                ),
            ),
            (
                "tax_and",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"post_tag","terms":[821,822],"operator":"AND"}]}"#,
                ),
            ),
            (
                "tax_and_one",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"post_tag","terms":[821],"operator":"AND"}]}"#,
                ),
            ),
            (
                "tax_and_none",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"post_tag","terms":[821,999],"operator":"AND"}]}"#,
                ),
            ),
            (
                "tax_and_tree",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"category","terms":[811],"operator":"AND"}]}"#,
                ),
            ),
            (
                "tax_and_flat",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"category","terms":[811],"operator":"AND","include_children":false}]}"#,
                ),
            ),
            (
                "tax_exists",
                found_ids(r#"{"tax_query":[{"taxonomy":"post_tag","operator":"EXISTS"}]}"#),
            ),
            (
                "tax_missing",
                found_ids(r#"{"tax_query":[{"taxonomy":"post_tag","operator":"NOT EXISTS"}]}"#),
            ),
            (
                "tax_exists_any",
                found_ids(
                    r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","operator":"EXISTS"},"1":{"taxonomy":"category","terms":[1]}}}"#,
                ),
            ),
            (
                "tax_empty",
                found_ids(r#"{"tax_query":[{"taxonomy":"post_tag","terms":[]}]}"#),
            ),
            (
                "tax_empty_out",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"post_tag","terms":[],"operator":"NOT IN"}]}"#,
                ),
            ),
            (
                "tax_empty_and",
                found_ids(r#"{"tax_query":[{"taxonomy":"post_tag","terms":[],"operator":"AND"}]}"#),
            ),
            (
                "tax_empty_any",
                found_ids(
                    r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","terms":[],"operator":"NOT IN"},"1":{"taxonomy":"post_tag","terms":[821]}}}"#,
                ),
            ),
            (
                "tax_zero",
                found_ids(r#"{"tax_query":[{"taxonomy":"post_tag","terms":[0]}]}"#),
            ),
            (
                "tax_negative",
                found_ids(r#"{"tax_query":[{"taxonomy":"post_tag","terms":[-821]}]}"#),
            ),
            (
                "tax_out_missing",
                found_ids(
                    r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","terms":[999],"operator":"NOT IN"},"1":{"taxonomy":"post_tag","terms":[821]}}}"#,
                ),
            ),
            (
                "tax_own",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"ext_kind","terms":[1],"operator":"NOT IN"}],"post_type":"post"}"#,
                ),
            ),
            (
                "tax_own_missing",
                found_ids(
                    r#"{"tax_query":[{"taxonomy":"ext_cat","operator":"NOT EXISTS"}],"post_type":"post"}"#,
                ),
            ),
            (
                "tax_or_cat",
                found_ids(
                    r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","terms":[821]}},"cat":1}"#,
                ),
            ),
            (
                "tax_or_lists",
                found_ids(
                    r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","terms":[821]}},"category__not_in":[811]}"#,
                ),
            ),
            (
                "date_after",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"after":"2026-11-02"}}"#),
            ),
            (
                "date_after_in",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"after":"2026-11-02","inclusive":true}}"#,
                ),
            ),
            (
                "date_before",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"before":"2026-11-04"}}"#),
            ),
            (
                "date_before_in",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"before":"2026-11-04","inclusive":true}}"#,
                ),
            ),
            (
                "date_between",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"after":"2026-11-02 10:00:00","before":"2026-11-02 12:00:00","inclusive":true}}"#,
                ),
            ),
            (
                "date_after_time",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"after":"2026-11-02 10:30"}}"#,
                ),
            ),
            (
                "date_after_month",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"after":"2026-10"}}"#),
            ),
            (
                "date_after_year",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"after":2025}}"#),
            ),
            (
                "date_before_month",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"before":"2026-11","inclusive":true}}"#,
                ),
            ),
            (
                "date_after_list",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"after":{"year":2026,"month":11,"day":2}}}"#,
                ),
            ),
            (
                "date_before_list",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"before":{"year":2026,"month":11,"day":2,"hour":11},"inclusive":true}}"#,
                ),
            ),
            (
                "date_any",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"relation":"OR","0":{"day":2},"1":{"day":4}}}"#,
                ),
            ),
            (
                "date_nested",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":[{"month":11},{"relation":"OR","0":{"hour":11},"1":{"hour":12}}]}"#,
                ),
            ),
            (
                "date_inherits",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"relation":"OR","0":{"day":2},"1":[{"hour":10},{"minute":0}]}}"#,
                ),
            ),
            (
                "date_more",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"day":2,"compare":">"}}"#),
            ),
            (
                "date_not",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"day":2,"compare":"!="}}"#),
            ),
            (
                "date_least",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"compare":">=","0":{"hour":11}}}"#,
                ),
            ),
            (
                "date_in",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"day":[2,4],"compare":"IN"}}"#,
                ),
            ),
            (
                "date_not_in",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"day":[2,4],"compare":"NOT IN"}}"#,
                ),
            ),
            (
                "date_range",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"hour":[9,11],"compare":"BETWEEN"}}"#,
                ),
            ),
            (
                "date_not_range",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"hour":[9,11],"compare":"NOT BETWEEN"}}"#,
                ),
            ),
            (
                "date_clock",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"hour":10,"minute":30,"compare":">"}}"#,
                ),
            ),
            (
                "date_clock_under",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"hour":11,"minute":0,"second":0,"compare":"<="}}"#,
                ),
            ),
            (
                "date_clock_in",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"hour":[10,11],"minute":[0],"compare":"IN"}}"#,
                ),
            ),
            (
                "date_weekday",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"dayofweek":2}}"#),
            ),
            (
                "date_weekday_iso",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"dayofweek_iso":[1,2],"compare":"IN"}}"#,
                ),
            ),
            (
                "date_yearday",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"dayofyear":[300,307],"compare":"BETWEEN"}}"#,
                ),
            ),
            (
                "date_monthnum",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"monthnum":11,"day":2}}"#),
            ),
            (
                "date_w",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"w":45,"compare":"<"}}"#),
            ),
            (
                "date_column",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"column":"post_modified","after":"2026-11-02"}}"#,
                ),
            ),
            (
                "date_columns",
                found_ids(
                    r#"{"post_type":["post","page"],"date_query":{"column":"post_date_gmt","0":{"day":2},"1":{"column":"post_modified_gmt","hour":10}}}"#,
                ),
            ),
            (
                "date_never",
                found_ids(r#"{"post_type":["post","page"],"date_query":{"hour":10,"second":5}}"#),
            ),
            ("search_types", found_ids(r#"{"s":"words"}"#)),
            ("search_none", found_ids(r#"{"s":"nothing to find"}"#)),
            (
                "search_dated",
                found_ids(r#"{"s":"words","date_query":{"after":"2026-11-02 10:30"}}"#),
            ),
        ],
        "authors" => {
            let printed = |field, user| read_text(reads::the_author_meta(field, user));
            vec![
                ("bio", printed("description", 801)),
                ("got", meta("description", 801)),
                ("since", printed("registered", 801)),
                ("since_long", printed("user_registered", 801)),
                ("name", printed("display_name", 801)),
                ("login", printed("login", 801)),
                ("title", printed("ext_title", 801)),
                ("none", printed("description", 999)),
            ]
        }
        "terms" => vec![
            ("of_post", reads::get_the_terms(1, "category")),
            ("of_written", reads::get_the_terms(831, "category")),
            ("tags", reads::get_the_terms(831, "post_tag")),
            ("no_tags", reads::get_the_terms(1, "post_tag")),
            ("no_post", reads::get_the_terms(999, "category")),
            ("term", reads::get_term(812, "category")),
            ("other_kind", reads::get_term(812, "post_tag")),
            ("no_term", reads::get_term(999, "category")),
            (
                "used",
                reads::get_terms(r#"{"taxonomy":"category","number":10}"#),
            ),
            (
                "all",
                reads::get_terms(
                    r#"{"taxonomy":"category","hide_empty":false,"number":2,"offset":1}"#,
                ),
            ),
            (
                "ids",
                reads::get_terms(
                    r#"{"taxonomy":["category"],"hide_empty":false,"number":10,"fields":"ids","orderby":"id","order":"DESC"}"#,
                ),
            ),
            (
                "used_tags",
                reads::get_terms(r#"{"taxonomy":"post_tag","number":10}"#),
            ),
            (
                "all_tags",
                reads::get_terms(
                    r#"{"taxonomy":"post_tag","hide_empty":0,"number":1,"offset":1,"fields":"ids"}"#,
                ),
            ),
            (
                "children",
                reads::get_terms(
                    r#"{"taxonomy":"category","parent":811,"number":1,"fields":"ids"}"#,
                ),
            ),
            (
                "top",
                reads::get_terms(
                    r#"{"taxonomy":"category","parent":0,"hide_empty":false,"number":10,"fields":"ids"}"#,
                ),
            ),
            ("search", cats(r#""search":"ar""#)),
            ("search_slug", cats(r#""search":"hil""#)),
            ("search_like", cats(r#""search":"%""#)),
            ("search_none", cats(r#""search":"zzz""#)),
            ("search_zero", cats(r#""search":"0""#)),
            ("search_empty", cats(r#""search":"""#)),
            ("slug", cats(r#""slug":"child""#)),
            ("slug_case", cats(r#""slug":"Child ""#)),
            ("slugs", cats(r#""slug":["Parent","child","nope"]"#)),
            ("slug_none", cats(r#""slug":"!!!""#)),
            ("slug_empty", cats(r#""slug":[]"#)),
            ("name", cats(r#""name":"Child""#)),
            ("name_case", cats(r#""name":"PARENT""#)),
            ("names", cats(r#""name":["parent","EMPTY","nope"]"#)),
            (
                "name_tag",
                reads::get_terms(
                    r#"{"taxonomy":"post_tag","hide_empty":false,"number":10,"name":"Alpha"}"#,
                ),
            ),
            (
                "name_other",
                reads::get_terms(
                    r#"{"taxonomy":"post_tag","hide_empty":false,"number":10,"name":"Child"}"#,
                ),
            ),
            ("name_slug", cats(r#""name":"Child","slug":"parent""#)),
            ("child_of", cats(r#""child_of":811,"fields":"ids""#)),
            (
                "child_of_used",
                reads::get_terms(
                    r#"{"taxonomy":"category","number":10,"child_of":811,"fields":"ids"}"#,
                ),
            ),
            ("child_of_leaf", cats(r#""child_of":812,"fields":"ids""#)),
            ("child_of_none", cats(r#""child_of":999,"fields":"ids""#)),
            ("child_of_neg", cats(r#""child_of":-811,"fields":"ids""#)),
            (
                "child_of_tag",
                reads::get_terms(
                    r#"{"taxonomy":"post_tag","hide_empty":false,"number":10,"child_of":821,"fields":"ids"}"#,
                ),
            ),
            ("child_of_all", cats(r#""child_of":811"#)),
            (
                "child_of_search",
                cats(r#""child_of":811,"search":"chi","fields":"ids""#),
            ),
            (
                "child_of_miss",
                cats(r#""child_of":811,"search":"zzz","fields":"ids""#),
            ),
            (
                "child_of_parent",
                cats(r#""child_of":811,"parent":0,"fields":"ids""#),
            ),
            ("children_of", reads::get_term_children(811, "category")),
            ("children_leaf", reads::get_term_children(812, "category")),
            ("children_none", reads::get_term_children(999, "category")),
            ("children_zero", reads::get_term_children(0, "category")),
            ("children_tag", reads::get_term_children(821, "post_tag")),
        ],
        // The taxonomies the manifest reads (`category` and `post_tag`),
        // and any user's capabilities, as `reference/plugins/hyscribe-test`
        // prints them.
        "taxonomies" => {
            let by = |field: &str, value: Value, taxonomy: &str| {
                reads::get_term_by(field, &value, taxonomy)
            };
            let text = |text: &str| Value::Text(text.into());
            let mut lines = vec![
                ("exists", reads::taxonomy_exists("category").map(boolean)),
                ("tag", reads::get_taxonomy("post_tag")),
                ("all", reads::get_taxonomies("{}", "names")),
                (
                    "hierarchical",
                    reads::get_taxonomies(r#"{"hierarchical":true}"#, "names"),
                ),
                (
                    "builtin",
                    reads::get_taxonomies(r#"{"_builtin":true,"object_type":["post"]}"#, "objects"),
                ),
                ("own", reads::get_taxonomy("ext_product_cat")),
                (
                    "own_exists",
                    reads::taxonomy_exists("ext_product_tag").map(boolean),
                ),
                (
                    "own_by_slug",
                    reads::get_term_by("slug", &text("child"), "ext_product_cat"),
                ),
                ("of_post", reads::get_object_taxonomies("post", "names")),
                ("of_page", reads::get_object_taxonomies("page", "names")),
                (
                    "of_product",
                    reads::get_object_taxonomies("ext_product", "names"),
                ),
            ];
            let found = [
                ("by_slug", by("slug", text("child"), "category")),
                ("by_slug_up", by("slug", text("CHILD"), "category")),
                ("by_slug_pad", by("slug", text("Child "), "category")),
                ("by_slug_none", by("slug", text(""), "category")),
                ("by_name", by("name", text("Child"), "category")),
                ("by_name_low", by("name", text("child"), "category")),
                ("by_name_up", by("name", text("ALPHA"), "post_tag")),
                ("by_name_spc", by("name", text("Nope"), "category")),
                ("by_name_kind", by("name", text("alpha"), "category")),
                ("by_name_none", by("name", text(""), "category")),
                ("by_id", by("id", Value::Int(821), "post_tag")),
                ("by_id_up", by("ID", Value::Int(821), "post_tag")),
                ("by_term_id", by("term_id", Value::Int(812), "category")),
                ("unknown", by("nope", Value::Int(812), "category")),
                ("field_case", by("Slug", text("child"), "category")),
                ("field_case_id", by("Id", Value::Int(812), "category")),
                ("other_kind", by("id", Value::Int(821), "category")),
                ("no_term", by("slug", text("nope"), "category")),
            ];
            lines.extend(found);
            lines.push((
                "included",
                reads::get_terms(
                    r#"{"taxonomy":"post_tag","hide_empty":false,"number":10,"include":[822,821],"orderby":"include"}"#,
                ),
            ));
            lines
        }
        // The post types the manifest reads, as the plugin prints them.
        "types" => {
            let names = |args: &str| reads::get_post_types(args, "names");
            let objects = |args: &str| reads::get_post_types(args, "objects");
            vec![
                ("all", names("{}")),
                ("public", names(r#"{"public":true}"#)),
                ("hierarchical", names(r#"{"hierarchical":true}"#)),
                ("builtin", names(r#"{"_builtin":true,"public":true}"#)),
                ("own", names(r#"{"_builtin":false}"#)),
                ("searchable", names(r#"{"exclude_from_search":false}"#)),
                (
                    "queryable",
                    names(r#"{"publicly_queryable":true,"_builtin":false}"#),
                ),
                ("objects", objects(r#"{"_builtin":true}"#)),
                ("own_objects", objects(r#"{"_builtin":false}"#)),
                ("post", reads::get_post_type_object("post")),
                ("page", reads::get_post_type_object("page")),
                ("attachment", reads::get_post_type_object("attachment")),
                ("product", reads::get_post_type_object("ext_product")),
                ("gadget", reads::get_post_type_object("ext_gadget")),
                ("doc", reads::get_post_type_object("ext_doc")),
                ("item", reads::get_post_type_object("ext_item")),
                ("note", reads::get_post_type_object("ext_note")),
                (
                    "none_match",
                    names(r#"{"public":false,"hierarchical":true}"#),
                ),
            ]
        }
        // What the manifest does not let it read, as nothing: no type shows.
        "types-private" => vec![
            ("nav", reads::get_post_type_object("nav_menu_item")),
            ("none", reads::get_post_type_object("nope")),
        ],
        // What the manifest does not let it read: PHP answers all of these.
        "taxonomies-private" => vec![
            ("exists", reads::taxonomy_exists("nav_menu").map(boolean)),
            ("object", reads::get_taxonomy("nav_menu")),
            (
                "by_slug",
                reads::get_term_by("slug", &Value::Text("a".into()), "nav_menu"),
            ),
            ("terms", reads::get_terms(r#"{"taxonomy":"nav_menu"}"#)),
            ("none_exists", reads::taxonomy_exists("nope").map(boolean)),
            ("none_object", reads::get_taxonomy("nope")),
            (
                "none_by_slug",
                reads::get_term_by("slug", &Value::Text("child".into()), "nope"),
            ),
        ],
        "capabilities" => {
            let can = |user, capability: &str, args: &[Value]| {
                hyscribe_sdk::users::user_can(user, capability, args).map(boolean)
            };
            let post = |id| [Value::Int(id)];
            vec![
                ("admin", can(1, "manage_options", &[])),
                ("administrator", can(1, "administrator", &[])),
                ("upper", can(1, "MANAGE_OPTIONS", &[])),
                ("author", can(801, "manage_options", &[])),
                ("writes", can(801, "edit_posts", &[])),
                ("reader", can(802, "edit_posts", &[])),
                ("reads", can(802, "read", &[])),
                ("editor", can(803, "manage_options", &[])),
                ("editor_others", can(803, "edit_others_posts", &[])),
                ("no_user", can(999, "read", &[])),
                ("user_zero", can(0, "read", &[])),
                ("own_post", can(801, "edit_post", &post(831))),
                ("others_post", can(802, "edit_post", &post(831))),
                ("admin_post", can(1, "delete_post", &post(831))),
                ("editor_edit", can(803, "edit_post", &post(831))),
                ("editor_delete", can(803, "delete_post", &post(831))),
                ("editor_publish", can(803, "publish_post", &post(831))),
                ("editor_page", can(803, "edit_page", &post(834))),
                ("author_page", can(801, "edit_page", &post(834))),
                ("author_delete", can(801, "delete_post", &post(831))),
                ("author_admins", can(801, "edit_post", &post(832))),
                ("reader_read", can(802, "read_post", &post(831))),
                ("reader_delete", can(802, "delete_post", &post(831))),
                ("no_user_post", can(999, "edit_post", &post(831))),
                ("no_post", can(1, "edit_post", &post(999))),
                ("no_post_delete", can(1, "delete_post", &post(999))),
                ("no_post_read", can(802, "read_post", &post(999))),
                ("edit_user", can(1, "edit_user", &post(801))),
                ("edit_self", can(801, "edit_user", &post(801))),
                ("edit_other", can(801, "edit_user", &post(802))),
                ("editor_user", can(803, "edit_user", &post(802))),
                ("delete_user", can(1, "delete_user", &post(802))),
                ("delete_self", can(801, "delete_user", &post(801))),
                ("promote_user", can(1, "promote_user", &post(802))),
                ("promote_author", can(801, "promote_user", &post(802))),
                ("edit_no_user", can(1, "edit_user", &post(999))),
            ]
        }
        // Posts a visitor does not see: PHP answers true to the administrator,
        // and the host answers as it does for no post at all.
        "capabilities-hidden" => {
            let can = |user, capability: &str, id| {
                hyscribe_sdk::users::user_can(user, capability, &[Value::Int(id)]).map(boolean)
            };
            vec![
                ("draft", can(1, "edit_post", 3)),
                ("private", can(1, "read_post", 833)),
                ("own_secret", can(801, "edit_post", 833)),
            ]
        }
        _ => Vec::new(),
    }
}

/// The group's content, URLs, attachments or thumbnail, as the plugin reads
/// them, its own `the_content` callbacks off.
fn lookups_of(group: &str) -> Vec<(&'static str, Read)> {
    let (kind, id) = group.rsplit_once('-').unwrap_or((group, ""));
    let id: u64 = id.parse().unwrap_or_default();
    let numbered = |list: &[(&'static str, &str)], read: fn(&str) -> Result<u64, SdkError>| {
        let each = list
            .iter()
            .map(|(name, url)| (*name, read(url).map(|id| Value::Json(id.to_string()))));
        each.collect()
    };
    match kind {
        "content" => {
            let content = post_content::the_content(id).map(|content| match content {
                Some(content) => Value::Text(String::from_utf8_lossy(&content).into_owned()),
                None => Value::Null,
            });
            vec![("content", content)]
        }
        "url" => {
            let link = reads::get_permalink(id).map(Option::unwrap_or_default);
            let found = link.and_then(|link| urls::url_to_postid(&link));
            vec![("url", found.map(|id| Value::Json(id.to_string())))]
        }
        "attachment" if group != "attachment-urls" => attachment_reads(id),
        "attachment" => numbered(&ATTACHMENT_URLS, attachments::url_to_postid),
        "thumbnail" => {
            vec![(
                "thumbnail",
                attachments::thumbnail_id(id).map(|id| Value::Json(id.to_string())),
            )]
        }
        "urls" => numbered(&URLS, urls::url_to_postid),
        "post" => {
            let field = |field| reads::get_post_field(field, id).map(Value::Text);
            let title =
                reads::the_title_attribute(id).map(|title| title.map_or(Value::Null, Value::Text));
            vec![
                ("title_attribute", title),
                ("title", field("post_title")),
                ("excerpt", field("post_excerpt")),
                ("name", field("post_name")),
                ("mime_type", field("post_mime_type")),
                ("date", field("post_date")),
                ("date_gmt", field("post_date_gmt")),
                ("modified", field("post_modified")),
                ("modified_gmt", field("post_modified_gmt")),
            ]
        }
        "balance" => BALANCED
            .iter()
            .map(|(name, html)| (*name, reads::force_balance_tags(html).map(Value::Text)))
            .collect(),
        "sidebars" => vec![("sidebars", widgets::registered_sidebars().map(Value::Json))],
        // An image of a private post, which PHP reads back and HyScribe does not.
        "hidden" => numbered(&HIDDEN_FILE, attachments::url_to_postid),
        _ => Vec::new(),
    }
}

/// The attachment URLs `attachment-urls` reads back, as the plugin names them.
const ATTACHMENT_URLS: [(&str, &str); 8] = [
    (
        "full",
        "http://127.0.0.1:8081/wp-content/uploads/2026/11/photo.jpg",
    ),
    (
        "https",
        "https://127.0.0.1:8081/wp-content/uploads/2026/11/photo.jpg",
    ),
    (
        "sized",
        "http://127.0.0.1:8081/wp-content/uploads/2026/11/photo-300x200.jpg",
    ),
    ("path", "2026/11/PHOTO.JPG"),
    ("exact", "2026/11/photo.jpg"),
    (
        "pdf",
        "http://127.0.0.1:8081/wp-content/uploads/2026/11/paper.pdf",
    ),
    (
        "elsewhere",
        "http://other.test/wp-content/uploads/2026/11/photo.jpg",
    ),
    ("empty", ""),
];

/// The HTML `balance` mends, as the plugin names it.
const BALANCED: [(&str, &str); 5] = [
    ("open", "<div><p>a<b>b"),
    ("stray", "a</p>b</div>"),
    ("nested", "<ul><li>a<li>b</ul>"),
    ("single", "<p>a<br>b<img src=\"x\">"),
    ("comment", "< !-- x --><b>1 < 2"),
];

const HIDDEN_FILE: [(&str, &str); 1] = [(
    "file",
    "http://127.0.0.1:8081/wp-content/uploads/2026/11/hidden.png",
)];

/// What attachment `id` reads as, as the plugin prints it: a size as its
/// URL, width, height and whether it stands in, `false` for none.
fn attachment_reads(id: u64) -> Vec<(&'static str, Read)> {
    let src = |size| {
        attachments::image_src(id, size).map(|found| match found {
            Some((url, width, height, intermediate)) => {
                Value::Text(format!("{url} {width} {height} {intermediate}"))
            }
            None => Value::Bool(false),
        })
    };
    let url = attachments::url(id);
    let back = url
        .clone()
        .and_then(|url| attachments::url_to_postid(&url.unwrap_or_default()));
    let large = [("class", "x y"), ("loading", "")];
    vec![
        (
            "url",
            url.map(|url| url.map_or(Value::Bool(false), Value::Text)),
        ),
        ("link", linked(reads::get_permalink(id))),
        ("back", back.map(|id| Value::Json(id.to_string()))),
        ("thumbnail", src(Size::Named("thumbnail"))),
        ("medium", src(Size::Named("medium"))),
        ("medium_large", src(Size::Named("medium_large"))),
        ("large", src(Size::Named("large"))),
        ("full", src(Size::Named("full"))),
        ("unknown", src(Size::Named("unknown"))),
        ("box", src(Size::Sides(100, 100))),
        ("wide", src(Size::Sides(600, 0))),
        (
            "metadata",
            attachments::metadata(id).map(|found| found.map_or(Value::Bool(false), Value::Json)),
        ),
        (
            "image",
            attachments::image(id, Size::Named("thumbnail"), &[]).map(Value::Text),
        ),
        (
            "image_large",
            attachments::image(id, Size::Named("large"), &large).map(Value::Text),
        ),
        (
            "image_box",
            attachments::image(id, Size::Sides(300, 300), &[]).map(Value::Text),
        ),
    ]
}

/// The URLs `urls` reads back, as the plugin names them.
const URLS: [(&str, &str); 29] = [
    ("p", "http://127.0.0.1:8081/?p=1"),
    ("page_id", "http://127.0.0.1:8081/?page_id=2"),
    ("no_post", "http://127.0.0.1:8081/?p=999"),
    (
        "attachment_id",
        "http://127.0.0.1:8081/?x=1&attachment_id=5",
    ),
    ("zero", "http://127.0.0.1:8081/?p=0"),
    ("name", "http://127.0.0.1:8081/hello-world/"),
    ("unslashed", "http://127.0.0.1:8081/hello-world"),
    ("www", "http://www.127.0.0.1:8081/hello-world/"),
    ("https", "https://127.0.0.1:8081/hello-world/#comments"),
    ("relative", "/hello-world/"),
    ("other_host", "http://other.test/hello-world/"),
    ("page", "http://127.0.0.1:8081/sample-page/"),
    ("index", "http://127.0.0.1:8081/index.php/hello-world/"),
    ("feed", "http://127.0.0.1:8081/hello-world/feed/"),
    ("paged", "http://127.0.0.1:8081/hello-world/2/"),
    ("embed", "http://127.0.0.1:8081/hello-world/embed/"),
    ("category", "http://127.0.0.1:8081/category/uncategorized/"),
    ("draft_page", "http://127.0.0.1:8081/privacy-policy/"),
    ("classic", "http://127.0.0.1:8081/classic/?replytocom=1"),
    ("private", "http://127.0.0.1:8081/hidden/"),
    ("parent", "http://127.0.0.1:8081/above-page/"),
    ("child", "http://127.0.0.1:8081/above-page/below-page/"),
    ("child_alone", "http://127.0.0.1:8081/below-page/"),
    ("missing", "http://127.0.0.1:8081/nope/"),
    ("month", "http://127.0.0.1:8081/2026/11/"),
    ("home", "http://127.0.0.1:8081/"),
    ("search", "http://127.0.0.1:8081/?s=hello"),
    ("attachment", "http://127.0.0.1:8081/classic/photo/"),
    ("hidden_image", "http://127.0.0.1:8081/hidden/hidden-image/"),
];

/// The lookups against their grants and bounds: a post of a type not
/// granted, none, one a visitor does not see, past the limit, failing.
fn lookups_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &post_content::the_content(1),
        &post_content::the_content(2),
        &post_content::the_content(3),
        &post_content::the_content(41),
        &post_content::the_content(42).map(|content| content.map(|c| c.len())),
        &post_content::the_content(44).map(|content| content.map(|c| c.len())),
        &post_content::the_content(43),
        &post_content::the_content(99),
        &urls::url_to_postid("http://x/a"),
        &urls::url_to_postid(&"x".repeat(8193)),
        &urls::url_to_postid(&"x".repeat(8192)),
        &urls::url_to_postid("http://x/fail"),
        &attachments::url_to_postid("http://x/a.jpg"),
        &attachments::url_to_postid(&"x".repeat(8193)),
        &attachments::url(1),
        &attachments::url(2),
        &attachments::url(41),
        &attachments::url(43),
        &attachments::image_src(1, Size::Named("thumbnail")),
        &attachments::image_src(2, Size::Sides(100, 100)),
        &attachments::image_src(43, Size::Named("thumbnail")),
        &raw_attachments::image_src(1, &(ValueKind::Int, 5, 0.0, String::new())),
        &raw_attachments::image_src(1, &(ValueKind::Json, 0, 0.0, "[1,2,3]".into())),
        &attachments::metadata(1),
        &attachments::metadata(2),
        &attachments::metadata(5),
        &attachments::thumbnail_id(1),
        &attachments::thumbnail_id(3),
        &attachments::thumbnail_id(99),
        &attachments::thumbnail_id(2),
        &attachments::image(1, Size::Named("large"), &[("class", "x")]),
        &raw_attachments::image(1, &(ValueKind::Text, 0, 0.0, "thumbnail".into()), ""),
        &attachments::image(1, Size::Sides(9, 9), &[("width", "5")]),
        &raw_attachments::image(1, &(ValueKind::Text, 0, 0.0, "x".into()), "{\"a\":[1]}"),
        &raw_attachments::image(1, &(ValueKind::Text, 0, 0.0, "x".into()), "[1"),
        &raw_attachments::image(1, &(ValueKind::Text, 0, 0.0, "x".into()), "\"5\""),
        &widgets::dynamic_sidebar(&Value::Text("sidebar-1".into())),
        &widgets::dynamic_sidebar(&Value::Int(2)),
        &widgets::dynamic_sidebar(&Value::Bool(true)),
        &widgets::dynamic_sidebar(&Value::Text("huge".into())),
        &widgets::dynamic_sidebar(&Value::Text("exact".into())).map(|printed| printed.len()),
        &widgets::dynamic_sidebar(&Value::Text("fail".into())),
        &widgets::registered_sidebars(),
    ])
}

/// The filters of an author's fields marked in the group `authors`.
const AUTHOR_FIELDS: [&str; 8] = [
    "get_the_author_description",
    "the_author_description",
    "get_the_author_user_registered",
    "the_author_registered",
    "the_author_user_registered",
    "get_the_author_user_login",
    "the_author_login",
    "the_author_ext_title",
];

/// An author's field marked with its filter and what it was handed, in the
/// group `authors` only.
fn author_field(args: Vec<Value>) -> Answer {
    let value = args.first().cloned().unwrap_or(Value::Null);
    if var("ext_reads") != "authors" {
        return Ok(value);
    }
    let rest = args.iter().skip(1).map(|arg| match arg {
        Value::Int(id) => id.to_string(),
        other => format!("{other:?}"),
    });
    let rest = rest.collect::<Vec<_>>().join(",");
    let hook = hooks::current().unwrap_or_default();
    appended(value, &format!("[{hook}:{rest}]"))
}

/// `template_redirect` at 1: the group `ext_reads` names, a line an answer,
/// a string as it is and anything else as JSON, as the plugin prints them.
fn reads_front(_: Vec<Value>) -> Answer {
    let group = var("ext_reads");
    if group.is_empty() {
        return Ok(Value::Null);
    }
    let mut body = String::new();
    let mut answers = reads_of(&group);
    answers.extend(lookups_of(&group));
    for (name, answer) in answers {
        let answer = match answer {
            Ok(Value::Text(text)) => text,
            Ok(Value::Json(json)) => json,
            Ok(Value::Bool(is)) => format!("{is}"),
            Ok(Value::Null) => "null".into(),
            other => format!("{other:?}"),
        };
        body.push_str(&format!("{name}={answer}\n"));
    }
    let plain = [("Content-Type", "text/plain; charset=UTF-8")];
    rewrite::respond(200, &plain, body.as_bytes()).map_err(why)?;
    Ok(Value::Null)
}

/// The links and reads against their grants: a taxonomy read or its own, a
/// taxonomy not granted or not named, the users' profiles, sign in names
/// and meta.
fn reads_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &reads::get_permalink(1),
        &reads::get_search_link("a"),
        &reads::comment_status(1),
        &reads::get_term_link(1, "category"),
        &reads::get_term(1, "ext_kind"),
        &reads::get_the_terms(1, "nav_menu"),
        &context::get("get_term", &[Value::Int(1)]),
        &context::get("get_term", &[Value::Int(1), Value::Int(2)]),
        &reads::get_terms(r#"{"taxonomy":"category"}"#),
        &reads::get_terms(r#"{"taxonomy":["category","nav_menu"]}"#),
        &reads::get_terms(r#"{"taxonomy":[]}"#),
        &reads::get_terms("{}"),
        &reads::get_author_posts_url(1),
        &reads::count_user_posts(1, &["post"]),
        &reads::get_users(r#"{"has_published_posts":true}"#),
        &reads::wp_user_query(r#"{"role":"customer","orderby":"ID","number":5}"#),
        &format::get_avatar_url(&Value::Int(1), Some(96)),
        &reads::get_the_author_meta("display_name", 1),
        &reads::get_the_author_meta("user_nicename", 1),
        &reads::get_the_author_meta("user_url", 1),
        &reads::the_author_meta("url", 1),
        &reads::get_the_author_meta("user_login", 1),
        &reads::get_the_author_meta("user_registered", 1),
        &reads::get_the_author_meta("registered", 1),
        &reads::get_the_author_meta("user_pass", 1),
        &context::get("get_the_author_meta", &[]),
        &reads::get_the_author_meta("description", 1),
        &reads::get_user_meta(1, "twitter"),
        &reads::get_the_author_meta("ext_title", 1),
        &reads::get_user_meta(1, "ext_note_a"),
        &reads::get_user_meta(1, "ext_other"),
        &reads::get_user_meta(1, "session_tokens"),
        &reads::get_the_author_meta("wp_capabilities", 1),
        &context::get("get_user_meta", &[]),
        &hyscribe_sdk::users::get_user_by_slug("a"),
        &hyscribe_sdk::users::get_user_by_login("a"),
        &hyscribe_sdk::users::get_user_by_email("a"),
        &reads::taxonomy_exists("category"),
        &reads::taxonomy_exists("nav_menu"),
        &context::get(
            "is_taxonomy_hierarchical",
            &[Value::Text("category".into())],
        ),
        &context::get(
            "is_taxonomy_hierarchical",
            &[Value::Text("nav_menu".into())],
        ),
        &reads::get_taxonomy("ext_kind"),
        &reads::get_taxonomy("nav_menu"),
        &reads::get_term_by("slug", &Value::Text("a".into()), "category"),
        &reads::get_term_by("slug", &Value::Text("a".into()), "nav_menu"),
        &context::get("get_term_by", &[]),
        &reads::get_taxonomies("{}", "names"),
        &reads::get_taxonomies("{}", "objects"),
        &reads::get_object_taxonomies("post", "names"),
        &reads::get_object_taxonomies("text", "names"),
        &hyscribe_sdk::users::user_can(1, "edit_posts", &[]),
    ])
}

/// `template_redirect` at 20, after `redirect_canonical()`: `ext_late`,
/// but for the values the callbacks at 99, 100 and 101 answer.
fn late_front(_: Vec<Value>) -> Answer {
    let late = var("ext_late");
    let later = ["99", "100", "101"].contains(&late.as_str());
    late_answer(truthy(&late) && !later, b"late")
}

/// `template_redirect` at 99: `ext_late=99`.
fn front_99(_: Vec<Value>) -> Answer {
    late_answer(var("ext_late") == "99", b"99")
}

/// `template_redirect` at 100, before core's random redirect of the same
/// priority, which `WP::main()` adds later: `ext_late=100`.
fn front_100(_: Vec<Value>) -> Answer {
    late_answer(var("ext_late") == "100", b"100")
}

/// `template_redirect` at 101, after core's random redirect: `ext_late=101`.
fn front_101(_: Vec<Value>) -> Answer {
    late_answer(var("ext_late") == "101", b"101")
}

/// Answers `body` as text when `answer`.
fn late_answer(answer: bool, body: &[u8]) -> Answer {
    if answer {
        let plain = [("Content-Type", "text/plain; charset=UTF-8")];
        rewrite::respond(200, &plain, body).map_err(why)?;
    }
    Ok(Value::Null)
}

/// What the files an extension keeps take and refuse (SDK 0.9): its folder
/// and names, a path of another folder or with a step the host does not
/// keep, what a call may read or append, and an upload that arrived.
fn kept_round(_: Vec<Value>) -> Answer {
    let big = vec![0u8; (4 << 20) + 1];
    rounds(&[
        &files::list("ext_uploads"),
        &files::list("other"),
        &files::read("ext_uploads/a.csv", 1, 2),
        &files::read("ext_uploads/a.csv", 0, 1 << 20),
        &files::read("ext_uploads/a.csv", 0, (1 << 20) + 1),
        &files::read("ext_uploads/boom", 0, 1),
        &files::read("other/a.csv", 0, 1),
        &files::read("ext_uploads/../a.csv", 0, 1),
        &files::read("ext_uploads/a..csv", 0, 1),
        &files::read("ext_uploads/.htaccess", 0, 1),
        &files::read("ext_uploads/index.html", 0, 1),
        &files::read("ext_uploads/a b", 0, 1),
        &files::read("ext_uploads/", 0, 1),
        &files::read(&format!("ext_uploads/{}", "a".repeat(129)), 0, 1),
        &files::read(&format!("ext_uploads/{}", "a".repeat(128)), 0, 1),
        &files::append("ext_uploads/a.csv", b"abc", false),
        &files::append("ext_uploads/a.csv", b"de", true),
        &files::append("ext_uploads/a.csv", &big, false),
        &files::append("ext_uploads/a.csv", &big[1..], false),
        &files::append("ext_uploads/a.csv", &big[1..], false),
        &files::append("ext_uploads/a.csv", &big[1..], false),
        &files::append("ext_uploads/a.csv", &big[1..], false),
        &files::append("ext_uploads/a.csv", b"x", false),
        &files::keep_upload("hyscribe-upload-1", "ext_uploads/in.csv"),
        &files::keep_upload("hyscribe-upload-1", "other/in.csv"),
        &files::remove("ext_uploads/a.csv"),
        &files::remove("ext_uploads/a b"),
        &files::serve("ext_uploads/a.csv", "a.csv", None, false),
    ])
}

/// What the host refuses off the front end's hooks, and once `init` is over.
fn rewrite_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &rewrite::add_rule("x$", "index.php?x=1", true),
        &rewrite::add_query_var("x"),
        &image_sizes::add("ext_wide", 1, 1, &Value::Bool(true)),
        &rewrite::respond(200, &[], b""),
        &rewrite::redirect("/x", 301, "by"),
        &rewrite::set_404(),
        &admin::wp_die("x", "", 403),
        &admin::wp_die("x", "", 99),
        &admin::enqueue_media(None),
        &auth::map_meta_cap("ext_edit", &["read"]),
        &auth::map_meta_cap("edit_posts", &["read"]),
        &auth::map_meta_cap("ext_edit", &["ext_cap"]),
        &auth::map_meta_cap("ext_edit", &["read"; 64]),
        &auth::map_meta_cap("ext_edit", &["read"; 65]),
        &auth::map_meta_cap("ext_edit", &["level_1"]),
        &files::serve("ext_downloads/a.pdf", "a.pdf", None, false),
    ])
}

/// The front end URLs the plugin it stands in for answers: its rules,
/// core's own coming first, and its query vars.
fn front_routes() -> Result<(), SdkError> {
    let rules = [
        (
            "ext-([a-z]+?)([0-9]+)?\\.xml$",
            "index.php?ext_map=$matches[1]&ext_n=$matches[2]",
            true,
        ),
        ("ext\\.css$", "index.php?ext_style=1", true),
        ("ext-late/?$", "index.php?ext_late=1", true),
        ("ext-early$", "index.php?ext_early=1", true),
        ("wp-sitemap\\.xml$", "index.php?ext_map=core", true),
        ("([^/]+)-ext$", "index.php?ext_map=$matches[1]", false),
    ];
    for (regex, query, top) in rules {
        rewrite::add_rule(regex, query, top)?;
    }
    for name in [
        "ext_map",
        "ext_n",
        "ext_style",
        "ext_late",
        "ext_early",
        "ext_reads",
        "ext_ctx",
        "ext_life",
        "ext_file",
    ] {
        rewrite::add_query_var(name)?;
    }
    if matches!(options::get("ext_endpoints"), Ok(Some(_))) {
        endpoints()?;
    }
    Ok(())
}

/// The query vars of the endpoints and tags `endpoints` adds, which
/// `template_redirect` answers with.
const ENDPOINT_VARS: [&str; 7] = [
    "ext-api",
    "ext/file/x",
    "ext-orders",
    "ext_pay",
    "ext-year",
    "ext_code",
    "ext_num",
];

/// Endpoints and rewrite tags, as WooCommerce adds its own (SDK 0.9): one
/// added again keeps its first place, a tag of core's or of a taxonomy
/// takes the new regex, and one not between `%` changes nothing.
fn endpoints() -> Result<(), SdkError> {
    use rewrite::{
        EP_ALL, EP_ATTACHMENT, EP_AUTHORS, EP_COMMENTS, EP_PAGES, EP_PERMALINK, EP_ROOT, EP_SEARCH,
        EP_YEAR,
    };
    let added = [
        ("ext-api", EP_ALL, Some("ext-api")),
        ("ext/file/x", EP_ALL, Some("ext/file/x")),
        ("ext-orders", EP_PAGES, Some("ext-orders")),
        ("ext-pay", EP_PAGES | EP_ROOT, Some("ext_pay")),
        ("ext-none", EP_ROOT | EP_PERMALINK, None),
        (
            "ext-year",
            EP_YEAR | EP_SEARCH | EP_AUTHORS | EP_COMMENTS,
            Some("ext-year"),
        ),
        ("ext-orders", EP_PAGES | EP_ATTACHMENT, Some("ext-orders")),
    ];
    for (name, places, var) in added {
        rewrite::add_endpoint(name, places, var)?;
    }
    let tags = [
        ("%ext_code%", "([a-z]{2})", "ext_code="),
        ("%ext_num%", "([0-9]+)", ""),
        ("%post_id%", "([0-9]{1,9})", "p="),
        ("%author%", "([a-z0-9-]+)", "author_name="),
        ("%ext_product_tag%", "([a-z-]+)", ""),
        ("ext_bad", ".*", ""),
    ];
    for (tag, regex, query) in tags {
        rewrite::add_tag(tag, regex, query)?;
    }
    Ok(())
}

/// A page under the menu of the tickets.
fn report_page() -> Result<(), SdkError> {
    admin::add_submenu_page(
        "edit.php?post_type=ext_ticket",
        "HyScribe Test Reports",
        "Reports",
        "edit_tickets",
        "hyscribe-test-reports",
        Cb::ReportsPage,
        None,
    )
}

/// The post types the admin screens of an extension's own types are shown
/// for, but the tickets: a page's capabilities, and a type without a screen.
fn screen_types() -> Result<(), SdkError> {
    // The tickets' meta in REST: a string, a list, an integer with a
    // default, a protected key, and one not shown.
    let shown = r#""show_in_rest":true"#;
    for (key, args) in [
        (
            "ext_priority",
            format!(r#"{{"type":"string","single":true,{shown}}}"#),
        ),
        (
            "ext_labels",
            format!(r#"{{"type":"string","single":false,{shown}}}"#),
        ),
        (
            "ext_count",
            format!(r#"{{"type":"integer","single":true,"default":3,{shown}}}"#),
        ),
        (
            "_ext_secret",
            format!(r#"{{"type":"string","single":true,{shown}}}"#),
        ),
        (
            "ext_unshown",
            r#"{"type":"string","single":true}"#.to_string(),
        ),
    ] {
        meta::register(ObjectKind::Post, "ext_ticket", key, &args)?;
    }
    content::register_post_type(
        "ext_lease",
        r#"{"labels":{"name":"Leases","singular_name":"Lease"},"public":false,"show_ui":true,"capability_type":"page","hierarchical":true,"supports":["title","page-attributes"],"menu_position":58}"#,
    )?;
    content::register_post_type("ext_closed", r#"{"public":true,"show_ui":false}"#)
}

/// A type of the classic editor: no REST items, every box core prints and
/// labels of its own.
fn record_type() -> Result<(), SdkError> {
    content::register_post_type(
        "ext_record",
        r#"{"labels":{"name":"Records","singular_name":"Record","add_new_item":"Add record","edit_item":"Edit record","view_item":"View record","attributes":"Record place","parent_item_colon":"Under:","featured_image":"Record cover","set_featured_image":"Set record cover","remove_featured_image":"Remove record cover","use_featured_image":"Use as record cover","insert_into_item":"Insert into record","uploaded_to_this_item":"Uploaded to this record"},"public":true,"hierarchical":true,"supports":["title","editor","author","thumbnail","excerpt","trackbacks","custom-fields","comments","revisions","page-attributes"],"taxonomies":["category","post_tag"]}"#,
    )
}

/// The same types with REST items: a lease whose capabilities map to no
/// others, in a hierarchy, and a type of core's categories.
fn rest_types() -> Result<(), SdkError> {
    ticket_type()?;
    content::register_post_type(
        "ext_lease",
        r#"{"labels":{"name":"Leases","singular_name":"Lease"},"public":true,"show_in_rest":true,"rest_base":"ext-leases","capability_type":"lease","hierarchical":true,"supports":["title","editor","custom-fields","page-attributes","thumbnail","post-formats"]}"#,
    )?;
    content::register_post_type(
        "ext_closed",
        r#"{"public":true,"show_ui":false,"show_in_rest":true,"supports":["title"],"taxonomies":["category"]}"#,
    )
}

/// Those types with two more taxonomies of the tickets: a hierarchical one
/// with capabilities of its own under another base, and one not in REST, and
/// the tickets' meta.
fn rest_terms() -> Result<(), SdkError> {
    rest_types()?;
    let ticket = ["ext_ticket".to_string()];
    content::register_taxonomy(
        "ext_label",
        &ticket,
        r#"{"hierarchical":true,"show_in_rest":true,"rest_base":"ext-labels","capabilities":{"edit_terms":"edit_others_posts","delete_terms":"manage_options"}}"#,
    )?;
    content::register_taxonomy("ext_hidden", &ticket, "{}")?;
    // The tickets' meta in REST: a string, a list, an integer with a
    // default, a protected key, and one not shown.
    let shown = r#""show_in_rest":true"#;
    for (key, args) in [
        (
            "ext_priority",
            format!(r#"{{"type":"string","single":true,{shown}}}"#),
        ),
        (
            "ext_labels",
            format!(r#"{{"type":"string","single":false,{shown}}}"#),
        ),
        (
            "ext_count",
            format!(r#"{{"type":"integer","single":true,"default":3,{shown}}}"#),
        ),
        (
            "_ext_secret",
            format!(r#"{{"type":"string","single":true,{shown}}}"#),
        ),
        (
            "ext_unshown",
            r#"{"type":"string","single":true}"#.to_string(),
        ),
    ] {
        meta::register(ObjectKind::Post, "ext_ticket", key, &args)?;
    }
    Ok(())
}

/// Attachments' meta in REST: a string, a list, an integer with a default and
/// a protected key.
fn media_meta() -> Result<(), SdkError> {
    let shown = r#""show_in_rest":true"#;
    let single = |of: &str| format!(r#"{{"type":{of},"single":true,{shown}}}"#);
    let list = format!(r#"{{"type":"string","single":false,{shown}}}"#);
    for (key, args) in [
        ("ext_priority", single(r#""string""#)),
        ("ext_labels", list),
        ("ext_count", single(r#""integer","default":3"#)),
        ("_ext_secret", single(r#""string""#)),
    ] {
        meta::register(ObjectKind::Post, "attachment", key, &args)?;
    }
    Ok(())
}

/// A user's meta in REST: a string key under `[users] meta`.
fn user_meta() -> Result<(), SdkError> {
    let args = r#"{"type":"string","single":true,"show_in_rest":true}"#;
    meta::register(ObjectKind::User, "", "_ext_bio", args)
}

/// Types and taxonomies registered twice, with features changed in between,
/// and the filters of what they are registered with and of their routes.
fn again_types() -> Result<(), SdkError> {
    for (hook, callback, accepted) in [
        ("register_post_type_args", Cb::TypeArgs, 2),
        ("register_ext_closed_post_type_args", Cb::ClosedArgs, 2),
        ("register_taxonomy_args", Cb::TaxonomyArgs, 3),
        ("register_ext_hidden_taxonomy_args", Cb::HiddenArgs, 3),
        ("rest_route_for_post_type_items", Cb::TypeItems, 2),
        ("rest_route_for_taxonomy_items", Cb::TaxonomyItems, 2),
    ] {
        hooks::on_filter(hook, callback, 10, accepted)?;
    }
    let ticket = ["ext_ticket".to_string()];
    let shown = r#"{"show_in_rest":true}"#;
    content::register_taxonomy("ext_ticket_kind", &ticket, shown)?;
    content::register_taxonomy("ext_label", &["ext_lease".to_string()], shown)?;
    content::register_post_type(
        "ext_ticket",
        r#"{"public":true,"show_in_rest":true,"rest_base":"ext-tickets","supports":["title","excerpt","revisions"],"taxonomies":["post_tag","ext_ticket_kind","ext_hidden"]}"#,
    )?;
    content::remove_post_type_support("ext_ticket", "excerpt")?;
    content::add_post_type_support("ext_ticket", "page-attributes")?;
    content::register_post_type(
        "ext_lease",
        r#"{"public":true,"show_in_rest":true,"taxonomies":["ext_label","ext_ticket_kind"]}"#,
    )?;
    content::register_taxonomy("ext_hidden", &ticket, "{}")?;
    content::register_post_type("ext_closed", r#"{"public":true,"supports":["title"]}"#)?;
    // Again: a type keeps its features and links, a taxonomy nothing.
    content::register_post_type(
        "ext_ticket",
        r#"{"public":true,"show_in_rest":true,"rest_base":"ext-tickets","supports":["author"],"taxonomies":["category"],"hierarchical":true}"#,
    )?;
    let none = r#"{"public":true,"show_in_rest":true,"supports":false}"#;
    content::register_post_type("ext_lease", none)?;
    content::register_taxonomy("ext_label", &ticket, shown)
}

/// `args` with `more` of its entries before the others.
fn with_entries(args: Option<&Value>, more: &str) -> Answer {
    let Some(Value::Json(args)) = args else {
        return Ok(Value::Null);
    };
    Ok(Value::Json(match args.strip_prefix('{') {
        Some(rest) => format!("{{{more},{rest}"),
        None => format!("{{{more}}}"),
    }))
}

fn type_args(args: Vec<Value>) -> Answer {
    match args.get(1) {
        Some(Value::Text(name)) if name == "ext_closed" => with_entries(
            args.first(),
            r#""show_in_rest":true,"rest_base":"ext-shut""#,
        ),
        _ => Ok(args.into_iter().next().unwrap_or(Value::Null)),
    }
}

fn closed_args(args: Vec<Value>) -> Answer {
    with_entries(
        args.first(),
        r#""description":"Shut.","taxonomies":["category"]"#,
    )
}

fn taxonomy_args(args: Vec<Value>) -> Answer {
    let (Some(Value::Text(name)), Some(Value::Json(types))) = (args.get(1), args.get(2)) else {
        return Ok(Value::Null);
    };
    let of = types.replace(['[', ']', '"'], "");
    with_entries(args.first(), &format!(r#""description":"{name} of {of}""#))
}

fn hidden_args(args: Vec<Value>) -> Answer {
    with_entries(args.first(), r#""show_in_rest":true"#)
}

/// The route of the items of the type or taxonomy the callback is handed.
fn items_of(args: Vec<Value>, routes: &[(&str, &str)]) -> Answer {
    if let Some(Value::Json(object)) = args.get(1) {
        for (name, route) in routes {
            if object.contains(&format!(r#""name":"{name}""#)) {
                return Ok(Value::Text((*route).into()));
            }
        }
    }
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

fn type_items(args: Vec<Value>) -> Answer {
    items_of(
        args,
        &[
            ("ext_closed", "/ext/v1/shut"),
            ("attachment", "/ext/v1/files"),
        ],
    )
}

fn taxonomy_items(args: Vec<Value>) -> Answer {
    items_of(args, &[("ext_label", "/ext/v1/labels"), ("category", "")])
}

/// The tickets and the taxonomy of their kinds.
fn ticket_type() -> Result<(), SdkError> {
    content::register_taxonomy(
        "ext_ticket_kind",
        &["ext_ticket".to_string()],
        r#"{"labels":{"name":"Kinds","singular_name":"Kind"},"show_in_rest":true,"show_in_menu":false,"show_admin_column":true}"#,
    )?;
    content::register_post_type(
        "ext_ticket",
        r#"{"labels":{"name":"Tickets","singular_name":"Ticket","add_new_item":"New ticket","edit_item":"Edit ticket"},"public":true,"show_in_rest":true,"rest_base":"ext-tickets","capability_type":["ticket","tickets"],"map_meta_cap":true,"supports":["title","editor","excerpt","author","custom-fields","revisions","comments"],"menu_position":57,"taxonomies":["ext_ticket_kind"]}"#,
    )
}

/// The taxonomies the term screens are shown for: labels, capabilities,
/// hierarchy and the menus they are under.
fn term_screens() -> Result<(), SdkError> {
    let products = ["ext_product".to_string(), "ext_gadget".to_string()];
    content::register_taxonomy(
        "ext_brand",
        &products,
        r#"{"labels":{"name":"Brands","singular_name":"Brand","search_items":"Search brands","add_new_item":"Add new brand","edit_item":"Edit brand","view_item":"View brand","update_item":"Update brand","not_found":"No brands here.","back_to_items":"&larr; Back to brands","name_field_description":"The brand as shoppers read it."},"capabilities":{"manage_terms":"edit_posts","edit_terms":"edit_others_posts","delete_terms":"manage_options"},"query_var":false,"rewrite":false}"#,
    )?;
    content::register_taxonomy(
        "ext_label",
        &["post".to_string()],
        r#"{"hierarchical":true,"rewrite":false}"#,
    )?;
    let product = ["ext_product".to_string()];
    content::register_taxonomy(
        "ext_private",
        &product,
        r#"{"public":false,"show_ui":true}"#,
    )?;
    content::register_taxonomy(
        "ext_hidden",
        &product,
        r#"{"show_ui":false,"rewrite":false}"#,
    )
}

/// A shop's post types and taxonomies, taxonomies first, as WooCommerce
/// registers its own.
fn shop(screens: bool) -> Result<(), SdkError> {
    let product = ["ext_product".to_string()];
    // The lists fixture omits the taxonomy submenus, as hyscribe-look.php does.
    let register = |name: &str, args: &str| {
        let args = args.replacen('{', &format!(r#"{{"show_in_menu":{screens},"#), 1);
        content::register_taxonomy(name, &product, &args)
    };
    register(
        "ext_product_cat",
        r#"{"hierarchical":true,"labels":{"name":"Product categories","singular_name":"Category"},"rewrite":{"slug":"ext-product-category","with_front":false,"hierarchical":true}}"#,
    )?;
    register(
        "ext_product_tag",
        r#"{"labels":{"name":"Product tags","singular_name":"Tag"},"rewrite":{"slug":"ext-product-tag","with_front":false}}"#,
    )?;
    for (name, args) in [
        (
            "ext_cat_plain",
            r#"{"hierarchical":true,"rewrite":{"slug":"ext-cat-plain"}}"#,
        ),
        ("ext_cat_off", r#"{"hierarchical":true,"rewrite":false}"#),
        (
            "ext_flat_path",
            r#"{"rewrite":{"slug":"ext-flat-path","hierarchical":true}}"#,
        ),
    ] {
        register(name, args)?;
    }
    content::register_post_type(
        "ext_product",
        r#"{"public":true,"labels":{"name":"Products","singular_name":"Product"},"has_archive":"ext-shop","rewrite":{"slug":"ext-product","with_front":false,"feeds":true},"supports":["title","editor","excerpt","thumbnail","comments"]}"#,
    )?;
    content::register_post_type("ext_gadget", r#"{"public":true,"has_archive":true}"#)?;
    content::register_post_type(
        "ext_doc",
        r#"{"public":true,"hierarchical":true,"rewrite":{"slug":"ext-docs"}}"#,
    )?;
    // A store's coupons: a screen of their own and nothing public.
    if lists_on() {
        content::register_post_type(
            "ext_coupon",
            r#"{"labels":{"name":"Coupons","singular_name":"Coupon","add_new_item":"Add coupon","edit_item":"Edit coupon","search_items":"Search coupons","not_found":"No coupons found","not_found_in_trash":"No coupons found in trash","filter_items_list":"Filter coupons","items_list_navigation":"Coupons navigation","items_list":"Coupons list"},"public":false,"show_ui":true,"menu_position":56,"supports":["title"]}"#,
        )?;
    }
    Ok(())
}

/// The widget and the page template the plugin it stands in for adds.
fn widget_and_template() -> Result<(), SdkError> {
    widgets::register(
        "ext_widget",
        "Ext Widget",
        "widget_ext",
        "A widget of the test extension",
        Cb::WidgetRender,
    )?;
    widgets::register_form("ext_widget", Cb::WidgetForm, Cb::WidgetUpdate)?;
    plugin_templates::add("templates/ext-archive.php", Cb::PageTemplate)
}

/// What `init` fails with when the option `ext_probe` names `widgets` or
/// `templates`: the answers of registrations the host refuses or bounds,
/// which a test reads from the report of the load.
fn probe(mode: &str) -> String {
    let register = |base: &str, name: &str| {
        let answer = widgets::register(base, name, "c", "d", Cb::WidgetRender);
        format!("{answer:?}")
    };
    let add = |file: &str| format!("{:?}", plugin_templates::add(file, Cb::PageTemplate));
    let mut steps = Vec::new();
    match mode {
        "widgets" => {
            steps.push(register("Bad", "n"));
            steps.push(register("", "n"));
            steps.push(register(&"a".repeat(65), "n"));
            steps.push(register("ext_widget", "n"));
            steps.push(register("ext_w1", &"x".repeat(1001)));
            steps.push(register("ext_w1", &"x".repeat(1000)));
            steps.push(register("ext_other", "n"));
            for n in 2..=15 {
                steps.push(register(&format!("ext_w{n}"), "n"));
            }
            steps.push(register("ext_w16", "n"));
            for base in ["ext_other", "ext_w16", "ext_widget"] {
                let answer = widgets::register_form(base, Cb::WidgetForm, Cb::WidgetUpdate);
                steps.push(format!("{answer:?}"));
            }
        }
        _ => {
            steps.push(add("../x.php"));
            steps.push(add("x.html"));
            steps.push(add("templates/ext-archive.php"));
            steps.push(add("templates/other.php"));
            for n in 0..127 {
                steps.push(add(&format!("templates/t{n}.php")));
            }
            steps.push(add("templates/t127.php"));
        }
    }
    // Each run of successes as one step, `Ok(())x14`.
    let mut out: Vec<String> = Vec::new();
    let mut run = 0;
    for step in steps {
        if step == "Ok(())" {
            run += 1;
            continue;
        }
        if run > 0 {
            out.push(format!("Ok(())x{run}"));
            run = 0;
        }
        out.push(step);
    }
    if run > 0 {
        out.push(format!("Ok(())x{run}"));
    }
    out.join(" ")
}

/// `WP_Widget::widget( $args, $instance )`: the widget's wrappers and its
/// instance as JSON, between marks.
fn widget_render(args: Vec<Value>) -> Answer {
    let json = |value: Option<&Value>| match value {
        Some(Value::Json(json)) => json.clone(),
        _ => "null".into(),
    };
    let [wrappers, instance] = [0, 1].map(|n| json(args.get(n)));
    text(format!("<b class=\"ext-widget\">{wrappers}|{instance}</b>"))
}

/// `WP_Widget::form( $instance )`: a title field.
fn widget_form(args: Vec<Value>) -> Answer {
    let number = first(&args);
    let title = json_field(&json_of(args.get(1)), "title").unwrap_or_default();
    let id = widgets::field_id("ext_widget", &number, "title");
    let name = widgets::field_name("ext_widget", &number, "title");
    let title = format::esc_attr(&title);
    text(format!(
        "<p><label for=\"{id}\">Title:</label> <input class=\"widefat\" id=\"{id}\" name=\"{name}\" type=\"text\" value=\"{title}\"></p>"
    ))
}

/// `WP_Widget::update( $new_instance, $old_instance )`: the title as text
/// and the one before, `refuse` keeping the instance as it was.
fn widget_update(args: Vec<Value>) -> Answer {
    let [new, old] = [0, 1].map(|n| json_field(&json_of(args.get(n)), "title").unwrap_or_default());
    if new == "refuse" {
        return Ok(Value::Bool(false));
    }
    let title = format::wp_strip_all_tags(&new, false).map_err(|err| format!("{err:?}"))?;
    let [title, was] = [title, old].map(|text| json::string(&text));
    Ok(Value::Json(json::object(&[
        ("title", &title),
        ("was", &was),
    ])))
}

/// A template of the package: the theme's header and footer around a mark
/// naming the file, or what the call answered where the grant is refused.
fn page_template(args: Vec<Value>) -> Answer {
    let file = first(&args);
    // The option `ext_part` names the theme's part, `header-{name}.php`,
    // and then the page shows what each part weighs.
    let named = match options::get("ext_part") {
        Ok(Some(Value::Text(name))) => Some(name),
        _ => None,
    };
    if named.as_deref() == Some("refuse") {
        return Err(REFUSED.into());
    }
    let part = |kind| match plugin_templates::theme_part(kind, named.as_deref()) {
        Ok(printed) if named.is_some() => format!("[{}]", printed.len()),
        Ok(printed) => String::from_utf8_lossy(&printed).into_owned(),
        Err(e) => format!("{e:?}"),
    };
    let head = part(plugin_templates::ThemePartKind::Header);
    let main = match options::get("ext_loop") {
        Ok(Some(_)) => looped()?,
        _ => file,
    };
    let foot = part(plugin_templates::ThemePartKind::Footer);
    text(format!(
        "{head}<main class=\"ext-template\">{main}</main>{foot}"
    ))
}

/// What a context call answers, as a template echoes it.
fn echoed(name: &str, args: &[Value]) -> Result<String, String> {
    Ok(match context::get(name, args).map_err(why)? {
        Value::Text(text) => text,
        Value::Int(number) => number.to_string(),
        _ => String::new(),
    })
}

/// The main query's loop twice, its paging and each post's comments and
/// form, as `reference/plugins/hyscribe-test/templates/ext-archive.php`.
fn looped() -> Result<String, String> {
    let mut out = String::new();
    let run = |out: &mut String| -> Result<(), String> {
        while context::get("have_posts", &[]).map_err(why)? == Value::Bool(true) {
            context::get("the_post", &[]).map_err(why)?;
            *out += &format!("<i>{}</i>", echoed("get_the_ID", &[])?);
            if context::is("post_password_required", &[]).map_err(why)? {
                *out += &echoed("get_the_password_form", &[])?;
            } else if context::is_singular(&[]).map_err(why)? {
                *out += &comments()?;
            }
        }
        Ok(())
    };
    run(&mut out)?;
    context::get("rewind_posts", &[]).map_err(why)?;
    run(&mut out)?;
    context::get("wp_reset_postdata", &[]).map_err(why)?;
    let [id, pages, found] = ["get_the_ID", "max_num_pages", "found_posts"].map(|n| echoed(n, &[]));
    out += &format!("<u>{}|{}|{}</u>", id?, pages?, found?);
    out += &echoed("paginate_links", &[Value::Json(r#"{"total":3}"#.into())])?;
    out += &echoed("get_pagenum_link", &[Value::Int(2)])?;
    out += &echoed("wptexturize", &["\"Quoted\" -- text".into()])?;
    out += &echoed("make_clickable", &[" http://example.test/a".into()])?;
    Ok(out)
}

/// The global post's comments and their form, as `ext-comments.php`.
fn comments() -> Result<String, String> {
    context::get("comments_template", &[]).map_err(why)?;
    let mut out = String::new();
    let list = echoed(
        "wp_list_comments",
        &[Value::Json(r#"{"style":"ol"}"#.into())],
    )?;
    if !list.is_empty() {
        let pages = echoed("paginate_comments_links", &[])?;
        out += &format!("<ol>{list}</ol>{pages}");
    }
    let form = [Value::Json(r#"{"title_reply":"Say it"}"#.into())];
    out += &echoed("comment_form", &form)?;
    Ok(out)
}

/// The theme's parts as an extension that is not in a page asks for them.
fn part_round(_: Vec<Value>) -> Answer {
    use plugin_templates::{
        ThemePartKind::{Footer, Header},
        get_sidebar, theme_part,
    };
    rounds(&[
        &theme_part(Header, None),
        &theme_part(Header, Some("bytes")),
        &theme_part(Footer, Some("x")),
        &theme_part(Header, Some("fail")),
        &theme_part(Header, Some(&"x".repeat(255))),
        &theme_part(Footer, Some(&"x".repeat(256))),
        &get_sidebar(None),
        &get_sidebar(Some("fail")),
        &get_sidebar(Some(&"x".repeat(256))),
        &context::get("comment_form", &[]),
        &context::get("have_posts", &[]),
    ])
}

/// `template_include`: the file named by the option `ext_template`, as the
/// template of every request; the pick when it is not set.
fn template_include(args: Vec<Value>) -> Answer {
    match options::get("ext_template").map_err(why)? {
        Some(Value::Text(name)) if !name.is_empty() => Ok(Value::Text(name)),
        _ => Ok(args.into_iter().next().unwrap_or(Value::Null)),
    }
}

/// The block templates the plugin it stands in for registers while
/// `ext_templates` is set: a product, its catalog and its categories, a
/// cart page, a custom template and one of a slug the theme has.
fn block_template_list() -> Result<(), SdkError> {
    use hyscribe_sdk::block_templates::{self, TemplateArgs};
    macro_rules! file {
        ($slug:literal) => {
            include_bytes!(concat!(
                "../../../../reference/plugins/hyscribe-test/templates/",
                $slug,
                ".html"
            ))
        };
    }
    let templates: [(&str, &str, &str, &[&str], &[u8]); 6] = [
        (
            "single-ext_product",
            "Single Product",
            "Displays a single product.",
            &[],
            file!("single-ext_product"),
        ),
        (
            "archive-ext_product",
            "Product Catalog",
            "Displays the products.",
            &[],
            file!("archive-ext_product"),
        ),
        (
            "taxonomy-ext_product_cat",
            "Products by Category",
            "Displays the products of a category.",
            &[],
            file!("taxonomy-ext_product_cat"),
        ),
        (
            "page-ext-cart",
            "Page: Cart",
            "The cart.",
            &["page"],
            file!("page-ext-cart"),
        ),
        (
            "404",
            "Shop 404",
            "Not shown: the theme has its own.",
            &[],
            file!("404"),
        ),
        (
            "ext-landing",
            "Landing",
            "A landing page.",
            &["page", "ext_product"],
            file!("ext-landing"),
        ),
    ];
    for (slug, title, description, post_types, content) in templates {
        let args = TemplateArgs {
            title: Some(title.into()),
            description: Some(description.into()),
            content: content.to_vec(),
            post_types: post_types.iter().map(|name| (*name).into()).collect(),
        };
        block_templates::register(&format!("hyscribe-test//{slug}"), &args)?;
    }
    Ok(())
}

/// The template parts the plugin it stands in for registers while
/// `ext_parts` is set: a header, a mini cart, a footer note, one part that
/// holds another, one that holds itself and one the site also saves.
fn block_template_part_list() -> Result<(), SdkError> {
    use hyscribe_sdk::block_templates::{self, PartArgs};
    macro_rules! file {
        ($slug:literal) => {
            include_bytes!(concat!(
                "../../../../reference/plugins/hyscribe-test/parts/",
                $slug,
                ".html"
            ))
        };
    }
    let parts: [(&str, &str, &str, &str, &[u8]); 6] = [
        (
            "checkout-header",
            "Checkout Header",
            "The checkout page's header.",
            "header",
            file!("checkout-header"),
        ),
        (
            "mini-cart",
            "Mini Cart",
            "The cart in the header.",
            "uncategorized",
            file!("mini-cart"),
        ),
        (
            "footer-note",
            "Footer Note",
            "A note in the footer.",
            "footer",
            file!("footer-note"),
        ),
        (
            "nested-part",
            "Nested Part",
            "A part that holds another.",
            "uncategorized",
            file!("nested-part"),
        ),
        (
            "loop-part",
            "Loop Part",
            "A part that holds itself.",
            "uncategorized",
            file!("loop-part"),
        ),
        (
            "site-part",
            "Site Part",
            "A part the site saves its own of.",
            "uncategorized",
            file!("site-part"),
        ),
    ];
    for (slug, title, description, area, content) in parts {
        let args = PartArgs {
            title: Some(title.into()),
            description: Some(description.into()),
            area: Some(area.into()),
            content: content.to_vec(),
        };
        block_templates::register_part(&format!("hyscribe-test//{slug}"), &args)?;
    }
    Ok(())
}

/// The image sizes the plugin it stands in for adds: a width with any
/// height, a square crop and one cropped from a corner.
fn image_size_list() -> Result<(), SdkError> {
    let corner = Value::Json(r#"["left","top"]"#.into());
    image_sizes::add("ext_wide", 600, 0, &Value::Bool(false))?;
    image_sizes::add("ext_crop", 200, 200, &Value::Bool(true))?;
    image_sizes::add("ext_corner", 100, 100, &corner)
}

/// Its callbacks on `parse_request` and `template_redirect`, which a
/// manifest without those hooks leaves out.
fn front_hooks() -> Result<(), SdkError> {
    hooks::on_action("parse_request", Cb::ParseRequest, 10, 1)?;
    hooks::on_action("parse_request", Cb::Parsed, 20, 0)?;
    hooks::on_action("template_redirect", Cb::Front, 1, 0)?;
    hooks::on_action("template_redirect", Cb::LateFront, 20, 0)?;
    hooks::on_action("template_redirect", Cb::Front99, 99, 0)?;
    hooks::on_action("template_redirect", Cb::Front100, 100, 0)?;
    hooks::on_action("template_redirect", Cb::Front101, 101, 0)?;
    hooks::on_action("template_redirect", Cb::ReadsFront, 1, 0)?;
    for hook in AUTHOR_FIELDS {
        hooks::on_filter(hook, Cb::AuthorField, 10, 3)?;
    }
    hooks::on_action("wp_loaded", Cb::LifeLoaded, 10, 0)?;
    hooks::on_action("wp", Cb::LifeWp, 10, 0)?;
    hooks::on_action("rest_api_init", Cb::LifeRest, 10, 0)?;
    hooks::on_action("shutdown", Cb::LifeShutdown, 10, 0)?;
    hooks::on_action("shutdown", Cb::LifeShutdown0, 0, 0)
}

/// `wp_loaded`, `rest_api_init`, `wp` and `shutdown` while the query var `ext_life` is set
/// (`$_GET` in PHP): the hooks fired so far are counted into the option
/// `ext_life`, a line for each hook it hears; `loaded` or `wp` as its value
/// ends the request there with a redirect, `answers` logs what an
/// answer by body or redirect gets instead, and `staff` and `page` what a
/// change of a customer's account and a new page do.
fn life(hook: &str) -> Answer {
    let Some(mode) = rewrite::query_var("ext_life").filter(|mode| !mode.is_empty()) else {
        return Ok(Value::Null);
    };
    if let Some(sending) = mode.strip_prefix("send-") {
        return life_send(hook.trim_start_matches("wp_"), sending);
    }
    let before = match options::get("ext_life").map_err(why)? {
        Some(Value::Text(before)) => before,
        _ => String::new(),
    };
    // What each hook lets it answer with, shown as the host answers.
    if mode == "answers" {
        let body = format!("{:?}", rewrite::respond(200, &[], b""));
        let moved = format!(
            "{:?}",
            rewrite::redirect("/ext-life-moved", 302, "HyScribe Test")
        );
        let line = format!("{before}{hook} {body} {moved}\n");
        options::set("ext_life", &Value::Text(line), Some(false)).map_err(why)?;
        return Ok(Value::Null);
    }
    // What a hook that runs before any check gets.
    if ["staff", "page"].contains(&mode.as_str()) {
        if hook == "shutdown" {
            return Ok(Value::Null);
        }
        let answer = match mode.as_str() {
            "page" => posts::insert(r#"{"post_type":"page","post_title":"Early"}"#).map_or_else(
                |why| match why {
                    SdkError::Denied(_) => "denied".into(),
                    other => format!("{other:?}"),
                },
                |_| "done".into(),
            ),
            _ => staff_moves(8606, "early@shop.test")?,
        };
        let line = Value::Text(format!("{before}{hook} {answer}\n"));
        options::set("ext_life", &line, Some(false)).map_err(why)?;
        return Ok(Value::Null);
    }
    let names = [
        "init",
        "wp_loaded",
        "rest_api_init",
        "parse_request",
        "send_headers",
        "wp",
        "template_redirect",
        "shutdown",
    ];
    let seen: Vec<String> = names
        .iter()
        .map(|name| hooks::did_action(name).to_string())
        .collect();
    let line = format!("{before}{hook} {}\n", seen.join(","));
    options::set("ext_life", &Value::Text(line), Some(false)).map_err(why)?;
    if mode == "loaded" && hook == "wp_loaded" || mode == "wp" && hook == "wp" {
        rewrite::redirect("/ext-life-moved", 302, "HyScribe Test").map_err(why)?;
    }
    Ok(Value::Null)
}

/// What `send-<hook>[-<part>...]` of `ext_life` sends from `hook`
/// (`loaded`, `wp`, `shutdown` or `shutdown0`, the last `shutdown` at
/// priority 0, where it is its name): the parts `cookie`, `nocache`
/// (`nocache_headers()`) and `header`, all three when none is named, then
/// `public` (a `Cache-Control` that opens the answer to every cache) and
/// `core` (cookies of WordPress's own names) where asked, and `redirect`
/// ends the request there. Nothing is logged, so what PHP sends is all that
/// is compared, and a call that answers an error is left alone, as a plugin
/// leaves what `setcookie()` returns.
fn life_send(hook: &str, sending: &str) -> Answer {
    let mut flags = sending.split('-');
    if flags.next() != Some(hook) {
        return Ok(Value::Null);
    }
    let flags: Vec<&str> = flags.collect();
    let parts = ["cookie", "nocache", "header"];
    let all = !flags.iter().any(|flag| parts.contains(flag));
    let sends = |part: &str| all || flags.contains(&part);
    if sends("cookie") {
        let _ = headers::set_cookie("ext_pref", hook.as_bytes(), 0);
    }
    if sends("nocache") {
        let _ = headers::nocache_headers();
    }
    if sends("header") {
        let _ = headers::header("X-Ext-Sent", hook);
    }
    if flags.contains(&"public") {
        let _ = headers::header("Cache-Control", "public, max-age=600");
    }
    if flags.contains(&"core") {
        for name in ["wordpress_x", "wp-settings-1", "comment_author_x"] {
            let _ = headers::set_cookie(name, b"1", 0);
        }
    }
    if flags.contains(&"redirect") {
        let _ = rewrite::redirect("/ext-life-moved", 302, "HyScribe Test");
    }
    Ok(Value::Null)
}

fn life_loaded(_: Vec<Value>) -> Answer {
    life("wp_loaded")
}

fn life_wp(_: Vec<Value>) -> Answer {
    life("wp")
}

fn life_rest(_: Vec<Value>) -> Answer {
    life("rest_api_init")
}

/// `shutdown` at priority 0, as WooCommerce sends its cart cookies from it:
/// only the `send-` modes act here, the log is the other callback's.
fn life_shutdown0(_: Vec<Value>) -> Answer {
    match rewrite::query_var("ext_life")
        .as_deref()
        .and_then(|mode| mode.strip_prefix("send-"))
    {
        Some(sending) => life_send("shutdown0", sending),
        None => Ok(Value::Null),
    }
}

fn life_shutdown(_: Vec<Value>) -> Answer {
    life("shutdown")
}

/// Random values and the clock, as their shapes: a password's characters
/// past the letters and digits, a draw's range, a UUID's version and variant.
fn random_round(_: Vec<Value>) -> Answer {
    let password = |special, extra| {
        random::wp_generate_password(200, special, extra).map(|password| {
            let mut odd: Vec<char> = password
                .chars()
                .filter(|c| !c.is_ascii_alphanumeric())
                .collect();
            odd.sort_unstable();
            odd.dedup();
            (password.len(), odd.into_iter().collect::<String>())
        })
    };
    let drawn = (0..200)
        .map(|_| random::wp_rand(-3, 2))
        .collect::<Result<Vec<_>, _>>();
    let range = drawn.map(|drawn| (drawn.iter().min().copied(), drawn.iter().max().copied()));
    let uuid = random::wp_generate_uuid4().map(|uuid| {
        let variant = uuid.get(19..20).is_some_and(|v| "89ab".contains(v));
        (uuid.len(), uuid.get(14..15).map(String::from), variant)
    });
    let (seconds, micros) = random::microtime();
    let (first, second) = (random::hrtime(), random::hrtime());
    rounds(&[
        &random::random_bytes(32).map(|bytes| bytes.len()),
        &random::random_bytes(65_537),
        &password(false, false),
        &password(true, false).map(|(n, odd)| (n, odd.chars().all(|c| "!@#$%^&*()".contains(c)))),
        &password(true, true).map(|(n, odd)| (n, odd.len() > 10)),
        &random::wp_generate_password(65_537, true, true),
        &range,
        &random::wp_rand(4, 4),
        &uuid,
        &(seconds > 1_765_000_000, micros < 1_000_000),
        &(second >= first, first % 1000),
    ])
}

/// A placeholder image copied from the package with its attachment, and
/// two folders kept from the web, as WooCommerce's installer makes them.
fn place_uploads() -> Result<(), SdkError> {
    let id = place_placeholder()?;
    let placed = if id > 0 { "placed" } else { "failed" };
    options::set("ext_locale", &Value::Text(placed.into()), None)?;
    uploads::generate_attachment_metadata(id, PLACEHOLDER)?;
    uploads::protect_folder("ext_uploads", "deny from all")?;
    uploads::protect_folder("ext-logs", "Options -Indexes")
}

const PLACEHOLDER: &str = "ext-placeholder.png";

/// The placeholder image copied from the package and its attachment: its ID.
fn place_placeholder() -> Result<u64, SdkError> {
    uploads::copy_file("assets/placeholder.png", PLACEHOLDER)?;
    let url = match urls::wp_upload_dir(None)? {
        Value::Json(json) => json
            .split("\"url\":\"")
            .nth(1)
            .unwrap_or_default()
            .split('"')
            .next()
            .unwrap_or_default()
            .replace("\\/", "/"),
        _ => String::new(),
    };
    let attachment = json::object(&[
        ("guid", &json::string(&format!("{url}/{PLACEHOLDER}"))),
        ("post_mime_type", &json::string("image/png")),
        ("post_title", &json::string("ext-placeholder")),
        ("post_content", &json::string("")),
        ("post_status", &json::string("inherit")),
    ]);
    uploads::insert_attachment(&attachment, PLACEHOLDER)
}

/// The image editor's calls the activation makes, on the placeholder's
/// attachment (`png`) and on a sideways photo of its own (`jpg`).
const EDITS: [(&str, &str); 14] = [
    ("png", "resize 300 200 0"),
    ("png", "resize 300 200 1"),
    ("png", "resize 300 0 left,top"),
    ("png", "resize 2000 2000 0"),
    ("png", "resize 2000 300 1"),
    ("png", "crop 100 50 400 300 200 0"),
    ("png", "crop 1000 700 400 300 0 0"),
    ("png", "crop 1200 0 50 50 0 0"),
    ("png", "rotate 90;flip 1 0;resize 100 100 0"),
    ("png", "rotate 30"),
    ("png", "quality 101"),
    ("jpg", "rotate 0"),
    ("jpg", "exif;resize 100 100 1"),
    ("jpg", "crop 0 0 100 50 0 0;quality 0"),
];

/// `steps` as [`EDITS`] writes them, made on `editor`.
fn edit(editor: &mut images::Editor, steps: &str) {
    for step in steps.split(';') {
        let mut words = step.split(' ');
        let name = words.next().unwrap_or_default();
        let words: Vec<&str> = words.collect();
        let int = |at: usize| {
            words
                .get(at)
                .and_then(|word| word.parse::<i32>().ok())
                .unwrap_or_default()
        };
        let side = |at| int(at).unsigned_abs();
        match name {
            "resize" => {
                let crop = match words.get(2).and_then(|crop| crop.split_once(',')) {
                    Some((x, y)) => {
                        Value::Json(format!("[{},{}]", json::string(x), json::string(y)))
                    }
                    None => Value::Bool(int(2) == 1),
                };
                editor.resize(side(0), side(1), &crop);
            }
            "crop" => {
                editor.crop((int(0), int(1)), (int(2), int(3)), (side(4), side(5)));
            }
            "rotate" => {
                editor.rotate(int(0).into());
            }
            "flip" => {
                editor.flip(int(0) == 1, int(1) == 1);
            }
            "quality" => {
                editor.set_quality(int(0));
            }
            _ => {
                editor.maybe_exif_rotate();
            }
        }
    }
}

/// Each of [`EDITS`] saved in a folder of its own, what each answered kept
/// in `ext_locale`, then two saved as attachments.
fn edit_images() -> Result<(), SdkError> {
    let id = place_placeholder()?;
    uploads::protect_folder("ext_uploads", "deny from all")?;
    uploads::copy_file("assets/side.jpg", "ext_uploads/side.jpg")?;
    let open = |kind: &str| match kind {
        "png" => images::Editor::of_attachment(id),
        _ => images::Editor::of_file("ext_uploads/side.jpg"),
    };
    let mut kept = String::new();
    for (at, (kind, steps)) in EDITS.iter().enumerate() {
        let mut editor = open(kind);
        edit(&mut editor, steps);
        let answer = match editor.save(&format!("ext_uploads/edit-{at}.{kind}"))? {
            // Its folder is the site's own and its size the encoder's.
            Ok(saved) => {
                let from = saved.find("\"file\"").unwrap_or_default();
                let to = saved.find(",\"filesize\"").unwrap_or(saved.len());
                saved.get(from..to).unwrap_or_default().to_string()
            }
            Err(code) => code,
        };
        kept.push_str(&format!("{steps}: {answer}\n"));
    }
    options::set("ext_locale", &Value::Text(kept), None)?;
    let mut editor = open("png");
    edit(&mut editor, "resize 400 300 1;rotate 90;quality 70");
    let titled = json::object(&[
        ("post_title", &json::string("Edited")),
        ("post_excerpt", &json::string("A caption")),
    ]);
    let made = editor.save_attachment(&titled, None)?;
    let mut editor = open("jpg");
    edit(&mut editor, "crop 0 0 200 100 0 0");
    let second = editor.save_attachment("{}", Some("ext side.jpg"))?;
    made.and(second).map(drop).map_err(SdkError::Failed)
}

/// The constants the manifest names, set and not, and one it does not name.
fn constants_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &constants::get("WC_REMOVE_ALL_DATA"),
        &constants::get("EXT_LIMIT"),
        &constants::get("EXT_UNSET"),
        &constants::get("AUTH_KEY"),
    ])
}

fn rounds(steps: &[&dyn Debug]) -> Answer {
    let all: Vec<String> = steps.iter().map(|step| format!("{step:?}")).collect();
    text(all.join(" "))
}

/// The top level admin page: its own markup and a nonce field with the
/// referer's (SDK 0.8).
fn top_page(_: Vec<Value>) -> Answer {
    let field =
        hyscribe_sdk::wp::wp_nonce_field("hyscribe_test-options", "_wpnonce", true).map_err(why)?;
    let forms = match switched().as_deref() {
        Some("forms") => forms_page().map_err(why)?,
        Some("locale") => locale_mark()?,
        _ => String::new(),
    };
    text(format!(
        "<div class=\"wrap\"><h1>HyScribe Test</h1><p id=\"ext-top\">ext-top</p>{field}{forms}</div>"
    ))
}

/// `determine_locale()`, as the PHP plugin prints it.
fn locale_mark() -> Result<String, String> {
    let locale = context::determine_locale().map_err(why)?;
    let locale = format::esc_html(&locale);
    Ok(format!("<i class=\"ext-locale\">{locale}</i>"))
}

fn locale(_: Vec<Value>) -> Answer {
    text(locale_mark()?)
}

/// An error while `ext_hooks` is `page-fails`, of the route `context` too,
/// where the host's tests alone ask it.
fn failing() -> Result<(), String> {
    match switched().as_deref() {
        Some("page-fails") => Err("The page failed.".into()),
        _ => Ok(()),
    }
}

/// Its submenu page.
fn sub_page(_: Vec<Value>) -> Answer {
    failing()?;
    if switched().as_deref() == Some("addon") {
        let screen = admin::get_current_screen().ok_or("no screen")?;
        let id = format::esc_html(&screen.id);
        let errors = admin::settings_errors("");
        let notices = String::from_utf8_lossy(&errors);
        return text(format!("<p>Child {id}</p>{notices}"));
    }
    text(
        "<div class=\"wrap\"><h1>HyScribe Test Tools</h1><p id=\"ext-sub\">ext-sub</p></div>"
            .into(),
    )
}

/// The settings page under Settings: a form of the settings API, as the
/// PHP plugin prints it.
fn settings_page(_: Vec<Value>) -> Answer {
    failing()?;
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
    if switched().as_deref() == Some("page-silent") {
        return Ok(Value::Null);
    }
    let refused = admin::settings_fields("ext_other").is_err();
    text(format!(
        "<div class=\"wrap\"><h1>HyScribe Test Admin</h1><p id=\"ext-admin\">{refused}</p></div>"
    ))
}

/// The page under the tickets' menu.
fn reports_page(_: Vec<Value>) -> Answer {
    text("<div class=\"wrap\"><h1>HyScribe Test Reports</h1><p id=\"ext-reports\">ext-reports</p></div>".into())
}

/// `ext_title`'s sanitize callback: letters, digits and spaces only.
fn sanitize(args: Vec<Value>) -> Answer {
    let given = first(&args);
    let kept = given
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ');
    text(kept.collect())
}

/// Every registration, after `init`: each refused.
fn late(_: Vec<Value>) -> Answer {
    rounds(&[
        &hooks::on_filter("the_content", Cb::Content, 10, 1),
        &content::register_post_type("ext_item", "{}"),
        &content::register_taxonomy("ext_kind", &["ext_item".into()], "{}"),
        &content::add_post_type_support("ext_item", "excerpt"),
        &content::remove_post_type_support("ext_item", "title"),
        &meta::register(ObjectKind::Post, "ext_item", "_ext", "{}"),
        &rest::route("ext/v1", "/late", &["GET"], Cb::Route, Cb::Permission, "{}"),
        &shortcodes::register("ext", Cb::Shortcode),
        &blocks::register("blocks/late", None),
        &admin::add_menu_page("T", "T", "read", "ext-late", Cb::TopPage, "", None),
        &admin::register_setting("hyscribe_test", "ext_title", "{}", None),
        &admin::add_settings_section("x", "X", None, "ext"),
        &admin::add_settings_field("x", "X", Cb::Field, "ext", "x", "{}"),
        &widgets::register("ext_widget", "W", "c", "d", Cb::WidgetRender),
        &widgets::register_form("ext_widget", Cb::WidgetForm, Cb::WidgetUpdate),
        &plugin_templates::add("templates/ext-archive.php", Cb::PageTemplate),
        &hyscribe_sdk::block_templates::unregister("hyscribe-test//ext-landing"),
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
        &options::get("admin_email"),
        &site_info::get_bloginfo("admin_email"),
        &site_info::get_bloginfo("name"),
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
        &options::get("blogname"),
        &options::get("start_of_week"),
        &options::get("show_avatars"),
        &options::get("disallowed_keys"),
        &options::get("users_can_register"),
        &options::set("users_can_register", &Value::Int(1), None),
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
        &meta::get(post, 1, "_thumbnail_id"),
        &meta::add(post, 1, "_thumbnail_id", &"a".into(), false),
        &meta::update(post, 1, "_thumbnail_id", &"a".into(), None),
        &meta::delete(post, 1, "_thumbnail_id", None),
        &meta::get(ObjectKind::User, 1, "_ext_capabilities"),
        &meta::update(ObjectKind::User, 1, "_ext_user_level", &"a".into(), None),
        &meta::update(ObjectKind::User, 1, "nickname", &"a".into(), None),
        &meta::update(ObjectKind::User, 1, "wp_user_level", &"a".into(), None),
        &meta::get(post, 1, "_ext_capabilities"),
        &meta::update(ObjectKind::User, 1, "_ext_title", &"u".into(), None),
        &meta::get(ObjectKind::User, 1, "_ext_title"),
        &meta::update(ObjectKind::User, 2, "_ext_title", &"u".into(), None),
        &meta::get(ObjectKind::User, 2, "_ext_title"),
        &meta::get(ObjectKind::User, 3, "_ext_title"),
        &meta::update(post, 2, "_ext_title", &"p".into(), None),
        &meta::get(post, 2, "_ext_title"),
        &meta::get(ObjectKind::User, 1, "ext_title"),
        &meta::get(ObjectKind::User, 1, "facebook"),
        &meta::get(post, 1, "ext_title"),
        &meta::update(ObjectKind::User, 1, "ext_title", &"u".into(), None),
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

/// `wp_insert_post_data`: an `ext_item`'s excerpt set, as the PHP plugin
/// sets it; the row crosses as JSON.
fn insert_data(args: Vec<Value>) -> Answer {
    match args.into_iter().next() {
        Some(Value::Json(row)) if row.contains(r#""post_type":"ext_item""#) => Ok(Value::Json(
            row.replacen(r#""post_excerpt":"""#, r#""post_excerpt":"Filtered""#, 1),
        )),
        row => Ok(row.unwrap_or(Value::Null)),
    }
}

/// `save_post_ext_item`: the post's status and whether it was an update,
/// kept in its meta, as the PHP plugin keeps them.
fn saved(args: Vec<Value>) -> Answer {
    let id = match args.first() {
        Some(Value::Int(id)) => u64::try_from(*id).unwrap_or_default(),
        _ => 0,
    };
    let status = match args.get(1) {
        Some(Value::Json(post)) => post
            .split_once(r#""post_status":""#)
            .and_then(|(_, rest)| rest.split_once('"'))
            .map_or("", |(status, _)| status),
        _ => "",
    };
    let update = if args.get(2) == Some(&Value::Bool(true)) {
        "update"
    } else {
        "new"
    };
    let mark = Value::Text(format!("{status} {update}"));
    meta::add(ObjectKind::Post, id, "_ext_saved", &mark, false).map_err(why)?;
    Ok(Value::Null)
}

/// The posts activation inserts while `ext_hooks` is `posts`, as the PHP
/// plugin inserts them, the first with the times the clock gives.
fn insert_posts() -> Result<(), SdkError> {
    let first = posts::insert(
        r#"{"post_type":"ext_item","post_status":"publish","post_title":"Contact form 1","post_content":"<p onclick=\"x()\">It\\'s [text* your-name]</p>","meta_input":{"_ext":"form"}}"#,
    )?;
    let post = ObjectKind::Post;
    meta::add(
        post,
        first,
        "_ext_time",
        &clock::current_time("mysql", false)?,
        false,
    )?;
    let unix = clock::current_time("timestamp", true)?;
    meta::add(post, first, "_ext_unix", &unix, false)?;
    posts::insert(r#"{"post_type":"ext_item"}"#).map(drop)
}

fn posts_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &posts::insert(r#"{"post_type":"ext_item","post_title":"A","meta_input":{"_ext":"v"}}"#),
        &posts::insert(r#"{"post_type":"secret"}"#),
        &posts::insert(r#"{"post_type":"ext_item_named_too_long"}"#),
        &posts::insert(r#"{"post_type":"ext_item","meta_input":{"_other":1}}"#),
        &posts::insert(r#"{"post_type":"ext_item","ID":3}"#),
        &posts::insert(r#"{"post_type":"ext_item","post_title":["A"]}"#),
        &posts::insert(r#"{"post_type":"ext_item","meta_input":"x"}"#),
        &posts::insert(r#"{"post_type":1}"#),
        &posts::insert(r#"{"post_type":"nav_menu_item"}"#),
        &posts::insert("1"),
        &posts::insert("{"),
        &posts::insert(r#"{"post_type":"ext_item","post_title":"fail"}"#),
        &clock::time(),
        &clock::current_time("mysql", true),
        &clock::current_time("fail", false),
        &clock::current_time("bytes", false),
        &posts::update(
            r#"{"ID":70,"post_type":"ext_item","post_title":"B","meta_input":{"_ext":"w"}}"#,
        ),
        &posts::update(r#"{"ID":5}"#),
        &posts::update(r#"{"ID":1}"#),
        &posts::update(r#"{"ID":72}"#),
        &posts::update(r#"{"ID":0}"#),
        &posts::update(r#"{"ID":"70"}"#),
        &posts::update(r#"{"ID":70,"post_type":"ext_kind"}"#),
        &posts::update(r#"{"ID":70,"meta_input":{"_other":1}}"#),
        &posts::update(r#"{"ID":70,"guid":"x"}"#),
        &posts::update(r#"{"ID":99}"#),
        &posts::update(r#"{"ID":70,"post_title":"fail"}"#),
        &posts::trash(70),
        &posts::untrash(70),
        &posts::delete(70, true),
        &posts::delete(5, false),
        &posts::trash(3),
        &posts::untrash(99),
        &posts::trash(71),
        &user_options::update("ext", &"a".into(), false),
        &user_options::get("ext"),
        &user_options::get("ext_fail"),
        &user_options::update("ext_fail", &"a".into(), true),
        &user_options::get("secret"),
        &user_options::get("user_email"),
        &user_options::update("wp_capabilities", &"a".into(), true),
        &user_options::update("ext", &Value::Json("{".into()), true),
        &dates::wp_date("Y", Some(0)),
        &dates::date_i18n("U", None, true),
        &dates::get_date_from_gmt("2026-12-04 00:00:00", "Y"),
        &dates::get_gmt_from_date("fail", "Y"),
        &dates::mysql2date("Y", "", true),
        &dates::mysql2date("Y", "2026-12-04 00:00:00", false),
    ])
}

/// The user writes, granted or not, and a failing one.
fn users_round(_: Vec<Value>) -> Answer {
    rounds(&[
        &users::wp_update_user(4, &[("nickname", "n"), ("description", "d")]),
        &users::wp_update_user(4, &[("nickname", "n"), ("user_email", "e@a.test")]),
        &users::wp_update_user(4, &[("display_name", "D")]),
        &users::update_login(4, "bob"),
        &users::update_login(4, "fail"),
    ])
}

/// The account calls, granted or not, a session of who it did not create,
/// and failing ones; for `tries`, one account too many.
fn accounts_round(args: Vec<Value>) -> Answer {
    let ann = [("user_login", "ann"), ("user_pass", "secret")];
    match first(&args).as_str() {
        "tries" => {
            let tried: Vec<_> = (0..11)
                .map(|_| users::wp_insert_user("ext_customer", &[("user_login", "taken")]))
                .collect();
            return rounds(&[&tried]);
        }
        "fail" => {
            return rounds(&[
                &users::wp_insert_user("ext_shop", &ann),
                &users::wp_insert_user("ext_customer", &ann),
                &users::update_own_account(&[("first_name", "fail")], None),
                &users::wp_signon("fail", "x", false),
                &users::start_session(7, false),
                &users::wp_logout(),
            ]);
        }
        staff if staff.starts_with("staff") => return staff_round(staff),
        _ => {}
    }
    rounds(&[
        &users::start_session(9, true),
        &users::wp_insert_user("editor", &ann),
        &users::wp_insert_user(
            "ext_customer",
            &[("user_login", "ann"), ("role", "administrator")],
        ),
        &users::wp_insert_user("ext_customer", &ann),
        &users::start_session(9, true),
        &users::start_session(8, true),
        &users::start_session(0, true),
        &users::start_session(7, false),
        &users::wp_insert_user("subscriber", &[("user_login", "bob")]),
        &users::update_own_account(&[("first_name", "Ann"), ("user_pass", "new")], Some("old")),
        &users::update_own_account(&[("first_name", "Ann"), ("user_url", "u")], None),
        &users::wp_signon("ann", "secret", true),
        &users::wp_signon("ann", "wrong", false),
        &users::wp_logout(),
    ])
}

/// The customer calls, a nonce checked before them as one of the action
/// after `staff `.
fn staff_round(asked: &str) -> Answer {
    if let Some(action) = asked.strip_prefix("staff ") {
        auth::verify_nonce(&auth::create_nonce("ext_staff"), action);
    }
    rounds(&[
        &users::update_customer(8, &[("user_email", "a@b.test"), ("user_pass", "new")]),
        &users::update_customer(8, &[("role", "administrator")]),
        &users::delete_customer(8, None),
        &users::delete_customer(9, Some(7)),
    ])
}

/// A field of the form posted, none when it was not.
fn posted(name: &str) -> Option<String> {
    let post = superglobals::post().ok()?;
    let mut value = String::new();
    let mut rest = post.split_once(&format!("\"{name}\":\""))?.1.chars();
    while let Some(c) = rest.next().filter(|c| *c != '"') {
        value.push(if c == '\\' { rest.next()? } else { c });
    }
    Some(value)
}

/// `wp_ajax_ext_account`: what a shop's checkout and account pages do of a
/// visitor's account, by `op`, as the PHP plugin does it.
fn ajax_account(_: Vec<Value>) -> Answer {
    let op = posted("op").unwrap_or_default();
    let names = [
        "user_login",
        "user_pass",
        "user_email",
        "first_name",
        "last_name",
        "display_name",
    ];
    let given: Vec<(&str, String)> = names
        .iter()
        .filter_map(|name| Some((*name, posted(name)?)))
        .collect();
    let fields: Vec<(&str, &str)> = given
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    let remember = posted("remember").is_some();
    let role = posted("role").unwrap_or("ext_customer".into());
    let done = |answer: Result<u64, String>| answer.map_or_else(|code| code, |_| "done".into());
    let answer = match op.as_str() {
        "role" => {
            roles::add("ext_customer", "Customer", &[("read", true)]).map_err(why)?;
            "done".into()
        }
        "create" => done(users::wp_insert_user(&role, &fields).map_err(why)?),
        "join" => match users::wp_insert_user(&role, &fields).map_err(why)? {
            Ok(id) => {
                users::start_session(id, true).map_err(why)?;
                format!("done {}", auth::current_user() == id)
            }
            Err(code) => code,
        },
        "again" => {
            users::start_session(auth::current_user(), remember).map_err(why)?;
            "done".into()
        }
        "session" => format!(
            "{:?}",
            users::start_session(int(&posted("id").unwrap_or_default()), true)
        ),
        "signon" => {
            let (login, pass) = (
                posted("log").unwrap_or_default(),
                posted("pwd").unwrap_or_default(),
            );
            match users::wp_signon(&login, &pass, remember).map_err(why)? {
                Ok(_) => format!("done {}", auth::current_user()),
                Err(errors) => errors
                    .into_iter()
                    .map(|(code, _)| code)
                    .collect::<Vec<_>>()
                    .join(","),
            }
        }
        "own" => {
            done(users::update_own_account(&fields, posted("current").as_deref()).map_err(why)?)
        }
        "logout" => {
            users::wp_logout().map_err(why)?;
            format!("done {}", auth::current_user())
        }
        _ => signed_in()?,
    };
    let data = json::object(&[("answer", &json::string(&answer))]);
    hyscribe_sdk::ajax::wp_send_json(&data, None).map_err(why)?;
    Ok(Value::Null)
}

/// A JSON value, as far as the host's answers need it.
enum Json {
    Null,
    Num(i64),
    Str(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn field(&self, name: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.iter().find(|(key, _)| key == name).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The text, or a number as text; empty for anything else.
    fn text(&self) -> String {
        match self {
            Json::Str(text) => text.clone(),
            Json::Num(n) => n.to_string(),
            _ => String::new(),
        }
    }

    fn items(&self) -> &[Json] {
        match self {
            Json::List(items) => items,
            _ => &[],
        }
    }
}

/// The JSON `text` holds, at most eight levels deep.
fn parse_json(text: &str) -> Option<Json> {
    fn value(b: &[u8], at: &mut usize, depth: u8) -> Option<Json> {
        if depth > 8 {
            return None;
        }
        match *b.get(*at)? {
            b'n' => {
                *at += 4;
                Some(Json::Null)
            }
            b't' | b'f' => None,
            b'"' => string(b, at).map(Json::Str),
            b'[' => {
                *at += 1;
                let mut items = Vec::new();
                while *b.get(*at)? != b']' {
                    items.push(value(b, at, depth + 1)?);
                    if *b.get(*at)? == b',' {
                        *at += 1;
                    }
                }
                *at += 1;
                Some(Json::List(items))
            }
            b'{' => {
                *at += 1;
                let mut fields = Vec::new();
                while *b.get(*at)? != b'}' {
                    let key = string(b, at)?;
                    if *b.get(*at)? != b':' {
                        return None;
                    }
                    *at += 1;
                    fields.push((key, value(b, at, depth + 1)?));
                    if *b.get(*at)? == b',' {
                        *at += 1;
                    }
                }
                *at += 1;
                Some(Json::Object(fields))
            }
            _ => {
                let start = *at;
                while b.get(*at).is_some_and(|c| c.is_ascii_digit() || *c == b'-') {
                    *at += 1;
                }
                core::str::from_utf8(&b[start..*at])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Json::Num)
            }
        }
    }
    fn string(b: &[u8], at: &mut usize) -> Option<String> {
        *at += 1;
        let mut units: Vec<u16> = Vec::new();
        let mut out = String::new();
        let flush = |units: &mut Vec<u16>, out: &mut String| {
            out.extend(char::decode_utf16(units.drain(..)).map(|c| c.unwrap_or('\u{fffd}')));
        };
        loop {
            let c = *b.get(*at)?;
            *at += 1;
            match c {
                b'"' => {
                    flush(&mut units, &mut out);
                    return Some(out);
                }
                b'\\' => {
                    let e = *b.get(*at)?;
                    *at += 1;
                    if e == b'u' {
                        let hex = core::str::from_utf8(b.get(*at..*at + 4)?).ok()?;
                        units.push(u16::from_str_radix(hex, 16).ok()?);
                        *at += 4;
                        continue;
                    }
                    flush(&mut units, &mut out);
                    out.push(match e {
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        other => char::from(other),
                    });
                }
                _ => {
                    flush(&mut units, &mut out);
                    let start = *at - 1;
                    let mut end = *at;
                    while b.get(end).is_some_and(|c| !matches!(c, b'"' | b'\\')) {
                        end += 1;
                    }
                    out.push_str(core::str::from_utf8(&b[start..end]).ok()?);
                    *at = end;
                }
            }
        }
    }
    let mut at = 0;
    value(text.as_bytes(), &mut at, 0)
}

/// `wp_slash()` of a text, as `$postarr` crosses.
fn slashed(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if matches!(c, '\\' | '\'' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// What a duplicate action answers for the post `id`: the copy a duplicator
/// makes of a post the person may edit, as the PHP plugin makes it.
fn duplicate(id: u64, status: &str, author: Option<u64>) -> Result<String, SdkError> {
    let source = context::get("get_post", &[Value::Int(id as i64)])?;
    let Value::Json(source) = source else {
        return Ok("none".into());
    };
    let source = parse_json(&source).ok_or(SdkError::Failed("the post".into()))?;
    let field = |name: &str| source.field(name).map(Json::text).unwrap_or_default();
    let post_type = field("post_type");
    let mut meta_input: Vec<(String, String)> = Vec::new();
    if let Value::Json(keys) = context::get("get_post_custom_keys", &[Value::Int(id as i64)])? {
        for key in parse_json(&keys).iter().flat_map(|keys| keys.items()) {
            let key = key.text();
            let first = meta::get(ObjectKind::Post, id, &key)?.into_iter().next();
            let first = match first {
                Some(Value::Text(text)) => text,
                Some(Value::Int(n)) => n.to_string(),
                _ => continue,
            };
            meta_input.push((key, first));
        }
    }
    let thumbnail = meta::get(ObjectKind::Post, id, "_thumbnail_id")?;
    if let Some(Value::Text(thumbnail)) = thumbnail.into_iter().next() {
        meta_input.push(("_thumbnail_id".into(), thumbnail));
    }
    let text = |name: &str, value: &str| format!("\"{name}\":{}", json::string(&slashed(value)));
    let mut parts = vec![
        text("post_type", &post_type),
        text("post_title", &field("post_title")),
        text("post_content", &field("post_content")),
        text("post_excerpt", &field("post_excerpt")),
        text("post_status", status),
        text("comment_status", &field("comment_status")),
        text("ping_status", &field("ping_status")),
        format!("\"post_parent\":{}", int(&field("post_parent"))),
        format!(
            "\"menu_order\":{}",
            field("menu_order").parse::<i64>().unwrap_or(0)
        ),
    ];
    if let Some(author) = author {
        parts.push(format!("\"post_author\":{author}"));
    }
    let meta: Vec<String> = meta_input
        .iter()
        .map(|(k, v)| format!("{}:{}", json::string(k), json::string(&slashed(v))))
        .collect();
    parts.push(format!("\"meta_input\":{{{}}}", meta.join(",")));
    let taxonomies = match post_type.as_str() {
        "post" => Some(("category", "post_tag")),
        "ext_product" => Some(("ext_product_cat", "ext_product_tag")),
        _ => None,
    };
    if let Some((category, tag)) = taxonomies {
        let terms = |taxonomy: &str, field: &str| -> Result<Vec<String>, SdkError> {
            let found = context::get(
                "get_the_terms",
                &[Value::Int(id as i64), Value::Text(taxonomy.into())],
            )?;
            let Value::Json(found) = found else {
                return Ok(Vec::new());
            };
            let found = parse_json(&found);
            Ok(found
                .iter()
                .flat_map(|terms| terms.items())
                .map(|term| term.field(field).map(Json::text).unwrap_or_default())
                .collect())
        };
        let categories = terms(category, "term_id")?.join(",");
        let tags: Vec<String> = terms(tag, "name")?
            .iter()
            .map(|tag| json::string(&slashed(tag)))
            .collect();
        parts.push(format!(
            "\"tax_input\":{{\"{category}\":[{categories}],\"{tag}\":[{}]}}",
            tags.join(",")
        ));
    }
    let postarr = format!("{{{}}}", parts.join(","));
    match posts::insert(&postarr) {
        Ok(_) => Ok("done".into()),
        Err(SdkError::Denied(_)) => Ok("denied".into()),
        Err(other) => Err(other),
    }
}

/// What the fields posted change of the post `id`, as the PHP plugin
/// changes it: `post_type` says which taxonomies `cats` and `tags` name.
fn changed(id: u64) -> Result<u64, SdkError> {
    let mut parts = vec![format!("\"ID\":{id}")];
    for (field, key) in [
        ("title", "post_title"),
        ("content", "post_content"),
        ("status", "post_status"),
        ("password", "post_password"),
        ("date", "post_date"),
    ] {
        if let Some(value) = posted(field) {
            parts.push(format!("\"{key}\":{}", json::string(&slashed(&value))));
        }
    }
    for (field, key) in [("author", "post_author"), ("parent", "post_parent")] {
        if let Some(value) = posted(field) {
            parts.push(format!("\"{key}\":{}", int(&value)));
        }
    }
    if let Some(color) = posted("color") {
        parts.push(format!(
            "\"meta_input\":{{\"color\":{}}}",
            json::string(&slashed(&color))
        ));
    }
    let product = posted("product").is_some();
    let (category, tag) = if product {
        ("ext_product_cat", "ext_product_tag")
    } else {
        ("category", "post_tag")
    };
    let mut terms = Vec::new();
    if let Some(cats) = posted("cats") {
        terms.push(format!("\"{category}\":[{cats}]"));
    }
    if let Some(tags) = posted("tags") {
        terms.push(format!("\"{tag}\":{}", json::string(&slashed(&tags))));
    }
    if !terms.is_empty() {
        parts.push(format!("\"tax_input\":{{{}}}", terms.join(",")));
    }
    posts::update(&format!("{{{}}}", parts.join(",")))
}

/// What the `op` posted does of the post `id`: its update, trash, untrash
/// or delete for the person using the plugin.
fn change(id: u64, op: &str) -> Result<String, SdkError> {
    let done = match op {
        "trash" => posts::trash(id),
        "untrash" => posts::untrash(id),
        "delete" => posts::delete(id, false),
        "destroy" => posts::delete(id, true),
        _ => changed(id).map(|id| id != 0),
    };
    match done {
        Ok(true) => Ok("done".into()),
        Ok(false) => Ok("none".into()),
        Err(SdkError::Denied(_)) => Ok("denied".into()),
        Err(SdkError::Invalid(_)) => Ok("invalid".into()),
        Err(other) => Err(other),
    }
}

/// What `op` does of the term `id` of `ext_topic`, or of a new one.
fn change_term(id: u64, op: &str) -> Result<String, SdkError> {
    let name = posted("name").unwrap_or_default();
    let done = match op {
        "term-insert" => terms::insert("ext_topic", &name, &format!(r#"{{"parent":{id}}}"#))?,
        "term-update" => {
            let named = json::object(&[("name", &json::string(&name))]);
            terms::update("ext_topic", id, &named)?
        }
        _ => {
            let gone = terms::delete("ext_topic", id)?;
            return Ok(if gone { "done" } else { "none" }.into());
        }
    };
    Ok(done.map_or_else(|(code, _)| code, |_| "done".into()))
}

/// `wp_ajax_ext_duplicate`: a duplicator's copy of a post, `id`, in the
/// `status` posted and, with `author`, for that user; with `op`, a change of
/// the post itself or of a term.
fn ajax_duplicate(_: Vec<Value>) -> Answer {
    if let Some(nonce) = posted("_ajax_nonce") {
        auth::verify_nonce(&nonce, "ext_staff");
    }
    let id = int(&posted("id").unwrap_or_default());
    let status = posted("status").unwrap_or("draft".into());
    let author = posted("author").map(|author| int(&author));
    let answer = match posted("op") {
        Some(op) if op.starts_with("term-") => change_term(id, &op),
        Some(op) => change(id, &op),
        None => duplicate(id, &status, author),
    };
    let answer = answer.map_err(why)?;
    let data = json::object(&[("answer", &json::string(&answer))]);
    hyscribe_sdk::ajax::wp_send_json(&data, None).map_err(why)?;
    Ok(Value::Null)
}

/// `admin_action_ext_copy` (SDK 0.10): the copy a list's row link asks for,
/// after the link's own nonce and the right to edit the post.
fn row_copy(_: Vec<Value>) -> Answer {
    let request = superglobals::request().map_err(why)?;
    let field = |name: &str| posted_in(&request, name).unwrap_or_default();
    let id = int(&field("post"));
    let refused = |message: &str, status| {
        admin::wp_die(message, "", status).map_err(why)?;
        Ok(Value::Null)
    };
    if id == 0 {
        return refused("No post to copy has been supplied!", 500);
    }
    if auth::verify_nonce(&field("_wpnonce"), &format!("ext-copy_{id}")) == 0 {
        return refused("The link you followed has expired.", 403);
    }
    if !auth::can("edit_post", &[Value::Int(id as i64)]) {
        return refused("Sorry, you are not allowed to copy this post.", 403);
    }
    let answer = duplicate(id, "draft", None).map_err(why)?;
    let back = urls::admin_url(&format!("edit.php?ext_copied={answer}"), None).map_err(why)?;
    admin::wp_safe_redirect(&back, 302).map_err(why)?;
    Ok(Value::Null)
}

/// `save_post` and `edited_term` while `ext_inside` is set: the title or the
/// name the site answers for what was saved, added to the option.
fn save_reads(args: Vec<Value>) -> Answer {
    let id = args.first().cloned().unwrap_or(Value::Null);
    if id != Value::Int(1) {
        return Ok(Value::Null);
    }
    let read = match args.get(2) {
        Some(taxonomy) => match context::get("get_term", &[id, taxonomy.clone()]) {
            Ok(Value::Json(term)) => posted_in(&term, "name").unwrap_or_default(),
            other => format!("{other:?}"),
        },
        None => match context::get("get_post_field", &["post_title".into(), id]) {
            Ok(Value::Text(title)) => title,
            other => format!("{other:?}"),
        },
    };
    let so_far = match options::get("ext_inside").map_err(why)? {
        Some(Value::Text(so_far)) => so_far,
        _ => String::new(),
    };
    let told = Value::Text(format!("{so_far}|{read}"));
    options::set("ext_inside", &told, None).map_err(why)?;
    Ok(Value::Null)
}

/// `admin_action_ext_quiet`: nothing, so the screen goes on.
fn row_quiet(_: Vec<Value>) -> Answer {
    Ok(Value::Null)
}

/// The nonce `ext-unchecked` the request sent and a capability, both checked.
fn checks_both(request: &str) {
    let nonce = posted_in(request, "_wpnonce").unwrap_or_default();
    auth::verify_nonce(&nonce, "ext-unchecked");
    auth::can("read", &[]);
}

/// What an extension changes other than through a write of the site's
/// content: each answer on a line of its own.
fn effects() -> String {
    let hello = Message {
        to: vec!["a@example.org".into()],
        subject: "Hello".into(),
        body: "Hello".into(),
        headers: Vec::new(),
        attachments: Vec::new(),
    };
    let mut wpdb = db::Db::default();
    let row = [
        ("created", Value::from("2026-12-01 10:00:00")),
        ("level", "info".into()),
        ("message", "unchecked".into()),
    ];
    let logged = db::table(LOG).map(|log| wpdb.insert(&log, &row, &[]));
    [
        format!("mail {:?}", mail::send(&hello)),
        format!("kept {:?}", files::append("ext_uploads/u.csv", b"a", true)),
        format!(
            "public {:?}",
            uploads::put_file("ext_uploads/u.css", b"a{}")
        ),
        format!(
            "sideload {:?}",
            uploads::sideload("ext_uploads", "u.txt", b"u")
        ),
        format!(
            "post {:?}",
            http::send("POST", "https://api.test/", &[], b"a", 5)
        ),
        format!("row {logged:?} {}", wpdb.last_error),
        format!("logout {:?}", hyscribe_sdk::users::wp_logout()),
    ]
    .join("\n")
}

/// `admin_action_ext_unchecked`: a write and a redirect with neither a nonce
/// nor a capability checked, or with one of them or a nonce the request did
/// not send, as `only` says; the host refuses both. `first` checks both in
/// the first extension that answers and neither in the next.
fn row_unchecked(_: Vec<Value>) -> Answer {
    let request = superglobals::request().map_err(why)?;
    match posted_in(&request, "only").as_deref() {
        Some("nonce") => {
            let nonce = posted_in(&request, "_wpnonce").unwrap_or_default();
            auth::verify_nonce(&nonce, "ext-unchecked");
        }
        Some("capability") => {
            auth::can("read", &[]);
        }
        Some("own nonce") => {
            let nonce = auth::create_nonce("ext-unchecked");
            auth::verify_nonce(&nonce, "ext-unchecked");
            auth::can("read", &[]);
        }
        Some("both") => checks_both(&request),
        Some("first") if options::get("ext_unchecked").map_err(why)?.is_none() => {
            checks_both(&request);
            options::set("ext_unchecked", &"first".into(), None).map_err(why)?;
            return Ok(Value::Null);
        }
        _ => {}
    }
    let wrote = options::set("ext_unchecked", &Value::Int(1), None);
    let did = match posted_in(&request, "effects") {
        Some(_) => effects(),
        None => String::new(),
    };
    let sent = admin::wp_safe_redirect("/hs-admin/", 302);
    let refusals = format!("{wrote:?} {did} {sent:?}");
    admin::wp_die(&refusals, "", 403).map_err(why)?;
    Ok(Value::Null)
}

/// `wp_ajax_ext_staff`: what a shop's staff does of the review `id`, the `op`
/// posted being spam, unspam, trash or untrash, or of the customer `id`.
fn ajax_staff(_: Vec<Value>) -> Answer {
    let id = int(&posted("id").unwrap_or_default());
    let send = |answer: &str| {
        let data = json::object(&[("answer", &json::string(answer))]);
        hyscribe_sdk::ajax::wp_send_json(&data, None).map_err(why)?;
        Ok(Value::Null)
    };
    match posted("op").unwrap_or_default().as_str() {
        "who" => return send(&signed_in()?),
        "nonce" => return send(&auth::create_nonce("ext_staff")),
        "update" => return send(&staff_update(id)?),
        "alter" => return send(&staff_alters()),
        "delete" => return send(&staff_delete(id)?),
        _ => {}
    }
    let done = match posted("op").unwrap_or_default().as_str() {
        "spam" => comments::spam(id),
        "unspam" => comments::unspam(id),
        "trash" => comments::trash(id),
        _ => comments::untrash(id),
    };
    let answer = match done {
        Ok(true) => "done",
        Ok(false) => "none",
        Err(SdkError::Denied(_)) => "denied",
        Err(other) => return Err(why(other)),
    };
    send(answer)
}

/// Its table's key changed, then the table dropped, after the posted nonce
/// and a capability passed.
fn staff_alters() -> String {
    auth::verify_nonce(&posted("nonce").unwrap_or_default(), "ext_staff");
    auth::can("manage_options", &[]);
    let altered = db::alter(&alter_log("DROP KEY by_level"));
    format!("{altered:?} {:?}", db::drop(LOG))
}

fn alter_log(clauses: &str) -> String {
    let table = db::table(LOG).unwrap_or_default();
    format!("ALTER TABLE {table} {clauses}")
}

/// The address and password posted, given to the customer `id`.
fn staff_update(id: u64) -> Result<String, String> {
    auth::verify_nonce(&posted("nonce").unwrap_or_default(), "ext_staff");
    let given: Vec<_> = ["user_email", "user_pass"]
        .into_iter()
        .filter_map(|name| posted(name).map(|value| (name, value)))
        .collect();
    let fields: Vec<(&str, &str)> = given.iter().map(|(n, v)| (*n, v.as_str())).collect();
    staff_changes(id, &fields)
}

/// The customer `id` deleted, what they wrote left to the user `heir` posted.
fn staff_delete(id: u64) -> Result<String, String> {
    auth::verify_nonce(&posted("nonce").unwrap_or_default(), "ext_staff");
    let heir = posted("heir").map(|heir| int(&heir));
    match users::delete_customer(id, heir) {
        Ok(true) => Ok("done".into()),
        Ok(false) => Ok("none".into()),
        Err(SdkError::Denied(_)) => Ok("denied".into()),
        Err(other) => Err(why(other)),
    }
}

fn staff_moves(id: u64, email: &str) -> Result<String, String> {
    staff_changes(id, &[("user_email", email)])
}

fn staff_changes(id: u64, fields: &[(&str, &str)]) -> Result<String, String> {
    match users::update_customer(id, fields) {
        Ok(Ok(_)) => Ok("done".into()),
        Ok(Err(code)) => Ok(code),
        Err(SdkError::Denied(_)) => Ok("denied".into()),
        Err(other) => Err(why(other)),
    }
}

/// The current user's sign in name, or `nobody`.
fn signed_in() -> Result<String, String> {
    Ok(match users::wp_get_current_user().map_err(why)? {
        Value::Json(user) if !user.contains("\"ID\":0,") => user
            .split_once("\"user_login\":\"")
            .map_or(String::new(), |(_, rest)| {
                rest.split('"').next().unwrap_or_default().into()
            }),
        _ => "nobody".into(),
    })
}

/// `wp_ajax_ext_may`: what the person may do with the post `id`, whether the
/// host reads it to them, and whether they may hold its comment of that ID.
fn ajax_may(_: Vec<Value>) -> Answer {
    let id = int(&posted("id").unwrap_or_default());
    let post = [Value::Int(id as i64)];
    if let Some(caps) = posted("caps") {
        let may: Vec<(&str, &str)> = caps
            .split(',')
            .map(|cap| {
                (
                    cap,
                    if auth::can(cap, &post) {
                        "true"
                    } else {
                        "false"
                    },
                )
            })
            .collect();
        hyscribe_sdk::ajax::wp_send_json(&json::object(&may), None).map_err(why)?;
        return Ok(Value::Null);
    }
    let mut may = Vec::new();
    for cap in ["edit_post", "read_post", "delete_post"] {
        may.push((cap, auth::can(cap, &post)));
    }
    let read = context::get("get_post", &post).map_err(why)?;
    may.push(("get_post", matches!(read, Value::Json(_))));
    may.push((
        "set_status",
        match comments::set_status(id, "hold") {
            Ok(_) => true,
            Err(SdkError::Denied(_)) => false,
            Err(other) => return Err(why(other)),
        },
    ));
    let may: Vec<(&str, &str)> = may
        .iter()
        .map(|&(name, may)| (name, if may { "true" } else { "false" }))
        .collect();
    hyscribe_sdk::ajax::wp_send_json(&json::object(&may), None).map_err(why)?;
    Ok(Value::Null)
}

/// The posts activation writes and edits while `ext_hooks` is `edits`, as
/// the PHP plugin does: revisions, slugs, the trash and deletes.
fn edit_posts() -> Result<(), SdkError> {
    let update = |id: u64, fields: &str| posts::update(&format!(r#"{{"ID":{id}{fields}}}"#));
    let first = posts::insert(
        r#"{"post_type":"ext_note","post_status":"publish","post_title":"First note","post_content":"One","meta_input":{"_ext":"a"}}"#,
    )?;
    update(
        first,
        r#","post_title":"First note, edited","post_name":"","meta_input":{"_ext":"b"}"#,
    )?;
    update(first, r#","post_content":"Two""#)?;
    update(first, "")?;
    let second = posts::insert(r#"{"post_type":"ext_note","post_title":"Second note"}"#)?;
    update(second, r#","post_status":"publish""#)?;
    posts::trash(second)?;
    posts::untrash(second)?;
    posts::delete(second, true)?;
    let third = posts::insert(
        r#"{"post_type":"ext_note","post_status":"publish","post_title":"Third note"}"#,
    )?;
    update(third, r#","post_content":"Edited""#)?;
    posts::delete(third, false)?;
    posts::trash(first).map(drop)
}

/// The user options activation writes and reads while `ext_hooks` is
/// `user-options`, kept in `ext_locale` as the PHP plugin keeps them.
fn edit_user_options() -> Result<(), SdkError> {
    user_options::update("ext", &"site".into(), false)?;
    user_options::update("ext_title", &"global".into(), true)?;
    let read = [
        user_options::get("ext")?,
        user_options::get("ext_title")?,
        user_options::get("ext_locale")?,
    ];
    let shown: Vec<String> = read.iter().map(|value| shown(value.as_ref())).collect();
    options::add("ext_locale", &Value::Text(shown.join("|")), None).map(drop)
}

/// A value as PHP's `strval()` prints it, `false` for none.
fn shown(value: Option<&Value>) -> String {
    match value {
        Some(Value::Text(text)) => text.clone(),
        Some(Value::Int(n)) => n.to_string(),
        _ => "false".into(),
    }
}

/// The profile fields and logins activation writes while `ext_hooks` is
/// `user-writes`, their answers kept in `ext_locale` as the PHP plugin keeps
/// them: its refusals, then user 1's fields, then its login.
fn write_users() -> Result<(), SdkError> {
    let fields = [
        ("user_nicename", "Ann Admin"),
        ("user_url", "example.test/ann"),
        ("first_name", "Ann\\'s"),
        ("last_name", "<b>Admin</b>"),
        ("nickname", "annie"),
        ("description", "Bio <script>x()</script> <em>kept</em>"),
    ];
    let long = "a".repeat(61);
    let answers = [
        users::wp_update_user(999, &[("nickname", "none")])?,
        users::update_login(999, "nobody")?,
        users::update_login(1, "ab")?,
        users::update_login(1, &long)?,
        users::update_login(1, "Ann Admin!")?,
        users::update_login(1, "ADMIN")?,
        users::update_login(1, "admin")?,
        users::wp_update_user(1, &fields)?,
        users::update_login(1, "oracle-admin")?,
    ];
    let shown: Vec<String> = answers
        .into_iter()
        .map(|answer| answer.map_or_else(|code| code, |id| id.to_string()))
        .collect();
    options::add("ext_locale", &Value::Text(shown.join("|")), None).map(drop)
}

/// What the date functions answer in the site's zone while `ext_hooks` is
/// `dates`, kept in `ext_locale` as the PHP plugin keeps them.
fn record_dates() -> Result<(), SdkError> {
    let (winter, summer) = (1_798_761_600, 1_783_002_600);
    let text = |text: String| Some(Value::Text(text));
    let answers = [
        text(dates::wp_date("Y-m-d H:i:s T e P I", Some(winter))?),
        text(dates::wp_date("D, d M Y g:i a l F jS", Some(summer))?),
        Some(dates::date_i18n("Y-m-d H:i:s T", Some(winter), false)?),
        Some(dates::date_i18n("U", Some(winter), true)?),
        text(dates::get_date_from_gmt(
            "2027-01-01 00:00:00",
            "Y-m-d H:i:s",
        )?),
        text(dates::get_date_from_gmt(
            "2026-07-02 12:30:00",
            "D, d M Y H:i",
        )?),
        text(dates::get_gmt_from_date(
            "2027-01-01 00:00:00",
            "Y-m-d H:i:s",
        )?),
        text(dates::get_gmt_from_date(
            "2026-07-02T12:30:00+02:00",
            "Y-m-d H:i:s",
        )?),
        text(dates::get_gmt_from_date(
            "2026-11-01 01:30:00",
            "Y-m-d H:i:s",
        )?),
        text(dates::get_gmt_from_date(
            "2026-03-08 02:30:00",
            "Y-m-d H:i:s",
        )?),
        dates::mysql2date("Y-m-d g:i A", "2026-07-02 12:30:00", true)?,
        dates::mysql2date("U", "2026-07-02 12:30:00", true)?,
        dates::mysql2date("G", "2027-01-01 00:00:00", true)?,
        dates::mysql2date("Y", "", true)?,
        dates::mysql2date("Y-m-d", "0000-00-00 00:00:00", false)?,
    ];
    let shown: Vec<String> = answers.iter().map(|value| shown(value.as_ref())).collect();
    options::add("ext_locale", &Value::Text(shown.join("|")), None).map(drop)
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
        &http::host_approved("https://API.test/x"),
        &http::host_approved("https://hooks.example/x"),
        &http::host_approved("ftp://api.test/"),
        &http::host_pending("https://api.test/x"),
        &http::host_pending("https://Hooks.example/x"),
        &http::host_pending("ftp://hooks.example/x"),
        &rewrite::redirect_approved("https://Pay.example.com/x"),
        &rewrite::redirect_approved("http://pay.example.com/x"),
        &rewrite::redirect_approved("https://pay.example.com@evil.test/"),
    ])
}

/// Three host calls of 40 ms each, past its budget were they the call's.
fn slow(_: Vec<Value>) -> Answer {
    let sent = (0..3).filter(|_| http::send("GET", "https://api.test/slow", &[], &[], 5).is_ok());
    Ok(Value::Int(sent.count() as i64))
}

/// Its role made from a base role of its own, given its own capabilities
/// and those core lets it, then brought in line with the administrator's
/// (SDK 0.8). A core role's capabilities are not ones a manifest names.
fn add_roles() -> Result<(), SdkError> {
    roles::add("ext_base", "Ext Base", &[("read", true), ("ext_cap", true)])?;
    roles::add_from("ext_manager", "Ext Manager", "ext_base")?;
    roles::add_from("ext_manager", "Again", "ext_base")?;
    roles::add_cap("administrator", "ext_cap", true)?;
    roles::add_cap("ext_manager", "ext_cap", false)?;
    roles::add_cap("ext_manager", "view_site_health_checks", true)?;
    roles::add_cap("ext_manager", "read", true)?;
    roles::sync("ext_manager", "administrator")?;
    roles::add_cap("editor", "ext_cap", true)?;
    roles::remove_cap("editor", "ext_cap").map(drop)
}

fn roles_round(args: Vec<Value>) -> Answer {
    if first(&args) == "editable" {
        return text(format!("{:?}", roles::editable()));
    }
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
        &roles::add_from("ext_manager", "Copy", "administrator"),
        &roles::add_from("ext_other", "Copy", "administrator"),
        &roles::add_cap("ext_manager", "view_site_health_checks", true),
        &roles::add_cap("editor", "read", true),
        &roles::sync("ext_manager", "administrator"),
        &roles::get("ext_manager"),
        &roles::sync("ext_other", "administrator"),
        &roles::remove("ext_manager"),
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
        &ids(raw_query::posts(
            r#"{"meta_query":[{"key":"_ext_hash"},{"relation":"OR","x":{"key":["_ext","_ext_a"]}}],"meta_key":" _ext "}"#,
        )),
        &ids(raw_query::posts(
            r#"{"meta_query":{"a":{"b":{"key":"_secret"}}}}"#,
        )),
        &ids(raw_query::posts(r#"{"meta_key":["_ext","_secret"]}"#)),
        &ids(raw_query::posts(r#"{"meta_query":[{"key":5}]}"#)),
        &ids(raw_query::posts(r#"{"meta_query":"x"}"#)),
        &ids(raw_query::posts(r#"{"meta_key":"_thumbnail_id"}"#)),
        &ids(raw_query::posts(r#"{"post_status":"ext_hold"}"#)),
        &ids(raw_query::posts(
            r#"{"post_status":["publish","ext_closed"]}"#,
        )),
        &ids(raw_query::posts(r#"{"post_status":"publish,ext_hold"}"#)),
        &ids(raw_query::posts(r#"{"post_status":"publish"}"#)),
        &ids(raw_query::posts(
            r#"{"post__in":[1,2],"author__in":[1],"tax_query":[{"taxonomy":"category","terms":[1]}]}"#,
        )),
        &ids(raw_query::posts(&format!(
            r#"{{"post__in":[{}1]}}"#,
            "1,".repeat(256)
        ))),
        &ids(raw_query::posts(&format!(
            r#"{{"tax_query":[{{"taxonomy":"category","terms":[{}1]}}]}}"#,
            "1,".repeat(256)
        ))),
        &ids(raw_query::posts(&format!(
            r#"{{"tax_query":[{}[]]}}"#,
            "[],".repeat(256)
        ))),
        &ids(raw_query::posts(&format!(
            r#"{{"post__in":[{}1]}}"#,
            "1,".repeat(255)
        ))),
        &ids(raw_query::posts(&format!(
            r#"{{"tax_query":[{{"taxonomy":"category","terms":[{}1]}}]}}"#,
            "1,".repeat(255)
        ))),
        &ids(raw_query::posts(&format!(
            r#"{{"tax_query":[{}[]]}}"#,
            "[],".repeat(255)
        ))),
        &ids(raw_query::posts(
            r#"{"tax_query":[{"taxonomy":"secret_tax","terms":[1]},"x"]}"#,
        )),
        &ids(raw_query::posts(
            r#"{"tax_query":[[{"taxonomy":"category"},[{"taxonomy":"secret_tax"}]]]}"#,
        )),
        &ids(raw_query::posts(&format!(
            r#"{{"tax_query":[[{{"taxonomy":"category","terms":[{}1]}}]]}}"#,
            "1,".repeat(256)
        ))),
        &ids(raw_query::posts(r#"{"tax_query":[[{"terms":[1]}]]}"#)),
        &ids(raw_query::posts(r#"{"tax_query":[{"taxonomy":1}]}"#)),
        &ids(raw_query::posts(r#"{"s":"x"}"#)),
        &ids(raw_query::posts(r#"{"s":"x","post_type":null}"#)),
        &ids(raw_query::posts(r#"{"s":"x","post_type":"post"}"#)),
        &ids(raw_query::posts(r#"{"s":null}"#)),
        &ids(raw_query::posts(r#"{"time":1}"#)),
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
        &cron::schedule(80, Some("ext_minute"), "ext_event", &[]),
        &cron::schedule(80, Some("ext_missing"), "ext_event", &[]),
        &cron::schedules(),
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
        &mail::send(&message("Hello", &["uploads/ext_uploads/a.pdf"])),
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
        &assets::add_data(AssetKind::Script, "ext-app", "strategy", "defer"),
        &assets::add_data(AssetKind::Style, "fail", "rtl", "replace"),
        &assets::set_script_translations("ext-app", "hyscribe-test", Some("languages")),
        &assets::set_script_translations("fail", "hyscribe-test", None),
        &assets::localize("ext-app", "extData", "{\"a\":1}"),
        &assets::localize("ext-app", "1st", "{}"),
        &assets::localize("ext-app", "extData", "\"text\""),
        &assets::dequeue(AssetKind::Style, "ext-app"),
        &assets::deregister(AssetKind::Script, "ext-app"),
        &assets::is(AssetKind::Script, "ext-a", "registered"),
        &assets::is(AssetKind::Script, "fail", "enqueued"),
        &assets::register_module(&module("ext/a", "js/a.js", "weird")),
        &assets::register_module(&module("ext/low", "", "low")),
        &assets::register_module(&module("ext/high", "", "high")),
        &assets::register_module(&ScriptModule {
            deps: vec![("ext/a".into(), true); 128],
            ..module("ext/most", "", "auto")
        }),
        &assets::register_module(&module("", "js/a.js", "low")),
        &assets::register_module(&module("@wordpress/a", "js/a.js", "low")),
        &assets::register_module(&module("ext/b", "../a.js", "high")),
        &assets::register_module(&ScriptModule {
            deps: vec![(String::new(), false)],
            ..module("ext/c", "", "auto")
        }),
        &assets::register_module(&ScriptModule {
            deps: vec![("ext/a".into(), true); 129],
            ..module("ext/d", "", "auto")
        }),
        &assets::register_module(&module("fail", "", "auto")),
        &assets::enqueue_module("ext/a"),
        &assets::enqueue_module("fail"),
    ])
}

fn module(id: &str, src: &str, fetchpriority: &str) -> ScriptModule {
    ScriptModule {
        id: id.into(),
        src: src.into(),
        deps: vec![("ext/base".into(), false)],
        version: Some("1.0".into()),
        in_footer: true,
        fetchpriority: fetchpriority.into(),
    }
}

/// `apply_filters()` and `do_action()` fired by the extension itself.
fn fire_round(_: Vec<Value>) -> Answer {
    let chained = hooks::filter::<Guest>("ext_chain", "x".into(), &[]);
    hooks::fire::<Guest>("ext_action", &["fired".into(), Value::Int(2)]);
    let stepped = hooks::filter::<Guest>("ext_action", "v".into(), &[]);
    let sensitive = hooks::filter::<Guest>("determine_current_user", "v".into(), &[]);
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
    let page =
        |slug, parent| admin::add_submenu_page(parent, "T", "T", "read", slug, Cb::TopPage, None);
    let steps: &[&dyn Debug] = &[
        &posts::insert("{}"),
        &clock::time(),
        &clock::current_time("U", true),
        &options::get("ext_secret"),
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
        &options::get("admin_email"),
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
        &content::register_post_type("attachment", "{}"),
        &content::register_post_type("ext_item", "{"),
        &content::register_taxonomy("category", &[], "{}"),
        &content::register_taxonomy("ext_kind", &["attachment".into()], "{}"),
        &content::register_taxonomy("ext_kind", &["ext_item".into()], "{"),
        &content::register_post_status("publish", "{}"),
        &content::register_post_status("ext_hold", "{"),
        &content::register_post_status("ext_hold", r#"{"public":1}"#),
        &meta::register(ObjectKind::Post, "ext_item", "_wp_x", "{}"),
        &meta::register(ObjectKind::Post, "ext_item", "_ext", "{"),
        &shortcodes::register("gallery", Cb::Shortcode),
        &blocks::register("../x", None),
        &hooks::on_filter("determine_current_user", Cb::Echo, 10, 1),
        &hooks::on_action("the_content", Cb::Echo, 10, 1),
        &page("Bad Slug", "tools.php"),
        &page("a/b", "tools.php"),
        &page("a..b", "tools.php"),
        &page("tools.php", "tools.php"),
        &admin::add_menu_page("T", "T", "read|", "ext-x", Cb::TopPage, "", Some(5)),
        &page("ext_x2", "profile.php"),
        &page("ext_x3", "edit.php?post_type=ext_nope"),
        &page("hyscribe-test", "tools.php"),
        &admin::add_menu_page("T", "T", "", "ext-x", Cb::TopPage, "", Some(5)),
        &admin::add_menu_page("T", "T", "read", "ext-x", Cb::TopPage, "x.svg", None),
        &admin::register_setting("hyscribe_test", "siteurl", "{}", None),
        &admin::register_setting("general", "ext", "{}", None),
        &admin::register_setting("hyscribe_test", "ext", "{\"prepare_callback\":1}", None),
        &admin::register_setting("hyscribe_test", "ext", "[", None),
        &admin::register_setting("hyscribe_test", "ext", "[1]", None),
        &admin::register_setting("hyscribe_test", "ext", "1", None),
        &admin::add_settings_section("x", "X", None, "reading"),
        &admin::add_settings_field("x", "X", Cb::Field, "", "x", "{}"),
        &admin::add_settings_field("x", "X", Cb::Field, "ext", "x", "1"),
        &admin::settings_fields("hyscribe_test"),
        &admin::do_settings_sections::<Guest>("hyscribe-test"),
        &format::esc_url("x", None),
        &format::strip_shortcodes("x"),
        &context::is_home(),
        &context::get_locale(),
        &format::wp_hash_scheme("d", "ext_scheme"),
        &superglobals::server("REMOTE_ADDR"),
        &superglobals::post(),
        &superglobals::files(),
        &superglobals::uploaded("hyscribe-upload-1"),
        &post_content::the_content(1),
        &urls::url_to_postid("/"),
        &attachments::url(1),
        &attachments::thumbnail_id(1),
        &widgets::dynamic_sidebar(&Value::Int(1)),
        &widgets::registered_sidebars(),
        &headers::set_cookie("ext_pref", b"1", 0),
        &headers::get_header("Nonce"),
        &headers::nocache_headers(),
        &plugin_templates::theme_part(plugin_templates::ThemePartKind::Header, None),
        &admin::add_settings_error("hyscribe_test", "c", "m", "info"),
        &assets::register_module(&ScriptModule {
            id: "ext/init".into(),
            src: String::new(),
            deps: Vec::new(),
            version: None,
            in_footer: false,
            fetchpriority: "auto".into(),
        }),
        &users::wp_update_user(1, &[("nickname", "x")]),
        &users::update_login(1, "x"),
        &roles::editable(),
    ];
    let all: Vec<String> = steps.iter().map(|step| format!("{step:?}")).collect();
    all.join("\n")
}

const IN_INIT: &str = r#"Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Denied("option ext_secret is not in the manifest"))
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
Err(SdkError::Denied("option admin_email is not in the manifest"))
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
Err(SdkError::Denied("post type attachment is not in the manifest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Denied("taxonomy category is not in the manifest"))
Err(SdkError::Denied("post type attachment is not in the manifest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Denied("post status publish is not in the manifest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Invalid("public is of another type"))
Err(SdkError::Denied("meta key _wp_x is not in the manifest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Denied("shortcode gallery is not in the manifest"))
Err(SdkError::Invalid("../x is not a folder inside the package"))
Err(SdkError::Denied("determine_current_user is not in the manifest"))
Err(SdkError::Denied("the_content is not in the manifest"))
Err(SdkError::Invalid("Bad Slug is not a page slug"))
Err(SdkError::Invalid("a/b is not a page slug"))
Err(SdkError::Invalid("a..b is not a page slug"))
Err(SdkError::Invalid("tools.php is not a page slug"))
Err(SdkError::Invalid("a page has a capability"))
Err(SdkError::Invalid("profile.php is not a menu"))
Err(SdkError::Invalid("edit.php?post_type=ext_nope is not a menu"))
Err(SdkError::Invalid("page hyscribe-test is added"))
Err(SdkError::Invalid("a page has a capability"))
Err(SdkError::Invalid("an icon is a dashicons class, or none"))
Err(SdkError::Denied("option siteurl is not in the manifest"))
Err(SdkError::Invalid("general is not a settings group of its own"))
Err(SdkError::Invalid("a setting's arguments are its type, label, description, default and show_in_rest"))
Err(SdkError::Invalid("not JSON"))
Err(SdkError::Invalid("a setting's arguments are its type, label, description, default and show_in_rest"))
Err(SdkError::Invalid("a setting's arguments are its type, label, description, default and show_in_rest"))
Err(SdkError::Invalid("reading is not a settings page of its own"))
Err(SdkError::Invalid(" is not a settings page of its own"))
Err(SdkError::Invalid("a field's arguments are an object"))
Err(SdkError::Failed("runs in a request, not in init"))
[]
Ok("http://x")
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
Err(SdkError::Failed("runs in a request, not in init"))
None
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
Err(SdkError::Failed("runs in a request, not in init"))"#;

const FILTERS: &[(&str, Cb, i32, u32)] = &[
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
    ("ext_interactivity", Cb::Interactivity, 10, 1),
    ("script_module_data_ext/live", Cb::ModuleData, 10, 1),
    ("ext_fire", Cb::Fire, 10, 1),
    ("ext_form", Cb::ParentForm, 10, 1),
    ("ext_widget", Cb::ParentWidget, 10, 1),
    ("ext_chain", Cb::LinkOne, 10, 1),
    ("ext_chain", Cb::LinkTwo, 20, 1),
    ("ext_remove", Cb::Remove, 10, 1),
    ("ext_current", Cb::Current, 10, 1),
    ("ext_bad_json", Cb::BadJson, 10, 1),
    ("ext_error", Cb::Refuse, 10, 1),
    ("ext_stack", Cb::Deep, 10, 1),
    ("ext_dive", Cb::Dive, 10, 1),
    ("ext_refire", Cb::Refire, 10, 1),
    ("ext_count", Cb::Count, 10, 2),
    ("map_meta_cap", Cb::MetaCap, 10, 2),
    ("user_has_cap", Cb::UserHasCap, 10, 4),
    ("ext_nest", Cb::Nest, 10, 1),
    ("body_class", Cb::BodyClass, 10, 1),
    ("admin_footer_text", Cb::Footer, 10, 1),
    ("ext_transients", Cb::Transients, 10, 1),
    ("ext_roles", Cb::Roles, 10, 1),
    ("ext_http", Cb::Http, 10, 1),
    ("ext_slow", Cb::Slow, 10, 1),
    ("wp_sitemaps_enabled", Cb::SitemapsOff, 10, 1),
    ("ext_rewrite", Cb::RewriteRound, 10, 1),
    ("ext_kept", Cb::KeptRound, 10, 1),
    ("pre_get_document_title", Cb::PreTitle, 10, 1),
    ("document_title_separator", Cb::TitleSep, 10, 1),
    ("document_title_parts", Cb::TitleParts, 10, 1),
    ("document_title", Cb::TitleText, 9, 1),
    ("wp_robots", Cb::RobotsFirst, 5, 1),
    ("wp_robots", Cb::RobotsLast, 20, 1),
    ("the_content", Cb::ContentEarly, 9, 1),
    ("ext_core", Cb::CoreRound, 10, 1),
    ("ext_context", Cb::Context, 10, 1),
    ("ext_posts", Cb::Posts, 10, 1),
    ("wp_insert_post_data", Cb::InsertData, 10, 1),
    ("ext_superglobals", Cb::Superglobals, 10, 1),
    ("ext_uploads", Cb::Keep, 10, 1),
    ("ext_db", Cb::Db, 10, 3),
    ("ext_sql", Cb::Sql, 10, 4),
    ("ext_fields", Cb::Fields, 10, 7),
    ("render_block", Cb::Block, 10, 2),
    ("render_block_core/site-title", Cb::SiteTitle, 10, 1),
    ("the_password_form", Cb::PasswordForm, 10, 3),
    (
        "wp_get_attachment_image_attributes",
        Cb::ImageAttributes,
        10,
        3,
    ),
    ("wp_nav_menu_args", Cb::MenuArgs, 10, 1),
    ("nav_menu_css_class", Cb::MenuClasses, 10, 4),
    ("nav_menu_item_id", Cb::MenuItemId, 10, 1),
    ("nav_menu_item_title", Cb::MenuTitle, 10, 2),
    ("nav_menu_link_attributes", Cb::LinkAttributes, 10, 2),
    ("walker_nav_menu_start_el", Cb::StartEl, 10, 4),
    ("nav_menu_submenu_css_class", Cb::SubmenuClasses, 10, 3),
    ("wp_nav_menu_items", Cb::MenuItems, 10, 2),
    ("wp_nav_menu_objects", Cb::MenuObjects, 10, 2),
    ("nav_menu_item_args", Cb::ItemArgs, 10, 3),
    ("pre_get_avatar", Cb::PreAvatar, 10, 3),
    ("pre_get_avatar_data", Cb::PreAvatarData, 10, 2),
    ("get_avatar_data", Cb::AvatarData, 10, 2),
    ("get_avatar_url", Cb::AvatarUrl, 10, 3),
    ("get_avatar", Cb::AvatarHtml, 10, 6),
    ("wp_nav_menu", Cb::Menu, 10, 1),
    ("ext_lookups", Cb::Lookups, 10, 1),
    ("ext_random", Cb::Random, 10, 1),
    ("ext_constants", Cb::Constants, 10, 1),
    ("comment_form_default_fields", Cb::CformFilter, 10, 1),
    ("comment_form_defaults", Cb::CformFilter, 10, 1),
    ("comment_form_fields", Cb::CformFilter, 10, 1),
    ("comment_form_field_comment", Cb::CformFilter, 10, 1),
    ("comment_form_field_author", Cb::CformFilter, 10, 1),
    ("comment_form_field_ext", Cb::CformFilter, 10, 1),
    ("comment_form_logged_in", Cb::CformFilter, 10, 3),
    ("comment_form_submit_button", Cb::CformFilter, 10, 2),
    ("comment_form_submit_field", Cb::CformFilter, 10, 2),
    ("comment_id_fields", Cb::CformFilter, 10, 3),
    ("cancel_comment_reply_link", Cb::CformFilter, 10, 3),
    ("ext_headers", Cb::Headers, 10, 1),
    ("wp_headers", Cb::WpHeaders, 10, 1),
    ("rest_exposed_cors_headers", Cb::CorsHeaders, 10, 1),
    ("rest_allowed_cors_headers", Cb::CorsHeaders, 10, 1),
    ("template_include", Cb::TemplateInclude, 10, 1),
    ("ext_part", Cb::PartRound, 10, 1),
    ("upload_dir", Cb::UploadDir, 10, 1),
    ("wp_handle_upload", Cb::HandledUpload, 10, 2),
    ("wp_unique_filename", Cb::UniqueFilename, 10, 3),
    ("excerpt_length", Cb::TmplLength, 10, 1),
    ("excerpt_more", Cb::TmplMore, 10, 1),
    ("excerpt_length", Cb::GlobalLength, 10, 1),
    ("excerpt_more", Cb::GlobalMore, 10, 1),
    ("the_content_more_link", Cb::TmplMoreLink, 10, 2),
    ("get_calendar", Cb::TmplCalendar, 10, 2),
    ("get_the_archive_title", Cb::TmplTitle, 10, 3),
    ("get_the_archive_title_prefix", Cb::TmplPrefix, 10, 1),
    ("default_wp_template_part_areas", Cb::PartAreas, 10, 1),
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
    let each: &[(&str, &[&str], Cb, Cb, &str)] = &[
        ("/items", &["GET", "POST"], open, echo, items),
        ("/items/(?P<id>\\d+)", &["GET"], open, echo, id),
        ("/items/(?P<id>\\d+)", &["DELETE"], Cb::Editor, echo, id),
        ("/need", &["POST"], open, echo, &need),
        ("/closed", &["GET"], Cb::Closed, echo, "{}"),
        ("/denied", &["GET"], Cb::Denied, echo, "{}"),
        ("/fail", &["GET"], open, Cb::Fail, "{}"),
        ("/made", &["POST"], open, Cb::Made, value),
        ("/trap", &["GET", "POST"], open, Cb::Trap, "{}"),
        (
            "/query/(?P<case>[a-z-]+)",
            &["GET"],
            open,
            Cb::Queried,
            "{}",
        ),
        ("/post/(?P<id>\\d+)", &["GET"], open, Cb::GotPost, "{}"),
        ("/mail", &["POST"], open, Cb::Mailed, "{}"),
        ("/form", &["POST"], open, Cb::Form, "{}"),
        ("/context", &["GET"], open, Cb::ContextRoute, "{}"),
        (
            "/basics/(?P<part>[a-z]+)",
            &["GET", "POST"],
            open,
            Cb::BasicsRoute,
            "{}",
        ),
        (
            "/user-meta/(?P<id>\\d+)",
            &["GET"],
            open,
            Cb::UserMetaRoute,
            "{}",
        ),
        ("/nothing", &["GET"], open, Cb::Nothing, "{}"),
        ("/gone", &["GET"], open, Cb::Gone, "{}"),
    ];
    for &(path, methods, permission, callback, args) in each {
        rest::route("ext/v1", path, methods, callback, permission, args)?;
    }
    // Its store's routes, where its own nonce keeps the logged in user
    // (SDK 0.9).
    let store: [(&str, &[&str], Cb); 3] = [
        ("/whoami", &["GET", "POST"], Cb::Whoami),
        ("/tokens", &["GET"], Cb::Tokens),
        ("/nonce", &["GET"], Cb::StoreNonce),
    ];
    for (path, methods, callback) in store {
        rest::route("ext/store", path, methods, callback, open, "{}")?;
    }
    let count = r#"{"count":{"type":"integer","minimum":1,"maximum":10,"default":3}}"#;
    let name = format!(r#"{{"name":{{"type":"string"}},{}"#, &count[1..]);
    let batched: [(&str, &[&str], Cb, Cb, &str); 5] = [
        ("/items", &["POST"], open, Cb::BatchEcho, &name),
        (
            "/items/(?P<id>\\d+)",
            &["DELETE"],
            Cb::Editor,
            Cb::BatchEcho,
            id,
        ),
        ("/closed", &["GET", "POST"], Cb::Closed, Cb::BatchEcho, "{}"),
        ("/count", &["POST"], Cb::Editor, Cb::BatchCount, "{}"),
        ("/plain", &["POST"], open, Cb::BatchEcho, "{}"),
    ];
    for (path, methods, permission, callback, args) in batched {
        // Only `/plain` stays out of `/batch/v1`.
        if path == "/plain" {
            rest::route("ext-batch/v1", path, methods, callback, permission, args)?;
        } else {
            rest::batch_route("ext-batch/v1", path, methods, callback, permission, args)?;
        }
    }
    Ok(())
}

/// `/ext/store/whoami`: who the request is, and how its own nonce, sent as
/// `Nonce`, verifies.
fn whoami_route(_: Vec<Value>) -> Answer {
    let nonce = headers::get_header("Nonce")
        .map_err(why)?
        .unwrap_or_default();
    let verified = match auth::verify_nonce(&String::from_utf8_lossy(&nonce), "ext_store") {
        0 => "false".to_string(),
        tick => tick.to_string(),
    };
    let user = auth::current_user().to_string();
    Ok(Value::Json(json::object(&[
        ("user", &user),
        ("nonce", &verified),
    ])))
}

/// `/ext/store/tokens?subject=`: a visitor's nonce of its own made for the
/// session `subject` names, as its store names a cart's: whether that
/// changed it, whether it verifies, whether a nonce of an action outside
/// its prefix stayed, and how long a token's signature is.
fn tokens_route(args: Vec<Value>) -> Answer {
    let subject = param(request(&args), "subject");
    let before = auth::create_nonce("ext_guest_cart");
    let plain = auth::create_nonce("ext_store");
    auth::set_guest_nonce_subject(&subject).map_err(why)?;
    let after = auth::create_nonce("ext_guest_cart");
    let signed = format::hmac_sha256_salt("header.payload").map_err(why)?;
    let fields = [
        ("user", auth::current_user().to_string()),
        ("changed", (before != after).to_string()),
        (
            "verified",
            auth::verify_nonce(&after, "ext_guest_cart").to_string(),
        ),
        (
            "kept",
            (plain == auth::create_nonce("ext_store")).to_string(),
        ),
        ("signed", signed.len().to_string()),
    ];
    let fields = fields.map(|(name, value)| (name, json::string(&value)));
    let fields: Vec<(&str, &str)> = fields.iter().map(|(n, v)| (*n, v.as_str())).collect();
    Ok(Value::Json(json::object(&fields)))
}

/// `/ext/store/nonce`: its own nonce, as its store's pages print it.
fn store_nonce(_: Vec<Value>) -> Answer {
    text(auth::create_nonce("ext_store"))
}

/// A dashboard widget's markup (SDK 0.9): its id, which the host passes after
/// the empty first argument, and the option the page builder's way of the
/// PHP plugin holds.
fn widget_round(args: Vec<Value>) -> Answer {
    match options::get("ext_admin") {
        Ok(Some(Value::Text(mode))) if mode == "limit" => return text("x".repeat(256 << 10)),
        Ok(Some(Value::Text(mode))) if mode == "large" => return text("x".repeat((256 << 10) + 1)),
        _ => {}
    }
    let id = args.get(1).and_then(Value::text).unwrap_or_default();
    text(format!(
        "<p class=\"ext-widget\" id=\"{id}-body\">Widget {id}</p>"
    ))
}

/// The section the plugin adds to the Permalinks screen.
fn permalink_section(_: Vec<Value>) -> Answer {
    if matches!(options::get("ext_admin"), Ok(Some(Value::Text(mode))) if mode == "probe") {
        let loads = hooks::did_action("load-options-permalink.php");
        return text(format!(
            "<p class=\"ext-permalink-section\">Ext permalink settings ({loads})</p>"
        ));
    }
    text("<p class=\"ext-permalink-section\">Ext permalink settings</p>".to_string())
}

/// Its fields: a text box named by the `name` its arguments give, holding
/// the option's text.
fn permalink_field(args: Vec<Value>) -> Answer {
    let given = match args.first() {
        Some(Value::Json(json)) => json.clone(),
        _ => String::new(),
    };
    let name = posted_in(&given, "name").unwrap_or_default();
    let kept = match options::get("ext_permalinks") {
        Ok(Some(Value::Text(kept))) => kept,
        _ => String::new(),
    };
    let value = format::esc_attr(&kept);
    text(format!(
        "<input name=\"{name}\" id=\"{name}\" type=\"text\" value=\"{value}\" class=\"regular-text\" />"
    ))
}

/// `load-options-permalink.php`: a base posted is kept as `ext_permalinks`
/// when the user may manage options, as the PHP plugin keeps it.
fn permalink_save(_: Vec<Value>) -> Answer {
    let post = superglobals::post().map_err(why)?;
    if let Some(base) = posted_in(&post, "ext_permalink_base")
        && auth::can("manage_options", &[])
    {
        options::set("ext_permalinks", &Value::Text(base), None).map_err(why)?;
    }
    Ok(Value::Null)
}

/// The string `name` holds in `json`, an object of strings with no escape in
/// the value.
fn posted_in(json: &str, name: &str) -> Option<String> {
    let key = format!("\"{name}\":\"");
    let rest = json.get(json.find(&key)? + key.len()..)?;
    Some(rest[..rest.find('"')?].to_string())
}

/// What the `ext_admin` state adds to the admin (SDK 0.9): dashboard
/// widgets, admin bar items and what the Permalinks screen shows.
fn admin_surfaces() -> Result<(), SdkError> {
    admin::add_dashboard_widget(
        "ext_widget",
        "Ext Widget",
        Cb::Widget,
        "edit_posts",
        ("", ""),
    )?;
    admin::add_dashboard_widget(
        "ext_widget_side",
        "Ext <em>Side</em>",
        Cb::Widget,
        "edit_posts",
        ("side", "high"),
    )?;
    admin::add_dashboard_widget(
        "ext_widget_late",
        "Ext Late",
        Cb::Widget,
        "manage_options",
        ("normal", "low"),
    )?;
    let link = "/ext-bar/";
    admin::add_admin_bar_node(
        ("ext-bar", ""),
        ("Ext Bar", link),
        "edit_posts",
        ("both", 90),
    )?;
    admin::add_admin_bar_node(
        ("ext-bar-child", "ext-bar"),
        ("Ext Child", link),
        "",
        ("both", 90),
    )?;
    admin::add_admin_bar_node(
        ("ext-bar-late", "site-name"),
        ("Ext Visit", link),
        "",
        ("front", 31),
    )?;
    admin::add_admin_bar_node(
        ("ext-bar-admin", ""),
        ("Ext Admin", link),
        "manage_options",
        ("admin", 5),
    )?;
    let (id, page) = ("ext_permalink", "permalink");
    admin::add_settings_section(
        id,
        "Ext permalinks",
        Some(Cb::PermalinkSection.into()),
        page,
    )?;
    let base = "{\"name\":\"ext_permalink_base\"}";
    admin::add_settings_field(
        "ext_permalink_base",
        "Ext base",
        Cb::PermalinkField,
        page,
        "optional",
        base,
    )?;
    let tag = "{\"name\":\"ext_permalink_tag\",\"label_for\":\"ext_permalink_tag\"}";
    admin::add_settings_field(
        "ext_permalink_tag",
        "Ext tag",
        Cb::PermalinkField,
        page,
        id,
        tag,
    )?;
    hooks::on_action("load-options-permalink.php", Cb::PermalinkSave, 10, 0)
}

/// The help tabs and sidebar of its page in the `help` state of `ext_hooks`
/// (SDK 0.10), then what each call answers in `ext_ran`: the tabs out of
/// order, one replacing another, one with an id to sanitise, one with no
/// title, and one past the size a tab holds.
fn help_round() -> Answer {
    let tab = |id: &str, title: &str, text: &str, priority: i32| {
        admin::add_help_tab(id, title, &format!("<p>{text}</p>"), priority)
    };
    let sidebar = "<p><strong>For more information:</strong></p><p>Ext sidebar</p>";
    ran(&[
        &tab("ext-late", "Late <b>Tab</b>", "Late", 20),
        &tab("ext-overview", "Overview", "First overview", 10),
        &tab("ext-early", "Early", "Early", 5),
        &tab("ext overview!", "Stripped id", "Stripped", 1),
        &tab("ext-overview", "Overview", "Second overview", 10),
        &tab("ext-untitled", "", "Untitled", 1),
        &tab("ext-same", "Same priority", "Same", 20),
        &admin::set_help_sidebar("<p>Replaced</p>"),
        &admin::set_help_sidebar(sidebar),
        &admin::add_help_tab("ext-large", "Large", &"x".repeat((64 << 10) + 1), 10),
    ])
}

/// `admin_init`: the `ext_box_side` field of the request's form, kept in the
/// option `ext_probe` where one is posted, as the PHP plugin keeps it.
fn boxes_form(_: Vec<Value>) -> Answer {
    if let Some(field) = posted("ext_box_side") {
        options::set("ext_probe", &Value::Text(field), None).map_err(why)?;
    }
    Ok(Value::Null)
}

/// The option `ext_classic` (SDK 0.10): the hooks of the classic editor's
/// screen and what each does, as the PHP plugin reads them.
fn classic_spec() -> Vec<(String, String)> {
    match options::get("ext_classic") {
        Ok(Some(Value::Text(spec))) => entries(&spec),
        _ => Vec::new(),
    }
}

/// The members of a JSON object, or a list's items without a name, each
/// value as it is written.
fn entries(json: &str) -> Vec<(String, String)> {
    let object = json.starts_with('{');
    let inside = json.get(1..json.len().saturating_sub(1)).unwrap_or("");
    let (mut depth, mut quoted, mut escaped, mut from) = (0u32, false, false, 0);
    let mut parts = Vec::new();
    for (at, c) in inside.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&inside[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    if !inside.is_empty() {
        parts.push(&inside[from..]);
    }
    let named = |part: &str| {
        let value = member_end(part);
        let name = parse_json(&part[..value]).map(|name| name.text());
        (name.unwrap_or_default(), part[value + 1..].to_string())
    };
    let unnamed = |part: &&str| (String::new(), part.to_string());
    match object {
        true => parts.into_iter().map(named).collect(),
        false => parts.iter().map(unnamed).collect(),
    }
}

/// Where the name of an object's member ends.
fn member_end(part: &str) -> usize {
    let mut escaped = false;
    let end = part.char_indices().skip(1).find(|(_, c)| {
        let ends = *c == '"' && !escaped;
        escaped = *c == '\\' && !escaped;
        ends
    });
    end.map_or(0, |(at, _)| at + 1)
}

/// The classic editor's hooks the option names, then the type's features,
/// the taxonomy with a meta box of its own and those of core's posts and pages.
fn classic_init() -> Result<(), SdkError> {
    for (hook, spec) in classic_spec() {
        match hook.as_str() {
            "@supports" => {
                for (_, feature) in entries(&spec) {
                    let feature = feature.trim_matches('"');
                    content::add_post_type_support("ext_record", feature)?;
                }
            }
            "@taxonomy" => {
                hooks::on_action("ext_label_box", Cb::LabelBox, 10, 2)?;
                content::register_taxonomy("ext_label", &["ext_record".to_string()], &spec)?;
            }
            "@core" => {
                for (_, taxonomy) in entries(&spec) {
                    let parts = entries(&taxonomy);
                    let part = |at: usize| parts.get(at).map_or("", |(_, raw)| raw.as_str());
                    let types = entries(part(1)).into_iter();
                    let types: Vec<String> = types
                        .map(|(_, name)| name.trim_matches('"').into())
                        .collect();
                    content::register_taxonomy(part(0).trim_matches('"'), &types, part(2))?;
                }
            }
            "media_buttons" | "dbx_post_advanced" | "do_meta_boxes" => {
                hooks::on_action(&hook, Cb::Classic, 10, 3)?;
            }
            hook if hook.starts_with("register_") => {}
            _ => hooks::on_filter(&hook, Cb::Classic, 10, 4)?,
        }
    }
    Ok(())
}

/// What an argument is in a text: an object's ID or name, an array's length.
fn told(arg: &Value) -> String {
    match arg {
        Value::Json(json) => {
            let id = member(json, "ID");
            let name = if id.is_empty() {
                member(json, "name")
            } else {
                id
            };
            match name.is_empty() {
                true => entries(json).len().to_string(),
                false => name.trim_matches('"').to_string(),
            }
        }
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        Value::Int(n) => n.to_string(),
        Value::Text(text) => text.clone(),
        _ => String::new(),
    }
}

/// What the hook running does by the option `ext_classic`.
fn classic_hook(args: Vec<Value>) -> Answer {
    let hook = hooks::current().unwrap_or_default();
    let Some((_, spec)) = classic_spec().into_iter().find(|(name, _)| *name == hook) else {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    };
    let value = args.first().cloned().unwrap_or(Value::Null);
    if hook == "dbx_post_advanced" || hook == "do_meta_boxes" {
        return classic_boxes(&hook, &spec, &args);
    }
    let scalar = match &value {
        Value::Bool(true) => "1".into(),
        Value::Bool(false) | Value::Json(_) => String::new(),
        value => told(value),
    };
    let expand = |raw: &str| {
        let mut text = raw.to_string();
        for n in 1..=3 {
            let arg = args.get(n).map(told).unwrap_or_default();
            text = text.replace(&format!("%{n}"), json::string(&arg).trim_matches('"'));
        }
        text.replace("%v", json::string(&scalar).trim_matches('"'))
    };
    match (spec.as_bytes().first(), &value) {
        (Some(b'"'), _) => text(parse_json(&expand(&spec)).map_or(String::new(), |t| t.text())),
        (Some(b'['), Value::Json(list)) => {
            let mut items = entries(list);
            items.extend(
                entries(&spec)
                    .into_iter()
                    .map(|(_, raw)| (String::new(), expand(&raw))),
            );
            let items: Vec<String> = items.into_iter().map(|(_, raw)| raw).collect();
            Ok(Value::Json(format!("[{}]", items.join(","))))
        }
        (Some(b'{'), Value::Json(object)) => {
            let mut members = entries(object);
            for (name, raw) in entries(&spec) {
                let at = members.iter().position(|(known, _)| *known == name);
                match (at, raw.as_str()) {
                    (Some(at), "null") => drop(members.remove(at)),
                    (Some(at), _) => members[at].1 = expand(&raw),
                    (None, "null") => {}
                    (None, _) => members.push((name, expand(&raw))),
                }
            }
            let members = members.iter();
            let members = members.map(|(name, raw)| format!("{}:{raw}", json::string(name)));
            let members: Vec<String> = members.collect();
            Ok(Value::Json(format!("{{{}}}", members.join(","))))
        }
        (Some(b't'), _) => Ok(Value::Bool(true)),
        (Some(b'f'), _) => Ok(Value::Bool(false)),
        _ => Ok(spec.parse().map_or(Value::Json(spec), Value::Int)),
    }
}

/// `dbx_post_advanced` and `do_meta_boxes`: the boxes the option adds there
/// and takes out.
fn classic_boxes(hook: &str, spec: &str, args: &[Value]) -> Answer {
    let context = args.get(1).and_then(Value::text).unwrap_or_default();
    let kind = match args.first() {
        Some(Value::Text(kind)) if hook == "do_meta_boxes" => kind.clone(),
        post => member(&json_of(post), "post_type").trim_matches('"').into(),
    };
    for (_, added) in entries(spec) {
        let words: Vec<&str> = added.trim_matches('"').split(' ').collect();
        let [when, id, place, priority] = words[..] else {
            return Err("a box of four words".into());
        };
        if when != "-" && when != context {
            continue;
        }
        let kinds = [kind.clone()];
        if priority == "gone" {
            admin::remove_meta_box(id, &kinds, place).map_err(why)?;
        } else {
            let title = format!("Ext {id}");
            admin::add_meta_box(id, &title, Cb::BoxPrint, &kinds, (place, priority))
                .map_err(why)?;
        }
    }
    Ok(Value::Null)
}

/// `ext_label`'s `meta_box_cb`, handed the post and the box.
fn label_box(args: Vec<Value>) -> Answer {
    let (post, shown) = (json_of(args.first()), json_of(args.get(1)));
    let said = |name: &str| member(&shown, name).trim_matches('"').to_string();
    text(format!(
        "<p>{} of post {}: {} {}</p><input type=\"text\" name=\"tax_input[ext_label]\" value=\"\" />",
        format::esc_html(&said("title")),
        member(&post, "ID"),
        said("id"),
        said("taxonomy")
    ))
}

/// The meta boxes in the `on` state of `ext_boxes` (SDK 0.10): two in each
/// context of the post editor, those of `init` and those its
/// `add_meta_boxes` callbacks add. In the `form` state it adds none and only
/// reads the form posted.
fn meta_boxes_init() -> Result<(), SdkError> {
    if matches!(options::get("ext_boxes"), Ok(Some(Value::Text(mode))) if mode == "form") {
        return hooks::on_action("admin_init", Cb::BoxesForm, 10, 0);
    }
    let posts = ["post".to_string()];
    let both = [
        "post".to_string(),
        "page".to_string(),
        "ext_record".to_string(),
    ];
    admin::add_meta_box(
        "ext_box_side",
        "Ext <em>Side</em> Box",
        Cb::BoxPrint,
        &posts,
        ("side", "high"),
    )?;
    admin::add_meta_box(
        "ext_box_normal",
        "Ext Normal Box",
        Cb::BoxPrint,
        &both,
        ("normal", ""),
    )?;
    // A box whose id core has, and one nobody granted.
    let _ = admin::add_meta_box("submitdiv", "Core", Cb::BoxPrint, &both, ("side", ""));
    let _ = admin::add_meta_box(
        "ext_box_secret",
        "Secret",
        Cb::BoxPrint,
        &["secret".to_string()],
        ("side", ""),
    );
    hooks::on_action("add_meta_boxes", Cb::BoxesAdd, 10, 2)?;
    hooks::on_action("add_meta_boxes_page", Cb::BoxesAddPage, 10, 1)?;
    hooks::on_action("admin_init", Cb::BoxesForm, 10, 0)?;
    hooks::on_action("save_post", Cb::BoxesSave, 10, 3)
}

/// `add_meta_boxes`: a box in the advanced context for both editors, and one
/// that is taken down again, which only its own can be.
fn boxes_add(args: Vec<Value>) -> Answer {
    let both = [
        "post".to_string(),
        "page".to_string(),
        "ext_record".to_string(),
    ];
    admin::add_meta_box(
        "ext_box_late",
        "Ext Late Box",
        Cb::BoxPrint,
        &both,
        ("advanced", "low"),
    )
    .map_err(why)?;
    admin::add_meta_box(
        "ext_box_adv",
        "Ext Advanced Box",
        Cb::BoxPrint,
        &both,
        ("advanced", "default"),
    )
    .map_err(why)?;
    admin::add_meta_box("ext_box_gone", "Gone", Cb::BoxPrint, &both, ("normal", ""))
        .map_err(why)?;
    admin::remove_meta_box("ext_box_gone", &both, "normal").map_err(why)?;
    // Core's own cannot be taken down, and the hook is not a place to add to a screen it is not.
    let _ = admin::remove_meta_box("submitdiv", &both, "side");
    let kind = args.first().and_then(Value::text).unwrap_or_default();
    admin::add_meta_box(
        "ext_box_normal_core",
        "Ext Core Box",
        Cb::BoxPrint,
        &[kind.to_string()],
        ("normal", "core"),
    )
    .map_err(why)?;
    Ok(Value::Null)
}

/// `add_meta_boxes_page`: a second box for the side of a page's editor.
fn boxes_add_page(_: Vec<Value>) -> Answer {
    let pages = ["page".to_string()];
    admin::add_meta_box(
        "ext_box_page_side",
        "Ext Page Box",
        Cb::BoxPrint,
        &pages,
        ("side", "low"),
    )
    .map_err(why)?;
    Ok(Value::Null)
}

/// What a box prints: a text field, the saved value, and its own nonce.
fn box_print(args: Vec<Value>) -> Answer {
    let post = match args.first() {
        Some(Value::Int(id)) => u64::try_from(*id).unwrap_or_default(),
        _ => 0,
    };
    let id = args.get(1).and_then(Value::text).unwrap_or_default();
    if id == "ext_box_adv"
        && matches!(options::get("ext_boxes"), Ok(Some(Value::Text(mode))) if mode == "fault")
    {
        return Err("this box fails".into());
    }
    let key = format!("_{id}");
    let kept = match meta::get(ObjectKind::Post, post, &key).map(|values| values.into_iter().next())
    {
        Ok(Some(Value::Text(kept))) => kept,
        _ => String::new(),
    };
    let nonce = auth::create_nonce(&format!("ext_box_{id}"));
    let value = format::esc_attr(&kept);
    text(format!(
        "<p>Box {id} of post {post}</p><input type=\"hidden\" name=\"{id}_nonce\" value=\"{nonce}\" /><input type=\"text\" name=\"{id}\" value=\"{value}\" />"
    ))
}

/// `save_post`: each box's field, kept in the post's meta when its nonce
/// and the user's capability check out, as the PHP plugin keeps them.
fn boxes_save(args: Vec<Value>) -> Answer {
    let id = match args.first() {
        Some(Value::Int(id)) => u64::try_from(*id).unwrap_or_default(),
        _ => 0,
    };
    let revision = matches!(args.get(1), Some(Value::Json(post)) if post.contains(r#""post_type":"revision""#));
    if revision
        || !auth::can(
            "edit_post",
            &[Value::Int(i64::try_from(id).unwrap_or_default())],
        )
    {
        return Ok(Value::Null);
    }
    let post = superglobals::post().map_err(why)?;
    for name in [
        "ext_box_side",
        "ext_box_normal",
        "ext_box_late",
        "ext_box_adv",
        "ext_box_normal_core",
        "ext_box_page_side",
    ] {
        let (Some(nonce), Some(value)) = (
            json_field(&post, &format!("{name}_nonce")),
            json_field(&post, name),
        ) else {
            continue;
        };
        if auth::verify_nonce(&nonce, &format!("ext_box_{name}")) != 0 {
            // Post meta takes slashed data, as `$_POST` is in PHP.
            let slashed = value
                .replace('\\', "\\\\")
                .replace('\'', "\\'")
                .replace('"', "\\\"");
            meta::update(
                ObjectKind::Post,
                id,
                &format!("_{name}"),
                &Value::Text(slashed),
                None,
            )
            .map_err(why)?;
        }
    }
    Ok(Value::Null)
}

/// The `file` state's pages: one named like a file (SDK 0.9), shown to
/// those with either capability, whose load action answers an export as a
/// download.
fn file_pages() -> Result<(), SdkError> {
    let file = "hyscribe-test-file.php";
    let title = "HyScribe Test File";
    admin::add_menu_page(
        title,
        title,
        "hyscribe_none|manage_options",
        file,
        Cb::FilePage,
        "",
        None,
    )?;
    admin::add_submenu_page(
        file,
        title,
        "File Tools",
        "manage_options",
        "hyscribe-test-file-sub.php",
        Cb::SubPage,
        None,
    )?;
    hooks::on_action("load-toplevel_page_hyscribe-test-file", Cb::FileLoad, 10, 0)
}

fn file_page(_: Vec<Value>) -> Answer {
    text(
        "<div class=\"wrap\"><h1>HyScribe Test File</h1><p id=\"ext-file\">ext-file</p></div>"
            .into(),
    )
}

/// `load-toplevel_page_hyscribe-test-file`: `ext_export` in the query is
/// answered with a CSV download, as a plugin's export is from `init`.
fn file_load(_: Vec<Value>) -> Answer {
    let get = superglobals::get().map_err(why)?;
    if posted_in(&get, "ext_export").is_some() {
        let headers = [
            ("Content-Type", "text/csv; charset=UTF-8"),
            ("Content-Disposition", "attachment; filename=\"ext.csv\""),
        ];
        rewrite::respond(200, &headers, b"id,name\n1,Ext\n").map_err(why)?;
    }
    Ok(Value::Null)
}

/// Settings of its own with a default that the REST API shows (SDK 0.10):
/// one by its option's name, one by a name and a schema.
fn shown_settings() -> Result<(), SdkError> {
    let group = "hyscribe_rest";
    let shown = r#"{"type":"integer","label":"Shown","description":"How many.","default":7,"show_in_rest":true}"#;
    admin::register_setting(group, "ext_shown", shown, None)?;
    let layout = r#"{"type":"object","default":{"cols":2},"show_in_rest":{"name":"ext_layout_rest","schema":{"properties":{"cols":{"type":"integer","minimum":1},"wide":{"type":"boolean"}}}}}"#;
    admin::register_setting(group, "ext_layout", layout, None)?;
    admin::register_setting(group, "ext_unshown", r#"{"default":"unshown"}"#, None)
}

fn addon_pages() -> Result<(), SdkError> {
    let parent = "hyscribe-test-top";
    let add = |slug| {
        admin::add_submenu_page(
            parent,
            "Add-on",
            "Add-on",
            "manage_options",
            slug,
            Cb::SubPage,
            None,
        )
    };
    add("ext-addon.php")?;
    add("hyscribe-test-admin")?;
    let title = "Extras";
    admin::add_management_page(title, title, "manage_options", "ext-extra", Cb::SubPage)?;
    admin::register_setting("addon_group", "ext_form_note", "{}", None)
}

fn admin_pages() -> Result<(), SdkError> {
    let top = "hyscribe-test-top";
    admin::add_menu_page(
        "HyScribe Test",
        "HyScribe Test",
        "read",
        top,
        Cb::TopPage,
        "",
        None,
    )?;
    let tools = "HyScribe Test Tools";
    admin::add_submenu_page(
        top,
        tools,
        "Tools",
        "manage_options",
        "hyscribe-test-sub",
        Cb::SubPage,
        None,
    )?;
    let settings = "HyScribe Test Settings";
    admin::add_options_page(
        settings,
        "HyScribe Test",
        "manage_options",
        "hyscribe-test",
        Cb::SettingsPage,
    )?;
    let title = "HyScribe Test Admin";
    admin::add_menu_page(
        title,
        title,
        "manage_options",
        "hyscribe-test-admin",
        Cb::AdminPage,
        "",
        None,
    )?;
    let string = "{\"type\":\"string\"}";
    admin::register_setting(
        "hyscribe_test",
        "ext_title",
        string,
        Some(Cb::Sanitize.into()),
    )?;
    let (main, page) = ("hyscribe_test_main", "hyscribe-test");
    // Each added twice: the second takes the first one's place.
    for _ in 0..2 {
        admin::add_settings_section(main, "Main", Some(Cb::Section.into()), page)?;
        let label = "{\"label_for\":\"ext_title\"}";
        admin::add_settings_field("ext_title", "Title", Cb::Field, page, main, label)?;
    }
    admin::add_settings_section("hyscribe_test_more", "", None, page)?;
    let class = "{\"class\":\"ext-row\"}";
    admin::add_settings_field(
        "ext_more",
        "More",
        Cb::More,
        page,
        "hyscribe_test_more",
        class,
    )?;
    admin::add_settings_section("hyscribe_test_empty", "Empty", None, page)
}

/// Whether `ext_hooks` is one of the shop's admin states, over the types of
/// `ext_catalog`: `store`, or `store-<what admin_init does>`.
fn store_on() -> bool {
    switched().is_some_and(|on| on.starts_with("store"))
}

/// The shop's admin: a reviews page under the products' menu, a type with
/// no screens and an `admin_init` of its own.
fn store_admin() -> Result<(), SdkError> {
    content::register_post_type("ext_closed", r#"{"public":true,"show_ui":false}"#)?;
    admin::add_submenu_page(
        "edit.php?post_type=ext_product",
        "Reviews",
        "Reviews",
        "moderate_comments",
        "hyscribe-test-reviews",
        Cb::StorePage,
        None,
    )?;
    hooks::on_action(
        "load-ext_product_page_hyscribe-test-reviews",
        Cb::StoreLoad,
        10,
        0,
    )?;
    hooks::on_action("admin_init", Cb::StoreOut, 10, 0)?;
    if switched().is_some_and(|on| on.starts_with("store-screen")) {
        for hook in STORE_LOADS {
            hooks::on_action(hook, Cb::StoreScreen, 10, 0)?;
        }
        for (hook, priority) in [
            ("admin_init", 11),
            ("admin_enqueue_scripts", 11),
            ("admin_footer", 10),
        ] {
            hooks::on_action(hook, Cb::StoreScreen, priority, 0)?;
        }
    }
    Ok(())
}

/// The core screens whose `load-` action the shop's admin is attached to.
const STORE_LOADS: [&str; 20] = [
    "load-index.php",
    "load-edit.php",
    "load-post.php",
    "load-page.php",
    "load-post-new.php",
    "load-page-new.php",
    "load-edit-tags.php",
    "load-categories.php",
    "load-term.php",
    "load-upload.php",
    "load-media-new.php",
    "load-edit-comments.php",
    "load-users.php",
    "load-user-new.php",
    "load-profile.php",
    "load-tools.php",
    "load-options-general.php",
    "load-options.php",
    "load-options-permalink.php",
    "load-plugins.php",
];

/// The current screen and what the page has of some styles and scripts, kept
/// for the end of the page; in `store-screen-<way>` a core screen ends there.
fn store_screen(_: Vec<Value>) -> Answer {
    let hook = hooks::current().unwrap_or_default();
    let way = switched().unwrap_or_default();
    if hook.starts_with("load-") {
        match way.as_str() {
            "store-screen-die" => admin::wp_die("<p>Shut.</p>", "Shut", 403),
            "store-screen-out" => {
                let to = urls::admin_url("profile.php", None).map_err(why)?;
                match hook.as_str() {
                    "load-profile.php" => Ok(()),
                    _ => admin::wp_safe_redirect(&to, 302),
                }
            }
            _ => Ok(()),
        }
        .map_err(why)?;
    }
    let screen = admin::get_current_screen().map_or("none".into(), |screen| {
        format!(
            "{}/{}/{}/{}/{}/{}",
            screen.id,
            screen.base,
            screen.action,
            screen.post_type,
            screen.taxonomy,
            u8::from(screen.is_block_editor)
        )
    });
    let mut seen = String::new();
    for (kind, handles) in [
        (
            AssetKind::Script,
            &[
                "common",
                "utils",
                "jquery",
                "ext-early",
                "wp-api-fetch",
                "none",
            ][..],
        ),
        (
            AssetKind::Style,
            &["admin-bar", "colors", "ext-early", "wp-components", "none"][..],
        ),
    ] {
        for handle in handles {
            seen.push(' ');
            for status in ["registered", "enqueued", "to_do", "done"] {
                let is = assets::is(kind, handle, status).map_err(why)?;
                seen.push(if is { '1' } else { '0' });
            }
        }
    }
    keep_note(&format!(
        "<p class=\"ext-screen\" title=\"{hook} {screen}{seen}\"></p>\n"
    ));
    match hook.as_str() {
        "admin_footer" => Ok(Value::Text(taken_notes())),
        _ => Ok(Value::Null),
    }
}

/// The page's own bulk action, behind its nonce, then back to the page.
fn store_load(_: Vec<Value>) -> Answer {
    let request = superglobals::request().map_err(why)?;
    let Some(action) = posted_in(&request, "action") else {
        return Ok(Value::Null);
    };
    let nonce = posted_in(&request, "_wpnonce").unwrap_or_default();
    if auth::verify_nonce(&nonce, "bulk-reviews") == 0 {
        admin::wp_die("The link you followed has expired.", "", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    let back = format!("edit.php?post_type=ext_product&page=hyscribe-test-reviews&done={action}");
    let back = urls::admin_url(&back, None).map_err(why)?;
    admin::wp_safe_redirect(&back, 302).map_err(why)?;
    Ok(Value::Null)
}

/// `admin_init`: out of the admin, as a shop sends its customers.
fn store_out(_: Vec<Value>) -> Answer {
    let on = switched().unwrap_or_default();
    let run = || match on.as_str() {
        "store-out" if !auth::can("edit_posts", &[]) => {
            admin::wp_safe_redirect(&urls::home_url("/?ext-account", None)?, 302)
        }
        "store-all" => admin::wp_safe_redirect(&urls::home_url("/?ext-account", None)?, 302),
        "store-away" => admin::wp_safe_redirect("https://evil.test/x", 302),
        "store-die" => admin::wp_die("<p>Closed.</p>", "Closed", 403),
        _ => Ok(()),
    };
    run().map_err(why)?;
    Ok(Value::Null)
}

/// A style for print over another and a footer script, their version the
/// post being edited.
fn store_enqueue() -> Result<(), SdkError> {
    // A screen that edits no post has none to answer.
    let post = context::get_the_id().unwrap_or(None).unwrap_or(0);
    let asset = |kind, handle: &str, deps: &[&str], placement: &str| Asset {
        kind,
        handle: handle.into(),
        src: "css/admin.css".into(),
        deps: deps.iter().map(|dep| (*dep).into()).collect(),
        version: Some(format!("p{post}")),
        placement: placement.into(),
    };
    assets::register(&asset(AssetKind::Style, "ext-base", &[], "all"))?;
    assets::register(&asset(
        AssetKind::Style,
        "ext-early",
        &["ext-base"],
        "print",
    ))?;
    assets::enqueue(AssetKind::Style, "ext-early")?;
    assets::register(&asset(AssetKind::Script, "ext-early", &[], "true"))?;
    assets::enqueue(AssetKind::Script, "ext-early")
}

/// The reviews page, which enqueues while it prints.
fn store_page(_: Vec<Value>) -> Answer {
    let run = || -> Result<String, SdkError> {
        let asset = |kind, placement: &str| Asset {
            kind,
            handle: "ext-late".into(),
            src: "css/admin.css".into(),
            deps: Vec::new(),
            version: Some("1.0".into()),
            placement: placement.into(),
        };
        assets::register(&asset(AssetKind::Style, "screen and (min-width:9px)"))?;
        assets::enqueue(AssetKind::Style, "ext-late")?;
        assets::register(&asset(AssetKind::Script, "false"))?;
        assets::enqueue(AssetKind::Script, "ext-late")?;
        if posted_in(&superglobals::get()?, "media").is_some() {
            admin::enqueue_media(None)?;
        }
        let mut found = String::new();
        for name in ["hirt", "S", "%", "", "none"] {
            let terms = reads::get_terms(&format!(
                r#"{{"taxonomy":"ext_product_cat","hide_empty":false,"fields":"ids","number":100,"name__like":"{name}"}}"#
            ))?;
            let Value::Json(terms) = terms else {
                continue;
            };
            found.push_str(&format!("<p class=\"ext-found\" title='{terms}'></p>"));
        }
        let field = hyscribe_sdk::wp::wp_nonce_field("bulk-reviews", "_wpnonce", true)?;
        let max = hyscribe_sdk::site::wp_max_upload_size()?;
        Ok(format!(
            "<div class=\"wrap\"><h1>Reviews</h1>{field}{found}<i id=\"max\">{max}</i></div>"
        ))
    };
    text(run().map_err(why)?)
}

/// The catalogue state `ext_catalog` names: the main query changes
/// WooCommerce's catalogue makes, over the posts and its lookup table.
fn catalog() -> String {
    match options::get("ext_catalog") {
        Ok(Some(Value::Text(state))) => state
            .strip_prefix("sticky-")
            .map_or(state.clone(), String::from),
        _ => String::new(),
    }
}

/// The posts' lookup table, as WooCommerce's product meta lookup: the
/// prices, sales and ratings by post.
const LOOKUP: [&str; 6] = [
    "product_id",
    "min_price",
    "max_price",
    "total_sales",
    "average_rating",
    "rating_count",
];

fn lookup_join(left: bool) -> Result<(), SdkError> {
    main_query::add_join("ext_lookup", "lookup", "product_id", &LOOKUP, left)
}

/// What each call answered, kept in `ext_ran` for the host's tests.
fn ran(steps: &[&dyn Debug]) -> Answer {
    let all: Vec<String> = steps.iter().map(|step| format!("{step:?}")).collect();
    let mut kept = match options::get("ext_ran") {
        Ok(Some(Value::Text(kept))) => kept,
        _ => String::new(),
    };
    kept.push_str(&all.join(" "));
    kept.push('|');
    options::set("ext_ran", &Value::Text(kept), None).map_err(why)?;
    Ok(Value::Null)
}

/// `pre_get_posts`: the catalogue's vars on the main query.
fn catalog_query(_: Vec<Value>) -> Answer {
    if lists_on() && context::is_admin().map_err(why)? {
        return list_query();
    }
    let state = catalog();
    if state == "probe" {
        let long = "v".repeat(65);
        let secret = Value::Json(r#"[{"key":"_secret","value":"1"}]"#.into());
        let hidden = Value::Json(r#"[{"taxonomy":"ext_none","terms":[1]}]"#.into());
        let nested = r#"{"relation":"OR","0":[{"taxonomy":"ext_none","terms":[1]}]}"#;
        let first = ran(&[
            &main_query::get("paged"),
            &main_query::get("posts_per_page"),
            &main_query::is("is_home"),
            &main_query::is("is_search"),
            &main_query::is("is_nothing"),
            &main_query::set("refused", &Value::Int(1)),
            &main_query::set(&long, &Value::Int(1)),
            &main_query::set("meta_query", &secret),
            &main_query::set("tax_query", &hidden),
            &main_query::set("tax_query", &Value::Json(nested.into())),
            &main_query::set("posts_per_page", &Value::Int(3)),
            &main_query::get("posts_per_page"),
            &main_query::set(&"v".repeat(64), &Value::Int(1)),
            &main_query::set("ext_big", &Value::Text("a".repeat(64 << 10))),
            &main_query::set("ext_bigger", &Value::Text("a".repeat((64 << 10) + 1))),
            &main_query::set("s", &Value::Text("x".into())),
            &main_query::set("ext_json", &Value::Json("{".into())),
            &lookup_join(true),
        ]);
        // At most 64 vars are set; one set already may be set again.
        let set = |i: usize| main_query::set(&format!("ext_{i}"), &Value::Int(1)).is_ok();
        let kept = (0..64).filter(|&i| set(i)).count();
        ran(&[&kept, &main_query::set("ext_0", &Value::Int(2))])?;
        return first;
    }
    if state == "others" {
        let set = |name: &str, value: &str| main_query::set(name, &Value::Text(value.into()));
        let taxes = |terms: &str| {
            let clause = format!(r#"[{{"taxonomy":"ext_none","terms":{terms}}}]"#);
            main_query::set("tax_query", &Value::Json(clause))
        };
        let own = Value::Json(r#"[{"key":"_ext"}]"#.into());
        // What another extension asks for is left, never changed.
        return ran(&[
            &set("meta_value", "2"),
            &set("meta_compare", "!="),
            &set("orderby", "meta_value"),
            &set("order", "ASC"),
            &main_query::set("meta_query", &own),
            &taxes("[2]"),
            &set("meta_key", "_secret"),
            &taxes("[1]"),
            &main_query::set("post__in", &Value::Json("[1]".into())),
            &set("meta_key", ""),
            &set("orderby", "title"),
        ]);
    }
    if state == "only" {
        main_query::set("post__in", &Value::Json("[851]".into())).map_err(why)?;
        return Ok(Value::Null);
    }
    if state == "personal" {
        superglobals::cookie("ext_pref").map_err(why)?;
        return Ok(Value::Null);
    }
    if state == "vars" {
        return answer_vars();
    }
    if state == "caps" {
        // 250 clauses fit a query's 256; ten more do not.
        let clause = r#"{"taxonomy":"category","field":"term_id","terms":[1]}"#;
        let many = |n: usize| Value::Json(format!("[{}]", vec![clause; n].join(",")));
        return ran(&[
            &main_query::set("tax_query", &many(250)),
            &main_query::set("tax_query", &many(10)),
        ]);
    }
    if !main_query::is("is_main_query").map_err(why)? {
        return Ok(Value::Null);
    }
    let set = |name: &str, value: Value| main_query::set(name, &value).map_err(why);
    match state.as_str() {
        "price" | "price-desc" | "popularity" | "rating" | "filter" => {
            let orderby = state.split('-').next().unwrap_or_default();
            set("orderby", Value::Text(orderby.into()))?;
            set(
                "order",
                Value::Text(if state == "price-desc" { "DESC" } else { "ASC" }.into()),
            )?;
            set("meta_key", Value::Text(String::new()))?;
            set("wc_query", Value::Text("product_query".into()))?;
            set("post__in", Value::Json("[]".into()))?;
        }
        "hide" => {
            let hidden = r#"[{"taxonomy":"post_tag","field":"term_taxonomy_id","terms":[861],"operator":"NOT IN"}]"#;
            set("tax_query", Value::Json(hidden.into()))?;
            set("posts_per_page", Value::Int(2))?;
            set("orderby", Value::Text("title".into()))?;
            set("order", Value::Text("ASC".into()))?;
        }
        "any" => {
            let terms = r#"{"relation":"OR","0":{"taxonomy":"post_tag","terms":[860]},
                "1":{"relation":"AND","0":{"taxonomy":"category","field":"name","terms":"Uncategorized"},
                "1":{"taxonomy":"post_tag","operator":"NOT EXISTS"}}}"#;
            set("tax_query", Value::Json(terms.into()))?;
            let meta = r#"{"relation":"OR","0":{"key":"_ext","value":"x"},
                "1":{"key":"_ext","compare":"NOT EXISTS"}}"#;
            set("meta_query", Value::Json(meta.into()))?;
        }
        "any-tag" => {
            let terms = r#"{"relation":"OR","0":{"taxonomy":"post_tag","terms":[860]}}"#;
            set("tax_query", Value::Json(terms.into()))?;
        }
        "terms" => {
            let terms = r#"[{"taxonomy":"category","field":"slug","terms":["uncategorized"]},
                {"taxonomy":"post_tag","terms":[860],"operator":"NOT IN"}]"#;
            set("tax_query", Value::Json(terms.into()))?;
            set(
                "meta_query",
                Value::Json(r#"[{"key":"_ext","value":"x"}]"#.into()),
            )?;
            set("post__in", Value::Json("[851,853,858]".into()))?;
            set("order", Value::Text("ASC".into()))?;
        }
        "per-page" => {
            set("posts_per_page", Value::Int(3))?;
            set("orderby", Value::Text("menu_order title".into()))?;
            set("order", Value::Text("ASC".into()))?;
        }
        _ => {}
    }
    Ok(Value::Null)
}

/// `get()`'s answers and the conditional tags that hold, as JSON in
/// `ext_vars`, in the shape the PHP plugin sends in `X-Mq-Vars`.
fn answer_vars() -> Answer {
    const NAMES: [&str; 43] = [
        "paged",
        "posts_per_page",
        "orderby",
        "order",
        "s",
        "cat",
        "p",
        "page_id",
        "year",
        "monthnum",
        "m",
        "post_type",
        "post_status",
        "nopaging",
        "offset",
        "meta_key",
        "author",
        "name",
        "tag",
        "category_name",
        "feed",
        "ignore_sticky_posts",
        "no_found_rows",
        "unset_var",
        "day",
        "w",
        "hour",
        "minute",
        "second",
        "menu_order",
        "attachment_id",
        "post_parent",
        "fields",
        "error",
        "preview",
        "embed",
        "tag_id",
        "author_name",
        "category__in",
        "post__in",
        "tag__in",
        "author__in",
        "post__not_in",
    ];
    const TAGS: [&str; 20] = [
        "is_home",
        "is_front_page",
        "is_archive",
        "is_search",
        "is_feed",
        "is_paged",
        "is_category",
        "is_tag",
        "is_tax",
        "is_author",
        "is_date",
        "is_year",
        "is_month",
        "is_day",
        "is_post_type_archive",
        "is_singular",
        "is_single",
        "is_page",
        "is_attachment",
        "is_404",
    ];
    let quoted = |text: &str| json::string(text);
    let mut vars = Vec::new();
    for name in NAMES {
        let value = match main_query::get(name).map_err(why)? {
            Value::Null => "null".to_string(),
            Value::Bool(on) => on.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Float(n) => n.to_string(),
            Value::Text(text) => quoted(&text),
            Value::Json(json) => json,
        };
        vars.push(format!("{}:{value}", quoted(name)));
    }
    for name in ["ext_product", "ext_product_tag", "ext_ctx"] {
        if let Value::Text(text) = main_query::get(name).map_err(why)?
            && !text.is_empty()
        {
            vars.push(format!("{}:{}", quoted(name), quoted(&text)));
        }
    }
    let mut held = Vec::new();
    let mut global = vec![
        quoted(&format!("uri={}", context::request_uri().map_err(why)?)).replace('/', "\\/"),
        quoted(&format!(
            "rtl={}",
            u8::from(context::is_rtl().map_err(why)?)
        )),
        quoted(&format!(
            "hash={}",
            format::wp_hash("a").map_err(why)?.len()
        )),
    ];
    for tag in TAGS {
        if main_query::is(tag).map_err(why)? {
            held.push(quoted(tag));
        }
        if context::is(tag, &[]).map_err(why)? {
            global.push(quoted(tag));
        }
    }
    let json = format!(
        "{{\"vars\":{{{}}},\"flags\":[{}],\"global\":[{}]}}",
        vars.join(","),
        held.join(","),
        global.join(",")
    );
    options::set("ext_vars", &Value::Text(json), None).map_err(why)?;
    Ok(Value::Null)
}

/// `posts_where`: the price filter's range, in `filter`.
fn catalog_where(args: Vec<Value>) -> Answer {
    let value = args.into_iter().next().unwrap_or(Value::Null);
    if lists_on() && context::is_admin().map_err(why)? {
        return list_where().map(|()| value);
    }
    match catalog().as_str() {
        "probe" => {
            let list = Value::Json("[1,2]".into());
            ran(&[
                &main_query::add_where("lookup.min_price", ">=", &Value::Float(1.5)),
                &main_query::add_where("ID", "IN", &list),
                &main_query::add_where("post_password", "=", &Value::Int(1)),
                &main_query::add_where("ID", "REGEXP", &Value::Int(1)),
                &main_query::add_where("ID", "IN", &Value::Int(1)),
                &main_query::add_where("ID", "=", &Value::Json("{".into())),
                &main_query::set("paged", &Value::Int(1)),
            ])?;
            let (low, high) = (Value::Float(1.5), Value::Int(9));
            let range = [("min_price", ">=", &low), ("MIN_PRICE", "<", &high)];
            let own = |conditions: &[(&str, &str, &Value)], child: &str| {
                main_query::add_where_children("ext_lookup", "product_id", conditions, child)
            };
            ran(&[
                &own(&range, "ext_item"),
                &own(&range, "post"),
                &own(&range, "ext_gadget"),
                &own(&[], "ext_item"),
                &own(&[("nothing", "=", &high)], "ext_item"),
                &own(&[("min_price", "~", &high)], "ext_item"),
                &own(&[("min_price", "IN", &high)], "ext_item"),
                &own(&[("min_price", "=", &Value::Json("{".into()))], "ext_item"),
                &main_query::add_where_children("ext_none", "id", &range, "ext_item"),
            ])?;
        }
        // Six more conditions fit the query's 256, the seventh does not.
        "caps" => {
            let one = || main_query::add_where("ID", ">", &Value::Int(0));
            let price = [("min_price", ">", &Value::Int(0))];
            let child =
                || main_query::add_where_children("ext_lookup", "product_id", &price, "ext_item");
            ran(&[
                &one(),
                &one(),
                &one(),
                &one(),
                &one(),
                &one(),
                &one(),
                &child(),
            ])?;
        }
        // A join that never comes: the query finds nothing.
        "dangling" => main_query::add_where("gone.x", "=", &Value::Int(1)).map_err(why)?,
        "filter" if main_query::is("is_main_query").map_err(why)? => {
            main_query::add_where("lookup.min_price", "<=", &Value::Float(20.0)).map_err(why)?;
            main_query::add_where("lookup.max_price", ">=", &Value::Int(10)).map_err(why)?;
        }
        _ => {}
    }
    Ok(value)
}

/// `posts_join`: the lookup table, in `filter`.
fn catalog_join(args: Vec<Value>) -> Answer {
    let value = args.into_iter().next().unwrap_or(Value::Null);
    match catalog().as_str() {
        "probe" => {
            ran(&[
                &lookup_join(true),
                &lookup_join(false),
                &main_query::add_join("ext_lookup", "other", "product_id", &["nothing"], false),
                &main_query::add_join(
                    "ext_lookup",
                    "bad name",
                    "product_id",
                    &["min_price"],
                    false,
                ),
                &main_query::add_join("ext_none", "none", "id", &["id"], false),
                &main_query::add_join(
                    "comments",
                    "c",
                    "comment_post_ID",
                    &["comment_author_email"],
                    false,
                ),
            ])?;
        }
        "filter" if main_query::is("is_main_query").map_err(why)? => {
            lookup_join(true).map_err(why)?
        }
        _ => {}
    }
    Ok(value)
}

/// `posts_orderby`: in `probe`, an order of its join's and the posts' columns.
fn catalog_order(args: Vec<Value>) -> Answer {
    let value = args.into_iter().next().unwrap_or(Value::Null);
    if catalog() == "probe" {
        ran(&[
            &main_query::set_orderby(&[("lookup.min_price", false), ("ID", true)]),
            &main_query::set_orderby(&[]),
            &main_query::set_orderby(&[("lookup.nothing", true)]),
            &main_query::set_orderby(&[("ID", true), ("bad name", true)]),
        ])?;
    }
    Ok(value)
}

/// `posts_clauses`: WooCommerce's orders by price, popularity and rating
/// over its lookup table.
fn catalog_clauses(args: Vec<Value>) -> Answer {
    let value = args.into_iter().next().unwrap_or(Value::Null);
    let state = catalog();
    if state == "empty" && main_query::is("is_singular").map_err(why)? {
        main_query::add_where("ID", "=", &Value::Int(0)).map_err(why)?;
    }
    if state == "probe" {
        ran(&[
            &main_query::get("posts_per_page"),
            &main_query::get("orderby"),
        ])?;
        return Ok(value);
    }
    let order: &[(&str, bool)] = match state.as_str() {
        "price" => &[("lookup.min_price", true), ("lookup.product_id", true)],
        "price-desc" => &[("lookup.max_price", false), ("lookup.product_id", false)],
        "popularity" => &[("lookup.total_sales", false), ("lookup.product_id", false)],
        "rating" => &[
            ("lookup.average_rating", false),
            ("lookup.rating_count", false),
            ("lookup.product_id", false),
        ],
        _ => return Ok(value),
    };
    if main_query::is("is_main_query").map_err(why)? {
        lookup_join(true).map_err(why)?;
        main_query::set_orderby(order).map_err(why)?;
    }
    Ok(value)
}

fn why(e: SdkError) -> String {
    match e {
        SdkError::Denied(why) | SdkError::Invalid(why) | SdkError::Failed(why) => why,
    }
}

impl Plugin for Guest {
    fn init() -> Result<(), String> {
        // As a runtime seeds its hashes before anything else runs.
        random::random_bytes(16).map_err(why)?;
        if switched().as_deref() == Some("addon")
            && matches!(options::get("ext_title"), Err(SdkError::Denied(_)))
        {
            return addon_pages().map_err(why);
        }
        // A copy whose manifest leaves the catalogue's option out is a
        // duplicator alone, beside the one that registers the types.
        if matches!(options::get("ext_catalog"), Err(SdkError::Denied(_)))
            && hooks::on_action("wp_ajax_ext_duplicate", Cb::AjaxDuplicate, 10, 1).is_ok()
        {
            return Ok(());
        }
        // States whose `init` attaches named hooks only, or fails after them:
        // `start:<trap|spin|grow|err|only>[:<hook>,...]`.
        if let Some(rest) = switched().as_deref().and_then(|s| s.strip_prefix("start:")) {
            let (kind, hooks) = rest.split_once(':').unwrap_or((rest, ""));
            for hook in hooks.split(',').filter(|hook| !hook.is_empty()) {
                hooks::on_filter(hook, Cb::Echo, 10, 99).map_err(why)?;
            }
            return match kind {
                "trap" => trap(Vec::new()).map(|_| ()),
                "spin" => spin(Vec::new()).map(|_| ()),
                "grow" => grow(vec![Value::Int(64)]).map(|_| ()),
                "err" => Err("start failed".into()),
                _ => Ok(()),
            };
        }
        // There are no settings errors before a request.
        let _ = (admin::get_settings_errors(""), admin::settings_errors(""));
        for &(hook, callback, priority, accepted) in FILTERS {
            hooks::on_filter(hook, callback, priority, accepted).map_err(why)?;
        }
        hooks::on_action("ext_action", Cb::Seen, 10, 2).map_err(why)?;
        for (hook, callback) in [
            ("init", Cb::InitSeen),
            ("wp_body_open", Cb::BodyOpen),
            ("wp_footer", Cb::FootMark),
            ("login_head", Cb::LoginHead),
            ("login_footer", Cb::LoginFoot),
            ("wp_ajax_ext_hooks", Cb::AjaxHooks),
            ("wp_ajax_nopriv_ext_hooks", Cb::AjaxHooks),
        ] {
            hooks::on_action(hook, callback, 10, 0).map_err(why)?;
        }
        hooks::on_action("ext_tally_count", Cb::Tally, 10, 2).map_err(why)?;
        hooks::on_action("ext_tally_set", Cb::TallySet, 10, 2).map_err(why)?;
        let held = r#"{"label":"Held","public":false,"exclude_from_search":true,"show_in_admin_all_list":false,"show_in_admin_status_list":false,"label_count":["Held (%s)","Held (%s)"]}"#;
        content::register_post_status("ext_hold", held).map_err(why)?;
        content::register_post_status("ext_closed", r#"{"label":"Closed"}"#).map_err(why)?;
        hooks::on_action("ext_event", Cb::Event, 10, 1).map_err(why)?;
        if switched().is_some_and(|s| s.starts_with("mail-hooks") || s.starts_with("mail-subject"))
        {
            let filters = [
                "wp_mail",
                "pre_wp_mail",
                "wp_mail_from",
                "wp_mail_from_name",
                "wp_mail_content_type",
                "wp_mail_charset",
            ];
            for hook in filters {
                hooks::on_filter(hook, Cb::MailHook, 10, 99).map_err(why)?;
            }
            for hook in ["wp_mail_succeeded", "wp_mail_failed"] {
                hooks::on_action(hook, Cb::MailHook, 10, 99).map_err(why)?;
            }
        }
        if switched().as_deref() == Some("traced") {
            for (hook, accepted) in [
                ("get_archives_link", 7),
                ("get_comment_date", 3),
                ("get_comment_time", 5),
                ("attachment_link", 2),
            ] {
                hooks::on_filter(hook, Cb::Traced, 10, accepted).map_err(why)?;
            }
        }
        if switched().as_deref() == Some("titles") {
            hooks::on_filter("the_title", Cb::Titled, 10, 2).map_err(why)?;
        }
        if switched().as_deref() == Some("personal") {
            for (hook, callback, accepted) in [
                ("wp_privacy_personal_data_exporters", Cb::Exporters, 1),
                ("wp_privacy_personal_data_erasers", Cb::Erasers, 1),
                ("ext_export_orders", Cb::ExportOrders, 2),
                ("ext_export_bad", Cb::ExportBad, 2),
                ("ext_export_last", Cb::ExportLast, 2),
                ("ext_erase_orders", Cb::EraseOrders, 2),
                ("ext_erase_bad", Cb::EraseBad, 2),
                ("ext_erase_last", Cb::EraseLast, 2),
            ] {
                hooks::on_filter(hook, callback, 10, accepted).map_err(why)?;
            }
            hooks::on_action("admin_init", Cb::Policies, 10, 0).map_err(why)?;
        }
        if switched().as_deref() == Some("traced-footer") {
            hooks::on_filter("emoji_svg_url", Cb::Traced, 10, 1).map_err(why)?;
            for (hook, callback, priority) in [
                ("wp_footer", Cb::FooterNineteen, 19),
                ("wp_footer", Cb::FooterTwentyOne, 21),
                ("wp_print_footer_scripts", Cb::ScriptsFive, 5),
                ("wp_print_footer_scripts", Cb::ScriptsEleven, 11),
            ] {
                hooks::on_action(hook, callback, priority, 0).map_err(why)?;
            }
        }
        if switched().as_deref() == Some("traced-more") {
            for (hook, accepted) in [
                ("wp_list_categories", 2),
                ("widget_tag_cloud_args", 2),
                ("widget_custom_html_content", 3),
                ("embed_defaults", 2),
                ("wp_resource_hints", 2),
                ("wp_get_attachment_metadata", 2),
                ("frontpage_template", 3),
                ("get_the_author_display_name", 3),
                ("get_the_author_description", 3),
                ("get_the_author_user_description", 3),
            ] {
                hooks::on_filter(hook, Cb::Noted, 10, accepted).map_err(why)?;
            }
            hooks::on_filter("wp_resource_hints", Cb::NotedHints, 11, 2).map_err(why)?;
            hooks::on_filter("wp_get_custom_css", Cb::NotedCss, 10, 2).map_err(why)?;
            for hook in ["wp_theme_json_data_theme", "wp_theme_json_data_user"] {
                hooks::on_filter(hook, Cb::NotedJson, 10, 1).map_err(why)?;
            }
            hooks::on_action("wp_footer", Cb::NotesFlush, 98, 0).map_err(why)?;
            hooks::on_action("login_enqueue_scripts", Cb::LoginScripts, 10, 0).map_err(why)?;
            hooks::on_action("register_form", Cb::RegisterForm, 10, 0).map_err(why)?;
        }
        attach_named().map_err(why)?;
        if switched().as_deref() == Some("frame") {
            frame().map_err(why)?;
        }
        attach_user_hooks().map_err(why)?;
        if switched().as_deref() == Some("checks") {
            for hook in ["login_form", "lostpassword_form", "comment_form"] {
                hooks::on_action(hook, Cb::CheckField, 10, 0).map_err(why)?;
            }
            for (hook, callback) in [
                ("login_form_top", Cb::CheckTop),
                ("login_form_middle", Cb::CheckMiddle),
                ("login_form_bottom", Cb::CheckBottom),
            ] {
                hooks::on_filter(hook, callback, 10, 2).map_err(why)?;
            }
            hooks::on_filter("authenticate", Cb::CheckLogin, 30, 3).map_err(why)?;
            hooks::on_filter("lostpassword_errors", Cb::CheckLost, 10, 2).map_err(why)?;
            hooks::on_action("pre_comment_on_post", Cb::CheckComment, 10, 1).map_err(why)?;
        }
        match switched().as_deref() {
            Some("checks-user") => {
                hooks::on_filter("wp_authenticate_user", Cb::HeldUser, 10, 2).map_err(why)?;
                hooks::on_action("wp_login_failed", Cb::HeldFailed, 10, 2).map_err(why)?;
                hooks::on_filter("login_errors", Cb::HeldErrors, 10, 1).map_err(why)?;
                hooks::on_action("resetpass_form", Cb::HeldReset, 10, 1).map_err(why)?;
            }
            Some("checks-fault") => {
                hooks::on_filter("authenticate", Cb::Trap, 30, 3).map_err(why)?
            }
            Some("checks-first") => {
                hooks::on_filter("authenticate", Cb::CheckFirst, 30, 3).map_err(why)?;
            }
            Some("commenter") => {
                hooks::on_action("pre_comment_on_post", Cb::Commenter, 10, 1).map_err(why)?;
                hooks::on_filter("preprocess_comment", Cb::Commenter, 10, 1).map_err(why)?;
                hooks::on_action("wp_insert_comment", Cb::Commenter, 10, 1).map_err(why)?;
                hooks::on_action("comment_post", Cb::Commenter, 10, 1).map_err(why)?;
            }
            Some("checks-low") => {
                hooks::on_action("pre_comment_on_post", Cb::CheckLow, 10, 1).map_err(why)?
            }
            Some("checks-read") => {
                hooks::on_filter("authenticate", Cb::CheckRead, 30, 3).map_err(why)?;
                hooks::on_filter("lostpassword_errors", Cb::CheckRead, 10, 2).map_err(why)?;
            }
            _ => {}
        }
        if switched().as_deref() == Some("scripts-tagged") {
            hooks::on_filter("script_loader_tag", Cb::Traced, 10, 3).map_err(why)?;
        }
        for (callback, priority) in [(Cb::HeadZero, 0), (Cb::HeadOne, 1), (Cb::HeadTen, 10)] {
            hooks::on_action("wp_head", callback, priority, 0).map_err(why)?;
        }
        for (hook, accepted) in [
            ("comment_form_before", 0),
            ("comment_form_top", 0),
            ("comment_form_before_fields", 0),
            ("comment_form_after_fields", 0),
            ("comment_form_after", 0),
            ("comment_form_must_log_in_after", 0),
            ("comment_form_comments_closed", 0),
            ("comment_form", 1),
            ("comment_form_logged_in_after", 2),
        ] {
            hooks::on_action(hook, Cb::CformAction, 10, accepted).map_err(why)?;
        }
        if switched().as_deref() == Some("locale") {
            for hook in ["wp_head", "wp_ajax_ext_locale", "wp_ajax_nopriv_ext_locale"] {
                hooks::on_action(hook, Cb::Locale, 5, 0).map_err(why)?;
            }
        }
        if switched().as_deref() == Some("kinds") {
            for (hook, callback, priority) in [
                ("send_headers", Cb::KindsHeaders, 5),
                ("wp", Cb::KindsWp, 5),
                ("template_redirect", Cb::KindsEarly, 2),
                ("template_redirect", Cb::KindsLate, 30),
                ("wp_head", Cb::KindsHead, 5),
            ] {
                hooks::on_action(hook, callback, priority, 0).map_err(why)?;
            }
        }
        for hook in ["comments_open", "pings_open"] {
            hooks::on_filter(hook, Cb::OpenLate, 20, 2).map_err(why)?;
            hooks::on_filter(hook, Cb::OpenEarly, 5, 1).map_err(why)?;
        }
        hooks::on_filter("get_comments_number", Cb::CommentsNumber, 20, 2).map_err(why)?;
        hooks::on_filter("post_password_required", Cb::PassLate, 20, 2).map_err(why)?;
        hooks::on_filter("post_password_required", Cb::PassEarly, 10, 2).map_err(why)?;
        for hook in [
            "comment_closed",
            "comment_on_trash",
            "comment_on_draft",
            "comment_on_password_protected",
        ] {
            hooks::on_action(hook, Cb::Refused, 10, 1).map_err(why)?;
        }
        hooks::on_action("save_post_ext_item", Cb::Saved, 10, 3).map_err(why)?;
        hooks::on_action("comment_post", Cb::ReviewRating, 1, 1).map_err(why)?;
        hooks::on_action("wp_enqueue_scripts", Cb::Scripts, 10, 0).map_err(why)?;
        hooks::on_action("enqueue_block_assets", Cb::BlockAssets, 10, 0).map_err(why)?;
        hooks::on_filter("pre_render_block", Cb::PreRender, 10, 3).map_err(why)?;
        for (hook, callback) in [
            ("admin_enqueue_scripts", Cb::AdminEnqueue),
            ("enqueue_block_editor_assets", Cb::EditorEnqueue),
            ("admin_head", Cb::AdminHead),
            ("load-toplevel_page_hyscribe-test-top", Cb::Load),
            ("admin_notices", Cb::AdminNotices),
            ("all_admin_notices", Cb::AllAdminNotices),
            ("admin_footer", Cb::AdminFooter),
            (
                "admin_print_styles-toplevel_page_hyscribe-test-top",
                Cb::PageStyles,
            ),
            (
                "admin_print_scripts-toplevel_page_hyscribe-test-top",
                Cb::PageScripts,
            ),
            ("admin_head-toplevel_page_hyscribe-test-top", Cb::PageHead),
            (
                "admin_print_footer_scripts-toplevel_page_hyscribe-test-top",
                Cb::PageFooterScripts,
            ),
            (
                "admin_footer-toplevel_page_hyscribe-test-top",
                Cb::PageFooter,
            ),
            ("admin_head-plugins.php", Cb::CoreHead),
            ("admin_footer-plugins.php", Cb::CoreFooter),
        ] {
            hooks::on_action(hook, callback, 10, 1).map_err(why)?;
        }
        for (hook, callback, accepted) in [
            ("manage_ext_product_posts_columns", Cb::ProductColumns, 1),
            ("manage_ext_coupon_posts_columns", Cb::CouponColumns, 1),
            ("manage_edit-ext_product_sortable_columns", Cb::Sortable, 1),
            ("list_table_primary_column", Cb::Primary, 2),
            ("post_row_actions", Cb::RowActions, 2),
            ("bulk_actions-edit-ext_product", Cb::BulkActions, 1),
            ("views_edit-ext_product", Cb::Views, 1),
            ("disable_months_dropdown", Cb::NoMonths, 2),
            ("default_hidden_columns", Cb::HiddenColumns, 2),
            ("get_search_query", Cb::SearchLabel, 1),
        ] {
            hooks::on_filter(hook, callback, 10, accepted).map_err(why)?;
        }
        for (hook, callback, accepted) in [
            ("manage_ext_product_posts_custom_column", Cb::ProductCell, 2),
            ("manage_ext_coupon_posts_custom_column", Cb::CouponCell, 2),
            ("restrict_manage_posts", Cb::Restrict, 2),
            ("quick_edit_custom_box", Cb::QuickBox, 3),
            ("bulk_edit_custom_box", Cb::BulkBox, 2),
        ] {
            hooks::on_action(hook, callback, 10, accepted).map_err(why)?;
        }
        hooks::on_filter(
            "plugin_action_links_hyscribe-test/hyscribe-test.php",
            Cb::ActionLinks,
            10,
            1,
        )
        .map_err(why)?;
        hooks::on_filter("plugin_row_meta", Cb::RowMeta, 10, 2).map_err(why)?;
        hooks::on_filter("ext_users", Cb::Users, 10, 1).map_err(why)?;
        hooks::on_action("restrict_manage_users", Cb::UsersControls, 10, 1).map_err(why)?;
        hooks::on_filter("views_users", Cb::UsersViews, 10, 1).map_err(why)?;
        hooks::on_filter("user_row_actions", Cb::UsersRowActions, 10, 2).map_err(why)?;
        hooks::on_filter("illegal_user_logins", Cb::IllegalLogins, 10, 1).map_err(why)?;
        hooks::on_filter("preprocess_comment", Cb::ReviewType, 1, 1).map_err(why)?;
        hooks::on_filter("ext_accounts", Cb::Accounts, 10, 1).map_err(why)?;
        for (hook, callback) in [
            ("wp_ajax_ext_ping", Cb::AjaxPing),
            ("wp_ajax_nopriv_ext_ping", Cb::AjaxRefuse),
            ("wp_ajax_ext_echo", Cb::AjaxEcho),
            ("wp_ajax_nopriv_ext_echo", Cb::AjaxEcho),
            ("wp_ajax_ext_may", Cb::AjaxMay),
            ("wp_ajax_nopriv_ext_may", Cb::AjaxMay),
            ("wp_ajax_ext_nonce", Cb::AjaxNonce),
            ("wp_ajax_ext_die", Cb::AjaxDie),
            ("wp_ajax_ext_files", Cb::AjaxFiles),
            ("wp_ajax_ext_cookie", Cb::AjaxCookie),
            ("wp_ajax_nopriv_ext_cookie", Cb::AjaxCookie),
            ("wp_ajax_ext_context", Cb::AjaxContext),
            ("wp_ajax_nopriv_ext_context", Cb::AjaxContext),
            ("wp_ajax_ext_account", Cb::AjaxAccount),
            ("wp_ajax_nopriv_ext_account", Cb::AjaxAccount),
            ("wp_ajax_ext_duplicate", Cb::AjaxDuplicate),
            ("admin_action_ext_copy", Cb::RowCopy),
            ("admin_action_ext_quiet", Cb::RowQuiet),
            ("admin_action_ext_unchecked", Cb::RowUnchecked),
            ("admin_action_trash", Cb::RowUnchecked),
            ("wp_ajax_nopriv_ext_duplicate", Cb::AjaxDuplicate),
            ("wp_ajax_ext_staff", Cb::AjaxStaff),
            ("wp_ajax_nopriv_ext_staff", Cb::AjaxStaff),
            ("send_headers", Cb::SendHeaders),
            // A core action, which no extension answers.
            ("wp_ajax_heartbeat", Cb::AjaxDie),
        ] {
            hooks::on_action(hook, callback, 10, 1).map_err(why)?;
        }
        // Its own capabilities, as Contact Form 7 maps its own (SDK 0.8).
        auth::map_meta_cap("ext_edit", &["edit_posts"]).map_err(why)?;
        auth::map_meta_cap("ext_manage", &["manage_options"]).map_err(why)?;
        // A shop's types in place of its own, as the plugin it stands in for
        // registers them.
        let catalog = matches!(options::get("ext_catalog"), Ok(Some(_)));
        if !catalog {
            // Out of the menu: the plugin registers it in its activation only.
            let item = r#"{"public":true,"show_in_menu":false}"#;
            content::register_post_type("ext_item", item).map_err(why)?;
            let note = r#"{"supports":["title","editor","revisions"]}"#;
            content::register_post_type("ext_note", note).map_err(why)?;
            // A feature added and taken off again leaves the type as it was.
            content::add_post_type_support("ext_note", "excerpt").map_err(why)?;
            content::remove_post_type_support("ext_note", "excerpt").map_err(why)?;
        }
        // A type with capabilities of its own.
        if switched().as_deref() == Some("tickets") {
            let ticket =
                r#"{"public":true,"capability_type":["ticket","tickets"],"map_meta_cap":true}"#;
            content::register_post_type("ext_ticket", ticket).map_err(why)?;
        }
        // The post type an option names, as CPT UI registers its stored types.
        if let Ok(Some(Value::Text(stored))) = options::get("ext_types") {
            // `tax:` before a name registers a taxonomy, as a shop does for
            // each attribute it stores.
            match stored.strip_prefix("tax:") {
                Some(name) => content::register_taxonomy(name, &["ext_item".into()], "{}"),
                None => content::register_post_type(&stored, "{}"),
            }
            .map_err(why)?;
        }
        // What its own stored data names, read as it loads (`[init] reads`).
        if let Ok(Some(Value::Text(from))) = options::get("ext_init") {
            init_rows(&from).map_err(why)?;
        }
        // A post type a constant turns on, as configured.
        if constants::get("EXT_LIMIT").map_err(why)? == Some(Value::Int(42)) {
            content::register_post_type("ext_limited", "{}").map_err(why)?;
        }
        let screens = matches!(options::get("ext_term_screens"), Ok(Some(_)));
        if catalog {
            shop(screens).map_err(why)?;
            if store_on() {
                store_admin().map_err(why)?;
            }
        } else {
            content::register_taxonomy("ext_kind", &["ext_item".into()], "{}").map_err(why)?;
            // A store's own categories, which its term writes reach.
            let hierarchical = r#"{"hierarchical":true}"#;
            content::register_taxonomy("ext_cat", &["ext_item".into()], hierarchical)
                .map_err(why)?;
            // Taxonomies whose counts the extension's own callbacks make.
            let tally = r#"{"update_count_callback":"ext_tally_count"}"#;
            content::register_taxonomy("ext_tally", &["ext_note".into()], tally).map_err(why)?;
            let set = r#"{"update_count_callback":"ext_tally_set"}"#;
            content::register_taxonomy("ext_tally_set", &["ext_note".into()], set).map_err(why)?;
            // One whose term writes are not ported, for its `tax_input`.
            let odd = r#"{"update_count_callback":"ext_none"}"#;
            content::register_taxonomy("ext_odd", &["ext_item".into()], odd).map_err(why)?;
        }
        if screens {
            term_screens().map_err(why)?;
        }
        if matches!(options::get("ext_media"), Ok(Some(_))) {
            media_meta().map_err(why)?;
        }
        if matches!(options::get("ext_user_meta"), Ok(Some(_))) {
            user_meta().map_err(why)?;
        }
        // Before the types whose arguments they filter.
        for (hook, _) in classic_spec() {
            if hook.starts_with("register_") {
                hooks::on_filter(&hook, Cb::Classic, 10, 4).map_err(why)?;
            }
        }
        match options::get("ext_screens") {
            Ok(Some(Value::Text(state))) if state == "rest" => rest_types().map_err(why)?,
            Ok(Some(Value::Text(state))) if state == "terms" => rest_terms().map_err(why)?,
            Ok(Some(Value::Text(state))) if state == "again" => again_types().map_err(why)?,
            Ok(Some(Value::Text(state))) if state == "classic" => {
                ticket_type().map_err(why)?;
                record_type().map_err(why)?;
                screen_types().map_err(why)?;
            }
            Ok(Some(_)) => {
                ticket_type().map_err(why)?;
                screen_types().map_err(why)?;
            }
            _ => {}
        }
        classic_init().map_err(why)?;
        meta::register(ObjectKind::Post, "ext_item", "_ext", "{\"single\":true}").map_err(why)?;
        routes().map_err(why)?;
        // An API client's routes, in a namespace whose keys the host checks.
        if matches!(options::get("ext_clients"), Ok(Some(_))) {
            client_routes().map_err(why)?;
        }
        front_routes().map_err(why)?;
        image_size_list().map_err(why)?;
        widget_and_template().map_err(why)?;
        // Other values of the option are the page the `untrash` state reuses.
        if let Ok(Some(Value::Text(mode))) = options::get("ext_probe")
            && matches!(mode.as_str(), "widgets" | "templates")
        {
            return Err(probe(&mode));
        }
        if matches!(options::get("ext_templates"), Ok(Some(_))) {
            block_template_list().map_err(why)?;
        }
        if matches!(options::get("ext_parts"), Ok(Some(_))) {
            block_template_part_list().map_err(why)?;
        }
        match front_hooks() {
            Err(SdkError::Denied(_)) | Ok(()) => {}
            Err(e) => return Err(why(e)),
        }
        hooks::on_filter("ext_reads", Cb::Reads, 10, 1).map_err(why)?;
        hooks::on_action("pre_get_posts", Cb::Catalog, 10, 1).map_err(why)?;
        for (hook, callback) in [
            ("posts_where", Cb::CatalogWhere),
            ("posts_join", Cb::CatalogJoin),
            ("posts_orderby", Cb::CatalogOrder),
            ("posts_clauses", Cb::CatalogClauses),
        ] {
            hooks::on_filter(hook, callback, 10, 2).map_err(why)?;
        }
        // The main query is a page view's: in `init` every call fails.
        let _ = main_query::get("paged");
        let _ = main_query::set("paged", &Value::Int(1));
        let _ = lookup_join(true);
        let _ = main_query::add_where("ID", "=", &Value::Int(1));
        let _ = main_query::set_orderby(&[("ID", true)]);
        let _ = main_query::add_where_children("ext_lookup", "product_id", &[], "ext_gadget");
        shortcodes::register("ext", Cb::Shortcode).map_err(why)?;
        blocks::register("blocks/card", Some(Cb::Render.into())).map_err(why)?;
        blocks::register("blocks/static", None).map_err(why)?;
        // The block types and filters of the `blocks` state: a package
        // with no `block.json` in these folders has no block types, and the
        // filters answer only in that state.
        blocks::register("blocks/ctx", Some(Cb::CardRender.into())).map_err(why)?;
        blocks::register("blocks/hooked", Some(Cb::CardRender.into())).map_err(why)?;
        blocks::register("blocks/single", Some(Cb::CardRender.into())).map_err(why)?;
        blocks::register_skipping_inner("blocks/each", Cb::Each.into()).map_err(why)?;
        blocks::register("blocks/loop", Some(Cb::QueryLoop.into())).map_err(why)?;
        hooks::on_action("init", Cb::Patterns, 10, 0).map_err(why)?;
        hooks::on_filter("query_loop_block_query_vars", Cb::LoopVars, 10, 3).map_err(why)?;
        hooks::on_filter("render_block_data", Cb::BlockData, 10, 3).map_err(why)?;
        for name in ["hyscribe-test/each", "core/null"] {
            let hook = format!("render_block_{name}");
            hooks::on_filter(&hook, Cb::BlockNamed, 10, 2).map_err(why)?;
        }
        blocks::register("blocks/live", Some(Cb::Live.into())).map_err(why)?;
        blocks::register("blocks/assets", None).map_err(why)?;
        blocks::register("blocks/data", None).map_err(why)?;
        hooks::on_filter("render_block_context", Cb::BlockContext, 10, 3).map_err(why)?;
        hooks::on_filter("hooked_block_types", Cb::HookedTypes, 10, 4).map_err(why)?;
        let name = "hooked_block_hyscribe-test/hooked";
        hooks::on_filter(name, Cb::HookedBlock, 10, 5).map_err(why)?;
        admin_pages().map_err(why)?;
        shown_settings().map_err(why)?;
        if matches!(options::get("ext_screens"), Ok(Some(_))) {
            report_page().map_err(why)?;
        }
        if matches!(options::get("ext_admin"), Ok(Some(_))) {
            admin_surfaces().map_err(why)?;
        }
        if switched().as_deref() == Some("file") {
            file_pages().map_err(why)?;
        }
        if matches!(options::get("ext_boxes"), Ok(Some(_))) {
            meta_boxes_init().map_err(why)?;
        }
        if matches!(options::get("ext_inside"), Ok(Some(_))) {
            hooks::on_action("save_post", Cb::SaveReads, 10, 1).map_err(why)?;
            hooks::on_action("edited_term", Cb::SaveReads, 10, 3).map_err(why)?;
        }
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
            Some("refuse") => Err(REFUSED.into()),
            // Refused after a statement of its failed, with more words than
            // a page shows.
            Some("refuse-late") => {
                let failed = options::add("ext_active", &Value::Bool(true), None).is_err();
                Err(format!("<b>late</b> {failed} {}", "x".repeat(2000)))
            }
            hooks => {
                options::add("ext_active", &Value::Bool(true), None).map_err(why)?;
                match hooks {
                    Some("posts") => insert_posts().map_err(why),
                    Some("index") => index_round(db::add_index(INDEX)),
                    Some("index-other") => index_round(db::add_index("comments.other")),
                    Some("index-late") => {
                        db::begin().and_then(|_| db::rollback()).map_err(why)?;
                        index_round(db::add_index(INDEX))
                    }
                    Some("index-unopened") => {
                        let _ = db::begin();
                        index_round(db::add_index(INDEX))
                    }
                    Some("index-early") => index_round(db::drop_index(INDEX)),
                    // A write to WordPress's tables first, whose transaction
                    // an index build would wait on.
                    Some(
                        written @ ("index-after-page" | "index-after-term" | "index-after-edit"
                        | "index-after-trash" | "index-after-option"),
                    ) => {
                        match written {
                            "index-after-page" => shop_page("shop", "Shop", "").map(drop),
                            "index-after-term" => terms::delete("ext_cat", 5).map(drop),
                            "index-after-edit" => posts::update(r#"{"ID":70}"#).map(drop),
                            "index-after-trash" => posts::trash(70).map(drop),
                            _ => user_options::update("ext", &"site".into(), false).map(drop),
                        }
                        .map_err(why)?;
                        index_round(db::add_index(INDEX))
                    }
                    Some("edits") => edit_posts().map_err(why),
                    Some("user-options") => edit_user_options().map_err(why),
                    Some("dates") => record_dates().map_err(why),
                    Some("userlist") => {
                        let ran = Value::Text(who_lists().into());
                        options::set("ext_ran", &ran, None).map(drop).map_err(why)
                    }
                    Some("user-writes") => write_users().map_err(why),
                    // Signing with its own scheme stores the site's key.
                    Some("hash") => {
                        let signed = format::wp_hash_scheme("admin1", "ext_scheme");
                        signed.map(drop).map_err(why)
                    }
                    // What the locale calls answer where an action asks.
                    Some("locale") => {
                        let answered = Value::Text(locales().map_err(why)?);
                        options::add("ext_locale", &answered, None)
                            .map(drop)
                            .map_err(why)
                    }
                    Some("addresses") => {
                        let answered = Value::Text(addresses().map_err(why)?);
                        options::add("ext_locale", &answered, None)
                            .map(drop)
                            .map_err(why)
                    }
                    Some("usermeta-write") => write_user_meta().map_err(why),
                    Some("unsent") => options::set("ext_ran", &unsent(), None)
                        .map(drop)
                        .map_err(why),
                    Some("cron") => schedule_events().map_err(why),
                    Some("recurrence") => schedule_recurrences().map_err(why),
                    Some("roles") => add_roles().map_err(why),
                    Some("uploads") => place_uploads().map_err(why),
                    Some("images") => edit_images().map_err(why),
                    Some("shop") => open_shop().map_err(why),
                    Some("reviews") => open_reviews().map_err(why),
                    Some("counts") => count_terms().map_err(why),
                    Some("statuses") => hold_note().map_err(why),
                    Some("untrash") => untrash_page().map_err(why),
                    Some("fresh") => keep_fresh().map_err(why),
                    // The lifecycle's refusals: a page that is not a draft or
                    // published, or with fields the grants do not reach.
                    Some("page-refusals") => {
                        let refused = [
                            posts::insert(r#"{"post_type":"page","post_status":"private"}"#),
                            posts::insert(r#"{"post_type":"page","post_author":-1}"#),
                            posts::insert(r#"{"post_type":"page","post_author":"1"}"#),
                            posts::insert(r#"{"post_type":"page","post_title":"fail"}"#),
                            posts::insert(r#"{"post_type":"page","tax_input":{}}"#),
                            posts::insert(r#"{"post_type":"page","meta_input":{"_other":1}}"#),
                        ];
                        let page = posts::insert(
                            r#"{"post_type":"page","post_status":"draft","post_author":2,"meta_input":{"_ext":"a"}}"#,
                        );
                        let kept = format!("{refused:?} {page:?}");
                        options::add("ext_locale", &Value::Text(kept), None)
                            .map(drop)
                            .map_err(why)
                    }
                    Some("table") => log_table().map(drop).map_err(why),
                    // Its keys changed in turn, as an upgrade does it.
                    Some("altered") => log_table().map_err(why).and_then(|_| {
                        db::alter(&alter_log(
                            "DROP INDEX level, ADD KEY by_level (level(5), id)",
                        ))
                        .map_err(why)
                    }),
                    Some("rows") => log_table().map_err(why).and_then(|_| log_rows()),
                    // What the introspection calls answer where an action asks.
                    Some("shape") => {
                        let shape = shape_round(&[Value::Null, "ext_fields".into(), "v5".into()]);
                        options::add("ext_locale", &shape?, None)
                            .map(drop)
                            .map_err(why)
                    }
                    // A statement first holds what `dbDelta()` would wait on.
                    Some("late") => {
                        db::Db::default().query("SELECT 1");
                        log_table().map(drop).map_err(why)
                    }
                    Some("invalid") => db::delta("SELECT 1").map(drop).map_err(why),
                    _ => Ok(()),
                }
            }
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

    /// The PHP plugin compares no schema version, so this keeps what it
    /// was told in `ext`, and makes the table again as activation does.
    fn upgrade(previous: &str) -> Result<(), String> {
        options::set("ext", &Value::Text(previous.into()), None).map_err(why)?;
        match switched().as_deref() {
            // Its cache emptied, as a plugin's upgrade does.
            Some("table") => log_table().and_then(|_| db::truncate(LOG)).map_err(why),
            // Its page again, as a store plugin's update does.
            Some("shop") => shop_page("shop", "Shop", "").map(drop).map_err(why),
            Some("index") => index_round(db::add_index(INDEX)),
            Some("altered") => db::alter(&alter_log("DROP PRIMARY KEY")).map_err(why),
            Some("refuse") => Err("refused <b>here</b>".into()),
            _ => Ok(()),
        }
    }

    /// Its table goes, if it made one.
    fn uninstall() -> Result<(), String> {
        match switched().as_deref() {
            Some("table") => db::drop(LOG).map_err(why),
            Some("shop") => {
                let page = posts::insert(r#"{"post_type":"page"}"#);
                options::add("ext_locale", &Value::Text(format!("{page:?}")), None)
                    .map(drop)
                    .map_err(why)
            }
            Some("index") => index_round(db::drop_index(INDEX)),
            Some("held") => db::transaction(|_| db::drop(LOG)).map_err(why),
            Some("refuse") => Err("refused".into()),
            Some("invalid") => db::delta("SELECT 1").map(drop).map_err(why),
            _ => Ok(()),
        }
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Cb::invoke(callback, args)
    }
}

hyscribe_sdk::plugin!(Guest);
