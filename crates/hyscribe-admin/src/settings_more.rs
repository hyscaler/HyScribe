// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Discussion, Media, Permalinks and Privacy settings screens, from
//! `options-discussion.php` to `options-privacy.php`.

use hyscribe_kses::{esc_attr, esc_html, esc_textarea};
use hyscribe_model::hooks::{apply_filters, apply_filters_taking_any, has_filter, policy_content};
use hyscribe_model::{OrderBy, PostQuery, StatusFilter};
use hyscribe_phpser::{Key, Value};
use hyscribe_render::date::{Zone, format_unix};
use hyscribe_render::default_avatar;
use hyscribe_render::kses::wp_kses_post;

use crate::admin_bar::BarSite;
use crate::list_table::{checked, fill, selected, wp_nonce_field};
use crate::page::{HelpTab, Request};
use crate::posts::{Answer, page_options};
use crate::settings::{
    Form, SettingsSite, checks, form_option, option, pages_dropdown, replaced, settings_fields,
    settings_page, url,
};
use crate::text;

const DISCUSSION: &str = include_str!("settings_more/discussion.html");
const MEDIA: &str = include_str!("settings_more/media.html");
const PERMALINK: &str = include_str!("settings_more/permalink.html");
const PRIVACY: &str = include_str!("settings_more/privacy.html");

/// The editable upload folder and URL, shown when either is not the default.
const UPLOAD_PATHS: &str = "<tr>\n<th scope=\"row\"><label for=\"upload_path\">Store uploads in this folder</label></th>\n<td><input name=\"upload_path\" type=\"text\" id=\"upload_path\" value=\"%upload_path%\" class=\"regular-text code\" />\n<p class=\"description\">\n\t\tDefault is <code>wp-content/uploads</code></p>\n</td>\n</tr>\n\n<tr>\n<th scope=\"row\"><label for=\"upload_url_path\">Full URL path to files</label></th>\n<td><input name=\"upload_url_path\" type=\"text\" id=\"upload_url_path\" value=\"%upload_url_path%\" class=\"regular-text code\" />\n<p class=\"description\">Configuring this is optional. By default, it should be blank.</p>\n</td>\n</tr>\n<tr>\n<td colspan=\"2\" class=\"td-full\">\n";

const STRUCTURE: &str = "\t\t\t<div class=\"row\">\n\t\t\t\t<input id=\"permalink-input-%id%\"\n\t\t\t\t\tname=\"selection\" aria-describedby=\"permalink-%id%\"\n\t\t\t\t\ttype=\"radio\" value=\"%value%\"\n\t\t\t\t\t%checked%\t\t\t\t/>\n\t\t\t\t<div>\n\t\t\t\t\t<label for=\"permalink-input-%id%\">\n\t\t\t\t\t\t%label%\t\t\t\t\t</label>\n\t\t\t\t\t<p>\n\t\t\t\t\t\t<code id=\"permalink-%id%\">\n\t\t\t\t\t\t\t%example%\t\t\t\t\t\t</code>\n\t\t\t\t\t</p>\n\t\t\t\t</div>\n\t\t\t</div><!-- .row -->\n";

const CHOOSE: &str = "\t\t\t\t<tr>\n\t\t\t<th scope=\"row\">\n\t\t\t\t<label for=\"page_for_privacy_policy\">\n\t\t\t\t\t%label%\t\t\t\t</label>\n\t\t\t</th>\n\t\t\t<td>\n\t\t\t\t<form method=\"post\">\n\t\t\t\t\t<input type=\"hidden\" name=\"action\" value=\"set-privacy-page\" />\n\t\t\t\t\t%select%%nonce%<input type=\"submit\" name=\"submit\" id=\"set-page\" class=\"button button-primary\" value=\"Use This Page\"  />\t\t\t\t</form>\n\t\t\t</td>\n\t\t</tr>\n";

const SAVE: &str = "<p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>";

/// `options_discussion_add_js()`, which shows the avatar settings with
/// avatars.
const DISCUSSION_JS: &str = "\t<script>\n\t(function($){\n\t\tvar parent = $( '#show_avatars' ),\n\t\t\tchildren = $( '.avatar-settings' );\n\t\tparent.on( 'change', function(){\n\t\t\tchildren.toggleClass( 'hide-if-js', ! this.checked );\n\t\t});\n\t})(jQuery);\n\t</script>\n\t";

