// SPDX-License-Identifier: AGPL-3.0-or-later

//! The avatar block with `get_avatar()` and `get_avatar_data()`: Gravatar
//! images by the SHA-256 of the email address.

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::{Comment, User};
use hyscribe_phpser::{
    Key, Value, absint, bin2hex, is_empty_string, isset, php_trim, rawurlencode,
};
use sha2::{Digest, Sha256};

use super::avatar_hooks::{self, Spec, who_email, who_user};
use super::{Block, Context};
use crate::style::get_styles;

/// Whose avatar to show.
pub(super) enum Subject<'a> {
    /// The user of an ID, which may name none.
    User(i64, Option<User>),
    Comment(&'a Comment),
}

/// `render_block_core_avatar()`.
pub(super) fn avatar(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let size = block.attribute("size").map_or(96, Value::to_int);
    let wrapper = block.wrapper(context, b"");
    let (border_class, border) = border_attributes(block);
    let shadow = Value::Array(vec![(
        Key::String(b"shadow".to_vec()),
        block
            .attributes
            .get_path(&["style", "shadow"])
            .cloned()
            .unwrap_or_default(),
    )]);
    let border_style = [border, get_styles(&shadow, false).css].concat();
    let class = if border_class.is_empty() {
        "wp-block-avatar__image".to_owned()
    } else {
        format!("wp-block-avatar__image {border_class}")
    };
    // get_avatar() escapes the class but not the extra attributes. The
    // style engine passes the border and shadow styles through
    // `safecss_filter_attr()`.
    let style = if is_empty_string(&border_style) {
        String::new()
    } else {
        format!(" style=\"{}\"", esc_attr(&border_style))
    };
    let link = block.attribute("isLink").is_some_and(|v| !v.is_empty());
    let target = block
        .attribute("linkTarget")
        .map(Value::to_php_string)
        .unwrap_or_default();
    let blank = target == b"_blank";
    let mut image;
    match &context.comment {
        None => {
            let author = match block.attribute("userId") {
                Some(id) => id.clone(),
                // Without a post, get_query_var( 'author' ), which is empty
                // as author archives are not routed.
                None => Value::String(
                    context
                        .post()
                        .map(|post| post.author.to_string().into_bytes())
                        .unwrap_or_default(),
                ),
            };
            if author.is_empty() {
                return Vec::new();
            }
            // The attribute is a number. get_avatar() takes its absolute
            // value, get_userdata() only IDs of 1 and up.
            let id = author.to_int();
            let user = context.site.user(id.unsigned_abs());
            let name = user
                .as_ref()
                .filter(|_| id >= 1)
                .map(|user| user.display_name.clone())
                .unwrap_or_default();
            let alt = [&name[..], b" Avatar"].concat();
            image = get_avatar(
                context,
                &Subject::User(id, user),
                size,
                &alt,
                &class,
                &style,
            );
            if link {
                let url = crate::permalinks::author_posts_url(context.site, id);
                let label = blank
                    .then(|| [&b"("[..], &name, b" author archive, opens in a new tab)"].concat());
                image = link_to(&esc_url(&url), &target, label, &image);
            }
        }
        Some(comment) => {
            let alt = [&comment.author[..], b" Avatar"].concat();
            image = get_avatar(
                context,
                &Subject::Comment(comment),
                size,
                &alt,
                &class,
                &style,
            );
            if link && !comment.author_url.is_empty() {
                let label = blank.then(|| {
                    [
                        &b"("[..],
                        &comment.author,
                        b" website link, opens in a new tab)",
                    ]
                    .concat()
                });
                image = link_to(&esc_url(&comment.author_url), &target, label, &image);
            }
        }
    }
    [format!("<div {wrapper}>").as_bytes(), &image, b"</div>"].concat()
}

