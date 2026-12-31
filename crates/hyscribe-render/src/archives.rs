// SPDX-License-Identifier: AGPL-3.0-or-later

//! The archives block, `render_block_core_archives()`, over
//! `wp_get_archives()`.

use std::any::Any;

use hyscribe_kses::{esc_attr, esc_url, strip_tags};
use hyscribe_model::hooks::{apply_filters_among, has_filter};
use hyscribe_model::{DateCount, OrderBy, Period, PostQuery};
use hyscribe_phpser::{Key, Value, add_query_arg, is_empty_string};

use crate::blocks::Block;
use crate::core_blocks::prepared;
use crate::date::{self, Zone};
use crate::formatting::{CORE_SHORTCODE_TAGS, repeats, wptexturize};
use crate::head::json_hex_tag;
use crate::permalinks::{date_archive_link, permalink};
use crate::post::title_filters;
use crate::site::Site;
use crate::supports::get_block_wrapper_attributes;
use crate::template::Renderer;

/// The dropdown's script up to its arguments, as the block's PHP template
/// prints it.
const SCRIPT: &str = "( ( [ dropdownId, homeUrl ] ) => {
\t\tconst dropdown = document.getElementById( dropdownId );
\t\tfunction onSelectChange() {
\t\t\tsetTimeout( () => {
\t\t\t\tif ( 'escape' === dropdown.dataset.lastkey ) {
\t\t\t\t\treturn;
\t\t\t\t}
\t\t\t\tif ( dropdown.value ) {
\t\t\t\t\tlocation.href = dropdown.value;
\t\t\t\t}
\t\t\t}, 250 );
\t\t}
\t\tfunction onKeyUp( event ) {
\t\t\tif ( 'Escape' === event.key ) {
\t\t\t\tdropdown.dataset.lastkey = 'escape';
\t\t\t} else {
\t\t\t\tdelete dropdown.dataset.lastkey;
\t\t\t}
\t\t}
\t\tfunction onClick() {
\t\t\tdelete dropdown.dataset.lastkey;
\t\t}
\t\tdropdown.addEventListener( 'keyup', onKeyUp );
\t\tdropdown.addEventListener( 'click', onClick );
\t\tdropdown.addEventListener( 'change', onSelectChange );
\t} )( ";

impl Renderer<'_> {
    /// `render_block_core_archives()`.
    pub(crate) fn archives(&mut self, block: &Block) -> Vec<u8> {
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let attributes = prepared("core/archives", parsed);
        let flag = |name| attributes.get_str(name).is_some_and(|v| !v.is_empty());
        // The attribute's default, `monthly`, is in `prepared`'s answer.
        let kind = attributes
            .get_str("type")
            .map(Value::to_php_string)
            .unwrap_or_default();
        let dropdown = flag("displayAsDropdown");
        let (args, _) = self.filtered_archives(&kind, flag("showPostCounts"), dropdown, None);
        let kind = args.kind.clone();
        // The block forces `echo` to 0: the list is returned, whatever the filter says.
        let archives = self.archive_links_with(&args).unwrap_or_default();
        let class = if dropdown {
            "wp-block-archives-dropdown"
        } else {
            "wp-block-archives-list"
        };
        let extra = [("class", Value::String(class.into()))];
        let theme = &self.context.theme.global;
        let wrapper = get_block_wrapper_attributes("core/archives", parsed, &extra, theme);
        if dropdown {
            let id = self.unique_id("wp-block-archives-");
            let label = match kind.as_slice() {
                b"yearly" => "Select Year",
                b"monthly" => "Select Month",
                b"daily" => "Select Day",
                b"weekly" => "Select Week",
                _ => "Select Post",
            };
            let hidden = if flag("showLabel") {
                ""
            } else {
                " screen-reader-text"
            };
            let id = String::from_utf8_lossy(&id).into_owned();
            let content = format!(
                "<label for=\"{id}\" class=\"wp-block-archives__label{hidden}\">Archives</label>\n\t\t<select id=\"{}\" name=\"archive-dropdown\">\n\t\t<option value=\"\">{label}</option>{}</select>{}",
                esc_attr(id.as_bytes()),
                String::from_utf8_lossy(&archives),
                dropdown_script(
                    self.context.site,
                    SCRIPT,
                    "block_core_archives_build_dropdown_script",
                    &id
                ),
            );
            return format!("<div {wrapper}>{content}</div>").into_bytes();
        }
        if archives.is_empty() {
            return format!("<div {wrapper}>No archives to show.</div>").into_bytes();
        }
        [format!("<ul {wrapper}>").as_bytes(), &archives, b"</ul>"].concat()
    }

    pub(crate) fn archive_arguments(
        &self,
        kind: &[u8],
        format: Format,
        show_post_count: bool,
    ) -> ArchiveArgs {
        let request = self.context.request;
        let var = |name| {
            request
                .vars
                .get_str(name)
                .map_or(0, hyscribe_phpser::absint)
                .to_string()
                .into_bytes()
        };
        ArchiveArgs {
            post_type: "post".into(),
            kind: kind.to_vec(),
            format,
            format_name: format.name(b"").to_vec(),
            before: Vec::new(),
            after: Vec::new(),
            show_post_count,
            ascending: false,
            limit: None,
            year: var("year"),
            monthnum: var("monthnum"),
            day: var("day"),
            week: var("w"),
            // `get_the_ID()`: the post of the loop the block is in.
            current: self.context.post_id.or(request.post),
        }
    }

    /// `wp_get_archives( $args )`, `echo` aside; `None` where what is
    /// before and after each link takes more than may be printed.
    pub(crate) fn archive_links_with(&self, args: &ArchiveArgs) -> Option<Vec<u8>> {
        let site = self.context.site;
        let option = |name| site.option(name).unwrap_or_default();
        let kind = args.kind.as_slice();
        let period = match kind {
            b"yearly" => Period::Year,
            b"monthly" | b"" => Period::Month,
            b"daily" => Period::Day,
            b"weekly" => Period::Week(Value::String(option("start_of_week")).to_int()),
            b"postbypost" | b"alpha" => {
                return post_links(site, args.current, kind == b"alpha", args);
            }
            _ => return Some(Vec::new()),
        };
        let request = self.context.request;
        let archive = request.archive.is_some();
        let date_format = String::from_utf8_lossy(&option("date_format")).into_owned();
        let zone = self.context.zone();
        let home = site.home_url();
        let mut last_week = None;
        let mut out = Vec::new();
        let mut counts = site.date_counts(&args.post_type, period);
        if args.ascending {
            counts.reverse();
        }
        counts.truncate(args.limit.unwrap_or(usize::MAX));
        if !args.fits(counts.len()) {
            return None;
        }
        let same = |wanted: &[u8], value: u64| wanted == value.to_string().as_bytes();
        for count in counts {
            let DateCount {
                year: y,
                month: m,
                day: d,
                week: w,
                posts,
            } = count;
            let (link, text, selected) = match period {
                Period::Year => (
                    date_archive_link(site, y, None),
                    y.to_string(),
                    same(&args.year, y),
                ),
                Period::Month => {
                    let first = format!("{y:04}-{m:02}-01 00:00:00");
                    let name = date::format("F", &first, zone);
                    (
                        date_archive_link(site, y, Some((m, None))),
                        format!("{name} {y}"),
                        same(&args.year, y) && same(&args.monthnum, m),
                    )
                }
                Period::Day => {
                    let stored = format!("{y}-{m:02}-{d:02} 00:00:00");
                    (
                        date_archive_link(site, y, Some((m, Some(d)))),
                        date::format(&date_format, &stored, zone),
                        same(&args.year, y) && same(&args.monthnum, m) && same(&args.day, d),
                    )
                }
                Period::Week(start) => {
                    // A week number that follows itself is listed once.
                    if last_week.replace(w) == Some(w) {
                        continue;
                    }
                    let (start, end) = week_start_end(y, m, d, start);
                    // date_i18n(): a timestamp's UTC time, as the site's.
                    let local = |unix| {
                        let stored = date::format_unix("Y-m-d H:i:s", unix, Zone::Utc);
                        date::format(&date_format, &stored, zone)
                    };
                    (
                        [&home[..], format!("/?m={y}&w={w}").as_bytes()].concat(),
                        format!("{}&#8211;{}", local(start), local(end)),
                        same(&args.year, y) && same(&args.week, w),
                    )
                }
            };
            let after = if args.show_post_count {
                [format!("&nbsp;({posts})").as_bytes(), &args.after].concat()
            } else {
                args.after.clone()
            };
            let selected = archive && selected;
            // The link says which type, so that the archive lists it.
            let link = match args.post_type.as_str() {
                "post" => link,
                kind => add_query_arg(&[(&b"post_type"[..], Some(kind.as_bytes()))], &link),
            };
            out.extend(archives_link(
                &link,
                text.as_bytes(),
                (args.format, &args.format_name, &args.before, &after),
                selected,
            ));
        }
        Some(out)
    }
}

