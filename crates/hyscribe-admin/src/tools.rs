// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Tools screens: `tools.php`, `import.php`, `export.php`,
//! `export-personal-data.php` and `erase-personal-data.php`.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_model::Term;
use hyscribe_phpser::{is_empty_string, remove_query_arg};
use hyscribe_render::date::MONTHS;
use hyscribe_render::formatting::wptexturize;

use crate::admin_bar::BarSite;
use crate::appearance::updates_settings;
use crate::list_table::{
    Column, Order, Paging, Sort, bulk_actions, column_headers, fill, pagenum, screen_options,
    search_box, wp_referer_field,
};
use crate::menu::{Screen, link};
use crate::page::{HelpTab, Page, PageSite, Request, admin_page, table_view};
use crate::posts::{Answer, PostsSite, hidden_columns, per_page};
use crate::text;
use crate::users::{UserQuery, UsersSite};

/// `wp_print_admin_notice_templates()`.
pub(crate) const NOTICES: &str = include_str!("tools/notices.html");
const IMPORT: &str = include_str!("tools/import.html");
const EXPORT: &str = include_str!("tools/export.html");
const EXPORT_REQUESTS: &str = include_str!("tools/export-personal-data.html");
const ERASE_REQUESTS: &str = include_str!("tools/erase-personal-data.html");

const HELP: &str = "<p>Categories have hierarchy, meaning that you can nest sub-categories. Tags do not have hierarchy and cannot be nested. Sometimes people start out using one on their posts, then later realize that the other would work better for their content.</p><p>The Categories and Tags Converter link on this screen will take you to the Import screen, where that Converter is one of the plugins you can install. Once that plugin is installed, the Activate Plugin &amp; Run Importer link will take you to a screen where you can choose to convert tags into categories or vice versa.</p>";

const SUPPORT: &str = "<p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";

const SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/tools-screen/\">Documentation on Tools</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";

/// `export_add_js()`, which shows a content type's filters once chosen.
const EXPORT_JS: &str = "<script>\n\tjQuery( function($) {\n\t\tvar form = $('#export-filters'),\n\t\t\tfilters = form.find('.export-filters');\n\t\tfilters.hide();\n\t\tform.find('input:radio').on( 'change', function() {\n\t\t\tfilters.slideUp('fast');\n\t\t\tswitch ( $(this).val() ) {\n\t\t\t\tcase 'attachment': $('#attachment-filters').slideDown(); break;\n\t\t\t\tcase 'posts': $('#post-filters').slideDown(); break;\n\t\t\t\tcase 'pages': $('#page-filters').slideDown(); break;\n\t\t\t}\n\t\t});\n\t} );\n</script>\n\t";

const EXPORT_OVERVIEW: &str = "<p>This screen is where you manage requests for an export of personal data.</p><p>Privacy Laws around the world require businesses and online services to provide an export of some of the data they collect about an individual, and to deliver that export on request. The rights those laws enshrine are sometimes called the \"Right of Data Portability\". It allows individuals to obtain and reuse their personal data for their own purposes across different services. It allows them to move, copy or transfer personal data easily from one IT environment to another.</p><p>The tool associates data stored in HyScribe with a supplied email address, including profile data and comments.</p><p><strong>Note: Since this tool only gathers data from HyScribe and participating plugins, you may need to do more to comply with export requests. For example, you should also send the requester some of the data collected from or stored with the 3rd party services your organization uses.</strong></p>";

const EXPORT_DATA: &str = "<p>HyScribe collects (but <em>never</em> publishes) a limited amount of data from registered users who have logged in to the site. Generally, these users are people who contribute to the site in some way -- content, store management, and so on. With rare exceptions, these users do not include occasional visitors who might have registered to comment on articles or buy products. The data HyScribe retains can include:</p><p><strong>Profile Information</strong> &mdash; user email address, username, display name, nickname, first name, last name, description/bio, and registration date.</p><p><strong>Community Events Location</strong> &mdash; The IP Address of the user, which populates the Upcoming Community Events dashboard widget with relevant information.</p><p><strong>Session Tokens</strong> &mdash; User login information, IP Addresses, Expiration Date, User Agent (Browser/OS), and Last Login.</p><p><strong>Comments</strong> &mdash; For user comments, Email Address, IP Address, User Agent (Browser/OS), Date/Time, Comment Content, and Content URL.</p><p><strong>Media</strong> &mdash; A list of URLs for media files the user uploads.</p>";