/// The most options the depth of threaded comments offers, whatever a
/// `thread_comments_depth_max` callback answers.
const DEPTH_LIMIT: i64 = 1000;

/// The most default avatars an `avatar_defaults` callback adds to the list
/// (the entries it keeps first), and the longest key and name of one.
const AVATAR_LIMITS: (usize, usize, usize) = (64, 128, 1024);

/// The longest list of default avatars a `default_avatar_select` callback
/// may answer with; a longer answer leaves the list as it was.
const AVATAR_LIST_LIMIT: usize = 262_144;

/// `apply_filters( 'default_avatar_select', $avatar_list )`, printed as the
/// callback gives it, as PHP prints it.
fn default_avatar_select(list: String) -> String {
    if !has_filter("default_avatar_select") {
        return list;
    }
    let answer = apply_filters("default_avatar_select", list.clone(), &[]);
    if answer.len() > AVATAR_LIST_LIMIT {
        return list;
    }
    answer
}

/// `(int) apply_filters( 'thread_comments_depth_max', 10 )`, to the limit.
fn depth_max() -> i64 {
    let max = apply_filters_taking_any("thread_comments_depth_max", Value::Int(10), Vec::new);
    max.to_int().min(DEPTH_LIMIT)
}

/// `apply_filters( 'avatar_defaults', $avatar_defaults )`: each key and the
/// name, as PHP prints each. An answer that is no array lists none, and
/// an entry past the limits is left out.
fn avatar_defaults() -> Vec<(Key, Vec<u8>)> {
    let core = [
        ("mystery", "Mystery Person"),
        ("blank", "Blank"),
        ("gravatar_default", "Gravatar Logo"),
        ("identicon", "Identicon (Generated)"),
        ("wavatar", "Wavatar (Generated)"),
        ("monsterid", "MonsterID (Generated)"),
        ("retro", "Retro (Generated)"),
        ("robohash", "RoboHash (Generated)"),
        ("initials", "Initials (Generated)"),
        ("color", "Color (Generated)"),
    ];
    let key = |key: &str| Key::String(key.as_bytes().to_vec());
    if !has_filter("avatar_defaults") {
        return core
            .map(|(name, text)| (key(name), text.as_bytes().to_vec()))
            .into();
    }
    let entry = |(name, text): (&str, &str)| (key(name), Value::String(text.as_bytes().to_vec()));
    let given = Value::Array(core.map(entry).into());
    let Value::Array(answer) = apply_filters_taking_any("avatar_defaults", given, Vec::new) else {
        return Vec::new();
    };
    let (most, longest_key, longest_name) = AVATAR_LIMITS;
    let kept = answer.into_iter().take(most).filter_map(|(key, name)| {
        // A list prints as "Array" and a null as nothing, as PHP prints them.
        let name = name.to_php_string();
        let fits = key.to_php_string().len() <= longest_key && name.len() <= longest_name;
        fits.then_some((key, name))
    });
    kept.collect()
}