/// `wp_get_archives()`'s arguments, as `wp_parse_args()` leaves
/// them: `limit` as the rows it keeps, and the `year`, `monthnum`, `day`
/// and `w` that decide which link is the current one, as strings.
pub(crate) struct ArchiveArgs {
    /// A type a visitor may view.
    pub(crate) post_type: String,
    pub(crate) kind: Vec<u8>,
    pub(crate) format: Format,
    /// `format` as it was given, which a filter is handed.
    pub(crate) format_name: Vec<u8>,
    pub(crate) before: Vec<u8>,
    pub(crate) after: Vec<u8>,
    pub(crate) show_post_count: bool,
    /// `order` is `ASC`.
    pub(crate) ascending: bool,
    pub(crate) limit: Option<usize>,
    pub(crate) year: Vec<u8>,
    pub(crate) monthnum: Vec<u8>,
    pub(crate) day: Vec<u8>,
    pub(crate) week: Vec<u8>,
    /// `get_the_ID()`, which the `postbypost` and `alpha` lists mark.
    pub(crate) current: Option<u64>,
}

impl ArchiveArgs {
    /// Whether what is before and after a link may be printed `count` times.
    fn fits(&self, count: usize) -> bool {
        repeats(count, self.before.len() + self.after.len())
    }
}

