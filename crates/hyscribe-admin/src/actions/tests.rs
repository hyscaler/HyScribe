// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_auth::caps::{CapPost, User as Capabilities};
use hyscribe_phpser::parse_str;

use super::*;
use crate::tests::options;

/// User 1 with a role's capabilities over the default install and
/// `reference/action-checks/content.sql`, as
/// `reference/admin-menu/as-role.php` sets PHP up; a valid nonce is
/// `%nonce:<action>%`.
struct Oracle {
    role: &'static str,
    /// A fresh edit lock of user 801's on every post.
    lock: bool,
    /// The user's `media_library_mode`.
    mode: Option<&'static str>,
    /// The settings an extension registered.
    settings: &'static [(&'static str, &'static str)],
    /// The post types of the test extension's `ext_screens` state, over
    /// `reference/own-types/content.sql`.
    types: bool,
    /// The UUID `adopted_changeset()` answers.
    adopted: Option<&'static str>,
    /// The stored roles in place of the install's.
    roles: Option<&'static [u8]>,
}

/// The test extension's `ext_screens` post types, as it registers them.
const SCREEN_TYPES: [(&str, &str); 3] = [
    (
        "ext_ticket",
        r#"{"labels":{"name":"Tickets","singular_name":"Ticket"},"public":true,"capability_type":["ticket","tickets"],"map_meta_cap":true,"supports":["title","editor"]}"#,
    ),
    (
        "ext_lease",
        r#"{"labels":{"name":"Leases","singular_name":"Lease"},"public":false,"show_ui":true,"capability_type":"page","hierarchical":true}"#,
    ),
    ("ext_closed", r#"{"public":true,"show_ui":false}"#),
];

/// What the test extension grants holders of `edit_others_posts`.
const TICKET_CAPS: [&str; 10] = [
    "edit_tickets",
    "edit_others_tickets",
    "delete_tickets",
    "publish_tickets",
    "read_private_tickets",
    "delete_private_tickets",
    "delete_published_tickets",
    "delete_others_tickets",
    "edit_private_tickets",
    "edit_published_tickets",
];

fn role(role: &'static str) -> Oracle {
    Oracle {
        role,
        lock: false,
        mode: Some("list"),
        settings: &[],
        types: false,
        adopted: None,
        roles: None,
    }
}

fn cap_post(id: u64, author: u64, status: &str, post_type: &str) -> CapPost {
    CapPost {
        id,
        author,
        status: status.into(),
        post_type: post_type.into(),
        parent: 0,
    }
}

impl CapabilityData for Oracle {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        options().get(name).cloned()
    }
    fn user_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        let role = match id {
            1 => self.role,
            801 => "author",
            _ => return None,
        };
        // `role+cap` grants the role and a capability of its own.
        let mut caps: Vec<String> = role
            .split('+')
            .map(|cap| format!("s:{}:\"{cap}\";b:1;", cap.len()))
            .collect();
        if self.types && ["administrator", "editor"].contains(&role) {
            caps.extend(
                TICKET_CAPS
                    .iter()
                    .map(|cap| format!("s:{}:\"{cap}\";b:1;", cap.len())),
            );
        }
        (key == "wp_capabilities")
            .then(|| format!("a:{}:{{{}}}", caps.len(), caps.concat()).into_bytes())
    }
    fn user_exists(&self, id: u64) -> bool {
        matches!(id, 1 | 801)
    }
    fn post(&self, id: u64) -> Option<CapPost> {
        match id {
            1 => Some(cap_post(1, 1, "publish", "post")),
            2 => Some(cap_post(2, 1, "publish", "page")),
            3 => Some(cap_post(3, 1, "draft", "page")),
            801 => Some(cap_post(801, 801, "publish", "post")),
            802 => Some(cap_post(802, 1, "trash", "post")),
            803 => Some(cap_post(803, 1, "publish", "unregistered")),
            804 => Some(cap_post(804, 1, "inherit", "attachment")),
            806 => Some(CapPost {
                parent: 801,
                ..cap_post(806, 1, "inherit", "attachment")
            }),
            807 => Some(cap_post(807, 1, "request-pending", "user_request")),
            808 => Some(cap_post(808, 801, "draft", "post")),
            809 => Some(cap_post(809, 801, "private", "post")),
            951 | 958 if self.types => {
                let status = if id == 958 { "private" } else { "publish" };
                Some(cap_post(id, 1, status, "ext_ticket"))
            }
            952 if self.types => Some(cap_post(952, 801, "publish", "ext_ticket")),
            953 if self.types => Some(cap_post(953, 1, "trash", "ext_ticket")),
            957 if self.types => Some(cap_post(957, 801, "draft", "ext_ticket")),
            954 if self.types => Some(cap_post(954, 1, "publish", "ext_lease")),
            955 if self.types => Some(cap_post(955, 1, "publish", "ext_closed")),
            956 if self.types => Some(cap_post(956, 1, "publish", "ext_gone")),
            // Revisions of a post of core's and of the tickets, which keep
            // none, the last an autosave.
            961..=963 if self.types => Some(CapPost {
                parent: if id == 961 { 1 } else { 951 },
                ..cap_post(id, 1, "inherit", "revision")
            }),
            _ => None,
        }
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        match (id, key) {
            (802 | 953, "_wp_trash_meta_status") => Some(b"publish".to_vec()),
            _ => None,
        }
    }
    fn comment_post(&self, id: u64) -> Option<u64> {
        match id {
            1 => Some(1),
            801 => Some(802),
            _ => None,
        }
    }
    fn term_taxonomy(&self, id: u64) -> Option<String> {
        match id {
            1 => Some("category".into()),
            801 => Some("post_tag".into()),
            _ => None,
        }
    }
    fn constant(&self, name: &str) -> bool {
        // `role+browser` is a site with `EXTENSION_BROWSER_INSTALL`.
        name == "DISALLOW_UNFILTERED_HTML"
            || (name == "EXTENSION_BROWSER_INSTALL" && self.role.ends_with("+browser"))
    }
}

impl ActionSite for Oracle {
    fn current_user_can(&self, cap: &str, args: &[Value]) -> bool {
        let mut user = Capabilities::load(self, "wp_", 1);
        for own in self.registered_types() {
            user.register_post_type(&own.name, own.caps.clone());
        }
        user.has_cap(self, cap, args)
    }
    fn verify_nonce(&self, nonce: &[u8], action: &str) -> bool {
        nonce == format!("%nonce:{action}%").as_bytes()
    }
    fn classic_widgets_screen(&self) -> bool {
        self.mode.is_some()
    }
    fn stylesheet(&self) -> String {
        "twentytwentyfive".into()
    }
    fn autosave(&self, id: u64) -> bool {
        id == 963
    }
    fn changeset(&self, uuid: &str) -> Option<(u64, String)> {
        match uuid {
            "22222222-2222-4222-8222-222222222222" => Some((811, "draft".into())),
            "33333333-3333-4333-8333-333333333333" => Some((812, "publish".into())),
            "44444444-4444-4444-8444-444444444444" => Some((813, "trash".into())),
            _ => None,
        }
    }
    fn adopted_changeset(&self) -> Option<String> {
        self.adopted.map(str::to_string)
    }
    fn validate_redirect(&self, location: &[u8]) -> Vec<u8> {
        let local = location.starts_with(b"http://127.0.0.1:8081/");
        if local { location.to_vec() } else { Vec::new() }
    }
    fn comment_approved(&self, id: u64) -> Option<Vec<u8>> {
        match id {
            1 => Some(b"1".to_vec()),
            2 => Some(b"spam".to_vec()),
            3 => Some(b"post-trashed".to_vec()),
            4 => Some(b"0".to_vec()),
            5 => Some(b"trash".to_vec()),
            801 => Some(b"post-trashed".to_vec()),
            _ => None,
        }
    }
    fn user_roles(&self) -> Option<Vec<u8>> {
        self.roles
            .map(<[u8]>::to_vec)
            .or_else(|| options().get("wp_user_roles").cloned())
    }
    fn lock_holder(&self, _: u64) -> Option<String> {
        self.lock.then(|| "<b>other</b>".to_string())
    }
    fn user_option(&self, _: &str) -> Option<Vec<u8>> {
        self.mode.map(|mode| mode.as_bytes().to_vec())
    }
    fn registered_types(&self) -> Vec<crate::own_types::OwnType> {
        let types = SCREEN_TYPES.iter().filter(|_| self.types);
        types
            .map(|(name, args)| {
                let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
                crate::own_types::OwnType::registered(name, &args, Vec::new())
            })
            .collect()
    }
    fn registered_settings(&self) -> Vec<(String, String)> {
        let settings = self.settings.iter();
        settings
            .map(|(group, option)| ((*group).into(), (*option).into()))
            .collect()
    }
}

const HOME: &str = "http://127.0.0.1:8081";

/// `$_GET` or `$_POST` of `query`.
fn fields(query: &str) -> Vec<(Key, Value)> {
    match parse_str(query.as_bytes()) {
        Value::Array(fields) => fields,
        _ => Vec::new(),
    }
}

/// The checks of `target` (a screen and its query, as PHP's under
/// `/wp-admin/`) with `body`, `None` for one that is not an action.
fn check(
    site: &Oracle,
    target: &str,
    body: Option<&str>,
    referer: Option<&[u8]>,
) -> Option<Checked> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (get, post) = (fields(query), fields(body.unwrap_or_default()));
    let uri = format!("/wp-admin/{target}");
    let asked = Asked {
        get: &get,
        post: &post,
        referer,
        uri: uri.as_bytes(),
        home: HOME,
        user: 1,
        now: 0,
        ip: b"",
        agent: b"",
        form: None,
    };
    let screen = path.strip_suffix(".php").unwrap();
    if screen == "admin-ajax" {
        return Some(admin_ajax(Some(site), &asked));
    }
    admin(site, screen, &asked, body.is_some())
}

/// Whether `deletes` finds the request at `target` one it names.
fn names(deletes: fn(&Asked) -> bool, target: &str) -> bool {
    let query = target.split_once('?').map_or("", |(_, query)| query);
    let get = fields(query);
    let asked = Asked {
        get: &get,
        post: &[],
        referer: None,
        uri: b"",
        home: HOME,
        user: 1,
        now: 0,
        ip: b"",
        agent: b"",
        form: None,
    };
    deletes(&asked)
}

/// What PHP sends for `refusal`, on the default install, which is public.
fn sent(refusal: &Refusal) -> Vec<u8> {
    match &refusal.body {
        Body::Page(title, message) => crate::die::page(true, title, message),
        Body::Text(text) => text.clone().into_bytes(),
        Body::Json(json) => json.as_bytes().to_vec(),
    }
}

/// Whether PHP's answer refuses: an error status, `wp_die()`'s page, an
/// Ajax `-1` or `0`, or `wp_send_json_error()`'s answer.
fn is_refusal(status: u16, body: &[u8]) -> bool {
    status >= 400
        || matches!(body, b"-1" | b"0")
        || body.starts_with(b"{\"success\":false")
        || String::from_utf8_lossy(body).contains("<body id=\"error-page\">")
}

/// The request of a golden row: the target and body, the nonce of the
/// variant placed in its field, and whether a referer is sent.
fn golden_request(case: &str, variant: &str) -> (String, Option<String>, bool) {
    let fields: Vec<&str> = case.split('\t').collect();
    let [_, method, target, body, action, field] = fields[..6] else {
        panic!("{case}");
    };
    let nonce = match variant {
        "none" => None,
        "wrong" => Some("0123456789".to_string()),
        "other" => Some("%other%".to_string()),
        _ => Some(format!("%nonce:{action}%")),
    };
    let mut data = (body != "-").then(|| body.to_string());
    let mut target = target.to_string();
    if let Some(nonce) = nonce {
        let field = format!("{field}={nonce}");
        match method {
            "POST" => data = Some(data.map_or(field.clone(), |d| format!("{d}&{field}"))),
            _ => target = format!("{target}&{field}"),
        }
    }
    (target, data, fields.len() > 6)
}

/// How PHP's answer to a save of a published changeset starts.
const PUBLISHED: &[u8] = b"{\"success\":false,\"data\":{\"message\":\"The previous set of changes has already been published";

/// The Site Health checks that run a test HyScribe does not have: with a valid
/// nonce, PHP answers the test's result, and HyScribe `wp_send_json_error()`.
const UNTESTED: [&str; 4] = [
    "ajax-health-dotorg",
    "ajax-health-background-updates",
    "ajax-health-loopback",
    "ajax-health-get-sizes",
];

fn is_untested(refusal: &Refusal, status: u16, php: &[u8]) -> bool {
    refusal.status == 200
        && status == 200
        && sent(refusal) == b"{\"success\":false}"
        && php.starts_with(b"{\"success\":true,\"data\":")
}