/// `options-discussion.php`.
pub fn discussion(site: &dyn SettingsSite, request: &Request) -> Answer {
    let depth = Value::String(option(site, "thread_comments_depth").into_bytes()).to_int();
    let mut select =
        String::from("<select name=\"thread_comments_depth\" id=\"thread_comments_depth\">");
    for i in 2..=depth_max() {
        let chosen = selected(depth == i);
        select.push_str(&format!("<option value='{i}'{chosen}>{i}</option>"));
    }
    select.push_str("</select>");
    let shows = option(site, "show_avatars");
    let rating = option(site, "avatar_rating");
    let ratings: String = [
        ("G", "G &#8212; Suitable for all audiences"),
        (
            "PG",
            "PG &#8212; Possibly offensive, usually for audiences 13 and above",
        ),
        ("R", "R &#8212; Intended for adult audiences above 17"),
        ("X", "X &#8212; Even more mature than above"),
    ]
    .iter()
    .map(|(key, label)| {
        let chosen = if rating == *key {
            "checked=\"checked\""
        } else {
            ""
        };
        format!("\n\t<label><input type='radio' name='avatar_rating' value='{key}' {chosen}/> {label}</label><br />")
    })
    .collect();
    let current = site.option("avatar_default").unwrap_or(b"mystery".to_vec());
    let email = site.user_email();
    let avatars: String = avatar_defaults()
        .into_iter()
        .map(|(key, name)| {
            // `$default === $default_key`: a key PHP made an integer is never it.
            let chosen = if matches!(&key, Key::String(key) if *key == current) {
                "checked=\"checked\" "
            } else {
                ""
            };
            let key = key.to_php_string();
            // The page is text: a key that is not UTF-8 reaches the avatar
            // with its bad bytes replaced, and `esc_attr()` empties it.
            let attr = esc_attr(&key);
            let key = text(&key);
            let avatar = default_avatar(&|name| site.option(name), &email, &key, 32);
            format!(
                "\n\t<label><input type='radio' name='avatar_default' id='avatar_{attr}' value='{attr}' {chosen}/> {} {}</label><br />",
                text(&avatar),
                text(&name)
            )
        })
        .collect();
    let avatars = default_avatar_select(avatars);
    let mut values = vec![
        ("fields", settings_fields(site, "discussion", request.uri)),
        (
            "default_ping_status",
            checks(site, "default_ping_status", "open").into(),
        ),
        (
            "default_comment_status",
            checks(site, "default_comment_status", "open").into(),
        ),
        ("depth", select),
        ("show_avatars", checked(shows == "1").into()),
        (
            "hide",
            if Value::String(shows.into_bytes()).is_empty() {
                " hide-if-js"
            } else {
                ""
            }
            .into(),
        ),
        ("ratings", ratings),
        ("avatars", avatars),
        (
            "wp_notes_notify",
            checked(site.option("wp_notes_notify").is_none_or(|v| v == b"1")).into(),
        ),
    ];
    for name in [
        "default_pingback_flag",
        "require_name_email",
        "comment_registration",
        "close_comments_for_old_posts",
        "show_comments_cookies_opt_in",
        "thread_comments",
        "page_comments",
        "comments_notify",
        "moderation_notify",
        "comment_moderation",
        "comment_previously_approved",
    ] {
        values.push((name, checks(site, name, "1").into()));
    }
    for name in [
        "close_comments_days_old",
        "comments_per_page",
        "comment_max_links",
    ] {
        values.push((name, form_option(site, name)));
    }
    for (name, choice) in [
        ("default_comments_page", "newest"),
        ("default_comments_page", "oldest"),
        ("comment_order", "asc"),
        ("comment_order", "desc"),
    ] {
        values.push((choice, selected(option(site, name) == choice).into()));
    }
    for name in ["moderation_keys", "disallowed_keys"] {
        let value = site.option(name).unwrap_or_default();
        values.push((name, text(&esc_textarea(&value))));
    }
    let content = fill(DISCUSSION, &values);
    let help = [HelpTab {
        id: "overview",
        title: "Overview",
        content: &format!(
            "<p>This screen provides many options for controlling the management and display of comments and links to your posts/pages. So many, in fact, they will not all fit here! :) Use the documentation links to get information on what each discussion setting does.</p>{SAVE}"
        ),
    }];
    let form = Form {
        file: "options-discussion.php",
        title: "Discussion Settings",
        help: &help,
        content: &content,
        ..Form::default()
    };
    // `admin_print_footer_scripts` prints the script before the emoji
    // detection script.
    replaced(
        settings_page(site, &form, request),
        "<script id=\"wp-emoji-settings\"",
        &format!("{DISCUSSION_JS}<script id=\"wp-emoji-settings\""),
    )
}

/// The read only status of the bucket the uploads are kept in, nothing for
/// the uploads folder.
fn storage_status(site: &dyn SettingsSite) -> String {
    let Some(note) = site.storage() else {
        return String::new();
    };
    let delivery = match &note.public_url {
        Some(url) => format!(
            "Visitors fetch them from <code>{}</code>.",
            esc_html(url.as_bytes())
        ),
        None => "HyScribe serves them.".to_string(),
    };
    format!(
        "<h2 id=\"wp-settings-section-storage\" class=\"title\">Storage</h2>\n<table class=\"form-table\" role=\"presentation\">\n<tr>\n<th scope=\"row\">Uploads are kept in</th>\n<td><code>{}</code>\n<p class=\"description\">{delivery} This is set in <code>.env</code> and cannot be changed here.</p></td>\n</tr>\n</table>\n",
        esc_html(note.location.as_bytes())
    )
}