/// `get_weekstartend()` of the day `year`-`month`-`day`: the Unix times
/// the week from the `start` day around it begins and ends, in UTC.
fn week_start_end(year: u64, month: u64, day: u64, start: i64) -> (i64, i64) {
    let number = |n: u64| i64::try_from(n).unwrap_or_default();
    let day = date::days_from_civil(number(year), number(month), number(day));
    let weekday = date::weekday(day);
    let weekday = if weekday < start {
        weekday + 7
    } else {
        weekday
    };
    let begins = (day - (weekday - start)) * 86_400;
    (begins, begins + 604_800 - 1)
}

/// The `postbypost` and `alpha` lists: published posts newest first, or
/// by title, the global post's marked current.
fn post_links(
    site: &dyn Site,
    current: Option<u64>,
    alpha: bool,
    args: &ArchiveArgs,
) -> Option<Vec<u8>> {
    let order = if alpha {
        vec![(OrderBy::Title, true)]
    } else {
        vec![(OrderBy::Date, false), (OrderBy::Id, false)]
    };
    let query = PostQuery {
        post_types: vec![args.post_type.clone()],
        order,
        limit: args
            .limit
            .map_or(u32::MAX, |n| u32::try_from(n).unwrap_or(u32::MAX)),
        ..PostQuery::default()
    };
    let posts = site.query(&query);
    if !args.fits(posts.len()) {
        return None;
    }
    let links = posts
        .iter()
        .filter(|post| post.date != "0000-00-00 00:00:00")
        .flat_map(|post| {
            let text = if is_empty_string(&post.title) {
                post.id.to_string().into_bytes()
            } else {
                strip_tags(&title_filters(&post.title, post.id.cast_signed()))
            };
            let selected = current == Some(post.id);
            archives_link(
                &permalink(site, post),
                &text,
                (args.format, &args.format_name, &args.before, &args.after),
                selected,
            )
        });
    Some(links.collect())
}