const EXPORT_PLUGINS: &str = "<p>Many plugins may collect or store personal data either in the HyScribe database or remotely. Any Export Personal Data request should include data from plugins as well.</p><p>If you are not sure, check the plugin documentation or contact the plugin author to see if the plugin collects data and if it supports the Data Exporter tool. This information may be available in the <a href=\"%guide%\">Privacy Policy Guide</a>.</p><p>If you are a plugin author, you can learn more about <a href=\"https://developer.wordpress.org/plugins/privacy/adding-the-personal-data-exporter-to-your-plugin/\">how to add the Personal Data Exporter to a plugin</a>.</p>";

const ERASE_OVERVIEW: &str = "<p>This screen is where you manage requests to erase personal data.</p><p>Privacy Laws around the world require businesses and online services to delete, anonymize, or forget the data they collect about an individual. The rights those laws enshrine are sometimes called the \"Right to be Forgotten\".</p><p>The tool associates data stored in HyScribe with a supplied email address, including profile data and comments.</p><p><strong>Note: As this tool only gathers data from HyScribe and participating plugins, you may need to do more to comply with erasure requests. For example, you are also responsible for ensuring that data collected by or stored with the 3rd party services your organization uses gets deleted.</strong></p>";

const ERASE_DATA: &str = "<p>HyScribe collects (but <em>never</em> publishes) a limited amount of data from logged-in users but then deletes it or anonymizes it. That data can include:</p><p><strong>Profile Information</strong> &mdash; user email address, username, display name, nickname, first name, last name, description/bio, and registration date.</p><p><strong>Community Events Location</strong> &mdash; The IP Address of the user which is used for the Upcoming Community Events shown in the dashboard widget.</p><p><strong>Session Tokens</strong> &mdash; User login information, IP Addresses, Expiration Date, User Agent (Browser/OS), and Last Login.</p><p><strong>Comments</strong> &mdash; HyScribe does not delete comments. The software does anonymize (but, again, <em>never</em> publishes) the associated Email Address, IP Address, and User Agent (Browser/OS).</p><p><strong>Media</strong> &mdash; A list of URLs for all media file uploads made by the user.</p>";

const ERASE_PLUGINS: &str = "<p>Many plugins may collect or store personal data either in the HyScribe database or remotely. Any Erase Personal Data request should delete data from plugins as well.</p><p>If you are not sure, check the plugin documentation or contact the plugin author to see if the plugin collects data and if it supports the Data Eraser tool. This information may be available in the <a href=\"%guide%\">Privacy Policy Guide</a>.</p><p>If you are a plugin author, you can learn more about <a href=\"https://developer.wordpress.org/plugins/privacy/adding-the-personal-data-eraser-to-your-plugin/\">how to add the Personal Data Eraser to a plugin</a>.</p>";

/// What the Tools screens ask of the site beyond its users.
pub trait ToolsSite: UsersSite {
    /// The IDs of the authors of posts of `post_type`, of any status.
    fn post_authors(&self, post_type: &str) -> Vec<u64>;
    /// The posts of `post_type` named `name` of each status.
    fn named_status_counts(&self, post_type: &str, name: &str) -> Vec<(String, u64)>;
}

/// A screen under Tools: its file, title, help and markup.
pub(crate) struct Tool<'a> {
    pub(crate) file: &'a str,
    pub(crate) title: &'a str,
    pub(crate) help: &'a [HelpTab<'a>],
    pub(crate) sidebar: &'a str,
    pub(crate) screen_options: &'a str,
    pub(crate) styles: &'a [&'a str],
    pub(crate) scripts: &'a [&'a str],
    pub(crate) script_data: &'a [(&'a str, String)],
    pub(crate) admin_head: &'a str,
    pub(crate) content: &'a str,
}