/// Every row of `golden` over the `cases` it was recorded from, on the site
/// `site` makes of each role: how many were refused as PHP refuses them,
/// answered as PHP goes on, and answered as Site Health's untested checks,
/// and what differed.
fn compared_with_php(
    (cases, golden): (&str, &str),
    site: impl Fn(&'static str) -> Oracle,
) -> ([usize; 3], Vec<String>) {
    let referer = b"http://127.0.0.1:8081/wp-admin/edit.php?paged=2&updated=1";
    let (mut refused, mut accepted, mut untested) = (0, 0, 0);
    let mut failures = Vec::new();
    for row in golden.lines() {
        let [who, name, variant, status, body] = row.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{row}");
        };
        let case = cases
            .lines()
            .find(|line| line.starts_with(&format!("{name}\t")));
        let (target, data, flagged) = golden_request(case.unwrap(), variant);
        let referer = flagged.then_some(&referer[..]);
        let what = format!("{who} {name} {variant}");
        let who = [
            "administrator",
            "editor",
            "author",
            "contributor",
            "subscriber",
        ]
        .into_iter()
        .find(|role| *role == who)
        .unwrap();
        let ours = check(&site(who), &target, data.as_deref(), referer).expect(&what);
        // PHP stopped before its first write: 200 and no body.
        let status: u16 = status.parse().unwrap_or(200);
        let php = hyscribe_testkit::unhex(body);
        match ours {
            Err(refusal) if refusal.status == status && sent(&refusal) == php => refused += 1,
            // PHP runs a check HyScribe has no test for, which answers an error.
            Err(refusal) if UNTESTED.contains(&name) && is_untested(&refusal, status, &php) => {
                untested += 1;
            }
            Ok(()) if !is_refusal(status, &php) => accepted += 1,
            // PHP refuses a published changeset with the UUID of the next
            // one, drawn at random: the save answers it, past these checks.
            Ok(()) if name == "customize-save-published" && php.starts_with(PUBLISHED) => {
                accepted += 1;
            }
            ours => failures.push(format!(
                "{what}: {ours:?}\n  php: {status} {}",
                String::from_utf8_lossy(&php)
            )),
        }
    }
    ([refused, accepted, untested], failures)
}

/// Every action of `reference/action-checks/golden.sh`, as each role with
/// each nonce, is refused as PHP refuses it, and answered 501 where PHP
/// goes on: to its first write, or to an answer that is not ported.
#[test]
fn refusals_match_php() {
    let cases = include_str!("../../../../reference/action-checks/cases.list");
    let golden = include_str!("../../tests/golden/action-checks.tsv");
    let ([refused, accepted, untested], failures) = compared_with_php((cases, golden), role);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(refused > 0 && accepted > 0);
    // Each of the four, as the administrator with a valid nonce.
    assert_eq!(untested, UNTESTED.len());
}

/// The same for the post types an extension registers
/// (`reference/own-types/golden.sh`): each by its own capabilities, one
/// without a screen and one nobody registered by what PHP answers.
#[test]
fn an_extension_s_types_are_refused_as_php_refuses_them() {
    let cases = include_str!("../../../../reference/own-types/cases.list");
    let golden = include_str!("../../tests/golden/own-type-checks.tsv");
    let own = |name| Oracle {
        types: true,
        ..role(name)
    };
    let ([refused, accepted, untested], failures) = compared_with_php((cases, golden), own);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(refused > 0 && accepted > 0 && untested == 0);
}

/// The checks' outcome: none for a request that is not an action, the
/// status of a refusal, or 501 for a request that goes on.
fn outcome(site: &Oracle, target: &str, body: Option<&str>) -> Option<u16> {
    let checked = check(site, target, body, None);
    checked.map(|checked| checked.map_or_else(|refusal| refusal.status, |()| 501))
}

/// `_wpnonce` for `action`.
fn nonce(action: &str) -> String {
    format!("_wpnonce=%nonce:{action}%")
}

/// The action a request past its checks names for its handler.
#[test]
fn actions_are_named_as_php_names_them() {
    for (screen, query, expected) in [
        ("users", "changeit=Change&action=delete", "promote"),
        ("users", "action=resetpassword", "resetpassword"),
        ("users", "action=-1", ""),
        ("edit", "changeit=Change&action=trash", "trash"),
        ("edit", "action=-1&delete_all=Empty+Trash", "delete_all"),
        ("edit", "action=trash&filter_action=Filter", ""),
        ("post", "action=trash&deletepost=Delete", "delete"),
        ("post", "action=trash", "trash"),
        ("edit-comments", "delete_all2=1&action=spam", "delete_all"),
        ("edit-comments", "action=-1", ""),
        ("comment", "action=cdc", "delete"),
        ("comment", "action=mac&dt=x", "approve"),
        ("comment", "action=approve&dt=spam", "spam"),
        ("comment", "action=approve&dt=trash", "trash"),
        (
            "comment",
            "action=approvecomment&deletecomment=1",
            "deletecomment",
        ),
        ("profile", "newuseremail=x&action=dismiss", "profile-email"),
        (
            "user-edit",
            "user_id=1&dismiss=1_new_email",
            "profile-email",
        ),
        ("profile", "action=update&newuseremail=x", "update"),
        ("profile", "action=profile-email", ""),
        ("user-edit", "user_id=1&dismiss=2_new_email", ""),
        // `IS_PROFILE_PAGE` is true only for one's own user on `user-edit.php`.
        ("user-edit", "user_id=2&newuseremail=x", ""),
        ("user-edit", "newuseremail=x", ""),
        ("user-edit", "user_id=1&newuseremail=x", "profile-email"),
        ("options", "adminhash=x&action=update", "adminhash"),
        ("options", "adminhash=&dismiss=new_admin_email", "dismiss"),
        ("options", "dismiss=x&action=update", "update"),
        // The names of the checked arguments' handlers are never asked for.
        ("options", "action=dismiss", ""),
        ("options", "action=adminhash", ""),
        ("options-privacy", "action=create-privacy-page", ""),
        ("edit-tags", "action=delete&delete_tags[]=2", "bulk-delete"),
        ("edit-tags", "action=-1", ""),
        // A Delete of no term is no action, unless the list was sent from
        // another address, which it is sent back to.
        ("edit-tags", "action=delete", ""),
        ("edit-tags", "action=delete&_wp_http_referer=", ""),
        ("edit-tags", "action=delete&_wp_http_referer=%2Fx", "delete"),
        ("edit-tags", "action=delete&tag_ID=2", "delete"),
        (
            "plugins",
            "action=deactivate-selected",
            "deactivate-selected",
        ),
        ("plugins", "action=-1", ""),
        (
            "export-personal-data",
            "action=resend&request_id[]=1",
            "privacy-requests",
        ),
        ("erase-personal-data", "x=1", "privacy-requests"),
    ] {
        // `post.php`'s and `comment.php`'s Delete buttons are posted.
        let (get, post) = match query.split_once("&deletepost") {
            Some((get, rest)) => (fields(get), fields(&format!("deletepost{rest}"))),
            None => (
                fields(query),
                fields(
                    query
                        .strip_prefix("action=approvecomment&")
                        .unwrap_or_default(),
                ),
            ),
        };
        let asked = Asked {
            get: &get,
            post: &post,
            referer: None,
            uri: b"/wp-admin/",
            home: HOME,
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        };
        assert_eq!(
            action(screen, &asked),
            expected.as_bytes(),
            "{screen} {query}"
        );
    }
}

/// The Privacy screen's actions are checked outside its policy guide, with
/// their own nonces, for those who may manage privacy options.
#[test]
fn privacy_actions() {
    let (admin, editor) = (role("administrator"), role("editor"));
    let set = format!("action=set-privacy-page&{}", nonce("set-privacy-page"));
    let file = "options-privacy.php";
    assert_eq!(outcome(&admin, file, Some(&set)), Some(501));
    let guide = "options-privacy.php?tab=policyguide";
    assert_eq!(outcome(&admin, guide, Some(&set)), None);
    assert_eq!(outcome(&admin, file, Some("x=1")), None);
    let unsigned = "action=set-privacy-page";
    assert_eq!(outcome(&admin, file, Some(unsigned)), Some(403));
    assert_eq!(outcome(&editor, file, Some(&set)), Some(403));
}

/// `comment.php`'s save of the edit screen: its nonce first, then
/// `edit_comment()`'s own check, which a comment that is not there fails.
#[test]
fn an_edited_comment_is_saved_only_where_the_user_may_edit_it() {
    let admin = role("administrator");
    let save =
        |id: &str, nonce: &str| format!("action=editedcomment&comment_ID={id}&_wpnonce={nonce}");
    let valid = |id: &str| save(id, &format!("%nonce:update-comment_{id}%"));
    let target = "comment.php";
    assert_eq!(outcome(&admin, target, Some(&valid("1"))), Some(501));
    assert_eq!(outcome(&admin, target, Some(&valid("99"))), Some(500));
    assert_eq!(outcome(&admin, target, Some(&save("1", "bad"))), Some(403));
}

/// Requests the goldens leave out: those that are not actions, those whose
/// next step is not ported, and arguments PHP reads oddly.
#[test]
fn what_is_not_ported_goes_on() {
    let admin = role("administrator");
    let (bulk, users) = (nonce("bulk-posts"), nonce("bulk-users"));
    let update = format!("action=update&{}", nonce("update-options"));
    for (target, body, expected) in [
        ("edit.php".to_string(), None, None),
        ("comment.php?action=editcomment&c=1".into(), None, None),
        ("revision.php?revision=1".into(), None, None),
        ("edit.php?action=-1".into(), None, None),
        ("edit.php?action=".into(), None, None),
        (
            "edit.php?action=trash&filter_action=Filter".into(),
            None,
            None,
        ),
        (
            "edit.php?action=trash&post_type=nope".into(),
            None,
            Some(500),
        ),
        (
            format!("edit.php?action=trash&post_type=post&post[]=1&{bulk}"),
            None,
            Some(501),
        ),
        // A core type with a screen of its own goes on to the bulk checks.
        (
            format!("edit.php?action=trash&post_type=wp_block&post[]=1&{bulk}"),
            None,
            Some(501),
        ),
        ("edit.php?action=trash&p=1".into(), None, Some(501)),
        (
            format!("edit.php?delete_all=1&post_status=trash&{bulk}"),
            None,
            Some(501),
        ),
        (
            format!("edit.php?action=trash&ids[]=1&{bulk}"),
            None,
            Some(501),
        ),
        (
            format!("edit.php?action=trash&post=1&{bulk}"),
            None,
            Some(501),
        ),
        (
            format!("edit.php?action=trash&media=0&{bulk}"),
            None,
            Some(501),
        ),
        (
            format!("edit.php?action=trash&post[]=&{bulk}"),
            None,
            Some(500),
        ),
        (
            format!("edit.php?action=edit&post[]=1&{bulk}"),
            None,
            Some(501),
        ),
        (
            format!("edit.php?action[]=trash&post[]=1&{bulk}"),
            None,
            Some(501),
        ),
        ("post.php?post=1".into(), None, None),
        ("post.php?action=edit&post=1".into(), None, None),
        (
            "post.php".into(),
            Some("action=editpost&post_ID=1".to_string()),
            Some(403),
        ),
        (
            format!("post.php?{}", nonce("update-post_1")),
            Some("action=editpost&post_ID=1".to_string()),
            Some(501),
        ),
        (
            format!("post.php?action=trash&post=-1&{}", nonce("trash-post_-1")),
            None,
            Some(410),
        ),
        (
            format!("post.php?action=trash&post=803&{}", nonce("trash-post_803")),
            None,
            Some(400),
        ),
        (
            "post.php".into(),
            Some("action=trash&post_ID=1&post_type[]=post".into()),
            Some(400),
        ),
        ("edit-tags.php?taxonomy=post_tag".into(), None, None),
        ("edit-tags.php?action=delete".into(), None, None),
        (
            "edit-tags.php?action=delete&taxonomy=nav_menu".into(),
            None,
            None,
        ),
        (
            "edit-tags.php?action=delete&taxonomy=post_tag".into(),
            None,
            None,
        ),
        (
            "edit-tags.php?action=delete&taxonomy=post_tag&_wp_http_referer=%2Fx".into(),
            None,
            Some(501),
        ),
        (
            "edit-tags.php?action=edit&taxonomy=post_tag&tag_ID=801".into(),
            None,
            Some(501),
        ),
        ("edit-comments.php".into(), None, None),
        (
            format!("edit-comments.php?delete_all=1&{}", nonce("bulk-comments")),
            None,
            Some(501),
        ),
        ("users.php".into(), None, None),
        (
            format!("users.php?changeit=1&new_role=editor&{users}"),
            None,
            Some(501),
        ),
        (
            format!("users.php?changeit=1&new_role[]=editor&users[]=801&{users}"),
            None,
            Some(501),
        ),
        (
            format!("users.php?changeit=1&users[]=801&{users}"),
            None,
            Some(403),
        ),
        (
            format!("users.php?changeit=1&new_role=editor&users[]=1&{users}"),
            None,
            Some(501),
        ),
        (
            format!(
                "users.php?action=dodelete&users[]=801&{}",
                nonce("delete-users")
            ),
            None,
            Some(501),
        ),
        (
            format!("users.php?action=resetpassword&{users}"),
            None,
            Some(501),
        ),
        (
            format!("users.php?action=resetpassword&users[]=1&users[]=9&{users}"),
            None,
            Some(501),
        ),
        (
            format!("users.php?action=delete&users[]=801&{users}"),
            None,
            Some(501),
        ),
        (
            "users.php?action=custom&users[]=801".into(),
            None,
            Some(501),
        ),
        ("user-new.php".into(), None, None),
        (
            "user-new.php".into(),
            Some("action=adduser&_wpnonce_add-user=%nonce:add-user%".into()),
            Some(501),
        ),
        ("profile.php".into(), None, None),
        (
            "profile.php".into(),
            Some("action=update&user_id=9".into()),
            Some(500),
        ),
        (
            "user-edit.php".into(),
            Some("action=update".into()),
            Some(500),
        ),
        ("profile.php?newuseremail=x".into(), None, Some(501)),
        (
            format!(
                "profile.php?dismiss=1_new_email&{}",
                nonce("dismiss-1_new_email")
            ),
            None,
            Some(501),
        ),
        ("profile.php?dismiss=1_new_email".into(), None, Some(403)),
        (
            "user-edit.php?user_id=801&dismiss=1_new_email".into(),
            None,
            None,
        ),
        ("options.php".into(), None, Some(501)),
        ("options.php?adminhash=x".into(), None, Some(501)),
        (
            "options.php?dismiss=new_admin_email".into(),
            None,
            Some(403),
        ),
        ("options.php".into(), Some(update.clone()), Some(501)),
        (
            "options.php?option_page=options".into(),
            Some(update),
            Some(501),
        ),
        (
            "options.php".into(),
            Some(format!(
                "action=update&option_page=0&{}",
                nonce("0-options")
            )),
            Some(403),
        ),
        (
            "options.php".into(),
            Some(format!(
                "action=update&option_page=misc&{}",
                nonce("misc-options")
            )),
            Some(501),
        ),
        ("options-permalink.php".into(), None, None),
        (
            "options-permalink.php".into(),
            Some("category_base=x".into()),
            Some(403),
        ),
        ("themes.php".into(), None, None),
        (
            "themes.php?action=delete&stylesheet=twentytwentyfive".into(),
            None,
            Some(403),
        ),
        (
            format!("themes.php?action=activate&{}", nonce("switch-theme_")),
            None,
            Some(501),
        ),
        ("index.php?action=trash".into(), None, None),
        (
            "edit.php?action=trash&post_type=post&post[]=1".into(),
            None,
            Some(403),
        ),
        (
            "users.php?action=delete&users[]=801".into(),
            None,
            Some(403),
        ),
        (
            "options.php?adminhash=x".into(),
            Some("action=update".into()),
            Some(501),
        ),
        (
            "options.php?adminhash=0".into(),
            Some("action=update".into()),
            Some(403),
        ),
        (
            "options.php?option_page=misc".into(),
            Some(format!("action=update&{}", nonce("misc-options"))),
            Some(501),
        ),
    ] {
        assert_eq!(
            outcome(&admin, &target, body.as_deref()),
            expected,
            "{target} {body:?}"
        );
    }
}

