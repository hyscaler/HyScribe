// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::{BROWSER, Role, SITE, request};

const FILE: &str = "hyscribe-test/hyscribe-test.php";

fn permission(item: &str, heading: &'static str, standing: Standing) -> Permission {
    Permission {
        item: item.into(),
        heading,
        words: item.split_once(':').map_or(item, |(_, name)| name).into(),
        required: false,
        standing,
        cautious: false,
        warnings: Vec::new(),
        page: None,
    }
}

fn permissions(activate: bool) -> Permissions {
    Permissions {
        name: "HyScribe <Test>".into(),
        version: "0.1.0".into(),
        whose: Whose::Plugin(FILE.into()),
        sha256: "ab".repeat(32),
        items: vec![
            Permission {
                words: "its actions, filters and shortcodes".into(),
                required: true,
                ..permission("hooks", "Hooks", Standing::Pending)
            },
            permission(
                "hooks.sensitive:map_meta_cap",
                "Sensitive hooks",
                Standing::Approved,
            ),
            permission("capabilities.options:ext", "Options", Standing::Refused),
            permission(
                "capabilities.options:ext_more",
                "Options",
                Standing::Pending,
            ),
            Permission {
                cautious: true,
                ..permission(
                    "http.hosts:api.test",
                    "Sends requests to",
                    Standing::Pending,
                )
            },
        ],
        stopped: None,
        names_hosts: false,
        names_redirects: false,
        unread: false,
        notes: Vec::new(),
        activate,
    }
}

/// An extension of an earlier SDK is told of its scripts on admin screens
/// in the words of the permission that later SDKs ask for, as a note.
#[test]
fn an_earlier_sdk_s_admin_scripts_are_noted() {
    let words = "Run its own scripts on admin screens. They run as the person looking at the screen, so they can do anything that person can do on this site.";
    let note =
        format!("<p><strong>Allowed without asking, as its SDK is older:</strong> {words}</p>");
    assert!(!shown(&permissions(false), Said::Nothing).contains(&note));
    let plugin = Permissions {
        notes: vec![words.into()],
        ..permissions(false)
    };
    let page = shown(&plugin, Said::Nothing);
    assert!(page.contains(&note), "{page}");
    assert!(page.contains("notice-warning inline"), "{page}");
}

fn page(role: &'static str, plugin: &Permissions, said: Said) -> Answer {
    let path = format!("/hs-admin/plugin-permissions?plugin={FILE}");
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, &path, &BROWSER);
    plugin_permissions(&Role(role), &request, plugin, said)
}

fn shown(plugin: &Permissions, said: Said) -> String {
    match page("x30on:administrator", plugin, said) {
        Answer::Page(page) => page,
        other => panic!("{other:?}"),
    }
}

/// What a plugin keeps of the files of requests is warned of, the visitors'
/// permission unchecked until decided.
#[test]
fn keeping_files_of_requests_is_warned_of() {
    let mut plugin = permissions(false);
    plugin.items = vec![
        permission(
            "uploads.handle:users",
            "Files it keeps from requests of",
            Standing::Pending,
        ),
        Permission {
            cautious: true,
            ..permission(
                "uploads.handle:visitors",
                "Files it keeps from requests of",
                Standing::Pending,
            )
        },
    ];
    let page = shown(&plugin, Said::Nothing);
    assert!(
        page.contains("value=\"uploads.handle:users\" checked='checked' /> users"),
        "{page}"
    );
    assert!(
        page.contains("value=\"uploads.handle:visitors\" /> visitors"),
        "{page}"
    );
    assert!(page.contains("<p>Visitors can then put files in the uploads folder, within the media library's checks.</p>"));
}

/// Under the options, what writing one that controls the site allows, a line
/// each, escaped; the checkboxes stand as without it.
#[test]
fn an_option_that_controls_the_site_is_warned_of() {
    let mut plugin = permissions(false);
    plugin.items = vec![
        Permission {
            warnings: vec!["One <b>.".into(), "Two.".into()],
            ..permission("capabilities.options:home", "Options", Standing::Approved)
        },
        permission("capabilities.options:ext", "Options", Standing::Pending),
        permission(
            "options.read:home",
            "Options it only reads",
            Standing::Pending,
        ),
    ];
    let page = shown(&plugin, Said::Nothing);
    let boxes = "value=\"capabilities.options:home\" checked='checked' /> home</label><br />\n<label for=\"permission-1\"><input name=\"approve[]\" type=\"checkbox\" id=\"permission-1\" value=\"capabilities.options:ext\" checked='checked' /> ext</label> <span class=\"description\">Not yet decided</span></fieldset><div class=\"notice notice-warning inline\"><p>One &lt;b&gt;.</p></div><div class=\"notice notice-warning inline\"><p>Two.</p></div></td>\n</tr>\n";
    assert!(page.contains(boxes), "{page}");
    assert_eq!(page.matches("notice-warning inline").count(), 2, "{page}");
}