/// `options-media.php` and `options.php` both check the stored paths.
pub fn editable_paths(path: &[u8], url: &[u8]) -> bool {
    use hyscribe_phpser::is_empty_string;
    !is_empty_string(url) || !is_empty_string(path) && path != b"wp-content/uploads"
}

/// `options-media.php`.
pub fn media(site: &dyn SettingsSite, request: &Request) -> Answer {
    let editable = editable_paths(
        option(site, "upload_path").as_bytes(),
        option(site, "upload_url_path").as_bytes(),
    );
    let paths = if editable {
        fill(
            UPLOAD_PATHS,
            &[
                ("upload_path", form_option(site, "upload_path")),
                ("upload_url_path", form_option(site, "upload_url_path")),
            ],
        )
    } else {
        "<tr>\n<td colspan=\"2\" class=\"td-full\">\n".into()
    };
    let mut values = vec![
        ("fields", settings_fields(site, "media", request.uri)),
        ("paths", paths),
    ];
    for name in [
        "thumbnail_size_w",
        "thumbnail_size_h",
        "medium_size_w",
        "medium_size_h",
        "large_size_w",
        "large_size_h",
    ] {
        values.push((name, form_option(site, name)));
    }
    for name in ["thumbnail_crop", "uploads_use_yearmonth_folders"] {
        values.push((name, checks(site, name, "1").into()));
    }
    values.push(("storage", storage_status(site)));
    let content = fill(MEDIA, &values);
    let uploading = if editable {
        "<p>Uploading Files allows you to choose the folder and path for storing your uploaded files.</p>"
    } else {
        ""
    };
    let help = [HelpTab {
        id: "overview",
        title: "Overview",
        content: &format!(
            "<p>You can set maximum sizes for images inserted into your written content; you can also insert an image as Full Size.</p>{uploading}{SAVE}"
        ),
    }];
    let form = Form {
        file: "options-media.php",
        title: "Media Settings",
        help: &help,
        content: &content,
        ..Form::default()
    };
    settings_page(site, &form, request)
}

/// The Random base row, when `wp_is_random_content_redirect_enabled()`.
fn random_row(site: &dyn SettingsSite) -> String {
    if !hyscribe_model::hooks::apply_filters("wp_enable_random_content_redirect", true, &[]) {
        return String::new();
    }
    let base =
        hyscribe_render::rewrite_rules::taxonomy_base(option(site, "wp_random_base").as_bytes());
    RANDOM_ROW.replace("%base%", &esc_attr(base.as_bytes()))
}

/// The Random base row of `options-permalink.php`.
const RANDOM_ROW: &str = "\t\t<tr>\n\t\t<th>\n\t\t\t<label for=\"wp_random_base\">\n\t\t\t\tRandom base\t\t\t</label>\n\t\t</th>\n\t\t<td>\n\t\t\t\t\t<input name=\"wp_random_base\" id=\"wp_random_base\" type=\"text\"\n\t\t\t\tvalue=\"%base%\" class=\"regular-text code\"\n\t\t\t/>\n\t\t\t\t</td>\n\t</tr>\n";