/// `get_avatar( $id_or_email, $size, $default, $alt, $args )` for a classic
/// theme's template tag: a user by ID, or whoever an address or its hash is
/// of. Empty where it returns `false`.
pub(crate) fn tag_avatar(
    context: &Context<'_>,
    who: &Value,
    (size, default, alt): (i64, Value, &[u8]),
    args: Vec<(Key, Value)>,
) -> Vec<u8> {
    let user = who
        .is_numeric()
        .then(|| context.site.user(absint(who)))
        .flatten();
    let (told, hash, name) = match (&user, who) {
        (Some(user), _) => (who.clone(), email_hash(&user.email), user_name(user)),
        (None, Value::String(address)) if !who.is_numeric() => {
            let given = String::from_utf8_lossy(address);
            let hashed = ["@sha256.gravatar.com", "@md5.gravatar.com"];
            match given.split_once('@') {
                Some((hash, _)) if hashed.iter().any(|host| given.contains(host)) => {
                    (who.clone(), hash.to_owned(), address_name(address))
                }
                _ => (
                    who_email(address),
                    email_hash(address),
                    address_name(address),
                ),
            }
        }
        _ => (who.clone(), String::new(), Vec::new()),
    };
    let spec = Spec {
        option: &|name| context.site.option(name),
        who: told,
        hash: &hash,
        name: &name,
        has_avatars: true,
        size,
        default: "",
        alt,
        class: "",
        extra: "",
        loading: [None; 3],
        force_default: false,
    };
    avatar_hooks::get_avatar_given(&spec, args, default, &context.loading)
}

fn link_to(url: &[u8], target: &[u8], label: Option<Vec<u8>>, image: &[u8]) -> Vec<u8> {
    let label = label.map_or(String::new(), |label| {
        format!("aria-label=\"{}\"", esc_attr(&label))
    });
    [
        &b"<a href=\""[..],
        url,
        b"\" target=\"",
        esc_attr(target).as_bytes(),
        b"\" ",
        label.as_bytes(),
        b" class=\"wp-block-avatar__link\">",
        image,
        b"</a>",
    ]
    .concat()
}

/// `get_block_core_avatar_border_attributes()`: the border's class names
/// and declarations, from the style engine.
pub(super) fn border_attributes(block: &Block<'_>) -> (String, Vec<u8>) {
    let border = block.attributes.get_path(&["style", "border"]);
    let field = |value: Option<&Value>, name: &str| {
        value
            .and_then(|v| v.get_str(name))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let mut styles = Vec::new();
    for name in ["radius", "style", "width"] {
        let value = field(border, name);
        if isset(Some(&value)) {
            styles.push((key(name), value));
        }
    }
    let color = match block.attributes.get_str("borderColor") {
        Some(preset) => {
            Value::String([&b"var:preset|color|"[..], &preset.to_php_string()].concat())
        }
        None => field(border, "color"),
    };
    styles.push((key("color"), color));
    for side in ["top", "right", "bottom", "left"] {
        let side_value = border.and_then(|b| b.get_str(side));
        let parts = ["color", "style", "width"]
            .map(|name| (key(name), field(side_value, name)))
            .to_vec();
        styles.push((key(side), Value::Array(parts)));
    }
    let styles = get_styles(
        &Value::Array(vec![(key("border"), Value::Array(styles))]),
        false,
    );
    (styles.classnames, styles.css)
}

/// `get_avatar( $id_or_email, $size, '', $alt, array( 'extra_attr' =>
/// $extra, 'class' => $class ) )`, or empty where it returns `false`.
pub(super) fn get_avatar(
    context: &Context<'_>,
    subject: &Subject<'_>,
    size: i64,
    alt: &[u8],
    class: &str,
    extra: &str,
) -> Vec<u8> {
    let site = context.site;
    let optimization = context.loading.img(size, size);
    if avatar_hooks::attached() {
        return filtered(context, subject, (size, alt, class, extra), &optimization);
    }
    if !shows_avatars(&|name| site.option(name)) {
        return Vec::new();
    }
    let (Some((url2x, _)), Some((url, found))) = (
        avatar_data(context, subject, size.saturating_mul(2)),
        avatar_data(context, subject, size),
    ) else {
        return Vec::new();
    };
    // get_avatar() adds these unless the extra attributes have them, and
    // the style, through safecss_filter_attr(), never holds an `=`.
    let mut extra = extra.to_owned();
    for (name, value) in [
        ("loading", optimization.loading),
        ("fetchpriority", optimization.fetchpriority),
        ("decoding", optimization.decoding),
    ] {
        if let Some(value) = value {
            if !extra.is_empty() {
                extra.push(' ');
            }
            extra.push_str(&format!("{name}='{value}'"));
        }
    }
    img(alt, (&url, &url2x, found), size, class, &extra)
}

/// [`get_avatar`] while an extension has a callback on one of the avatar
/// filters.
fn filtered(
    context: &Context<'_>,
    subject: &Subject<'_>,
    (size, alt, class, extra): (i64, &[u8], &str, &str),
    optimization: &crate::media::Optimization,
) -> Vec<u8> {
    let site = context.site;
    let (user, has_avatars) = match subject {
        Subject::User(_, user) => (user.clone(), true),
        Subject::Comment(comment) => (
            (comment.user_id != 0)
                .then(|| site.user(comment.user_id))
                .flatten(),
            is_avatar_comment_type(&comment.comment_type),
        ),
    };
    let (who, email, name) = match (&user, subject) {
        (Some(user), Subject::User(id, _)) => {
            (Value::Int(*id), user.email.clone(), user_name(user))
        }
        (Some(user), _) => (who_user(user.id), user.email.clone(), user_name(user)),
        (None, Subject::Comment(comment)) => (
            who_email(&comment.author_email),
            comment.author_email.clone(),
            comment.author.clone(),
        ),
        (None, Subject::User(id, _)) => (Value::Int(*id), Vec::new(), Vec::new()),
    };
    avatar_hooks::get_avatar(&Spec {
        option: &|name| site.option(name),
        who,
        hash: &email_hash(&email),
        name: &name,
        has_avatars,
        size,
        default: "",
        alt,
        class,
        extra,
        loading: [
            optimization.loading,
            optimization.fetchpriority,
            optimization.decoding,
        ],
        force_default: false,
    })
}

/// A spec for the admin's avatars: lazy, with no alternative text or class.
fn admin_spec<'a>(
    option: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    who: (Value, &'a str, &'a [u8]),
    size: i64,
    default: &'a str,
) -> Spec<'a> {
    Spec {
        option,
        who: who.0,
        hash: who.1,
        name: who.2,
        has_avatars: true,
        size,
        default,
        alt: b"",
        class: "",
        extra: "",
        loading: [Some("lazy"), None, Some("async")],
        force_default: false,
    }
}