/// Each group a row, each permission a checkbox: required ones checked and
/// disabled, undecided ones checked unless cautious, decided ones as
/// decided; the posted SHA-256 and the nonce of the plugin's save.
#[test]
fn the_screen_lists_each_permission() {
    let page = shown(&permissions(false), Said::Nothing);
    assert!(
        page.contains("<title>Plugin Permissions &lsaquo;"),
        "{page}"
    );
    assert!(page.contains("<h1>Permissions for HyScribe &lt;Test&gt;</h1>"));
    assert!(page.contains("<p>HyScribe &lt;Test&gt; 0.1.0 asks for the permissions below."));
    let rows = [
        "<tr>\n<th scope=\"row\">Hooks</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Hooks</span></legend><label for=\"permission-0\"><input name=\"approve[]\" type=\"checkbox\" id=\"permission-0\" value=\"hooks\" checked='checked' disabled='disabled' /> its actions, filters and shortcodes</label> <span class=\"description\">Required by this plugin</span></fieldset></td>\n</tr>\n",
        "<tr>\n<th scope=\"row\">Sensitive hooks</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Sensitive hooks</span></legend><label for=\"permission-1\"><input name=\"approve[]\" type=\"checkbox\" id=\"permission-1\" value=\"hooks.sensitive:map_meta_cap\" checked='checked' /> map_meta_cap</label></fieldset><div class=\"notice notice-warning inline\"><p>They can change who is logged in, what they may do, or what is filtered.</p></div></td>\n</tr>\n",
        "<tr>\n<th scope=\"row\">Options</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Options</span></legend><label for=\"permission-2\"><input name=\"approve[]\" type=\"checkbox\" id=\"permission-2\" value=\"capabilities.options:ext\" /> ext</label><br />\n<label for=\"permission-3\"><input name=\"approve[]\" type=\"checkbox\" id=\"permission-3\" value=\"capabilities.options:ext_more\" checked='checked' /> ext_more</label> <span class=\"description\">Not yet decided</span></fieldset></td>\n</tr>\n",
        "<tr>\n<th scope=\"row\">Sends requests to</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Sends requests to</span></legend><label for=\"permission-4\"><input name=\"approve[]\" type=\"checkbox\" id=\"permission-4\" value=\"http.hosts:api.test\" /> api.test</label> <span class=\"description\">Not yet decided</span></fieldset></td>\n</tr>\n",
    ];
    let table = format!(
        "<table class=\"form-table\" role=\"presentation\">\n{}",
        rows.concat()
    );
    assert!(page.contains(&table), "{page}");
    let sha = "ab".repeat(32);
    assert!(page.contains(&format!(
        "<input type=\"hidden\" name=\"package\" value=\"{sha}\" />"
    )));
    assert!(page.contains(
        "<form method=\"post\" action=\"http://127.0.0.1:8081/hs-admin/plugin-permissions?plugin=hyscribe-test%2Fhyscribe-test.php\">\n<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\""
    ));
    assert!(page.contains("value=\"Save Changes\""));
    assert!(page.contains("<input type=\"password\" name=\"pwd\" id=\"pass\""));
    // Under Plugins in the menu.
    assert!(
        page.contains(
            "class=\"wp-has-submenu wp-has-current-submenu wp-menu-open menu-top menu-icon-plugins"
        ),
        "{page}"
    );
}

/// Before an activation the button says so and the form keeps it; why it
/// does not run and what a save said are told.
#[test]
fn the_screen_tells_what_it_does() {
    let plugin = Permissions {
        stopped: Some("hooks is required".into()),
        ..permissions(true)
    };
    let page = shown(&plugin, Said::Saved);
    assert!(page.contains("value=\"Activate with these permissions\""));
    assert!(
        page.contains(
            "plugin-permissions?plugin=hyscribe-test%2Fhyscribe-test.php&#038;activate=1\""
        ),
        "{page}"
    );
    assert!(
        page.contains("<p><strong>This plugin does not run:</strong> hooks is required.</p>"),
        "{page}"
    );
    assert!(page.contains("<p>Permissions saved.</p>"));
    let page = shown(&permissions(false), Said::Refused("the <password>"));
    assert!(
        page.contains("<p>Nothing was changed: the &lt;password&gt;.</p>"),
        "{page}"
    );
    assert!(!page.contains("does not run:"));
}

/// Decisions that no longer read are made anew: the screen says what
/// approving the hooks then covers, and the save says it was told.
#[test]
fn a_lost_record_says_what_approving_hooks_covers() {
    let words = "Approving its hooks approves every hook and shortcode of this version, those refused or left undecided before among them.";
    let field = "<input type=\"hidden\" name=\"unread\" value=\"1\" />";
    let mut plugin = permissions(false);
    let page = shown(&plugin, Said::Nothing);
    assert!(!page.contains(words) && !page.contains(field), "{page}");
    plugin.unread = true;
    let page = shown(&plugin, Said::Nothing);
    assert!(page.contains(words) && page.contains(field), "{page}");
    // One that asks for no hooks has none to approve.
    plugin.items.retain(|item| item.item != "hooks");
    let page = shown(&plugin, Said::Nothing);
    assert!(!page.contains(words) && page.contains(field), "{page}");
}

