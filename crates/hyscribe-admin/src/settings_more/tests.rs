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