/// `get_option( 'show_avatars' )`.
fn shows_avatars(option: &dyn Fn(&str) -> Option<Vec<u8>>) -> bool {
    option("show_avatars").is_some_and(|v| !is_empty_string(&v))
}

/// The `<img>` `get_avatar()` prints, with its URLs at the size and twice it.
fn img(
    alt: &[u8],
    (url, url2x, found): (&[u8], &[u8], bool),
    size: i64,
    class: &str,
    extra: &str,
) -> Vec<u8> {
    let size = data_size(size);
    let mut classes = vec![
        "avatar".to_owned(),
        format!("avatar-{size}"),
        "photo".to_owned(),
    ];
    if !found {
        classes.push("avatar-default".to_owned());
    }
    if !class.is_empty() {
        classes.push(class.to_owned());
    }
    format!(
        "<img alt='{}' src='{}' srcset='{} 2x' class='{}' height='{size}' width='{size}' {extra}/>",
        esc_attr(alt),
        String::from_utf8_lossy(&esc_url(url)),
        String::from_utf8_lossy(&esc_url(url2x)),
        esc_attr(classes.join(" ").as_bytes()),
    )
    .into_bytes()
}

/// `get_avatar( $user_id, $size )` in the admin, where avatars load lazily:
/// empty when the site shows none.
pub fn user_avatar(option: &dyn Fn(&str) -> Option<Vec<u8>>, user: &User, size: i64) -> Vec<u8> {
    let name = user_name(user);
    if avatar_hooks::attached() {
        let hash = email_hash(&user.email);
        let who = (who_user(user.id), hash.as_str(), &name[..]);
        return avatar_hooks::get_avatar(&admin_spec(option, who, size, ""));
    }
    if !shows_avatars(option) {
        return Vec::new();
    }
    let (url, found) = gravatar(option, &user.email, &name, size, false);
    let (url2x, _) = gravatar(option, &user.email, &name, size.saturating_mul(2), false);
    img(
        b"",
        (&url, &url2x, found),
        size,
        "",
        "loading='lazy' decoding='async'",
    )
}