/// The page of a screen under Tools, or `None` for one who may not see it.
pub(crate) fn tool_page(site: &dyn PageSite, tool: &Tool, request: &Request) -> Option<String> {
    let page = Page {
        screen: Screen {
            pagenow: tool.file,
            typenow: "",
            taxonomy: "",
            parent_file: None,
            submenu_file: None,
            plugin_page: None,
        },
        id: tool.file.trim_end_matches(".php"),
        title: tool.title,
        help: tool.help,
        sidebar: tool.sidebar,
        screen_options: tool.screen_options,
        styles: tool.styles,
        scripts: tool.scripts,
        late_scripts: &[],
        script_data: tool.script_data,
        script_after: &[],
        late_styles: &[],
        admin_head: tool.admin_head,
        admin_footer: "",
        footer_scripts: "",
        content: tool.content,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    admin_page(site, &page, request.browser)
}

/// The Tools screen, or `None` when the user may not see it.
pub fn tools(site: &dyn PageSite, request: &Request) -> Option<String> {
    let mut content = String::from("<div class=\"wrap\">\n<h1>Tools</h1>\n");
    // Categories and tags both need `manage_categories`.
    if site.can("import") && site.can("manage_categories") {
        content.push_str(&format!(
            "\t\t<div class=\"card\">\n\t\t\t<h2 class=\"title\">Categories and Tags Converter</h2>\n\t\t\t<p>\n\t\t\tIf you want to convert your categories to tags (or vice versa), use the <a href=\"{}\">Categories and Tags Converter</a> available from the Import screen.\t\t\t</p>\n\t\t</div>\n\t\t",
            link("import.php")
        ));
    }
    content.push_str("</div>\n");
    let help = [HelpTab {
        id: "converter",
        title: "Categories and Tags Converter",
        content: HELP,
    }];
    let tool = Tool {
        file: "tools.php",
        title: "Tools",
        help: &help,
        sidebar: SIDEBAR,
        screen_options: "",
        styles: &[],
        scripts: &[],
        script_data: &[],
        admin_head: "",
        content: &content,
    };
    tool_page(site, &tool, request)
}

/// `import.php`, with no importer: none is installed, and none can be.
pub fn import(site: &dyn PostsSite, request: &Request) -> Answer {
    let help = [HelpTab {
        id: "overview",
        title: "Overview",
        content: "<p>This screen lists links to plugins to import data from blogging/content management platforms. Choose the platform you want to import from, and click Install Now when you are prompted in the popup window. If your platform is not listed, click the link to search the plugin directory for other importer plugins to see if there is one for your platform.</p><p>Importers are plugins, since most people only use them once or infrequently.</p>",
    }];
    let sidebar = format!(
        "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/tools-import-screen/\">Documentation on Import</a></p>{SUPPORT}"
    );
    let tool = Tool {
        file: "import.php",
        title: "Import",
        help: &help,
        sidebar: &sidebar,
        screen_options: "",
        styles: &["thickbox"],
        scripts: &["thickbox", "plugin-install", "updates"],
        script_data: &[("updates", updates_settings(site, None))],
        admin_head: "",
        content: &(IMPORT.to_string() + NOTICES),
    };
    Answer::from_page(tool_page(site, &tool, request))
}

/// `export_date_options( $post_type )`: the months with posts of
/// `post_type` but auto-drafts, newest first.
fn date_options(site: &dyn PostsSite, post_type: &str) -> String {
    let mut months = site.months(post_type, false);
    months.extend(site.months(post_type, true));
    months.sort_unstable_by(|a, b| b.cmp(a));
    months.dedup();
    if let [(_, 0)] = months[..] {
        return String::new();
    }
    months
        .iter()
        .filter(|(year, _)| *year != 0)
        .map(|(year, month)| {
            let name = MONTHS
                .get(usize::try_from(*month).unwrap_or_default().wrapping_sub(1))
                .copied()
                .unwrap_or_default();
            format!(
                "<option value=\"{}\">{name} {year}</option>",
                esc_attr(format!("{year}-{month:02}").as_bytes())
            )
        })
        .collect()
}

/// `wp_dropdown_users()` of the authors of posts of `post_type`, every
/// user when there is none.
fn authors_dropdown(site: &dyn ToolsSite, post_type: &str) -> String {
    let authors = site.post_authors(post_type);
    let query = UserQuery {
        roles: &[],
        include: &authors,
        search: None,
        order: &[("display_name", false)],
        offset: 0,
        number: u64::MAX,
    };
    let options: String = site
        .list_users(&query)
        .0
        .iter()
        .map(|listed| {
            let user = &listed.user;
            let name = [&user.display_name[..], b" (", &user.login, b")"].concat();
            format!(
                "\t<option value='{}'>{}</option>\n",
                user.id,
                esc_html(&name)
            )
        })
        .collect();
    format!(
        "<select name='{post_type}_author' class=''>\n\t<option value='0'>All</option>\n{options}</select>"
    )
}

/// `wp_dropdown_categories()` of the categories with posts, by ID.
fn categories_dropdown(site: &dyn PostsSite) -> String {
    let mut terms: Vec<Term> = site
        .terms("category")
        .into_iter()
        .filter(|term| term.count > 0)
        .collect();
    terms.sort_unstable_by_key(|term| term.id);
    let options: String = terms
        .iter()
        .map(|term| {
            format!(
                "\t<option class=\"level-0\" value=\"{}\">{}</option>\n",
                term.id,
                text(&wptexturize(&term.name, &[]))
            )
        })
        .collect();
    format!(
        "<select  name='cat' id='cat' class='postform'>\n\t<option value='0' selected='selected'>All</option>\n{options}</select>\n"
    )
}

/// `export.php`'s form, without its `download` and the rest of its
/// arguments.
pub fn export(site: &dyn ToolsSite, request: &Request) -> Answer {
    let content = fill(
        EXPORT,
        &[
            ("categories", categories_dropdown(site)),
            ("post_authors", authors_dropdown(site, "post")),
            ("page_authors", authors_dropdown(site, "page")),
            ("post_months", date_options(site, "post")),
            ("page_months", date_options(site, "page")),
            ("attachment_months", date_options(site, "attachment")),
        ],
    );
    let help = [HelpTab {
        id: "overview",
        title: "Overview",
        content: "<p>You can export a file of your site&#8217;s content in order to import it into another installation or platform. The export file will be an XML file format called WXR. Posts, pages, comments, custom fields, categories, and tags can be included. You can choose for the WXR file to include only certain posts or pages by setting the dropdown filters to limit the export by category, author, date range by month, or publishing status.</p><p>Once generated, your WXR file can be imported by another HyScribe site or by another blogging platform able to access this format.</p>",
    }];
    let sidebar = format!(
        "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/tools-export-screen/\">Documentation on Export</a></p>{SUPPORT}"
    );
    let tool = Tool {
        file: "export.php",
        title: "Export",
        help: &help,
        sidebar: &sidebar,
        screen_options: "",
        styles: &[],
        scripts: &[],
        script_data: &[],
        admin_head: EXPORT_JS,
        content: &content,
    };
    Answer::from_page(tool_page(site, &tool, request))
}

/// Which personal data requests a screen lists.
#[derive(Clone, Copy)]
pub enum Requests {
    /// `export-personal-data.php`.
    Export,
    /// `erase-personal-data.php`.
    Erase,
}

/// What sets the two personal data screens apart.
struct RequestsScreen {
    file: &'static str,
    title: &'static str,
    /// The requests' `action_name`.
    action: &'static str,
    template: &'static str,
    /// The Overview, Default Data and Plugin Data help.
    help: [&'static str; 3],
    /// The pagination's heading.
    heading: &'static str,
}

impl Requests {
    fn screen(self) -> RequestsScreen {
        match self {
            Requests::Export => RequestsScreen {
                file: "export-personal-data.php",
                title: "Export Personal Data",
                action: "export_personal_data",
                template: EXPORT_REQUESTS,
                help: [EXPORT_OVERVIEW, EXPORT_DATA, EXPORT_PLUGINS],
                heading: "Export personal data list navigation",
            },
            Requests::Erase => RequestsScreen {
                file: "erase-personal-data.php",
                title: "Erase Personal Data",
                action: "remove_personal_data",
                template: ERASE_REQUESTS,
                help: [ERASE_OVERVIEW, ERASE_DATA, ERASE_PLUGINS],
                heading: "Erase personal data list navigation",
            },
        }
    }
}

/// `get_columns()` of the requests list, sortable as `args` ask.
fn request_columns(args: &RequestsArgs) -> [Column; 5] {
    let sort = |orderby: &'static str, desc_first| {
        Some(Sort {
            orderby: orderby.into(),
            desc_first,
            abbr: "".into(),
            caption: "".into(),
            initial: None,
        })
    };
    let column = |key: &'static str, label: &str, sort| Column {
        key: key.into(),
        label: label.into(),
        sort,
        primary: false,
    };
    [
        column("cb", "", None),
        column("email", "Requester", sort("requester", false)),
        column("status", "Status", None),
        column(
            "created_timestamp",
            "Requested",
            sort("requested", args.orderby.is_some()),
        ),
        column("next_steps", "Next steps", None),
    ]
}