/// `options-permalink.php`, on a server that rewrites URLs and whose
/// rewrite rules need no hand editing.
pub fn permalink(site: &dyn SettingsSite, request: &Request) -> Answer {
    let structure = option(site, "permalink_structure");
    let home = BarSite::home_url(site);
    let base = home.trim_end_matches('/');
    let now = site.clock().1;
    let date = |format| format_unix(format, now, Zone::Utc);
    let structures = [
        ("plain", "Plain", String::new(), format!("{base}/?p=123")),
        (
            "day-name",
            "Day and name",
            "/%year%/%monthnum%/%day%/%postname%/".into(),
            format!("{base}/{}/sample-post/", date("Y/m/d")),
        ),
        (
            "month-name",
            "Month and name",
            "/%year%/%monthnum%/%postname%/".into(),
            format!("{base}/{}/sample-post/", date("Y/m")),
        ),
        (
            "numeric",
            "Numeric",
            "/archives/%post_id%".into(),
            format!("{base}/archives/123"),
        ),
        (
            "post-name",
            "Post name",
            "/%postname%/".into(),
            format!("{base}/sample-post/"),
        ),
    ];
    let custom = !structures
        .iter()
        .any(|(_, _, value, _)| structure == *value);
    let rows: Vec<String> = structures
        .iter()
        .map(|(id, label, value, example)| {
            fill(
                STRUCTURE,
                &[
                    ("id", (*id).into()),
                    ("value", esc_attr(value.as_bytes())),
                    ("checked", checked(structure == *value).into()),
                    ("label", (*label).into()),
                    ("example", esc_html(example.as_bytes())),
                ],
            )
        })
        .collect();
    let content = fill(
        PERMALINK,
        &[
            (
                "fields",
                wp_nonce_field(site, "update-permalink", "_wpnonce", request.uri),
            ),
            ("structures", rows.join("\t\t\t")),
            ("custom", checked(custom).into()),
            ("base_url", url(base)),
            ("structure", form_option(site, "permalink_structure")),
            ("base", base.into()),
            ("category_base", form_option(site, "category_base")),
            ("tag_base", form_option(site, "tag_base")),
            ("random", random_row(site)),
            ("optional", site.extension_fields("permalink", "optional")),
            ("sections", site.extension_sections("permalink")),
        ],
    );
    let help = [
        HelpTab {
            id: "overview",
            title: "Overview",
            content: &format!(
                "<p>Permalinks are the permanent URLs to your individual pages and blog posts, as well as your category and tag archives. A permalink is the web address used to link to your content. The URL to each post should be permanent, and never change &#8212; hence the name permalink.</p><p>This screen allows you to choose your permalink structure. You can choose from common settings or create custom URL structures.</p>{SAVE}"
            ),
        },
        HelpTab {
            id: "permalink-settings",
            title: "Permalink Settings",
            content: &format!(
                "<p>Permalinks can contain useful information, such as the post date, title, or other elements. You can choose from any of the suggested permalink formats, or you can craft your own if you select Custom Structure.</p><p>If you pick an option other than Plain, your general URL path with structure tags (terms surrounded by <code>%</code>) will also appear in the custom structure field and your path can be further modified there.</p><p>When you assign multiple categories or tags to a post, only one can show up in the permalink: the lowest numbered category. This applies if your custom structure includes <code>%category%</code> or <code>%tag%</code>.</p>{SAVE}"
            ),
        },
        HelpTab {
            id: "custom-structures",
            title: "Custom Structures",
            content: &format!(
                "<p>The Optional fields let you customize the &#8220;category&#8221; and &#8220;tag&#8221; base names that will appear in archive URLs. For example, the page listing all posts in the &#8220;Uncategorized&#8221; category could be <code>/topics/uncategorized</code> instead of <code>/category/uncategorized</code>.</p>{SAVE}"
            ),
        },
    ];
    let form = Form {
        file: "options-permalink.php",
        title: "Permalink Settings",
        help: &help,
        sidebar: Some(
            "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/settings-permalinks-screen/\">Documentation on Permalinks Settings</a></p><p><a href=\"https://wordpress.org/documentation/article/customize-permalinks/\">Documentation on Using Permalinks</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>",
        ),
        content: &content,
        ..Form::default()
    };
    settings_page(site, &form, request)
}

/// `settings_errors()` of one error for `page_for_privacy_policy`.
fn privacy_error(message: &str) -> String {
    crate::page::wp_admin_notice(
        &format!("<strong>{message}</strong>"),
        "setting-error-page_for_privacy_policy",
        "notice-error is-dismissible settings-error",
        true,
        "",
    )
}

/// The Policy Guide tab's frame: `privacy-policy-guide.php`'s markup, the
/// suggested policy text of the one section core contributes filled in.
const GUIDE: &str = include_str!("settings_more/privacy-guide.html");

