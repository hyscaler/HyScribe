// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// Every page of `reference/settings-more/golden.sh`, today's date the test
/// site's.
#[test]
fn pages_are_php_s() {
    let golden = include_str!("../../tests/golden/settings-more.tsv");
    let now = 1_794_500_000;
    let (mut failures, mut pages) = (Vec::new(), 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let role: &'static str = match f[0] {
            "default" => Box::leak(f[2].to_string().into_boxed_str()),
            variant => Box::leak(format!("{variant}:{}", f[2]).into_boxed_str()),
        };
        let file = f[1].trim_end_matches(".php");
        let path = format!("/hs-admin/{file}");
        let screen = match file {
            "options-discussion" => discussion,
            "options-media" => media,
            "options-permalink" => permalink,
            _ => privacy,
        };
        let canonical = format!("{SITE}{path}");
        let asked = request(&canonical, &path, &BROWSER);
        // x72off: an extension turned the random content redirect off.
        let off: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(RandomOff);
        let ours = if f[0] == "x72off" {
            hyscribe_model::hooks::scoped(&off, || screen(&Role(role), &asked))
        } else {
            screen(&Role(role), &asked)
        };
        let recorded = String::from_utf8(unhex(f[3])).unwrap();
        let Answer::Page(ours) = ours else {
            let refusal = "Sorry, you are not allowed to access this page.";
            assert!(recorded.starts_with("403\t") && recorded.contains(refusal));
            continue;
        };
        let php = hs_admin_page(&recorded)
            .replace("%ymd%", &format_unix("Y/m/d", now, Zone::Utc))
            .replace("%ym%", &format_unix("Y/m", now, Zone::Utc));
        pages += 1;
        if ours != php {
            failures.push(format!("{role} {file}: {}", first_difference(&php, &ours)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(pages, 22);
}

/// A dispatcher turning `wp_enable_random_content_redirect` off.
struct RandomOff;

impl hyscribe_model::hooks::Dispatch for RandomOff {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_enable_random_content_redirect"
    }
    fn filter(
        &self,
        _hook: &str,
        _value: hyscribe_phpser::Value,
        _args: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        hyscribe_phpser::Value::Bool(false)
    }
    fn action(&self, _hook: &str, _args: &[hyscribe_phpser::Value]) {}
}

/// The Random base row of the Permalinks screen shows the option's value
/// as the screen escapes it, and is gone while the redirect is off.
#[test]
fn the_random_base_row_follows_the_option_and_the_filter() {
    let path = "/hs-admin/options-permalink";
    let canonical = format!("{SITE}{path}");
    let page = |variant: &'static str| {
        let asked = request(&canonical, path, &BROWSER);
        let role = Role(variant);
        let Answer::Page(page) = permalink(&role, &asked) else {
            panic!("{variant}: no page");
        };
        page
    };
    let row = "<label for=\"wp_random_base\">";
    let default = page("administrator");
    assert!(
        default.contains(row)
            && default.contains("id=\"wp_random_base\" type=\"text\"\n\t\t\t\tvalue=\"\"")
    );
    let set = page("x72random:administrator");
    assert!(set.contains("value=\"any&quot;&lt;\""));
    let off: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(RandomOff);
    let hidden = hyscribe_model::hooks::scoped(&off, || page("administrator"));
    assert!(!hidden.contains("wp_random_base"));
    assert!(hidden.contains("</table>"));
}

/// An extension's fields close the Optional table and its sections follow
/// it, before the save button; without any the screen is PHP's.
#[test]
fn extensions_add_to_the_permalinks_screen() {
    let path = "/hs-admin/options-permalink";
    let canonical = format!("{SITE}{path}");
    let page = |variant: &'static str| {
        let asked = request(&canonical, path, &BROWSER);
        let Answer::Page(page) = permalink(&Role(variant), &asked) else {
            panic!("{variant}: no page");
        };
        page
    };
    let plain = page("administrator");
    let added = page("x48perm:administrator");
    let fields = "\t<tr><th>Ext base</th></tr>\n\t\t</table>\n\n<h2>Ext section</h2>\n\n<p class=\"submit\">";
    assert!(added.contains(fields), "{added}");
    assert!(!plain.contains("Ext base") && !plain.contains("Ext section"));
    assert_eq!(
        added
            .replace("\t<tr><th>Ext base</th></tr>\n", "")
            .replace("<h2>Ext section</h2>\n", ""),
        plain
    );
}