/// The requests list of one screen as `args` ask.
struct RequestsForm<'a> {
    site: &'a dyn ToolsSite,
    screen: &'a RequestsScreen,
    args: &'a RequestsArgs,
    request: &'a Request<'a>,
    columns: &'a [Column],
    hidden: &'a [&'a str],
}

impl RequestsForm<'_> {
    /// The add request form and the list of `listing`, whose `rows` are
    /// printed, `per_page` a page.
    fn content(&self, listing: &requests::Listing, rows: String, per_page: u64) -> String {
        let (site, args, request) = (self.site, self.args, self.request);
        let has_items = !listing.items.is_empty();
        let shown = self
            .columns
            .iter()
            .filter(|c| !self.hidden.contains(&c.key.as_str()))
            .count();
        let rows = if has_items {
            rows
        } else {
            format!(
                "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"{shown}\">No items found.</td></tr>"
            )
        };
        let order = Order {
            orderby: args.orderby.as_deref(),
            desc: args.order.as_deref() == Some("desc"),
        };
        let unpaged = text(&remove_query_arg(&[b"paged"], request.canonical.as_bytes()));
        let headers = |counter, with_id| {
            column_headers(
                self.columns,
                self.hidden,
                &order,
                &unpaged,
                counter,
                with_id,
            )
        };
        let pages = listing.total.div_ceil(per_page);
        let paging = Paging {
            total: listing.total,
            pages,
            page: pagenum(args.paged.as_deref()).min(pages).max(1),
        };
        let paging = |which| paging.nav(which, self.screen.heading, request.canonical);
        let bulk = [
            ("resend", "Resend confirmation requests"),
            ("complete", "Mark requests as completed"),
            ("delete", "Delete requests"),
        ];
        let bottom = if has_items {
            format!(
                "\t\t\t<div class=\"tablenav bottom\">\n\n\t\t\t\t<div class=\"alignleft actions bulkactions\">\n\t\t\t{}\t\t</div>\n\t\t{}\n\t\t<br class=\"clear\" />\n\t</div>\n",
                bulk_actions("bottom", &bulk),
                paging("bottom")
            )
        } else {
            String::new()
        };
        let url = BarSite::admin_url(site, self.screen.file);
        fill(
            self.screen.template,
            &[
                ("view", table_view(site)),
                ("url", text(&esc_url(url.as_bytes()))),
                ("request_nonce", site.nonce("personal-data-request")),
                ("views", requests::views(site, self.screen.file, listing)),
                ("search", self.search_box(has_items)),
                ("filter_status", esc_attr(listing.filter.as_bytes())),
                (
                    "orderby",
                    esc_attr(RequestsArgs::sanitized(args.orderby.as_ref()).as_bytes()),
                ),
                (
                    "order",
                    esc_attr(RequestsArgs::sanitized(args.order.as_ref()).as_bytes()),
                ),
                ("bulk_nonce", site.nonce("bulk-privacy_requests")),
                ("referer", wp_referer_field(request.uri)),
                ("bulk_class", if has_items { "" } else { " hidden" }.into()),
                ("bulk_top", bulk_actions("top", &bulk)),
                ("pages_top", paging("top")),
                ("head", headers(1, true)),
                ("rows", rows),
                ("foot", headers(2, false)),
                ("bottom", bottom),
            ],
        )
    }

    /// The search box, which a list without requests or a search goes
    /// without.
    fn search_box(&self, has_items: bool) -> String {
        let args = self.args;
        let searched = args
            .search
            .as_deref()
            .is_some_and(|s| !is_empty_string(s.as_bytes()));
        if !searched && !has_items {
            return String::new();
        }
        let order = [
            ("orderby", args.orderby.as_deref().unwrap_or_default()),
            ("order", args.order.as_deref().unwrap_or_default()),
        ];
        search_box(
            "Search Requests",
            "requests",
            args.search.as_deref().unwrap_or_default(),
            &order,
        )
    }
}