/// `get_avatar( $comment, $size, 'mystery' )` in the admin, for the
/// commenter's `user` and `email`: empty when the site shows none.
pub fn comment_avatar(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
    (user, email): (Option<&User>, &[u8]),
    size: i64,
) -> Vec<u8> {
    if avatar_hooks::attached() {
        let who = user.map_or_else(|| who_email(email), |user| who_user(user.id));
        let hash = email_hash(email);
        let spec = admin_spec(option, (who, &hash, b""), size, "mystery");
        return avatar_hooks::get_avatar(&spec);
    }
    if !shows_avatars(option) {
        return Vec::new();
    }
    let mystery = |name: &str| match name {
        "avatar_default" => Some(b"mystery".to_vec()),
        name => option(name),
    };
    let (url, found) = gravatar(&mystery, email, b"", size, false);
    let (url2x, _) = gravatar(&mystery, email, b"", size.saturating_mul(2), false);
    img(
        b"",
        (&url, &url2x, found),
        size,
        "",
        "loading='lazy' decoding='async'",
    )
}

/// `get_avatar( $email, $size, $default, '', array( 'force_default' => true ) )`
/// as the Discussion settings show each default, whether or not avatars show.
pub fn default_avatar(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
    email: &[u8],
    default: &str,
    size: i64,
) -> Vec<u8> {
    let chosen = |name: &str| match name {
        "avatar_default" => Some(default.as_bytes().to_vec()),
        name => option(name),
    };
    let name = address_name(email);
    if avatar_hooks::attached() {
        // options-discussion.php filters `show_avatars` to true for these.
        let shown = |name: &str| match name {
            "show_avatars" => Some(b"1".to_vec()),
            name => option(name),
        };
        let hash = email_hash(email);
        let who = (who_email(email), hash.as_str(), &name[..]);
        let spec = Spec {
            force_default: true,
            ..admin_spec(&shown, who, size, default)
        };
        return avatar_hooks::get_avatar(&spec);
    }
    let (url, _) = gravatar(&chosen, email, &name, size, true);
    let (url2x, _) = gravatar(&chosen, email, &name, size.saturating_mul(2), true);
    img(
        b"",
        (&url, &url2x, false),
        size,
        "",
        "loading='lazy' decoding='async'",
    )
}

/// The name initials come from for an address: what is before its `@`, dots,
/// underscores and hyphens read as spaces.
fn address_name(address: &[u8]) -> Vec<u8> {
    let end = address.iter().position(|&b| b == b'@').unwrap_or_default();
    address
        .iter()
        .take(end)
        .map(|&b| match b {
            b'.' | b'_' | b'-' => b' ',
            b => b,
        })
        .collect()
}

/// `get_avatar_url()` of `email`, initials from `name`.
pub fn avatar_url(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
    email: &[u8],
    name: &[u8],
    size: i64,
) -> Value {
    url_of(option, (who_email(email), email, name), size, false)
}

/// `get_avatar_url( $comment, array( 'size' => $size ) )`, the comment's
/// author being `user` where they have an account: `false` for a comment
/// type without avatars.
pub fn comment_avatar_url(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
    (comment, user): (&Comment, Option<&User>),
    size: i64,
) -> Value {
    let has_avatars = is_avatar_comment_type(&comment.comment_type);
    let (who, email, name) = match user {
        Some(user) => (who_user(user.id), &user.email, user_name(user)),
        None => {
            let email = &comment.author_email;
            (who_email(email), email, comment.author.clone())
        }
    };
    if avatar_hooks::attached() {
        return avatar_hooks::get_avatar_url(&Spec {
            has_avatars,
            ..admin_spec(option, (who, &email_hash(email), &name), size, "")
        });
    }
    if !has_avatars {
        return Value::Bool(false);
    }
    Value::String(gravatar(option, email, &name, size, false).0)
}

/// `is_avatar_comment_type( get_comment_type( $comment ) )`.
fn is_avatar_comment_type(kind: &[u8]) -> bool {
    matches!(kind, b"" | b"comment" | b"note" | b"reaction")
}