/// The screen is under Plugins: one who may not reach Plugins is refused.
#[test]
fn an_editor_is_refused() {
    let answer = page("x30on:editor", &permissions(false), Said::Nothing);
    assert!(matches!(answer, Answer::Denied(_)), "{answer:?}");
}

#[test]
fn the_url_and_nonce_name_the_plugin() {
    let site = Role("x30on:administrator");
    assert_eq!(
        url(&site, &Whose::Plugin(FILE.into()), true),
        "http://127.0.0.1:8081/hs-admin/plugin-permissions?plugin=hyscribe-test%2Fhyscribe-test.php&activate=1"
    );
    assert_eq!(
        nonce_action(&Whose::Plugin(FILE.into())),
        "plugin-permissions_hyscribe-test/hyscribe-test.php"
    );
}

/// A theme's screen is under Appearance, names the theme throughout and is
/// for who may switch themes.
#[test]
fn a_theme_has_the_same_screen() {
    let theme = Permissions {
        whose: Whose::Theme("hyscribe-theme".into()),
        stopped: Some("hooks is required".into()),
        names_hosts: true,
        names_redirects: true,
        unread: false,
        ..permissions(true)
    };
    let page = shown(&theme, Said::Nothing);
    for part in [
        "<title>Theme Permissions &lsaquo;",
        "<p>A theme runs with the permissions approved on this screen.",
        "<strong>This theme does not run:</strong> hooks is required.",
        "action=\"http://127.0.0.1:8081/hs-admin/theme-permissions?theme=hyscribe-theme&#038;activate=1\"",
        "Required by this theme</span>",
        "Hosts this theme may send requests to",
        "class=\"wp-has-submenu wp-has-current-submenu wp-menu-open menu-top menu-icon-appearance",
    ] {
        assert!(page.contains(part), "{part}\n{page}");
    }
    assert!(!page.contains("this plugin"), "{page}");
    assert_eq!(
        nonce_action(&theme.whose),
        "theme-permissions_hyscribe-theme"
    );
    let editor = super::plugin_permissions(
        &Role("x30on:editor"),
        &request(SITE, "/", &BROWSER),
        &theme,
        Said::Nothing,
    );
    assert!(matches!(editor, Answer::Denied(_)), "{editor:?}");
}

/// A page's permission posts the page it was shown holding, and one
/// approved for a page its option no longer holds is shown unchecked with
/// the reason.
#[test]
fn a_page_permission_posts_its_page_and_says_when_it_changed() {
    let item = "templates.pages:ext_shop_page";
    let mut plugin = permissions(false);
    plugin.items = vec![
        Permission {
            page: Some(12),
            words: "Shop (page 12)".into(),
            ..permission(
                item,
                "Pages whose template it may take over",
                Standing::Approved,
            )
        },
        Permission {
            page: Some(0),
            ..permission(
                "templates.pages:other",
                "Pages whose template it may take over",
                Standing::Changed,
            )
        },
        permission("hooks", "Hooks", Standing::Changed),
    ];
    let page = shown(&plugin, Said::Nothing);
    assert!(
        page.contains(&format!(
            "value=\"{item}\" checked='checked' /> Shop (page 12)</label><input type=\"hidden\" name=\"page[{item}]\" value=\"12\" />"
        )),
        "{page}"
    );
    let changed = "The page changed since you approved it: approve it again";
    assert!(
        page.contains(&format!(
            "name=\"page[templates.pages:other]\" value=\"0\" /> <span class=\"description\">{changed}</span>"
        )),
        "{page}"
    );
    // A permission that is no page's posts no page.
    assert!(!page.contains("name=\"page[hooks]\""), "{page}");
}

/// A plugin that lets the owner name hosts gets a field for them; one that
/// does not has none.
#[test]
fn the_screen_takes_hosts_for_a_plugin_that_asks_for_them() {
    let plain = shown(&permissions(false), Said::Nothing);
    assert!(!plain.contains("new_hosts"), "{plain}");
    let plugin = Permissions {
        names_hosts: true,
        names_redirects: true,
        unread: false,
        ..permissions(false)
    };
    let page = shown(&plugin, Said::Nothing);
    assert!(
        page.contains("<label for=\"new-hosts\">Hosts to add</label>"),
        "{page}"
    );
    assert!(page.contains("<textarea name=\"new_hosts\" id=\"new-hosts\""));
    assert!(page.contains("<textarea name=\"new_redirect_hosts\" id=\"new-redirect-hosts\""));
    assert!(!plain.contains("new_redirect_hosts"), "{plain}");
    assert!(page.contains("leaves this site"), "{page}");
}