/// A block's inline dropdown script, `script` called with the select's
/// `id` and the home URL, as `wp_get_inline_script_tag()` prints it with
/// the PHP function `source` as its source URL.
pub(crate) fn dropdown_script(site: &dyn Site, script: &str, source: &str, id: &str) -> String {
    let exports = Value::Array(vec![
        (Key::Int(0), Value::String(id.into())),
        (Key::Int(1), Value::String(site.home_url())),
    ]);
    let json = String::from_utf8_lossy(&json_hex_tag(&exports)).into_owned();
    format!("<script>\n{script}{json} );\n//# sourceURL={source}\n</script>\n")
}

/// The formats of [`archives_link`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Html,
    Option,
    Link,
    Custom,
}

impl Format {
    /// `$format` as a string: `link`, `option` and `html`, any other being
    /// custom.
    pub(crate) fn of(name: &[u8]) -> Format {
        match name {
            b"link" => Format::Link,
            b"option" => Format::Option,
            b"html" => Format::Html,
            _ => Format::Custom,
        }
    }

    fn name(self, given: &[u8]) -> &[u8] {
        match self {
            Format::Link => b"link",
            Format::Option => b"option",
            Format::Html => b"html",
            Format::Custom => given,
        }
    }
}

/// `get_archives_link( $url, $text, $format, $before, $after, $selected )`.
fn archives_link(
    url: &[u8],
    text: &[u8],
    (format, name, before, after): (Format, &[u8], &[u8], &[u8]),
    selected: bool,
) -> Vec<u8> {
    let text = wptexturize(text, &CORE_SHORTCODE_TAGS);
    let url = esc_url(url);
    let current: &[u8] = if selected {
        b" aria-current=\"page\""
    } else {
        b""
    };
    let link = match format {
        Format::Link => [
            &b"\t<link rel='archives' title='"[..],
            esc_attr(&text).as_bytes(),
            b"' href='",
            &url,
            b"' />\n",
        ]
        .concat(),
        Format::Option => {
            let chosen: &[u8] = if selected {
                b" selected='selected'"
            } else {
                b""
            };
            [
                &b"\t<option value='"[..],
                &url,
                b"'",
                chosen,
                b">",
                before,
                b" ",
                &text,
                b" ",
                after,
                b"</option>\n",
            ]
            .concat()
        }
        Format::Html => [
            &b"\t<li>"[..],
            before,
            b"<a href='",
            &url,
            b"'",
            current,
            b">",
            &text,
            b"</a>",
            after,
            b"</li>\n",
        ]
        .concat(),
        Format::Custom => [
            &b"\t"[..],
            before,
            b"<a href='",
            &url,
            b"'",
            current,
            b">",
            &text,
            b"</a>",
            after,
            b"\n",
        ]
        .concat(),
    };
    if !has_filter("get_archives_link") {
        return link;
    }
    let handed: [&dyn Any; 6] = [
        &Value::String(url),
        &Value::String(text),
        &Value::String(name.to_vec()),
        &Value::String(before.to_vec()),
        &Value::String(after.to_vec()),
        &selected,
    ];
    apply_filters_among(
        "get_archives_link",
        Value::String(link),
        &handed,
        Vec::new(),
    )
    .to_php_string()
}

#[cfg(test)]
mod tests;