/// The screen of `requests` with `args`; `None` for a request of another
/// status, or a pending one over a day old, which PHP marks failed.
pub fn privacy_requests(
    site: &dyn ToolsSite,
    requests: Requests,
    args: &RequestsArgs,
    request: &Request,
) -> Option<Answer> {
    // `erase-personal-data.php` asks for `delete_users` as well as its menu's
    // capability, and answers with `wp_die()`'s default status.
    if matches!(requests, Requests::Erase)
        && site.can("erase_others_personal_data")
        && !site.can("delete_users")
    {
        return Some(Answer::Died(
            "Sorry, you are not allowed to erase personal data on this site.",
        ));
    }
    if requests::stale(site) {
        return None;
    }
    let screen = requests.screen();
    let hidden = hidden_columns(site, screen.file.trim_end_matches(".php"));
    let hidden: Vec<&str> = hidden.iter().map(String::as_str).collect();
    let mut columns = request_columns(args);
    // The Requester column holds the row actions, yet Screen Options can
    // hide it.
    let option = format!("{}_requests_per_page", screen.action);
    let per_page = per_page(site, &option, 20);
    let options = screen_options(
        &columns,
        &hidden.iter().map(|h| (*h).to_string()).collect::<Vec<_>>(),
        &option,
        per_page,
        "",
        site.nonce("screen-options-nonce"),
    );
    columns[1].primary = true;
    let listing = requests::listing(site, screen.action, args, per_page);
    let rows = requests::rows(
        site,
        requests,
        screen.file,
        (&columns, &hidden),
        &listing.items,
    )?;
    let form = RequestsForm {
        site,
        screen: &screen,
        args,
        request,
        columns: &columns,
        hidden: &hidden,
    };
    let content = form.content(&listing, rows, per_page);
    Some(Answer::from_page(requests_page(
        site, &screen, request, &options, &content,
    )))
}