/// The suggested policy text, the one copy in the repository: the page draft
/// `create-privacy-page` writes, in block markup, the same strings
/// `WP_Privacy_Policy_Content::get_default_content()` builds.
const POLICY: &str = include_str!("../../hyscribe-http/src/admin/saves/privacy-policy.html");

/// `WP_Privacy_Policy_Content::privacy_policy_guide()`'s section `n` of the
/// text `policy` of `name`. WordPress also keeps the texts in the policy
/// page's meta on this view, to say what changed since: neither is done.
fn policy_section(n: usize, name: &str, policy: &str) -> String {
    let name = esc_html(name.as_bytes());
    format!(
        "\t\t\t<h4 class=\"privacy-settings-accordion-heading\">\n\t\t\t\t<button aria-expanded=\"false\" class=\"privacy-settings-accordion-trigger\" aria-controls=\"privacy-settings-accordion-block-{n}\" type=\"button\">\n\t\t\t\t<span class=\"title\">{name}</span>\n\t\t\t\t\t\t\t\t<span class=\"icon\"></span>\n\t\t\t</button>\n\t\t\t</h4>\n\t\t\t<div id=\"privacy-settings-accordion-block-{n}\" class=\"privacy-settings-accordion-panel privacy-text-box-body\" hidden=\"hidden\">\n\t\t\t\t<div class=\"privacy-text-copy-content\">\n\t\t\t\t\t{policy}\t\t\t\t</div>\n\t\t\t\t\t\t\t\t<div class=\"privacy-settings-accordion-actions\">\n\t\t\t\t\t<span class=\"success\" aria-hidden=\"true\">Copied!</span>\n\t\t\t\t\t<button type=\"button\" class=\"privacy-text-copy button\">\n\t\t\t\t\t\t<span aria-hidden=\"true\">Copy suggested policy text to clipboard</span>\n\t\t\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\t\t\t\tCopy suggested policy text from {name}.\t\t\t\t\t\t</span>\n\t\t\t\t\t</button>\n\t\t\t\t</div>\n\t\t\t\t\t\t\t</div>\n\t\t\t"
    )
}

/// `privacy-policy-guide.php`, the Privacy screen's Policy Guide tab: core's
/// suggestions, then those of the active extensions.
pub fn privacy_policy_guide(site: &dyn SettingsSite, request: &Request) -> Answer {
    // `get_default_content( false, false )`: the draft's strings without the
    // block markup, the site address filled in, concatenated as PHP does.
    let home = url(&option(site, "home"));
    let policy = POLICY
        .lines()
        .filter(|line| !line.starts_with("<!--"))
        .collect::<Vec<&str>>()
        .join("")
        .replace("%s", &home);
    let mut policies = policy_section(1, "WordPress", &policy);
    let upload_host = hyscribe_render::link::host(option(site, "siteurl").as_bytes());
    for ((name, policy), n) in policy_content().iter().zip(2..) {
        let policy = wp_kses_post(policy.as_bytes(), &upload_host);
        policies += &policy_section(n, name, &String::from_utf8_lossy(&policy));
    }
    let admin_url = |path: &str| url(&BarSite::admin_url(site, path));
    let content = fill(
        GUIDE,
        &[
            ("settings_url", admin_url("options-privacy.php")),
            (
                "guide_url",
                admin_url("options-privacy.php?tab=policyguide"),
            ),
            ("policies", policies),
        ],
    );
    let form = Form {
        file: "options-privacy.php",
        title: "Privacy Policy Guide",
        // The screen asks for no help tab, and its sidebar stays empty.
        help: &[],
        sidebar: Some(""),
        scripts: &["privacy-tools"],
        content: &content,
        ..Form::default()
    };
    // The `admin_body_class` filter's class comes before the screen's own.
    replaced(
        settings_page(site, &form, request),
        "no-js options-privacy-php ",
        "no-js privacy-settings  options-privacy-php ",
    )
}