/// The checks that read a lock or the role: a locked post is skipped by
/// the bulk trash, refused by `post.php` and by Quick Edit.
#[test]
fn locks_and_roles() {
    let locked = Oracle {
        lock: true,
        ..role("administrator")
    };
    let bulk = nonce("bulk-posts");
    let trash = format!("edit.php?action=trash&post[]=1&{bulk}");
    assert_eq!(outcome(&locked, &trash, None), Some(501));
    let untrash = format!("edit.php?action=untrash&post[]=1&{bulk}");
    assert_eq!(outcome(&locked, &untrash, None), Some(500));
    let single = format!("post.php?action=trash&post=1&{}", nonce("trash-post_1"));
    let editing = "You cannot move this item to the Trash. <b>other</b> is currently editing.";
    let refused = check(&locked, &single, None, None);
    assert_eq!(refused, Some(Err(died(409, editing))));
    // The trashed post would refuse, were it not locked.
    let trashed = format!("edit.php?action=trash&post[]=802&{bulk}");
    assert_eq!(outcome(&locked, &trashed, None), Some(501));
    let trashed = format!("post.php?action=trash&post=802&{}", nonce("trash-post_802"));
    assert_eq!(outcome(&locked, &trashed, None), Some(409));
    for (kind, body) in [("post", "post_ID=1"), ("page", "post_ID=2&post_type=page")] {
        let body = format!("action=inline-save&{body}&_inline_edit=%nonce:inlineeditnonce%");
        let disabled = format!(
            "Saving is disabled: &lt;b&gt;other&lt;/b&gt; is currently editing this {kind}."
        );
        let refused = check(&locked, "admin-ajax.php", Some(&body), None);
        assert_eq!(refused, Some(Err(ajax(200, &disabled))));
    }
    let untrash = format!("post.php?action=untrash&post=1&{}", nonce("untrash-post_1"));
    assert_eq!(outcome(&locked, &untrash, None), Some(500));
    let activate = "themes.php?action=activate";
    assert_eq!(outcome(&role("subscriber"), activate, None), Some(403));
}

/// Who may edit theme options but not switch themes is shown the Themes
/// screen for any of its actions, a valid nonce or not, as PHP shows it:
/// nothing goes on to a write.
#[test]
fn only_who_may_switch_themes_acts_on_them() {
    let options = role("editor+edit_theme_options");
    let switch = nonce("switch-theme_twentytwentyfour");
    for target in [
        "themes.php?action=activate&stylesheet=twentytwentyfour".to_string(),
        format!("themes.php?action=activate&stylesheet=twentytwentyfour&{switch}"),
        "themes.php?action=delete&stylesheet=twentytwentyfour".to_string(),
    ] {
        assert_eq!(outcome(&options, &target, None), None, "{target}");
    }
    let admin = role("administrator");
    let target = format!("themes.php?action=activate&stylesheet=twentytwentyfour&{switch}");
    assert_eq!(outcome(&admin, &target, None), Some(501));
    let other = format!(
        "themes.php?action=activate&stylesheet=twentytwentyfour&{}",
        nonce("switch-theme_twentytwentythree")
    );
    assert_eq!(outcome(&admin, &other, None), Some(403));
}

/// `themes.php?action=delete` checks its nonce, then `delete_themes`, which
/// the browser switch grants to administrators; who may only edit options is
/// shown the screen.
#[test]
fn deleting_a_theme_checks_the_nonce_then_the_capability() {
    let target = "themes.php?action=delete&stylesheet=hyscribe-classic-fixture";
    let nonced = format!(
        "{target}&{}",
        nonce("delete-theme_hyscribe-classic-fixture")
    );
    let on = role("administrator+browser");
    assert_eq!(outcome(&on, target, None), Some(403));
    assert_eq!(outcome(&on, &nonced, None), Some(501));
    let other = format!("{target}&{}", nonce("delete-theme_x"));
    assert_eq!(outcome(&on, &other, None), Some(403));
    // Without the switch the capability is never granted.
    let refusal = check(&role("administrator"), &nonced, None, None);
    let Some(Err(refusal)) = refusal else {
        panic!("not refused");
    };
    assert_eq!(refusal.status, 403);
    let body = sent(&refusal);
    let body = String::from_utf8_lossy(&body);
    assert!(
        body.contains("Sorry, you are not allowed to delete this item."),
        "{body}"
    );
    let options = role("editor+edit_theme_options+browser");
    assert_eq!(outcome(&options, &nonced, None), None);
    assert!(names(deletes_theme, &nonced));
    assert!(!names(deletes_theme, "themes.php?action=activate"));
}

/// `wp_get_referer()` prefers `_wp_http_referer`, and gives nothing for the
/// page itself or another site.
#[test]
fn referers() {
    let admin = role("administrator");
    let link = |target: &str, referer: Option<&[u8]>| {
        let Some(Err(Refusal {
            body: Body::Page(_, message),
            ..
        })) = check(&admin, target, None, referer)
        else {
            panic!("{target}");
        };
        message.contains("href")
    };
    let given = "edit.php?action=trash&_wp_http_referer=http://127.0.0.1:8081/wp-admin/x.php";
    assert!(link(given, None));
    let target = "edit.php?action=trash";
    assert!(!link(target, Some(b"/wp-admin/edit.php?action=trash")));
    assert!(!link(
        target,
        Some(b"http://127.0.0.1:8081/wp-admin/edit.php?action=trash")
    ));
    assert!(!link(target, Some(b"http://elsewhere.test/")));
    assert!(!link(target, Some(b"0")));
}

/// The block editor's `meta-box-loader` request is checked for its own
/// nonce before `post.php`'s checks, for a post that exists and a request
/// whose IDs agree; a mismatch is the checks' own.
#[test]
fn the_meta_box_loader_nonce_comes_first() {
    let admin = role("administrator");
    let update = nonce("update-post_1");
    let status = |target: String, body: &str| outcome(&admin, &target, Some(body));
    let base = "post.php?post=1&action=edit&meta-box-loader=1";
    let body = format!("action=editpost&post_ID=1&{update}");
    assert_eq!(
        status(format!("{base}&meta-box-loader-nonce=bad"), &body),
        Some(403)
    );
    assert_eq!(status(base.into(), &body), Some(403));
    let good = format!("{base}&meta-box-loader-nonce=%nonce:meta-box-loader%");
    assert_eq!(status(good, &body), Some(501));
    // A post that is not there, and a mismatch, are the checks' own.
    let form = "action=editpost&post_ID=99999";
    let missing = status(
        "post.php?post=99999&action=edit&meta-box-loader=1".into(),
        form,
    );
    let plain = status("post.php?post=99999&action=edit".into(), form);
    assert_eq!(missing, plain);
    let differ = format!("{base}&meta-box-loader-nonce=bad");
    assert_eq!(status(differ, "action=editpost&post_ID=2"), Some(400));
}

/// `admin-ajax.php` before the actions: the action given, and the user.
#[test]
fn ajax_shell() {
    let ajax = |site: Option<&dyn ActionSite>, query: &str, body: &str| {
        let (get, post) = (fields(query), fields(body));
        let asked = Asked {
            get: &get,
            post: &post,
            referer: None,
            uri: b"/wp-admin/admin-ajax.php",
            home: HOME,
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        };
        admin_ajax(site, &asked).map_or_else(|refusal| refusal.status, |()| 501)
    };
    assert_eq!(ajax(None, "", "action[]=x"), 400);
    assert_eq!(ajax(None, "", "action=heartbeat"), 501);
    assert_eq!(ajax(None, "", "action=generate-password"), 501);
    assert_eq!(ajax(None, "", "action=delete-tag"), 400);
    let admin = role("administrator");
    let site: Option<&dyn ActionSite> = Some(&admin);
    assert_eq!(ajax(site, "", "action=x&wp_customize=on"), 501);
    assert_eq!(ajax(site, "", "action=check_plugin_dependencies"), 501);
    assert_eq!(ajax(site, "action=rest-nonce", ""), 501);
    assert_eq!(ajax(site, "action=heartbeat", ""), 400);
    // A heartbeat without its nonce is `wp_send_json_error()`'s.
    assert_eq!(ajax(site, "action=rest-nonce", "action=heartbeat"), 200);
    assert_eq!(ajax(site, "", "action=heartbeat&_nonce=0"), 200);
    assert_eq!(ajax(site, "", "action=heartbeat&_nonce=x"), 501);
    // The Events and News widget's two requests: the feed loader is a GET
    // with no checks of its own, the events a POST past `community_events`.
    assert_eq!(ajax(site, "action=dashboard-widgets", ""), 501);
    assert_eq!(ajax(site, "", "action=dashboard-widgets"), 400);
    assert_eq!(ajax(site, "action=get-community-events", ""), 400);
    assert_eq!(ajax(site, "", "action=get-community-events"), 403);
    assert_eq!(
        ajax(
            site,
            "",
            "action=get-community-events&_ajax_nonce=%nonce:community_events%"
        ),
        501
    );
}

/// No other branch lets a write past its own checks: the Customizer's
/// flags, an email change's confirmation or dismissal, an array role.
#[test]
fn no_branch_skips_a_write_s_checks() {
    let (subscriber, admin) = (role("subscriber"), role("administrator"));
    let passed = |site: &Oracle, target: &str, body: Option<&str>| {
        check(site, target, body, None).is_some_and(|checked| checked.is_ok())
    };
    for body in [
        "action=delete-tag&tag_ID=1&wp_customize=on",
        "action=destroy-sessions&user_id=801&customize_changeset_uuid=x",
        "action=customize_save&wp_customize=on",
    ] {
        assert!(!passed(&subscriber, "admin-ajax.php", Some(body)), "{body}");
        assert!(!passed(&admin, "admin-ajax.php", Some(body)), "{body}");
        let refused = outcome(&subscriber, "admin-ajax.php", Some(body));
        assert_eq!(refused, Some(501), "{body}");
    }
    let dismiss = nonce("dismiss-1_new_email");
    for target in [
        "profile.php?newuseremail=x".to_string(),
        "user-edit.php?user_id=1&newuseremail=x".to_string(),
        format!("profile.php?dismiss=1_new_email&{dismiss}"),
    ] {
        let update = Some("action=update");
        assert_eq!(outcome(&admin, &target, update), Some(403), "{target}");
    }
    let users = nonce("bulk-users");
    let array = format!("users.php?changeit=1&new_role[]=editor&users[]=801&{users}");
    assert!(!passed(&admin, &array, None));
    assert_eq!(outcome(&admin, &array, None), Some(501));
}