/// The tool page of the requests list around `content`.
fn requests_page(
    site: &dyn ToolsSite,
    screen: &RequestsScreen,
    request: &Request<'_>,
    screen_options: &str,
    content: &str,
) -> Option<String> {
    let guide = esc_url(BarSite::admin_url(site, "options-privacy.php?tab=policyguide").as_bytes());
    let plugins = screen.help[2].replace("%guide%", &text(&guide));
    let help = [
        HelpTab {
            id: "overview",
            title: "Overview",
            content: screen.help[0],
        },
        HelpTab {
            id: "default-data",
            title: "Default Data",
            content: screen.help[1],
        },
        HelpTab {
            id: "plugin-data",
            title: "Plugin Data",
            content: &plugins,
        },
    ];
    let sidebar = format!(
        "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/tools-{}-screen/\">Documentation on {}</a></p>{SUPPORT}",
        screen.file.trim_end_matches(".php"),
        screen.title
    );
    let tool = Tool {
        file: screen.file,
        title: screen.title,
        help: &help,
        sidebar: &sidebar,
        screen_options,
        styles: &[],
        scripts: &["privacy-tools"],
        script_data: &[],
        admin_head: "",
        content,
    };
    tool_page(site, &tool, request)
}

pub mod personal_data;
mod requests;

pub use requests::RequestsArgs;

#[cfg(test)]
pub(crate) mod content;
#[cfg(test)]
mod tests;