/// A bucket's status is read only text added to Media Settings, and the page
/// is PHP's without it.
#[test]
fn media_settings_say_where_a_bucket_keeps_the_uploads() {
    let page = |variant: &'static str| {
        let path = "/hs-admin/options-media";
        let canonical = format!("{SITE}{path}");
        let asked = request(&canonical, path, &BROWSER);
        match media(&Role(variant), &asked) {
            Answer::Page(page) => page,
            _ => panic!("a page"),
        }
    };
    let plain = page("administrator");
    assert!(!plain.contains("wp-settings-section-storage"));
    let public = page("x80public:administrator");
    let proxy = page("x80proxy:administrator");
    let row = |delivery: &str| {
        format!(
            "<h2 id=\"wp-settings-section-storage\" class=\"title\">Storage</h2>\n<table class=\"form-table\" role=\"presentation\">\n<tr>\n<th scope=\"row\">Uploads are kept in</th>\n<td><code>s3://media-bucket/uploads</code>\n<p class=\"description\">{delivery} This is set in <code>.env</code> and cannot be changed here.</p></td>\n</tr>\n</table>\n"
        )
    };
    let public_row =
        row("Visitors fetch them from <code>https://cdn.example.com/a&amp;b/uploads</code>.");
    assert!(public.contains(&public_row));
    assert_eq!(public.replace(&public_row, ""), plain);
    let proxy_row = row("HyScribe serves them.");
    assert_eq!(proxy.replace(&proxy_row, ""), plain);
}

/// The Policy Guide tab, whose main parts are as PHP 7.2 prints the screen
/// for an administrator with no plugin active: the headings in order, the
/// two accordions with their one section each, and the suggested text.
#[test]
fn the_guide_is_php_s() {
    let path = "/hs-admin/options-privacy";
    let canonical = format!("{SITE}{path}?tab=policyguide");
    let asked = request(&canonical, path, &BROWSER);
    let Answer::Page(page) = privacy_policy_guide(&Role("administrator"), &asked) else {
        panic!("the guide renders for an administrator");
    };
    assert!(page.contains("no-js privacy-settings  options-privacy-php"));
    assert!(page.contains("privacy-tools"));
    // The tabs, the other one active.
    assert!(page.contains(&format!(
        "<a href=\"{SITE}/hs-admin/options-privacy?tab=policyguide\" class=\"privacy-settings-tab active\" aria-current=\"true\">\n\t\t\tPolicy Guide"
    )));
    // The headings in order, as the screen prints them.
    let mut last = 0;
    for heading in [
        "<h1>\n\t\t\tPrivacy",
        "<h2>Privacy Policy Guide</h2>",
        "<h3 class=\"section-title\">Introduction</h3>",
        "<h3 class=\"section-title\">Policies</h3>",
    ] {
        let at = page
            .find(heading)
            .unwrap_or_else(|| panic!("missing {heading}"));
        assert!(at > last, "{heading} is out of order");
        last = at;
    }
    // The Introduction accordion holds the guide text, the Policies one the
    // core's section, hidden until clicked.
    assert_eq!(
        page.matches("privacy-settings-accordion-heading").count(),
        2
    );
    assert_eq!(page.matches("privacy-settings-accordion-panel").count(), 2);
    assert!(
        page.contains("aria-controls=\"privacy-settings-accordion-block-privacy-policy-guide\"")
    );
    assert!(page.contains("<div class=\"privacy-settings-accordion wp-privacy-policy-guide\">"));
    assert_eq!(page.matches("privacy-text-copy-content").count(), 1);
    assert!(page.contains("<span class=\"title\">WordPress</span>"));
    assert!(page.contains("Copy suggested policy text from WordPress."));
    // The suggested text: the page draft's strings without the block markup,
    // the site address filled in, and the guide text's summaries.
    assert!(!page.contains("<!-- wp:"));
    assert!(!page.contains("<!-- /wp:"));
    assert!(!page.contains("%policy_text%"));
    assert!(page.contains("<p><strong class=\"privacy-policy-tutorial\">Suggested text: </strong>Our website address is: http://127.0.0.1:8081.</p>"));
    assert!(page.contains("detection service.</p>\t\t\t\t</div>"));
    assert!(page.contains("<div class=\"wp-suggested-text\"><h2 class=\"wp-block-heading\">Who we are</h2><p class=\"privacy-policy-tutorial\">In this section you should note your site URL"));
    assert!(
        page.contains("<h2 class=\"wp-block-heading\">Embedded content from other websites</h2>")
    );
}