/// `get_avatar_url( $user_id, array( 'size' => $size ) )`.
pub fn user_avatar_url(option: &dyn Fn(&str) -> Option<Vec<u8>>, user: &User, size: i64) -> Value {
    let name = user_name(user);
    url_of(option, (who_user(user.id), &user.email, &name), size, false)
}

/// [`user_avatar_url`] of an id no user has, as a visitor's: the default.
pub fn nobody_avatar_url(option: &dyn Fn(&str) -> Option<Vec<u8>>, id: u64, size: i64) -> Value {
    url_of(option, (who_user(id), b"", b""), size, false)
}

/// `get_avatar_url( '', array( 'size' => $size, 'force_default' => true ) )`.
pub fn forced_avatar_url(option: &dyn Fn(&str) -> Option<Vec<u8>>, size: i64) -> Value {
    url_of(option, (who_email(b""), b"", b""), size, true)
}

/// The URL of one avatar, through the filters while an extension has one.
fn url_of(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
    (who, email, name): (Value, &[u8], &[u8]),
    size: i64,
    force: bool,
) -> Value {
    if avatar_hooks::attached() {
        let hash = email_hash(email);
        let spec = Spec {
            force_default: force,
            ..admin_spec(option, (who, &hash, name), size, "")
        };
        return avatar_hooks::get_avatar_url(&spec);
    }
    Value::String(gravatar(option, email, name, size, force).0)
}

/// The name a user's avatar initials come from.
pub fn user_name(user: &User) -> Vec<u8> {
    if !user.display_name.is_empty() {
        user.display_name.clone()
    } else if !user.first_name.is_empty() && !user.last_name.is_empty() {
        [&user.first_name[..], b" ", &user.last_name].concat()
    } else {
        user.login.clone()
    }
}

/// `get_avatar_data()`'s size: the absolute value, or 96 for none.
fn data_size(size: i64) -> u64 {
    match size.unsigned_abs() {
        0 => 96,
        size => size,
    }
}

/// `get_avatar_data()`: the URL and whether an email address was found,
/// `None` for a comment type that has no avatars.
fn avatar_data(context: &Context<'_>, subject: &Subject<'_>, size: i64) -> Option<(Vec<u8>, bool)> {
    let site = context.site;
    let user = match subject {
        Subject::User(_, user) => user.clone(),
        Subject::Comment(comment) => {
            if !is_avatar_comment_type(&comment.comment_type) {
                return None;
            }
            (comment.user_id != 0)
                .then(|| site.user(comment.user_id))
                .flatten()
        }
    };
    let (email, name) = match (&user, subject) {
        (Some(user), _) => (user.email.clone(), user_name(user)),
        (None, Subject::Comment(comment)) => (comment.author_email.clone(), comment.author.clone()),
        (None, Subject::User(..)) => (Vec::new(), Vec::new()),
    };
    Some(gravatar(
        &|name| site.option(name),
        &email,
        &name,
        size,
        false,
    ))
}

/// `get_avatar_data()`'s Gravatar URL for `email`, initials from `name`, and
/// whether there was an address; `force` shows the default whatever Gravatar holds.
fn gravatar(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
    email: &[u8],
    name: &[u8],
    size: i64,
    force: bool,
) -> (Vec<u8>, bool) {
    // get_option( 'avatar_default', 'mystery' ): an empty value stays empty.
    let mut default = option("avatar_default").unwrap_or_else(|| b"mystery".to_vec());
    match &default[..] {
        b"mm" | b"mystery" | b"mysteryman" => default = b"mm".to_vec(),
        b"gravatar_default" => default.clear(),
        _ => {}
    }
    let rating = option("avatar_rating").unwrap_or_default();
    let rating = rating.to_ascii_lowercase();
    let hash = email_hash(email);
    let size = data_size(size).to_string();
    let url = gravatar_url(&hash, name, size.as_bytes(), &default, force, &rating);
    (url, !hash.is_empty())
}

/// The SHA-256 of an address as `get_avatar_data()` hashes it, nothing for none.
pub(super) fn email_hash(email: &[u8]) -> String {
    if is_empty_string(email) {
        String::new()
    } else {
        bin2hex(&Sha256::digest(php_trim(email).to_ascii_lowercase()))
    }
}