/// What the Customizer's save leaves to a later port answers 501 as it did
/// before, and what it decides alone is decided as PHP decides it (the
/// recorded cases are in `refusals_match_php`).
#[test]
fn the_customizer_s_save_leaves_what_is_not_ported() {
    let admin = role("administrator");
    let new = "customize_changeset_uuid=11111111-1111-4111-8111-111111111111";
    let nonce = "nonce=%nonce:save-customize_twentytwentyfive%";
    let checked = |target: &str, body: &str| {
        let checked = check(&admin, target, Some(body), None);
        checked.map(|checked| checked.map_or_else(|refusal| refusal.status, |()| 0))
    };
    let post = |extra: &str| {
        let body = format!("action=customize_save&{new}&{nonce}{extra}");
        checked("admin-ajax.php", &body)
    };
    // Past every check: the handler's.
    assert_eq!(post(""), Some(0));
    assert_eq!(post("&customize_theme=twentytwentyfive"), Some(0));
    assert_eq!(post("&customize_changeset_autosave=0"), Some(0));
    for extra in [
        "&customize_theme=twentytwentyfour",
        "&customize_changeset_autosave=1",
        "&customize_changeset_date=2999-01-01+00:00:00",
    ] {
        assert_eq!(post(extra), Some(501), "{extra}");
    }
    let body = |uuid: &str| format!("action=customize_save&{uuid}&{nonce}");
    let uuid = "customize_changeset_uuid=44444444-4444-4444-8444-444444444444";
    assert_eq!(checked("admin-ajax.php", &body(uuid)), Some(0));
    assert_eq!(
        checked("admin-ajax.php", &body("customize_changeset_uuid=")),
        Some(501)
    );
    assert_eq!(
        checked("admin-ajax.php", &body("customize_changeset_uuid[]=x")),
        Some(200)
    );
    // The action is a `$_GET` one: the manager is made, but nothing is posted.
    let target = format!("admin-ajax.php?action=customize_save&{new}");
    assert_eq!(checked(&target, nonce), Some(501));
}

/// A widget's update from the Customizer: its own nonce and capability, for
/// the active theme, and only where the manager is made.
#[test]
fn the_customizer_s_widget_update_is_checked() {
    let checked = |role_name: &'static str, target: &str, body: &str| {
        let checked = check(&role(role_name), target, Some(body), None);
        checked.map(|checked| checked.map_or_else(|refusal| refusal.status, |()| 0))
    };
    let post = |who: &'static str, body: &str| {
        checked(
            who,
            "admin-ajax.php",
            &format!("action=update-widget&{body}"),
        )
    };
    let on = "wp_customize=on&nonce=%nonce:update-widget%";
    let uuid = "customize_changeset_uuid=11111111-1111-4111-8111-111111111111";
    assert_eq!(post("administrator", on), Some(0));
    assert_eq!(post("administrator", &format!("{on}&{uuid}")), Some(0));
    let empty = format!("{on}&customize_changeset_uuid=");
    assert_eq!(post("administrator", &empty), Some(0));
    let by_uuid = format!("{uuid}&nonce=%nonce:update-widget%");
    assert_eq!(post("administrator", &by_uuid), Some(0));
    assert_eq!(post("administrator", "wp_customize=on"), Some(403));
    assert_eq!(
        post("administrator", &format!("{on}&customize_changeset_uuid=x")),
        Some(200)
    );
    assert_eq!(post("editor", on), Some(200));
    for unported in [
        "wp_customize=off&nonce=%nonce:update-widget%",
        "wp_customize=on&nonce=%nonce:update-widget%&customize_theme=twentytwentyfour",
    ] {
        assert_eq!(post("administrator", unported), Some(501), "{unported}");
    }
    let target = "admin-ajax.php?action=update-widget";
    assert_eq!(checked("administrator", target, on), Some(501));
    // Without the Customizer there is no such action, nonce or not.
    for who in ["administrator", "subscriber"] {
        let bare = "nonce=%nonce:update-widget%&widget-id=text-2";
        assert_eq!(post(who, bare), Some(400), "{who}");
    }
}

/// The Menus panel's actions: only where the manager is made for a user who
/// may customize, behind their nonce, a new post behind its type's
/// permissions too.
#[test]
fn the_menus_panel_s_actions_are_checked() {
    let post = |who: &'static str, body: &str| {
        let checked = check(&role(who), "admin-ajax.php", Some(body), None);
        checked.map(|checked| checked.map_or_else(|refusal| refusal.status, |()| 0))
    };
    let field = "customize-menus-nonce=%nonce:customize-menus%";
    let on = format!("wp_customize=on&{field}");
    // Who may not customize gets no further than the preview without a changeset.
    let draft = "customize_changeset_uuid=22222222-2222-4222-8222-222222222222";
    for action in [
        "load-available-menu-items-customizer",
        "search-available-menu-items-customizer",
    ] {
        let post = |who, body: &str| post(who, &format!("action={action}&{body}"));
        assert_eq!(post("administrator", &on), Some(0), "{action}");
        assert_eq!(post("administrator", "wp_customize=on"), Some(403));
        for who in ["editor", "subscriber"] {
            assert_eq!(post(who, &on), Some(200));
            assert_eq!(post(who, &format!("{on}&{draft}")), Some(400));
        }
        assert_eq!(post("administrator", field), Some(400));
        let elsewhere = format!("{on}&customize_theme=twentytwentyfour");
        assert_eq!(post("administrator", &elsewhere), Some(501));
    }
    let insert = |who, given: &str| {
        let action = "action=customize-nav-menus-insert-auto-draft";
        post(who, &format!("{action}&{on}{given}"))
    };
    let bare = "action=customize-nav-menus-insert-auto-draft&wp_customize=on";
    let refused = check(&role("administrator"), "admin-ajax.php", Some(bare), None);
    let refused = refused.unwrap().err().unwrap();
    assert_eq!(refused.status, 400);
    assert!(matches!(refused.body, Body::Json(body) if body.contains("bad_nonce")));
    let page = "&params[post_type]=page&params[post_title]=x";
    assert_eq!(insert("administrator", page), Some(0));
    assert_eq!(insert("editor", page), Some(200));
    assert_eq!(insert("editor", &format!("{page}&{draft}")), Some(400));
    // Who may customize but not write gets no post.
    let designer = "subscriber+edit_theme_options";
    assert_eq!(insert(designer, page), Some(403));
    assert_eq!(insert("contributor+edit_theme_options", page), Some(403));
    let written = "&params[post_type]=post&params[post_title]=x";
    let contributor = "contributor+edit_theme_options";
    assert_eq!(insert(contributor, written), Some(403));
    assert_eq!(insert("author+edit_theme_options", written), Some(0));
    for (given, status) in [
        ("&params[post_type]=attachment&params[post_title]=x", 501),
        ("&params[post_type]=nope&params[post_title]=x", 400),
        ("&params[post_type]=page&params[post_title]=0", 200),
        ("&params[post_type]=post&params[post_title]=0", 200),
        ("&params[post_type]=page&params[post_title]=+", 400),
        (
            "&params[post_type]=page&params[post_title]=x&params[x]=1",
            400,
        ),
        ("&params=x", 400),
        ("", 400),
    ] {
        assert_eq!(insert("administrator", given), Some(status), "{given}");
    }
}

/// The users list's refusals of a role that may list users but not change
/// them, which no core role is, and of a term that does not exist.
#[test]
fn refusals_of_other_roles() {
    let lister = role("editor+list_users");
    let users = nonce("bulk-users");
    for (target, expected) in [
        (
            format!("users.php?changeit=1&new_role=editor&users[]=801&{users}"),
            403,
        ),
        (
            format!("users.php?action=resetpassword&users[]=801&{users}"),
            500,
        ),
        (
            format!("users.php?action=resetpassword&users[]=1&{users}"),
            501,
        ),
        (
            format!(
                "users.php?action=dodelete&users[]=801&delete_option=delete&{}",
                nonce("delete-users")
            ),
            403,
        ),
    ] {
        assert_eq!(outcome(&lister, &target, None), Some(expected), "{target}");
    }
    let deleting = format!(
        "users.php?action=dodelete&users[]=801&{}",
        nonce("delete-users")
    );
    assert_eq!(outcome(&lister, &deleting, None), Some(501));
    let resetting = format!("users.php?action=resetpassword&users[]=1&users[]=801&{users}");
    assert_eq!(outcome(&lister, &resetting, None), Some(500));
    let tag = "action=add-tag&taxonomy=&_wpnonce_add-tag=%nonce:add-tag%";
    assert_eq!(
        outcome(&role("contributor"), "admin-ajax.php", Some(tag)),
        Some(200)
    );
    let edited = format!(
        "action=editedtag&taxonomy=post_tag&tag_ID=9&{}",
        nonce("update-tag_9")
    );
    let admin = role("administrator");
    assert_eq!(outcome(&admin, "edit-tags.php", Some(&edited)), Some(403));
}

/// The Ajax actions' checks past their nonce, where the goldens do not go.
#[test]
fn ajax_actions() {
    let admin = role("administrator");
    for (body, expected) in [
        (
            "action=add-tag&taxonomy=nope&_wpnonce_add-tag=%nonce:add-tag%",
            501,
        ),
        ("action=add-tag&_wpnonce_add-tag=%nonce:add-tag%", 501),
        (
            "action=inline-save-tax&taxonomy=post_tag&_inline_edit=%nonce:taxinlineeditnonce%",
            200,
        ),
        (
            "action=inline-save&_inline_edit=%nonce:inlineeditnonce%",
            200,
        ),
        (
            "action=closed-postboxes&hidden[]=x&closedpostboxesnonce=%nonce:closedpostboxes%",
            501,
        ),
        (
            "action=hidden-columns&page[]=x&screenoptionnonce=%nonce:screen-options-nonce%",
            200,
        ),
        (
            "action=meta-box-order&_ajax_nonce=%nonce:meta-box-order%",
            501,
        ),
        (
            "action=meta-box-reordering&enabled=0&screenoptionnonce=%nonce:screen-options-nonce%",
            501,
        ),
        ("action=meta-box-reordering&enabled=0", 403),
        ("action=delete-comment&id=9", 501),
        ("action=delete-comment&id=-1", 501),
        ("action=dim-comment&id=1&new=approved", 501),
        ("action=dim-comment&id=2&new=spam", 501),
        ("action=dim-comment&id=4&new=unapproved", 501),
        ("action=dim-comment&id=5&new=trash", 501),
        ("action=dim-comment&id=3&new=", 403),
        (
            "action=dim-comment&id=3&_wpnonce=%nonce:approve-comment_3%",
            501,
        ),
        (
            "action=save-user-color-scheme&nonce=%nonce:save-color-scheme%",
            200,
        ),
        // The live search of Add Plugins, past `check_ajax_referer( 'updates' )`.
        (
            "action=search-install-plugins&_ajax_nonce=%nonce:updates%",
            501,
        ),
        (
            "action=search-install-plugins&_wpnonce=%nonce:updates%",
            501,
        ),
        ("action=search-install-plugins", 403),
        (
            "action=search-install-plugins&_ajax_nonce=%nonce:heartbeat-nonce%",
            403,
        ),
    ] {
        assert_eq!(
            outcome(&admin, "admin-ajax.php", Some(body)),
            Some(expected),
            "{body}"
        );
    }
    let dim = "action=dim-comment&id=2&_wpnonce=%nonce:approve-comment_2%";
    assert_eq!(
        outcome(&role("contributor"), "admin-ajax.php", Some(dim)),
        Some(200)
    );
}

/// `post.php`'s Quick Draft: `exit` for who may not write posts, the form
/// for a bad nonce or an empty form, else the referer of its post's type
/// and `edit_post()`'s capability; and the Screen Options form on any screen.
#[test]
fn quick_drafts_and_screen_options() {
    let draft = |id: &str, rest: &str| {
        format!(
            "action=post-quickdraft-save&post_ID={id}&post_title=T&_wpnonce=%nonce:add-post%{rest}"
        )
    };
    for (who, body, expected) in [
        ("subscriber", draft("1", ""), 200),
        ("administrator", draft("1", "&_wpnonce=bad"), 501),
        ("administrator", draft("99", ""), 403),
        ("administrator", draft("2", ""), 403),
        ("administrator", draft("1", "&post_type=post"), 501),
        ("author", draft("801", ""), 500),
        ("author", draft("801", "&post_title=+"), 501),
        ("author", draft("801", "&content[]=x"), 501),
        ("author", draft("801", "&post_title[]=x"), 501),
    ] {
        assert_eq!(
            outcome(&role(who), "post.php", Some(&body)),
            Some(expected),
            "{who} {body}"
        );
    }
    let admin = role("administrator");
    assert_eq!(
        outcome(
            &admin,
            "post.php?action=post-quickdraft-save&post_ID=1",
            None
        ),
        None
    );
    let options = "wp_screen_options[option]=edit_per_page&screenoptionnonce=";
    let valid = format!("{options}%nonce:screen-options-nonce%");
    for (target, body, expected) in [
        ("index.php", valid.as_str(), Some(501)),
        ("edit.php", options, Some(403)),
        ("index.php", "wp_screen_options=x", None),
    ] {
        assert_eq!(
            outcome(&admin, target, Some(body)),
            expected,
            "{target} {body}"
        );
    }
    let both = "removewidget=1&removeinactivewidgets=1";
    for (screen, body, expected) in [
        ("edit", valid.as_str(), "screen-options"),
        ("admin-ajax", valid.as_str(), ""),
        ("widgets", "savewidget=", "savewidget"),
        ("widgets", both, "savewidget"),
        (
            "widgets",
            "removeinactivewidgets=1",
            "removeinactivewidgets",
        ),
        ("widgets", "action=savewidget", ""),
        // `themes.php` checks `$_GET['action']`, so a body's names none.
        ("themes", "action=activate", ""),
    ] {
        let post = fields(body);
        let asked = Asked {
            get: &[],
            post: &post,
            referer: None,
            uri: b"/wp-admin/",
            home: HOME,
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        };
        assert_eq!(
            action(screen, &asked),
            expected.as_bytes(),
            "{screen} {body}"
        );
    }
}