/// `options-privacy.php`.
pub fn privacy(site: &dyn SettingsSite, request: &Request) -> Answer {
    let saved = site.privacy_saved();
    let id = saved.as_ref().map_or_else(
        || Value::String(option(site, "wp_page_for_privacy_policy").into_bytes()).to_int(),
        |saved| saved.page,
    );
    let policy = (id != 0).then(|| u64::try_from(id).ok().and_then(|id| site.post(id)));
    let (mut error, page) = match policy {
        None => (String::new(), None),
        Some(None) => (
            privacy_error(
                "The currently selected Privacy Policy page does not exist. Please create or select a new page.",
            ),
            None,
        ),
        Some(Some(page)) if page.status == "trash" => (
            privacy_error(
                "The currently selected Privacy Policy page is in the Trash. Please create or select a new Privacy Policy page or <a href=\"edit?post_status=trash&post_type=page\">restore the current page</a>.",
            ),
            None,
        ),
        Some(page) => (String::new(), page),
    };
    // `add_settings_error()` of the save comes before the page's own.
    if let Some(saved) = &saved {
        let code = "page_for_privacy_policy".to_string();
        let entry = (code.clone(), code, saved.message.clone(), saved.kind.into());
        error.insert_str(0, &crate::settings::extension_notices(&[entry]));
    }
    let links = page.as_ref().map_or("\t\t".into(), |page| {
        let edit = BarSite::admin_url(site, &format!("post.php?post={id}&action=edit"));
        format!(
            "\t\t\t\t\t\t<strong>\n\t\t\t\t<a href=\"{}\">Edit</a> or <a href=\"{}\">{}</a> your Privacy Policy page content.\t\t\t\t</strong>\n\t\t\t",
            url(&edit),
            url(&site.permalink(page)),
            if page.status == "publish" {
                "view"
            } else {
                "preview"
            }
        )
    });
    let query = PostQuery {
        post_types: vec!["page".into()],
        statuses: ["publish", "draft"]
            .map(|status| StatusFilter {
                status: status.into(),
                author: None,
                post_type: None,
            })
            .to_vec(),
        order: vec![(OrderBy::MenuOrder, true), (OrderBy::Title, true)],
        limit: u32::MAX,
        ..PostQuery::default()
    };
    let (pages, _) = site.list_posts(&query);
    let choose = if pages.is_empty() {
        String::new()
    } else {
        let options = page_options(&pages, &id.to_string());
        let select = pages_dropdown("page_for_privacy_policy", &options);
        fill(
            CHOOSE,
            &[
                (
                    "label",
                    if page.is_some() {
                        "Change your Privacy Policy page"
                    } else {
                        "Select a Privacy Policy page"
                    }
                    .into(),
                ),
                ("select", select),
                (
                    "nonce",
                    wp_nonce_field(site, "set-privacy-page", "_wpnonce", request.uri),
                ),
            ],
        )
    };
    let admin_url = |path: &str| url(&BarSite::admin_url(site, path));
    let content = fill(
        PRIVACY,
        &[
            ("settings_url", admin_url("options-privacy.php")),
            (
                "guide_url",
                admin_url("options-privacy.php?tab=policyguide"),
            ),
            ("links", links),
            (
                "create",
                if pages.is_empty() {
                    "There are no pages."
                } else {
                    "Create a new Privacy Policy page"
                }
                .into(),
            ),
            (
                "create_nonce",
                wp_nonce_field(site, "create-privacy-page", "_wpnonce", request.uri),
            ),
            ("choose", choose),
        ],
    );
    let help = [HelpTab {
        id: "overview",
        title: "Overview",
        content: "<p>The Privacy screen lets you either build a new privacy-policy page or choose one you already have to show.</p><p>This screen includes suggestions to help you write your own privacy policy. However, it is your responsibility to use these resources correctly, to provide the information required by your privacy policy, and to keep this information current and accurate.</p>",
    }];
    let form = Form {
        file: "options-privacy.php",
        title: "Privacy",
        help: &help,
        sidebar: Some(
            "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/settings-privacy-screen/\">Documentation on Privacy Settings</a></p>",
        ),
        scripts: &["privacy-tools"],
        errors: &error,
        content: &content,
        ..Form::default()
    };
    // The `admin_body_class` filter's class comes before the screen's own.
    replaced(
        settings_page(site, &form, request),
        "no-js options-privacy-php ",
        "no-js privacy-settings  options-privacy-php ",
    )
}

#[cfg(test)]
mod tests;