/// The tab refuses a user who may not manage the privacy options, as the
/// Settings tab of the same screen does.
#[test]
fn the_guide_refuses_a_user_without_privacy_options() {
    let path = "/hs-admin/options-privacy";
    let canonical = format!("{SITE}{path}?tab=policyguide");
    let asked = request(&canonical, path, &BROWSER);
    assert!(matches!(
        privacy_policy_guide(&Role("subscriber"), &asked),
        Answer::Denied(_)
    ));
}

/// A dispatcher answering the hooks of the Discussion screen with the
/// values it was given.
struct Discussion(Vec<(&'static str, Value)>);

impl hyscribe_model::hooks::Dispatch for Discussion {
    fn attached(&self, hook: &str) -> bool {
        self.0.iter().any(|(name, _)| *name == hook)
    }
    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        let answer = self.0.iter().find(|(name, _)| *name == hook);
        answer.map_or(value, |(_, answer)| answer.clone())
    }
    fn action(&self, _hook: &str, _args: &[Value]) {}
}

/// The Discussion screen's page for an administrator with `answers` for
/// the hooks it names.
fn discussion_with(answers: Vec<(&'static str, Value)>) -> String {
    let path = "/hs-admin/options-discussion";
    let canonical = format!("{SITE}{path}");
    let asked = request(&canonical, path, &BROWSER);
    let filters: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Discussion(answers));
    let Answer::Page(page) =
        hyscribe_model::hooks::scoped(&filters, || discussion(&Role("administrator"), &asked))
    else {
        panic!("no page");
    };
    page
}

fn discussion_page(depth: Option<Value>, avatars: Option<Value>) -> String {
    let given = [
        ("thread_comments_depth_max", depth),
        ("avatar_defaults", avatars),
    ];
    discussion_with(
        given
            .into_iter()
            .filter_map(|(hook, answer)| Some((hook, answer?)))
            .collect(),
    )
}

fn text_value(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn avatar_list(entries: Vec<(Key, Value)>) -> Option<Value> {
    Some(Value::Array(entries))
}

/// The options of the depth select run to what the filter answers, read as
/// `(int)` reads it, and never past the limit.
#[test]
fn the_depth_of_threaded_comments_follows_its_filter() {
    let options = |page: &str| {
        let (_, after) = page
            .split_once("<select name=\"thread_comments_depth\"")
            .unwrap();
        let (select, _) = after.split_once("</select>").unwrap();
        select.matches("<option").count()
    };
    assert_eq!(options(&discussion_page(None, None)), 9);
    for (answer, count) in [
        (Value::Int(4), 3),
        (text_value("5"), 4),
        (Value::Int(1), 0),
        (Value::Array(vec![(Key::Int(0), Value::Int(3))]), 0),
        (Value::Int(1_000_000), 999),
    ] {
        let page = discussion_page(Some(answer.clone()), None);
        assert_eq!(options(&page), count, "{answer:?}");
    }
}

/// The default avatars are what the filter answers, printed as PHP prints
/// them: names as they are (a list as "Array"), each key escaped in the
/// `id` and `value` of its radio button, one that is not text emptied. The
/// list is bounded: an entry too long or past the 64th is left out, and
/// an answer that is no list shows none.
#[test]
fn the_default_avatars_follow_their_filter() {
    let radios = |page: &str| page.matches("name='avatar_default'").count();
    assert_eq!(radios(&discussion_page(None, None)), 10);
    let key = |text: &str| Key::String(text.as_bytes().to_vec());
    let entries = vec![
        (
            key("mystery"),
            text_value("Mine <b>bold</b><script>alert(1)</script>"),
        ),
        (key("a'\"<b"), text_value("Odd")),
        (Key::Int(7), Value::Int(12)),
        (key("list"), Value::Array(Vec::new())),
        (Key::String(vec![0xff, 0xfe]), text_value("Not text")),
        (key(&"k".repeat(129)), text_value("Long key")),
        (key("long-name"), text_value(&"n".repeat(1025))),
        (key(&"j".repeat(128)), text_value(&"m".repeat(1024))),
    ];
    let page = discussion_page(None, avatar_list(entries));
    assert_eq!(radios(&page), 6);
    let first = "id='avatar_mystery' value='mystery' checked=\"checked\" />";
    assert!(page.contains(first), "{page}");
    assert!(page.contains(" Mine <b>bold</b><script>alert(1)</script></label>"));
    assert!(page.contains("id='avatar_a&#039;&quot;&lt;b' value='a&#039;&quot;&lt;b' />"));
    assert!(page.contains("id='avatar_7' value='7' /"));
    assert!(page.contains(" 12</label>") && page.contains(" Array</label>"));
    assert!(page.contains("id='avatar_' value='' />") && page.contains(" Not text</label>"));
    assert!(page.contains(&format!("id='avatar_{}'", "j".repeat(128))));
    assert_eq!(page.matches("checked=\"checked\" /> <img").count(), 1);
    assert_eq!(radios(&discussion_page(None, Some(text_value("none")))), 0);
    assert_eq!(radios(&discussion_page(None, avatar_list(Vec::new()))), 0);
    let many = (0..70)
        .map(|n| (key(&format!("d{n}")), text_value("D")))
        .collect();
    let page = discussion_page(None, avatar_list(many));
    assert_eq!(radios(&page), 64);
    assert!(page.contains("id='avatar_d63'") && !page.contains("id='avatar_d64'"));
}

/// `default_avatar_select` gets the finished list and its answer is printed
/// as it is, unless it is past the limit.
#[test]
fn the_list_of_default_avatars_follows_default_avatar_select() {
    let hook = "default_avatar_select";
    let page = discussion_with(vec![(hook, text_value("<b>mine</b>"))]);
    assert!(page.contains("<b>mine</b>") && !page.contains("name='avatar_default'"));
    let long = "x".repeat(262_145);
    let page = discussion_with(vec![(hook, text_value(&long))]);
    assert!(!page.contains("xxxxxxxx") && page.contains("name='avatar_default'"));
    let page = discussion_with(vec![(hook, text_value(&"y".repeat(262_144)))]);
    assert!(page.contains("yyyyyyyy") && !page.contains("name='avatar_default'"));
    let page = discussion_with(vec![(hook, Value::Int(5))]);
    assert!(page.contains("name='avatar_default'"));
}

/// The Privacy screen's page for the variant `variant:administrator`.
fn privacy_page(variant: &'static str) -> String {
    let path = "/hs-admin/options-privacy";
    let canonical = format!("{SITE}{path}");
    let asked = request(&canonical, path, &BROWSER);
    let role: &'static str = Box::leak(format!("{variant}:administrator").into_boxed_str());
    let Answer::Page(page) = privacy(&Role(role), &asked) else {
        panic!("{variant}: no page");
    };
    page
}

/// The Privacy screen's notice and links follow the page chosen: none, one
/// that does not exist, one in the Trash, a published one, and the page a
/// save has just chosen, whose message comes before the screen's own.
#[test]
fn the_privacy_page_chosen_decides_the_notice_and_the_links() {
    let missing = "The currently selected Privacy Policy page does not exist.";
    let trashed = "The currently selected Privacy Policy page is in the Trash.";
    let edit = "post=2&#038;action=edit";

    let unset = privacy_page("s2unset");
    assert!(!unset.contains(missing) && !unset.contains(trashed));
    assert!(!unset.contains("your Privacy Policy page content"));
    assert!(unset.contains("Select a Privacy Policy page"));

    let gone = privacy_page("s2missing");
    assert!(gone.contains(missing) && !gone.contains(trashed));
    assert!(!gone.contains("your Privacy Policy page content"));
    assert!(gone.contains("Select a Privacy Policy page"));

    let trash = privacy_page("s2trashed");
    assert!(trash.contains(trashed) && !trash.contains(missing));
    assert!(trash.contains("restore the current page</a>"));
    assert!(!trash.contains("your Privacy Policy page content"));

    let published = privacy_page("s2published");
    assert!(!published.contains(missing) && !published.contains(trashed));
    assert!(published.contains(edit));
    assert!(published.contains(">view</a> your Privacy Policy page content."));
    assert!(published.contains("Change your Privacy Policy page"));

    let none = privacy_page("s2nopages");
    assert!(none.contains("There are no pages."));
    assert!(!none.contains("Use This Page"));

    let saved = privacy_page("x70saved");
    assert!(saved.contains("Privacy Policy page updated successfully."));
    assert!(saved.contains(edit));
    assert!(saved.contains("Change your Privacy Policy page"));
}