/// `upload.php`'s bulk actions in list mode: the grid, a screen of its own
/// and no action are not actions; who may not upload, or has no valid
/// nonce, is refused; what `wp_trash_post()`, `wp_untrash_post()` and
/// `wp_delete_attachment()` fail on dies, and the rest goes on.
#[test]
fn media_bulk_actions_are_checked_as_php_checks_them() {
    let bulk = nonce("bulk-media");
    let upload = |query: &str| format!("upload.php?{query}&{bulk}");
    let delete = upload("action=delete&media[]=804");
    for mode in [Some("grid"), Some(""), None] {
        let site = Oracle {
            mode,
            ..role("administrator")
        };
        assert_eq!(outcome(&site, &delete, None), None, "{mode:?}");
    }
    // The list's own form names its mode, whatever the user's is.
    let site = Oracle {
        mode: Some("grid"),
        ..role("administrator")
    };
    for (query, expected) in [
        ("mode=list&action=trash&media[]=801", Some(501)),
        ("mode=list&action=-1&action2=-1&media[]=801", None),
        ("mode=grid&action=trash&media[]=801", None),
        ("mode=table&action=trash&media[]=801", None),
        ("mode[]=list&action=trash&media[]=801", None),
    ] {
        assert_eq!(outcome(&site, &upload(query), None), expected, "{query}");
    }
    let site = role("administrator");
    let grid = upload("mode=grid&action=trash&media[]=801");
    assert_eq!(outcome(&site, &grid, None), None);
    assert_eq!(outcome(&site, "upload.php", None), None);
    assert_eq!(outcome(&role("subscriber"), &delete, None), Some(403));
    let unsigned = "upload.php?action=delete&media[]=804";
    assert_eq!(outcome(&site, unsigned, None), Some(403));
    for (query, expected) in [
        ("action=trash&media[]=802", 500),
        ("action=trash&media[]=801", 501),
        ("action=untrash&media[]=801", 500),
        ("action=untrash&media[]=802", 501),
        ("action=delete&media[]=801", 500),
        ("action=delete&media[]=804", 501),
        ("action=delete&media[]=999", 500),
        ("action=delete&ids=804,801", 501),
        ("action=delete&ids=999,804", 500),
        ("action=delete&ids[]=804", 501),
        ("action=attach&found_post_id=1&media[]=804", 501),
    ] {
        let status = outcome(&site, &upload(query), None);
        assert_eq!(status, Some(expected), "{query}");
    }
    // Who may not delete the post is refused.
    let author = role("author");
    let status = outcome(&author, &upload("action=delete&media[]=801"), None);
    assert_eq!(status, Some(500));
    // Nothing to check without an attachment, which a parsed request never lacks.
    let none = [(Key::String(b"media".to_vec()), Value::Array(Vec::new()))];
    let asked = Asked {
        get: &[],
        post: &none,
        referer: None,
        uri: b"/wp-admin/upload.php",
        home: HOME,
        user: 1,
        now: 0,
        ip: b"",
        agent: b"",
        form: None,
    };
    let trash = Value::String(b"trash".to_vec());
    assert_eq!(media_bulk(&site, &asked, &trash), Ok(()));
}

/// `wp_ajax_save_attachment_compat()` does not read fields that are no list.
#[test]
fn attachment_fields_that_are_no_list_are_not_ported() {
    let site = role("administrator");
    let nonce = "nonce=%nonce:update-post_804%";
    let sent = |fields: &str| {
        let body = format!("action=save-attachment-compat&id=804&{nonce}{fields}");
        outcome(&site, "admin-ajax.php", Some(&body))
    };
    assert_eq!(sent("&attachments=x"), Some(501));
    assert_eq!(sent("&attachments[804][a]=b"), Some(501));
    // No fields, or none of this attachment, change nothing.
    assert_eq!(sent(""), Some(200));
    assert_eq!(sent("&attachments[805][a]=b"), Some(200));
}

/// `wp_ajax_delete_post()`: its nonce, and a post the user may delete.
#[test]
fn deleting_a_post_by_ajax_is_checked_as_php_checks_it() {
    let site = role("administrator");
    let sent = |id: u64, nonce: &str| {
        let body = format!("action=delete-post&id={id}&{nonce}");
        outcome(&site, "admin-ajax.php", Some(&body))
    };
    assert_eq!(sent(804, "_ajax_nonce=%nonce:delete-post_804%"), Some(501));
    assert_eq!(sent(804, "_ajax_nonce=wrong"), Some(403));
    assert_eq!(sent(999, "_ajax_nonce=%nonce:delete-post_999%"), Some(200));
}

/// `wp_ajax_image_editor()`: a post the user may edit, checked before its
/// nonce, which is the post's own.
#[test]
fn the_image_editor_by_ajax_is_checked_as_php_checks_it() {
    let site = role("administrator");
    let sent = |post: &str, nonce: &str| {
        let body = format!("action=image-editor&postid={post}&do=save&{nonce}");
        outcome(&site, "admin-ajax.php", Some(&body))
    };
    assert_eq!(
        sent("804", "_ajax_nonce=%nonce:image_editor-804%"),
        Some(501)
    );
    assert_eq!(sent("804", "_wpnonce=%nonce:image_editor-804%"), Some(501));
    assert_eq!(sent("804", "_ajax_nonce=wrong"), Some(403));
    assert_eq!(
        sent("804", "_ajax_nonce=%nonce:image_editor-805%"),
        Some(403)
    );
    // A post the user may not edit, or none, is refused before its nonce.
    assert_eq!(
        sent("999", "_ajax_nonce=%nonce:image_editor-999%"),
        Some(200)
    );
    assert_eq!(sent("", "_ajax_nonce=wrong"), Some(200));
    assert_eq!(sent("x", "_ajax_nonce=wrong"), Some(200));
    let author = role("author");
    let body = "action=image-editor&postid=801&_ajax_nonce=%nonce:image_editor-801%";
    assert_eq!(outcome(&author, "admin-ajax.php", Some(body)), Some(200));
    // Only `$_POST` registers it.
    let query =
        "admin-ajax.php?action=image-editor&postid=804&_ajax_nonce=%nonce:image_editor-804%";
    assert_eq!(outcome(&site, query, None), Some(400));
}

/// `wp_ajax_imgedit_preview()`: `$_GET` alone, a post the user may edit, then
/// the post's nonce.
#[test]
fn the_image_preview_by_ajax_is_checked_as_php_checks_it() {
    let site = role("administrator");
    let sent = |post: &str, nonce: &str| {
        let query = format!("admin-ajax.php?action=imgedit-preview&postid={post}&{nonce}");
        outcome(&site, &query, None)
    };
    assert_eq!(
        sent("804", "_ajax_nonce=%nonce:image_editor-804%"),
        Some(501)
    );
    assert_eq!(sent("804", "_wpnonce=%nonce:image_editor-804%"), Some(501));
    assert_eq!(sent("804", "_ajax_nonce=wrong"), Some(403));
    assert_eq!(sent("999", "_ajax_nonce=wrong"), Some(200));
    assert_eq!(sent("", "_ajax_nonce=wrong"), Some(200));
    let body = "action=imgedit-preview&postid=804&_ajax_nonce=%nonce:image_editor-804%";
    assert_eq!(outcome(&site, "admin-ajax.php", Some(body)), Some(400));
}

/// `wp_ajax_crop_image()`: the nonce of `nonce` alone, then a post the user
/// may edit, which `wp_send_json_error()` refuses.
#[test]
fn cropping_an_image_by_ajax_is_checked_as_php_checks_it() {
    let site = role("administrator");
    let sent = |id: &str, nonce: &str| {
        let body = format!("action=crop-image&id={id}&{nonce}");
        outcome(&site, "admin-ajax.php", Some(&body))
    };
    assert_eq!(sent("804", "nonce=%nonce:image_editor-804%"), Some(501));
    assert_eq!(
        sent("804", "_ajax_nonce=%nonce:image_editor-804%"),
        Some(403)
    );
    assert_eq!(sent("804", "nonce=wrong"), Some(403));
    assert_eq!(sent("999", "nonce=%nonce:image_editor-999%"), Some(200));
    assert_eq!(sent("-804", "nonce=%nonce:image_editor-804%"), Some(501));
    assert_eq!(sent("0", "nonce=%nonce:image_editor-0%"), Some(200));
    let author = role("author");
    let body = "action=crop-image&id=801&nonce=%nonce:image_editor-801%";
    assert_eq!(outcome(&author, "admin-ajax.php", Some(body)), Some(200));
}

/// `wp_ajax_wp_remove_post_lock()`: `wp_die( 0 )` without a post or a lock,
/// its nonce of the post, a post the user may edit, and a list lock, which
/// PHP's `explode()` cannot take.
#[test]
fn removing_a_post_lock_by_ajax_is_checked_as_php_checks_it() {
    let site = role("administrator");
    let sent = |post: &str, lock: &str, nonce: &str| {
        let body =
            format!("action=wp-remove-post-lock&post_ID={post}&active_post_lock={lock}&{nonce}");
        outcome(&site, "admin-ajax.php", Some(&body))
    };
    let good = "_wpnonce=%nonce:update-post_804%";
    assert_eq!(sent("804", "100:1", good), Some(501));
    assert_eq!(sent("", "100:1", good), Some(200));
    assert_eq!(sent("804", "", good), Some(200));
    assert_eq!(sent("999", "100:1", good), Some(200));
    assert_eq!(sent("804", "100:1", "_wpnonce=wrong"), Some(403));
    assert_eq!(
        sent("804", "100:1", "_ajax_nonce=%nonce:update-post_804%"),
        Some(501)
    );
    let list = format!("action=wp-remove-post-lock&post_ID=804&active_post_lock[]=100&{good}");
    assert_eq!(outcome(&site, "admin-ajax.php", Some(&list)), Some(501));
    // Who may not edit the post, here another user's draft, is refused
    // with `-1`.
    let author = role("author");
    let body = "action=wp-remove-post-lock&post_ID=3&active_post_lock=100:1&_wpnonce=%nonce:update-post_3%";
    assert_eq!(outcome(&author, "admin-ajax.php", Some(body)), Some(200));
}

/// What `current_action()` makes of the media list's arguments: attaching,
/// detaching and emptying the Trash, from either button.
#[test]
fn the_media_lists_actions_are_named_as_php_names_them() {
    let named = |query: &str| {
        let get = fields(query);
        let asked = Asked {
            get: &get,
            post: &[],
            referer: None,
            uri: b"/wp-admin/upload.php",
            home: HOME,
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        };
        media_action(&asked).map(|action| action.to_php_string())
    };
    let some = |name: &str| Some(name.as_bytes().to_vec());
    assert_eq!(named("media[]=1&found_post_id=2"), some("attach"));
    assert_eq!(named("media[]=1&parent_post_id=2"), some("detach"));
    assert_eq!(named("delete_all=1"), some("delete_all"));
    assert_eq!(named("delete_all2=1"), some("delete_all"));
    assert_eq!(named("action=trash"), some("trash"));
    assert_eq!(named("found_post_id=2"), None);
}

/// `wp_ajax_save_attachment()` answers an error before it saves, for a
/// request without what it needs, a nonce, or a post that is no attachment.
#[test]
fn attachment_saves_that_php_answers_an_error_are_refused() {
    let site = role("administrator");
    let sent = |body: &str| outcome(&site, "admin-ajax.php", Some(body));
    let nonce = "nonce=%nonce:update-post_804%";
    let saved = format!("action=save-attachment&id=804&changes[title]=x&{nonce}");
    assert_eq!(sent(&saved), Some(501));
    let unchanged = format!("action=save-attachment&id=804&{nonce}");
    assert_eq!(sent(&unchanged), Some(200));
    assert_eq!(sent("action=save-attachment&changes[title]=x"), Some(200));
    assert_eq!(
        sent("action=save-attachment&id=0&changes[title]=x"),
        Some(200)
    );
    let wrong = "action=save-attachment&id=804&changes[title]=x&nonce=wrong";
    assert_eq!(sent(wrong), Some(403));
    let post = "action=save-attachment&id=1&changes[title]=x&nonce=%nonce:update-post_1%";
    assert_eq!(sent(post), Some(200));
}