/// The URL `get_avatar_data()` builds from the hash of an address, the
/// size, the default, whether to force it and the rating, each as
/// `pre_get_avatar_data` left it.
pub(super) fn gravatar_url(
    hash: &str,
    name: &[u8],
    size: &[u8],
    default: &[u8],
    force: bool,
    rating: &[u8],
) -> Vec<u8> {
    let mut url = format!("https://secure.gravatar.com/avatar/{hash}").into_bytes();
    let mut separator = '?';
    let mut arg = |key: &str, value: &[u8]| {
        if !is_empty_string(value) {
            url.extend(format!("{separator}{key}=").into_bytes());
            url.extend(rawurlencode(value));
            separator = '&';
        }
    };
    arg("s", size);
    arg("d", default);
    if force {
        arg("f", b"y");
    }
    arg("r", rating);
    if default == b"initials" && !name.is_empty() {
        arg("initials", &initials(name));
    }
    url
}

/// The initials `get_avatar_data()` sends: the first two characters of a
/// single word or of East Asian script, else the first characters of the
/// first and last words. Names are UTF-8, as the database columns are.
fn initials(name: &[u8]) -> Vec<u8> {
    let name = String::from_utf8_lossy(name);
    let chars: Vec<char> = name.chars().collect();
    let east_asian = chars.iter().any(|&c| is_east_asian(c));
    let picked: String = match name.rfind(' ').filter(|_| !east_asian) {
        None => chars.iter().take(2).collect(),
        // strrpos() gives a byte offset, which mb_substr() reads as characters.
        Some(space) => chars
            .first()
            .into_iter()
            .chain(chars.get(space + 1))
            .collect(),
    };
    picked.into_bytes()
}

/// `\p{Han}`, `\p{Hiragana}`, `\p{Katakana}` or `\p{Hangul}`.
fn is_east_asian(c: char) -> bool {
    const RANGES: [(u32, u32); 56] = [
        (0x1100, 0x11FF),
        (0x2E80, 0x2E99),
        (0x2E9B, 0x2EF3),
        (0x2F00, 0x2FD5),
        (0x3005, 0x3005),
        (0x3007, 0x3007),
        (0x3021, 0x3029),
        (0x302E, 0x302F),
        (0x3038, 0x303B),
        (0x3041, 0x3096),
        (0x309D, 0x309F),
        (0x30A1, 0x30FA),
        (0x30FD, 0x30FF),
        (0x3131, 0x318E),
        (0x31F0, 0x31FF),
        (0x3200, 0x321E),
        (0x3260, 0x327E),
        (0x32D0, 0x32FE),
        (0x3300, 0x3357),
        (0x3400, 0x4DBF),
        (0x4E00, 0x9FFF),
        (0xA960, 0xA97C),
        (0xAC00, 0xD7A3),
        (0xD7B0, 0xD7C6),
        (0xD7CB, 0xD7FB),
        (0xF900, 0xFA6D),
        (0xFA70, 0xFAD9),
        (0xFF66, 0xFF6F),
        (0xFF71, 0xFF9D),
        (0xFFA0, 0xFFBE),
        (0xFFC2, 0xFFC7),
        (0xFFCA, 0xFFCF),
        (0xFFD2, 0xFFD7),
        (0xFFDA, 0xFFDC),
        (0x16FE2, 0x16FE3),
        (0x16FF0, 0x16FF1),
        (0x1AFF0, 0x1AFF3),
        (0x1AFF5, 0x1AFFB),
        (0x1AFFD, 0x1AFFE),
        (0x1B000, 0x1B000),
        (0x1B001, 0x1B11F),
        (0x1B120, 0x1B122),
        (0x1B132, 0x1B132),
        (0x1B150, 0x1B152),
        (0x1B155, 0x1B155),
        (0x1B164, 0x1B167),
        (0x1F200, 0x1F200),
        (0x20000, 0x2A6DF),
        (0x2A700, 0x2B739),
        (0x2B740, 0x2B81D),
        (0x2B820, 0x2CEA1),
        (0x2CEB0, 0x2EBE0),
        (0x2EBF0, 0x2EE5D),
        (0x2F800, 0x2FA1D),
        (0x30000, 0x3134A),
        (0x31350, 0x323AF),
    ];
    RANGES
        .iter()
        .any(|&(from, to)| (from..=to).contains(&u32::from(c)))
}