/// `plugins.php`'s actions: activating and deactivating one plugin by its
/// nonce, deleting refused as `delete_plugins` is never granted, and the
/// others, clearing the recently active list among them, not ported.
#[test]
fn plugin_actions() {
    let admin = role("administrator");
    let file = "hyscribe-test/hyscribe-test.php";
    assert_eq!(outcome(&admin, "plugins.php", None), None);
    for action in ["activate", "deactivate"] {
        let target = format!("plugins.php?action={action}&plugin={file}");
        let nonced = format!("{target}&{}", nonce(&format!("{action}-plugin_{file}")));
        assert_eq!(outcome(&admin, &nonced, None), Some(501), "{action}");
        assert_eq!(outcome(&admin, &target, None), Some(403), "{action}");
        assert_eq!(
            outcome(&role("editor"), &nonced, None),
            Some(403),
            "{action}"
        );
    }
    let delete = format!(
        "plugins.php?action=delete-selected&checked[]={file}&{}",
        nonce("bulk-plugins")
    );
    assert_eq!(outcome(&admin, &delete, None), Some(500));
    // With the switch, the list's nonce lets the deletion on to the site.
    let on = role("administrator+browser");
    assert_eq!(outcome(&on, &delete, None), Some(501));
    let bare = format!("plugins.php?action=delete-selected&checked[]={file}");
    assert_eq!(outcome(&on, &bare, None), Some(403));
    assert!(names(deletes_plugins, &delete));
    assert!(!names(
        deletes_plugins,
        &bare.replace("delete-selected", "activate")
    ));
    let clear = Some("clear-recent-list=Clear+List&action=-1");
    assert_eq!(outcome(&admin, "plugins.php", clear), Some(501));
    assert_eq!(
        outcome(&admin, "plugins.php?action=resume", None),
        Some(501)
    );
}

/// WordPress 7.2 removed the compression test: `wp-compression-test` is an
/// action no handler answers, so every role gets `wp_die( 0 )` with 400,
/// whatever `test` it carries (recorded by `reference/compression-test`'s
/// last run).
#[test]
fn the_compression_test_action_is_unknown() {
    for who in ["administrator", "editor", "subscriber"] {
        for query in ["test=1", "test=2", "test=yes&_ajax_nonce=x", ""] {
            let target = format!("admin-ajax.php?action=wp-compression-test&{query}");
            let refusal = check(&role(who), &target, None, None).unwrap().unwrap_err();
            assert_eq!(refusal.status, 400, "{who} {query}");
            assert_eq!(sent(&refusal), b"0", "{who} {query}");
        }
    }
}

/// `options.php` saves the group of a setting an extension registered, as
/// the plugin it stands in for adds it to `allowed_options`; who may save
/// it is what `option_page_capability_{$option_page}` leaves.
#[test]
fn an_extension_s_settings_group_is_allowed() {
    let body = format!(
        "option_page=hyscribe_test&action=update&{}",
        nonce("hyscribe_test-options")
    );
    let site = Oracle {
        settings: &[("hyscribe_test", "ext_title")],
        ..role("administrator")
    };
    assert_eq!(outcome(&site, "options.php", Some(&body)), Some(501));
    // Core's site default has no such group.
    assert_eq!(
        check(&role("administrator"), "options.php", Some(&body), None)
            .unwrap()
            .unwrap_err()
            .status,
        500
    );
    let editor = Oracle {
        settings: &[("hyscribe_test", "ext_title")],
        ..role("editor")
    };
    assert_eq!(outcome(&editor, "options.php", Some(&body)), Some(403));
    let cap = Value::String(b"edit_posts".to_vec());
    let answers = [("option_page_capability_hyscribe_test", cap)];
    let (checked, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
        outcome(&editor, "options.php", Some(&body))
    });
    assert_eq!(checked, Some(501));
    let manage = Value::String(b"manage_options".to_vec());
    let asked = (
        "option_page_capability_hyscribe_test".to_string(),
        manage,
        Vec::new(),
    );
    // Then the capability is checked, through `map_meta_cap`.
    assert_eq!(fired.first(), Some(&asked));
}

/// Each action of the Menus screen asks for its own nonce in its own field,
/// and the locations' only when some were posted.
#[test]
fn the_menus_screen_s_nonces() {
    let site = role("administrator");
    let settings = "menu-settings-column-nonce";
    for (action, field, nonce, saves) in [
        ("add-menu-item", settings, "add-menu_item", false),
        ("move-up-menu-item", "_wpnonce", "move-menu_item", false),
        ("move-down-menu-item", "_wpnonce", "move-menu_item", false),
        ("delete-menu-item", "_wpnonce", "delete-menu_item_7", false),
        ("delete", "_wpnonce", "delete-nav_menu-5", false),
        ("delete_menus", "_wpnonce", "nav_menus_bulk_actions", false),
        ("update", "update-nav-menu-nonce", "update-nav_menu", false),
        ("locations", "_wpnonce", "save-menu-locations", true),
    ] {
        let passes = |field: &str, nonce: &str, saves| {
            let nonce = Value::String(format!("%nonce:{nonce}%").into_bytes());
            let mut get = fields("menu=5&menu-item=7");
            get.push((Key::String(field.into()), nonce));
            let asked = Asked {
                get: &get,
                post: &[],
                referer: None,
                uri: b"/hs-admin/nav-menus",
                home: "http://127.0.0.1:8081",
                user: 1,
                now: 0,
                ip: b"",
                agent: b"",
                form: None,
            };
            nav_menus(&site, &asked, action.as_bytes(), saves).is_ok()
        };
        assert!(passes(field, nonce, saves), "{action}");
        assert!(!passes(field, "other", saves), "{action}");
        assert!(!passes("other", nonce, saves), "{action}");
        assert!(action != "locations" || passes(field, "other", false));
    }
}

/// The Menus screen's Ajax actions ask for the capability, and those that
/// write for the nonce too.
#[test]
fn the_menus_ajax_actions_checks() {
    let refused = |who: &'static str, body: &str| {
        let site = role(who);
        let post = fields(body);
        let asked = Asked {
            get: &[],
            post: &post,
            referer: None,
            uri: b"/hs-admin/admin-ajax",
            home: "http://127.0.0.1:8081",
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        };
        let said = |refusal: Refusal| match refusal.body {
            Body::Text(text) => (refusal.status, text),
            other => panic!("{other:?}"),
        };
        admin_ajax(Some(&site), &asked).err().map(said)
    };
    let nonce = "menu-settings-column-nonce=%25nonce:add-menu_item%25";
    let no = |status, text: &str| Some((status, text.to_string()));
    for (action, writes) in [
        ("add-menu-item", true),
        ("menu-locations-save", true),
        ("menu-get-metabox", false),
        ("menu-quick-search", false),
    ] {
        let body = format!("action={action}&menu-locations[a]=1");
        let given = format!("{body}&{nonce}");
        assert_eq!(refused("administrator", &given), None, "{action}");
        assert_eq!(refused("editor", &given), no(200, "-1"), "{action}");
        let bare = if writes { no(403, "-1") } else { None };
        assert_eq!(refused("administrator", &body), bare, "{action}");
    }
    let none = format!("action=menu-locations-save&{nonce}");
    assert_eq!(refused("administrator", &none), no(200, "0"));
}

/// The saves of the Widgets screen in `reference/widgets/saves.list` are
/// refused where PHP refuses them, with its answer; only the classic screen
/// takes the form.
#[test]
fn widget_saves_are_checked_as_php_checks_them() {
    let golden = include_str!("../../../hyscribe-http/tests/golden/widget-saves.tsv");
    let cases = include_str!("../../../../reference/widgets/saves.list");
    let mut refused = Vec::new();
    for case in cases.lines().filter(|line| !line.starts_with('#')) {
        let [name, _, user, target, body, action, field] = case.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{case}");
        };
        if action == "-" {
            continue;
        }
        let nonce = format!("&{field}=%nonce:{action}%");
        let (target, body) = match body {
            "-" => (format!("{target}{nonce}"), None),
            body => (target.to_string(), Some(format!("{body}{nonce}"))),
        };
        let site = role(match user {
            "editor" => "editor",
            _ => "administrator",
        });
        let checked = check(&site, &target, body.as_deref(), None);
        // The screen follows a link of its accessibility mode past its checks.
        let link = body.is_none();
        let checked = match (link, checked) {
            (true, None) => Ok(()),
            (link, checked) => {
                let checked = checked.unwrap();
                assert!(!link || checked.is_err(), "{name}");
                checked
            }
        };
        let answer = golden
            .lines()
            .find_map(|line| line.strip_prefix(&format!("answer\t{name}\t")));
        let answer: Vec<&str> = answer.unwrap().split('\t').collect();
        if let Err(refusal) = checked {
            assert_eq!(refusal.status.to_string(), answer[0], "{name}");
            let php = String::from_utf8(hyscribe_testkit::unhex(answer[2])).unwrap();
            let ours = String::from_utf8(sent(&refusal)).unwrap();
            assert_eq!(ours, hyscribe_testkit::hs_admin_page(&php), "{name}");
            refused.push(name);
        } else {
            assert_eq!(answer[0].parse::<u16>().unwrap() / 200, 1, "{name}");
        }
    }
    let expected = [
        "form-bad-nonce",
        "form-editor",
        "form-clear-bad-nonce",
        "form-clear-editor",
        "save-no-base",
        "save-bad-nonce",
        "save-editor",
        "order-bad-nonce",
        "order-editor",
        "clear-bad-nonce",
        "clear-editor",
        "customize-bad-nonce",
        "customize-editor",
        "access-bad-nonce",
        "access-editor",
    ];
    assert_eq!(refused, expected);
    let blocks = Oracle {
        mode: None,
        ..role("administrator")
    };
    assert!(check(&blocks, "widgets.php", Some("savewidget=1"), None).is_none());
    assert!(check(&blocks, "widgets.php?widgets-access=on", None, None).is_none());
    let admin = role("administrator");
    assert!(check(&admin, "widgets.php", Some("x=1"), None).is_none());
}

/// A personal data request is carried out past its ID, its capability, of
/// which an erasure takes both, and the nonce of that request and action.
#[test]
fn personal_data_requests_take_their_capabilities_and_nonce() {
    let ask = |role: Oracle, action: &str, rest: &str| {
        let post = fields(&format!("action=wp-privacy-{action}-personal-data{rest}"));
        let asked = Asked {
            get: &[],
            post: &post,
            referer: None,
            uri: b"",
            home: HOME,
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        };
        admin_ajax(Some(&role), &asked)
    };
    let error = |message: &str| match message {
        "missing" => "{\"success\":false,\"data\":\"Missing request ID.\"}",
        "invalid" => "{\"success\":false,\"data\":\"Invalid request ID.\"}",
        _ => "{\"success\":false,\"data\":\"Sorry, you are not allowed to perform this action.\"}",
    };
    let refused = |message| {
        Err(Refusal {
            status: 200,
            body: Body::Json(error(message)),
        })
    };
    let keeper = "editor+manage_options";
    for action in ["export", "erase"] {
        let nonce = |id| {
            let action = format!("wp-privacy-{action}-personal-data-{id}");
            format!("&id={id}&security=%25nonce:{action}%25")
        };
        for (rest, message) in [("", "missing"), ("&id=0", "missing"), ("&id=-7", "invalid")] {
            assert_eq!(ask(role("administrator"), action, rest), refused(message));
        }
        for refusing in ["editor", "editor+delete_users", "subscriber"] {
            assert_eq!(ask(role(refusing), action, &nonce(7)), refused("cap"));
        }
        assert_eq!(ask(role("administrator"), action, &nonce(1)), Ok(()));
        assert_eq!(ask(role("administrator"), action, &nonce(7)), Ok(()));
        let other = nonce(7).replace("id=7", "id=8");
        for rest in ["&id=7", &other] {
            assert_eq!(
                ask(role("administrator"), action, rest),
                Err(ajax(403, "-1"))
            );
        }
        let by_keeper = match action {
            "export" => Ok(()),
            _ => refused("cap"),
        };
        assert_eq!(ask(role(keeper), action, &nonce(7)), by_keeper);
    }
}

/// The Ajax actions of the classic editor's boxes take the nonce of their
/// box and the capability on the post or the taxonomy they name.
#[test]
fn the_classic_boxes_actions_take_their_nonce_and_capability() {
    let refused = |status, text: &str| {
        Err(Refusal {
            status,
            body: Body::Text(text.into()),
        })
    };
    let ask = |role: Oracle, query: &str, body: &str| {
        let target = format!("admin-ajax.php?{query}");
        check(&role, &target, Some(body), None).unwrap()
    };
    // Each action's body, its nonce, and what a contributor is answered.
    let no = || refused(200, "-1");
    for (body, nonce, contributor) in [
        (
            "action=sample-permalink&post_id=1",
            "samplepermalinknonce=%25nonce:samplepermalink%25",
            no(),
        ),
        (
            "action=sample-permalink&post_id=801",
            "samplepermalinknonce=%25nonce:samplepermalink%25",
            no(),
        ),
        (
            "action=get-post-thumbnail-html&post_id=801",
            "_ajax_nonce=%25nonce:update-post_801%25",
            no(),
        ),
        (
            "action=get-comments&p=801",
            "_ajax_nonce=%25nonce:get-comments%25",
            no(),
        ),
        (
            "action=wp-link-ajax",
            "_ajax_linking_nonce=%25nonce:internal-linking%25",
            Ok(()),
        ),
        (
            "action=add-meta&metakeyselect=a&post_id=801",
            "_ajax_nonce-add-meta=%25nonce:add-meta%25",
            no(),
        ),
        (
            "action=add-meta&metakeyinput=a&post_id=801",
            "_ajax_nonce-add-meta=%25nonce:add-meta%25",
            no(),
        ),
        (
            "action=add-meta&meta[1][key]=a",
            "_ajax_nonce-add-meta=%25nonce:add-meta%25",
            Ok(()),
        ),
        (
            "action=delete-meta&id=7",
            "_ajax_nonce=%25nonce:delete-meta_7%25",
            Ok(()),
        ),
        (
            "action=add-category",
            "_ajax_nonce-add-category=%25nonce:add-category%25",
            no(),
        ),
        (
            "action=add-post_tag",
            "_ajax_nonce-add-post_tag=%25nonce:add-post_tag%25",
            no(),
        ),
    ] {
        let given = format!("{body}&{nonce}");
        let admin = role("administrator");
        assert_eq!(ask(admin, "", &given), Ok(()), "{body}");
        assert_eq!(ask(role("contributor"), "", &given), contributor, "{body}");
        let bare = ask(role("administrator"), "", body);
        assert_eq!(bare, refused(403, "-1"), "{body}");
        let other = given.replace("%25nonce:", "%25nonce:x");
        let other = ask(role("administrator"), "", &other);
        assert_eq!(other, refused(403, "-1"), "{body}");
    }
    let sample = "action=sample-permalink&samplepermalinknonce=%25nonce:samplepermalink%25";
    assert_eq!(ask(role("administrator"), "", sample), refused(200, ""));
    for id in ["0", "x"] {
        let none = format!("action=get-comments&p={id}&_ajax_nonce=%25nonce:get-comments%25");
        assert_eq!(ask(role("administrator"), "", &none), no());
    }
    // The searches of terms need no nonce.
    for (query, body) in [
        ("action=ajax-tag-search&tax=post_tag&q=a", ""),
        ("", "action=get-tagcloud&tax=post_tag"),
    ] {
        assert_eq!(ask(role("contributor"), query, body), Ok(()));
        assert_eq!(ask(role("subscriber"), query, body), no());
        let (query, body) = (
            query.replace("post_tag", "x"),
            body.replace("post_tag", "x"),
        );
        assert_eq!(ask(role("administrator"), &query, &body), refused(200, "0"));
    }
}

/// The classic editor's Preview button is `post.php`'s own action, and the
/// link that takes a lock over is past the lock's nonce on a post the user
/// edits, in the trash or not.
#[test]
fn a_preview_and_a_lock_taken_over_are_checked() {
    let site = || Oracle {
        types: true,
        ..role("administrator")
    };
    let preview = |nonce: &str| {
        let body = format!("post_ID=951&action=editpost&wp-preview=dopreview&_wpnonce={nonce}");
        check(&site(), "post.php", Some(&body), None).unwrap()
    };
    assert_eq!(preview("%25nonce:update-post_951%25"), Ok(()));
    assert_eq!(preview("x").unwrap_err().status, 403);
    let take = |site: Oracle, id: u64, nonce: &str| {
        let target = format!("post.php?post={id}&action=edit&get-post-lock=1&_wpnonce={nonce}");
        check(&site, &target, None, None)
    };
    for id in [1, 2, 804, 951, 954] {
        let nonce = format!("%25nonce:lock-post_{id}%25");
        assert_eq!(take(site(), id, &nonce), Some(Ok(())), "{id}");
        assert_eq!(take(site(), id, "x").unwrap().unwrap_err().status, 403);
    }
    let trashed = take(site(), 953, "%25nonce:lock-post_953%25").unwrap();
    assert_eq!(trashed.unwrap_err().status, 409);
    let other = Oracle {
        types: true,
        ..role("subscriber")
    };
    let denied = take(other, 951, "%25nonce:lock-post_951%25").unwrap();
    assert_eq!(
        denied.unwrap_err(),
        died(403, "Sorry, you are not allowed to edit this item.")
    );
    // No editor, and no lock, for these.
    for id in [803, 955, 956, 9999] {
        assert_eq!(take(site(), id, "x"), None, "{id}");
    }
    let edit = "post.php?post=951&action=edit&get-post-lock=";
    assert_eq!(check(&site(), edit, None, None), None);
}

/// A revision of a type that keeps none is restored only as an autosave.
#[test]
fn a_revision_is_restored_where_its_type_keeps_them() {
    let restore = |id: u64, nonce: &str| {
        let site = Oracle {
            types: true,
            ..role("administrator")
        };
        let target = format!("revision.php?revision={id}&action=restore&_wpnonce={nonce}");
        check(&site, &target, None, None)
    };
    assert_eq!(restore(961, "%25nonce:restore-post_961%25"), Some(Ok(())));
    assert_eq!(restore(962, "%25nonce:restore-post_962%25"), None);
    assert_eq!(restore(963, "%25nonce:restore-post_963%25"), Some(Ok(())));
    assert_eq!(restore(963, "x").unwrap().unwrap_err().status, 403);
}

/// Every action `admin-ajax.php` and core's classes hook is core's, so no
/// extension answers it; another is not.
#[test]
fn core_s_ajax_actions_are_core_s() {
    let served = AJAX_GET.iter().chain(&AJAX_POST).chain(&AJAX_HOOKED);
    for action in served.chain(&[DEPENDENCIES]) {
        assert!(core_ajax(action), "{action}");
    }
    for action in ["meta-box-reordering", "customize_save", "fetch-list"] {
        assert!(core_ajax(action), "{action}");
    }
    for action in ["", "ext_ping", "customize"] {
        assert!(!core_ajax(action), "{action}");
    }
}

/// The posts list's own actions are core's; an extension's is not.
#[test]
fn the_posts_list_s_actions_are_core_s() {
    for action in ["-1", "delete", "delete_all", "edit", "trash", "untrash"] {
        assert!(core_list_action(action), "{action}");
    }
    for action in ["", "duplicate_product", "Trash"] {
        assert!(!core_list_action(action), "{action}");
    }
}

/// `wp_is_uuid()`: five groups of the right sizes, lower case
/// hexadecimal digits only.
#[test]
fn a_uuid_is_five_groups_of_hexadecimal_digits() {
    assert!(is_uuid("0c3a1b2c-1111-4222-8333-444455556abf"));
    for not in [
        "",
        "0c3a1b2c-1111-4222-8333",
        "0c3a1b2c-1111-4222-8333-444455556666-1111",
        "0c3a1b2c-111-4222-8333-444455556666",
        "0c3a1b2g-1111-4222-8333-444455556666",
        "0c3a1b2c-1111-4222-8333-444455556ABF",
    ] {
        assert!(!is_uuid(not), "{not}");
    }
}

/// The Customizer pane's Ajax actions: `customize_refresh_nonces`,
/// `customize_trash` and `customize_dismiss_autosave_or_lock` keep PHP's
/// inclusion, preview, nonce and capability checks; lock takeover
/// (`customize_override_changeset_lock`) stays 501 (ADR 0037).
#[test]
fn the_customizer_pane_actions_are_checked() {
    let draft = "22222222-2222-4222-8222-222222222222";
    let missing = "11111111-1111-4111-8111-111111111111";
    let adopted = Oracle {
        adopted: Some(draft),
        ..role("administrator")
    };
    let post = |site: &Oracle, body: &str| check(site, "admin-ajax.php", Some(body), None).unwrap();
    let get = |site: &Oracle, query: &str| {
        check(site, &format!("admin-ajax.php?{query}"), None, None).unwrap()
    };
    let admin = role("administrator");
    let sub = role("subscriber");

    // `customize_refresh_nonces`: included via `wp_customize=on` or non-empty UUID.
    assert_eq!(
        post(&admin, "action=customize_refresh_nonces&wp_customize=on"),
        Ok(())
    );
    assert_eq!(
        get(&admin, "action=customize_refresh_nonces&wp_customize=on"),
        Ok(())
    );
    assert_eq!(
        post(
            &sub,
            &format!("action=customize_refresh_nonces&customize_changeset_uuid={draft}")
        ),
        Ok(())
    );
    assert_eq!(
        post(&sub, "action=customize_refresh_nonces&wp_customize=on"),
        Err(ajax(200, "-1"))
    );
    assert_eq!(
        post(
            &sub,
            "action=customize_refresh_nonces&wp_customize=on&customize_messenger_channel=preview-0"
        ),
        Err(ajax(200, "0"))
    );
    for unincluded in [
        "action=customize_refresh_nonces",
        "action=customize_refresh_nonces&wp_customize=off",
        "action=customize_refresh_nonces&customize_changeset_uuid=",
    ] {
        assert_eq!(
            post(&admin, unincluded),
            Err(ajax(400, "0")),
            "{unincluded}"
        );
    }
    assert_eq!(
        post(
            &admin,
            "action=customize_refresh_nonces&customize_changeset_uuid=bad"
        ),
        Err(ajax(200, "-1"))
    );
    assert_eq!(
        post(
            &admin,
            "action=customize_refresh_nonces&wp_customize=on&customize_theme=twentytwentyfour"
        ),
        Err(not_ported())
    );

    // `customize_trash`: nonce, changeset existence (named or adopted), capability.
    let trash_nonce = "nonce=%nonce:trash_customize_changeset%";
    assert_eq!(
        post(
            &admin,
            &format!("action=customize_trash&customize_changeset_uuid={draft}&{trash_nonce}")
        ),
        Ok(())
    );
    assert_eq!(
        post(
            &adopted,
            "action=customize_trash&wp_customize=on&_ajax_nonce=%nonce:trash_customize_changeset%"
        ),
        Ok(())
    );
    assert_eq!(
        post(&admin, "action=customize_trash&wp_customize=on"),
        Err(json_error(
            200,
            r#"{"success":false,"data":{"code":"invalid_nonce","message":"There was an authentication problem. Please reload and try again."}}"#
        ))
    );
    assert_eq!(
        post(
            &admin,
            &format!("action=customize_trash&wp_customize=on&{trash_nonce}")
        ),
        Err(json_error(
            200,
            r#"{"success":false,"data":{"message":"No changes saved yet, so there is nothing to trash.","code":"non_existent_changeset"}}"#
        ))
    );
    assert_eq!(
        post(
            &admin,
            &format!("action=customize_trash&customize_changeset_uuid={missing}&{trash_nonce}")
        ),
        Err(json_error(
            200,
            r#"{"success":false,"data":{"message":"No changes saved yet, so there is nothing to trash.","code":"non_existent_changeset"}}"#
        ))
    );
    assert_eq!(
        post(
            &sub,
            &format!("action=customize_trash&customize_changeset_uuid={draft}&{trash_nonce}")
        ),
        Err(json_error(
            200,
            r#"{"success":false,"data":{"code":"changeset_trash_unauthorized","message":"Unable to trash changes."}}"#
        ))
    );
    assert_eq!(
        post(&admin, "action=customize_trash&wp_customize=off"),
        Err(ajax(400, "0"))
    );
    assert_eq!(post(&admin, "action=customize_trash"), Err(ajax(400, "0")));

    // `customize_dismiss_autosave_or_lock`: nonce, flags, lock existence and capability.
    let dismiss_nonce = "nonce=%nonce:customize_dismiss_autosave_or_lock%";
    assert_eq!(
        post(
            &admin,
            "action=customize_dismiss_autosave_or_lock&wp_customize=on"
        ),
        Err(json_error(
            403,
            r#"{"success":false,"data":"invalid_nonce"}"#
        ))
    );
    assert_eq!(
        post(
            &admin,
            &format!("action=customize_dismiss_autosave_or_lock&wp_customize=on&{dismiss_nonce}")
        ),
        Err(json_error(
            500,
            r#"{"success":false,"data":"unknown_error"}"#
        ))
    );
    assert_eq!(
        post(
            &admin,
            &format!(
                "action=customize_dismiss_autosave_or_lock&wp_customize=on&{dismiss_nonce}&dismiss_lock=1"
            )
        ),
        Err(json_error(
            404,
            r#"{"success":false,"data":"no_changeset_to_dismiss_lock"}"#
        ))
    );
    for flags in ["dismiss_lock=1", "dismiss_lock=1&dismiss_autosave=1"] {
        assert_eq!(
            post(
                &sub,
                &format!(
                    "action=customize_dismiss_autosave_or_lock&customize_changeset_uuid={draft}&{dismiss_nonce}&{flags}"
                )
            ),
            Err(json_error(
                403,
                r#"{"success":false,"data":"cannot_remove_changeset_lock"}"#
            )),
            "{flags}"
        );
    }
    assert_eq!(
        post(
            &adopted,
            &format!(
                "action=customize_dismiss_autosave_or_lock&wp_customize=on&{dismiss_nonce}&dismiss_lock=1"
            )
        ),
        Ok(())
    );
    assert_eq!(
        post(
            &admin,
            &format!(
                "action=customize_dismiss_autosave_or_lock&wp_customize=on&{dismiss_nonce}&dismiss_lock=1&dismiss_autosave=1"
            )
        ),
        Ok(())
    );
    assert_eq!(
        post(
            &admin,
            &format!(
                "action=customize_dismiss_autosave_or_lock&wp_customize=on&{dismiss_nonce}&dismiss_autosave=1"
            )
        ),
        Ok(())
    );
    assert_eq!(
        post(
            &sub,
            &format!(
                "action=customize_dismiss_autosave_or_lock&customize_changeset_uuid={draft}&{dismiss_nonce}&dismiss_autosave=1"
            )
        ),
        Ok(())
    );
    assert_eq!(
        post(
            &admin,
            "action=customize_dismiss_autosave_or_lock&wp_customize=off"
        ),
        Err(ajax(400, "0"))
    );

    // `customize_override_changeset_lock` stays refused (ADR 0037).
    assert_eq!(
        post(
            &admin,
            &format!(
                "action=customize_override_changeset_lock&wp_customize=on&customize_changeset_uuid={draft}"
            )
        ),
        Err(not_ported())
    );
}

/// A plugin's `editable_roles` filter narrows the roles the Users list
/// gives, and one that fails or answers no array leaves none: only the
/// roles it keeps, and "none", are given.
#[test]
fn the_users_list_gives_the_roles_a_filter_leaves() {
    let site = role("administrator");
    let users = nonce("bulk-users");
    let change = |role: &str| format!("users.php?changeit=1&new_role={role}&users[]=801&{users}");
    for role in ["editor", "none"] {
        assert_eq!(outcome(&site, &change(role), None), Some(501), "{role}");
    }
    assert_eq!(outcome(&site, &change("bogus"), None), Some(403));
    let author = Value::Array(vec![(
        hyscribe_phpser::Key::String(b"author".to_vec()),
        Value::Array(vec![(
            hyscribe_phpser::Key::String(b"name".to_vec()),
            Value::String(b"Author".to_vec()),
        )]),
    )]);
    let answers = [("editable_roles", author)];
    let (results, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
        ["editor", "author", "none"].map(|role| outcome(&site, &change(role), None))
    });
    assert_eq!(results, [Some(403), Some(501), Some(501)]);
    // Asked of each role given, not of "none".
    let asked: Vec<_> = fired
        .iter()
        .filter(|(hook, _, _)| hook == "editable_roles")
        .collect();
    assert_eq!(asked.len(), 2);
    let answers = [("editable_roles", Value::String(b"all".to_vec()))];
    let (answered, _) =
        hyscribe_testkit::hooks::recorded(&answers, || outcome(&site, &change("editor"), None));
    assert_eq!(answered, Some(403));
    let failing = hyscribe_testkit::hooks::unrun(&["editable_roles"], None);
    let failed =
        hyscribe_model::hooks::scoped(&failing, || outcome(&site, &change("editor"), None));
    assert_eq!(failed, Some(403));
}

/// `edit-tags.php` refuses every action on an extension taxonomy without
/// `show_ui` before capability or nonce checks, while one with `show_ui`
/// runs its own capability and nonce checks.
#[test]
fn terms_list_refuses_taxonomies_without_show_ui() {
    use hyscribe_model::hooks::{RegisteredTaxonomy, scoped};
    let taxonomies = vec![
        RegisteredTaxonomy {
            name: "ext_hidden".into(),
            object_types: vec!["post".into()],
            args: hyscribe_phpser::json_decode(br#"{"show_ui":false}"#).unwrap(),
        },
        RegisteredTaxonomy {
            name: "ext_private".into(),
            object_types: vec!["post".into()],
            args: hyscribe_phpser::json_decode(br#"{"public":false}"#).unwrap(),
        },
        RegisteredTaxonomy {
            name: "ext_shown".into(),
            object_types: vec!["post".into()],
            args: hyscribe_phpser::json_decode(br#"{"show_ui":true}"#).unwrap(),
        },
    ];
    let dispatch = hyscribe_testkit::hooks::registered(Vec::new(), taxonomies);
    let admin = role("administrator");
    let sub = role("subscriber");
    let expected = || {
        Err(died(
            500,
            "Sorry, you are not allowed to edit terms in this taxonomy.",
        ))
    };
    scoped(&dispatch, || {
        for target in [
            "edit-tags.php?action=add-tag&taxonomy=ext_hidden",
            "edit-tags.php?action=delete&taxonomy=ext_hidden&tag_ID=1",
            "edit-tags.php?action=delete&taxonomy=ext_hidden&delete_tags[]=1",
            "edit-tags.php?action=editedtag&taxonomy=ext_hidden&tag_ID=1",
            "edit-tags.php?action=edit&taxonomy=ext_hidden&tag_ID=1",
            "edit-tags.php?action=add-tag&taxonomy=ext_private",
        ] {
            for site in [&admin, &sub] {
                assert_eq!(
                    check(site, target, None, None),
                    Some(expected()),
                    "{target}"
                );
            }
        }
        let ok = "edit-tags.php?action=add-tag&taxonomy=ext_shown\
                  &_wpnonce_add-tag=%25nonce:add-tag%25";
        assert_eq!(check(&admin, ok, None, None), Some(Ok(())));
        assert_eq!(outcome(&sub, ok, None), Some(403));
    });
}

/// An action on a taxonomy no extension registered, or on none, has no
/// screen to check: it passes as the list shows it.
#[test]
fn terms_list_passes_a_taxonomy_without_a_screen() {
    let admin = role("administrator");
    for target in [
        "edit-tags.php?action=delete&taxonomy=nav_menu&_wp_http_referer=%2Fx",
        "edit-tags.php?action=delete&_wp_http_referer=%2Fx",
    ] {
        assert_eq!(check(&admin, target, None, None), Some(Ok(())), "{target}");
    }
}

/// Stored roles that are no array leave no role to give.
#[test]
fn the_users_list_gives_no_role_from_unreadable_stored_roles() {
    let users = nonce("bulk-users");
    let site = Oracle {
        roles: Some(b"not an array"),
        ..role("administrator")
    };
    let change = format!("users.php?changeit=1&new_role=editor&users[]=801&{users}");
    assert_eq!(outcome(&site, &change, None), Some(403));
    let none = format!("users.php?changeit=1&new_role=none&users[]=801&{users}");
    assert_eq!(outcome(&site, &none, None), Some(501));
}

/// `edit.php` checks post type and permissions for `?p=`, `?attachment_id=`
/// and `?page_id=` before any bulk action, without requiring a bulk nonce.
#[test]
fn edit_php_redirects_comments_without_an_action() {
    let admin = role("administrator");
    let author = role("author");
    let sub = role("subscriber");
    for query in [
        "edit.php?p=5",
        "edit.php?attachment_id=5",
        "edit.php?page_id=5",
        "edit.php?p=0&page_id=5",
        "edit.php?p=5&post_type=page",
    ] {
        assert_eq!(check(&admin, query, None, None), Some(Ok(())), "{query}");
    }
    assert_eq!(check(&admin, "edit.php?p=0", None, None), None);
    assert_eq!(check(&admin, "edit.php?p=", None, None), None);
    assert_eq!(
        outcome(&admin, "edit.php?p=5&post_type=nope", None),
        Some(500)
    );
    assert_eq!(outcome(&sub, "edit.php?p=5", None), Some(403));
    assert_eq!(
        check(&author, "edit.php?p=5&post_type=page", None, None),
        Some(Err(higher(
            "Sorry, you are not allowed to edit posts in this post type.",
        )))
    );
    let get = fields("p=0&attachment_id=-7&page_id=9");
    let asked = Asked {
        get: &get,
        post: &[],
        referer: None,
        uri: b"/hs-admin/edit",
        home: "http://127.0.0.1:8081",
        user: 1,
        now: 0,
        ip: b"",
        agent: b"",
        form: None,
    };
    assert_eq!(edit_comment_redirect(&asked), Some(7));
}

/// wp-admin/includes/privacy-tools.php:73 and class-wp-privacy-requests-table.php:228.
#[test]
fn personal_data_forms_check_the_screen_then_the_right_nonce() {
    let admin = role("administrator");
    let manager = role("editor+manage_options");
    let bulk = nonce("bulk-privacy_requests");
    let add = nonce("personal-data-request");
    for (screen, action) in [
        ("export-personal-data.php", "export"),
        ("erase-personal-data.php", "remove"),
    ] {
        let form = format!("action=add_{action}_personal_data_request");
        let retry = "privacy_action_email_retry[12]=";
        let selected = "action=delete&request_id[]=12";
        for (body, right, wrong) in [
            (form.as_str(), &add, &bulk),
            (retry, &bulk, &add),
            (selected, &bulk, &add),
        ] {
            let signed = format!("{body}&{right}");
            assert_eq!(outcome(&admin, screen, Some(&signed)), Some(501));
            assert_eq!(
                outcome(&admin, screen, Some(&format!("{body}&{wrong}"))),
                Some(403)
            );
            assert_eq!(outcome(&role("editor"), screen, Some(&signed)), Some(403));
            assert_eq!(
                outcome(&manager, screen, Some(&signed)),
                Some(if action == "export" { 501 } else { 500 })
            );
        }
        assert_eq!(
            outcome(&admin, &format!("{screen}?{selected}&{bulk}"), None),
            Some(501)
        );
        assert_eq!(
            outcome(&admin, screen, Some(&format!("{form}&{add}&request_id=12"))),
            Some(403)
        );
        assert_eq!(
            outcome(&admin, screen, Some(&format!("{form}&{retry}&{bulk}"))),
            Some(501)
        );
        assert_eq!(
            outcome(&admin, screen, Some("action=-1&request_id[]=9")),
            Some(403)
        );
        assert_eq!(outcome(&admin, screen, Some("action=complete")), Some(501));
        assert_eq!(outcome(&admin, screen, None), None);
        assert_eq!(outcome(&admin, &format!("{screen}?{form}"), None), None);
    }
}

/// wp-admin/includes/privacy-tools.php:95 and
/// class-wp-privacy-requests-table.php:230: an Add form, unless a Retry
/// button was pressed, and the rows selected from the body or the query.
#[test]
fn personal_data_arguments_are_read_as_php_reads_them() {
    let asked = |get: &str, post: &str| {
        let (get, post) = (fields(get), fields(post));
        let asked = Asked {
            get: &get,
            post: &post,
            referer: None,
            uri: b"/wp-admin/",
            home: HOME,
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        };
        (asked.adds_request(), asked.request_ids())
    };
    let add = "action=add_export_personal_data_request";
    assert_eq!(asked("", add), (true, vec![]));
    assert!(asked("", "action=add_remove_personal_data_request").0);
    assert!(asked("", "action=Add_Export_Personal_Data_Request").0);
    assert!(!asked(add, "").0);
    let retry = "privacy_action_email_retry[5]=&action=add_remove_personal_data_request";
    assert!(!asked("", retry).0);
    assert!(!asked("", "action=resend").0);
    assert!(!asked("", "x=1").0);
    assert_eq!(asked("", "request_id[]=3&request_id[]=4").1, [3, 4]);
    assert_eq!(asked("request_id[0]=9", "").1, [9]);
    assert_eq!(asked("request_id=7,x,7,8", "").1, [7, 0, 8]);
    assert_eq!(asked("request_id[0]=9", "request_id[]=2").1, [2]);
    assert_eq!(asked("request_id=0", "").1, [0]);
    assert_eq!(asked("request_id=", "").1, Vec::<u64>::new());
}

/// A file is attached to a post its user may edit, or left where it is; a
/// missing post is refused as one that is not theirs.
#[test]
fn a_new_parent_is_one_the_user_may_edit() {
    let sent = |who, id: u64, parent: &str| {
        let nonce = format!("nonce=%nonce:update-post_{id}%");
        let body = format!("action=save-attachment&id={id}&changes[parent]={parent}&{nonce}");
        outcome(&role(who), "admin-ajax.php", Some(&body))
    };
    for parent in ["801", "807", "808", "809", "999", "-1", "808abc"] {
        assert_eq!(sent("author", 804, parent), Some(200), "{parent}");
    }
    for parent in ["0", "1", ""] {
        assert_eq!(sent("author", 804, parent), Some(501), "{parent}");
    }
    assert_eq!(sent("author", 806, "801"), Some(501));
    assert_eq!(sent("author", 806, "0"), Some(501));
    assert_eq!(sent("author", 806, "808"), Some(200));
    for parent in ["801", "808", "809"] {
        assert_eq!(sent("editor", 804, parent), Some(501), "{parent}");
    }
    assert_eq!(sent("editor", 804, "807"), Some(200));
    assert_eq!(sent("administrator", 804, "807"), Some(501));
    // The compat form changes no parent.
    let compat = "action=save-attachment-compat&id=804&changes[parent]=808\
                  &attachments[804][a]=b&nonce=%nonce:update-post_804%";
    assert_eq!(
        outcome(&role("author"), "admin-ajax.php", Some(compat)),
        Some(501)
    );
}
