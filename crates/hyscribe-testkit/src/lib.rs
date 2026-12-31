// SPDX-License-Identifier: AGPL-3.0-or-later

//! Shared test helpers: fixture locations and a reader for the `mysqldump`
//! files under `fixtures/`, so tests can check real WordPress rows without a
//! running database, and the write oracle's HyScribe side ([`writes`]).

use std::path::PathBuf;

pub mod cache;
pub mod hooks;
pub mod hyx;
pub mod minisign;
pub mod pages;
pub mod registry;
pub mod saves;
pub mod unshuffle;
pub mod writes;

/// Clears the process's umask for the rest of the test binary, as `docker
/// exec` leaves it, so a file gets only the mode its code asks for. It is
/// never put back: the umask is the whole process's, so the other tests of
/// the binary also run without one, which code that sets its modes
/// explicitly does not notice.
#[cfg(unix)]
pub fn clear_umask() {
    rustix::process::umask(rustix::fs::Mode::empty());
}

/// A column value from an `INSERT` statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SqlValue {
    /// `NULL`
    Null,
    /// An unquoted number, as written.
    Number(String),
    /// A quoted string with MySQL escapes resolved.
    Text(Vec<u8>),
}

impl SqlValue {
    /// The bytes of a text value.
    pub fn as_text(&self) -> Option<&[u8]> {
        match self {
            SqlValue::Text(bytes) => Some(bytes),
            _ => None,
        }
    }
}

/// One row of one table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Table name without backticks.
    pub table: String,
    /// Column values in table order.
    pub values: Vec<SqlValue>,
}

/// All rows inserted by a dump, in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dump {
    /// Rows in file order.
    pub rows: Vec<Row>,
}

impl Dump {
    /// Parses the `INSERT INTO` statements of a `mysqldump` file and ignores
    /// everything else.
    pub fn parse(sql: &[u8]) -> Result<Dump, String> {
        const PREFIX: &[u8] = b"INSERT INTO `";
        let mut rows = Vec::new();
        for line in sql.split(|&b| b == b'\n') {
            let Some(rest) = line.strip_prefix(PREFIX) else {
                continue;
            };
            let name_len = rest
                .iter()
                .position(|&b| b == b'`')
                .ok_or("unterminated table name")?;
            let (name, rest) = rest.split_at(name_len);
            let table = String::from_utf8(name.to_vec()).map_err(|_| "table name is not UTF-8")?;
            let mut rest = rest.strip_prefix(b"` VALUES ").ok_or("expected VALUES")?;
            loop {
                let (values, after) = tuple(rest)?;
                rows.push(Row {
                    table: table.clone(),
                    values,
                });
                match after {
                    [b',', tail @ ..] => rest = tail,
                    [b';'] => break,
                    _ => return Err("expected ',' or ';' after a row".into()),
                }
            }
        }
        Ok(Dump { rows })
    }

    /// Values of every row in `table`.
    pub fn table<'a>(&'a self, table: &'a str) -> impl Iterator<Item = &'a [SqlValue]> + 'a {
        self.rows
            .iter()
            .filter(move |row| row.table == table)
            .map(|row| row.values.as_slice())
    }
}

/// Parses `(v, v, ...)` and returns the values and what follows.
fn tuple(input: &[u8]) -> Result<(Vec<SqlValue>, &[u8]), String> {
    let mut rest = input.strip_prefix(b"(").ok_or("expected '('")?;
    let mut values = Vec::new();
    loop {
        let (value, after) = value(rest)?;
        values.push(value);
        match after {
            [b',', tail @ ..] => rest = tail,
            [b')', tail @ ..] => return Ok((values, tail)),
            _ => return Err("expected ',' or ')' in a row".into()),
        }
    }
}

fn value(input: &[u8]) -> Result<(SqlValue, &[u8]), String> {
    if let Some(rest) = input.strip_prefix(b"NULL") {
        return Ok((SqlValue::Null, rest));
    }
    let Some(mut rest) = input.strip_prefix(b"'") else {
        let len = input
            .iter()
            .take_while(|b| b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'e' | b'E' | b'+'))
            .count();
        if len == 0 {
            return Err("expected a value".into());
        }
        let (number, rest) = input.split_at(len);
        // Only ASCII digits and signs were taken.
        let number = String::from_utf8_lossy(number).into_owned();
        return Ok((SqlValue::Number(number), rest));
    };
    let mut text = Vec::new();
    loop {
        match rest {
            [b'\'', b'\'', tail @ ..] => {
                text.push(b'\'');
                rest = tail;
            }
            [b'\'', tail @ ..] => return Ok((SqlValue::Text(text), tail)),
            [b'\\', escaped, tail @ ..] => {
                text.push(match escaped {
                    b'0' => b'\0',
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'b' => 0x08,
                    b'Z' => 0x1A,
                    other => *other,
                });
                rest = tail;
            }
            [byte, tail @ ..] => {
                text.push(*byte);
                rest = tail;
            }
            [] => return Err("unterminated string".into()),
        }
    }
}

/// An admin `page` with what differs by chance in PHP's settled:
/// `antispambot()`'s random references in `mailto:` links decoded, and the
/// time a comments list was made masked as `%pagegen%`.
pub fn settled_page(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some(at) = rest.find("mailto:") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let end = tail.find("</a>").unwrap_or(tail.len());
        let (link, tail) = tail.split_at(end);
        out.push_str(&decoded(link));
        rest = tail;
    }
    out.push_str(rest);
    match out.split_once("name=\"pagegen_timestamp\" value=\"") {
        Some((head, tail)) => {
            let tail = tail.split_once('"').map_or("", |(_, tail)| tail);
            format!("{head}name=\"pagegen_timestamp\" value=\"%pagegen%\"{tail}")
        }
        None => out,
    }
}

/// `text` with its decimal character references as the characters.
fn decoded(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((head, tail)) = rest.split_once("&#") {
        out.push_str(head);
        let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
        let after = tail.strip_prefix(digits.as_str()).unwrap_or(tail);
        let code = digits.parse::<u8>().ok().filter(u8::is_ascii);
        if let (Some(after), Some(code)) = (after.strip_prefix(';'), code) {
            out.push(char::from(code));
            rest = after;
        } else {
            out.push_str("&#");
            rest = tail;
        }
    }
    out.push_str(rest);
    out
}

/// `page` with each `from` as `to`, and without the `.php` of the `wp-admin`
/// file named right after it (`edit.php?x`, `edit.php%3Fx`, `edit.php"`).
fn admin_paths(page: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some(at) = rest.find(from) {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        out.push_str(to);
        let tail = tail.get(from.len()..).unwrap_or_default();
        let named = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        let end = tail.find(|c: char| !named(c)).unwrap_or(tail.len());
        let (file, tail) = tail.split_at(end);
        out.push_str(file);
        rest = match tail.strip_prefix(".php") {
            Some(after)
                if !file.is_empty() && !after.starts_with(|c| named(c) || c == '.' || c == '/') =>
            {
                after
            }
            _ => tail,
        };
    }
    out.push_str(rest);
    out
}

/// The PHP oracle's page under hs-admin's URLs, without the update notice
/// hs-admin leaves out for now: `wp-admin/<file>.php` is
/// `hs-admin/<file>`, plain, JSON-escaped and URL-encoded, and relative
/// links name the file without `.php` (ADR 0008).
pub fn hs_admin_page(page: &str) -> String {
    let nag = "<div class=\"notice notice-warning update-nag inline\">";
    let mut page = match page.split_once(nag) {
        Some((head, tail)) => format!(
            "{head}{}",
            tail.split_once("</div>").map_or("", |(_, rest)| rest)
        ),
        None => page.to_string(),
    };
    page = unbuilt_links(&page);
    for (from, to) in [
        ("/wp-admin/", "/hs-admin/"),
        ("\\/wp-admin\\/", "\\/hs-admin\\/"),
        ("%2Fwp-admin%2F", "%2Fhs-admin%2F"),
    ] {
        page = admin_paths(&page, from, to);
    }
    page = page.replace("/wp-login.php", "/hs-login");
    for prefix in ["href='", "href=\"", "action='", "action=\"", "\"url\":\""] {
        page = admin_paths(&page, prefix, prefix);
    }
    hyscribe_version(&page, env!("CARGO_PKG_VERSION"))
}

/// The PHP oracle's `page` as hs-admin shows an About tab (`main` for the
/// About tab itself). The oracle's look
/// plugin names HyScribe wherever core says WordPress, release copy included;
/// the tabs keep WordPress's name for what is WordPress's own, so the
/// renaming is undone inside the tab. On `about` the screen also states
/// which WordPress it serves, shows no release badge, and makes no claim of
/// speed.
pub fn about_copy(page: &str, main: bool) -> String {
    let start = "<div class=\"wrap about__container\">";
    let end = "<div class=\"clear\"></div></div><!-- wpbody-content -->";
    let (head, rest) = page.split_once(start).unwrap_or((page, ""));
    let (body, tail) = rest.split_once(end).unwrap_or((rest, ""));
    let mut body = body.replace("HyScribe", "WordPress");
    if main {
        let section = "\t\t<div class=\"about__section\">\n\t\t\t<div class=\"column is-left-padding-zero is-right-padding-zero\">\n\t\t\t\t";
        let note = format!(
            "{section}<p class=\"is-subheading\">HyScribe serves WordPress 7.2. The release notes below are WordPress&#8217;s own.</p>\n\t\t\t</div>\n\t\t</div>\n\n"
        );
        body = body.replacen(
            &format!("{section}<h2>"),
            &format!("{note}{section}<h2>"),
            1,
        );
        let badge = "\t\t\t<div class=\"column about__image is-vertically-aligned-top is-left-padding-zero\">";
        let (before, after) = body.split_once(badge).unwrap_or((&body, ""));
        let (_, after) = after.split_once("</div>\n").unwrap_or_default();
        body = format!("{before}{after}");
        body = body.replacen("The admin feels faster in WordPress 7.2. ", "", 1);
    }
    format!("{head}{start}{body}{end}{tail}")
}

/// The PHP oracle's Privacy tab with the header line and the paragraphs of
/// `ours`: core's say what WordPress.org may collect, which this server does
/// not send. The wrapper, the headings, the tabs, the picture and the page
/// around them stay PHP's.
pub fn privacy_copy(php: &str, ours: &str) -> String {
    let header = "<div class=\"about__header-text\">\n";
    let column = "<div class=\"column is-vertically-aligned-center\">";
    let close = "\t\t</div>\n\t</div>\n\n</div>";
    let between = |page: &str, start: &str, end: &str| {
        let (before, rest) = page.split_once(start).unwrap_or((page, ""));
        let (text, after) = rest.split_once(end).unwrap_or((rest, ""));
        (before.to_string(), text.to_string(), after.to_string())
    };
    let (_, line, rest) = between(ours, header, "\t\t</div>\n");
    let (_, text, _) = between(&rest, column, close);
    let (before, _, rest) = between(php, header, "\t\t</div>\n");
    let (middle, _, after) = between(&rest, column, close);
    format!("{before}{header}{line}\t\t</div>\n{middle}{column}{text}{close}{after}")
}

/// `page` without its links to the screens hs-admin answers 501 for and
/// leaves out: the Customizer (with a theme's Header and Background), and a
/// classic theme's site editor (Design or Patterns), in the Appearance menu, its commands, the Themes
/// screen's buttons, a classic theme's Live Preview, which PHP prints without
/// its link, the welcome panel, and the Widgets screen's Live Preview.
pub fn unbuilt_links(page: &str) -> String {
    let mut page = page.to_string();
    for link in [
        "<li><a href='site-editor.php?p=/pattern'>Patterns</a></li>",
        "<li><a href='site-editor.php'>Design</a></li>",
        "<a class='button button-compact' href='site-editor.php?p=/pattern'>Patterns</a> ",
    ] {
        page = page.replace(link, "");
    }
    for (start, end) in [
        (
            "<li class=\"hide-if-no-customize\"><a href='customize.php",
            "</a></li>",
        ),
        (",{\"label\":\"Appearance \\u003E Patterns\",", "}"),
        (",{\"label\":\"Appearance \\u003E Design\",", "}"),
        (",{\"label\":\"Appearance \\u003E Customize\",", "}"),
        (",{\"label\":\"Appearance \\u003E Header\",", "}"),
        (",{\"label\":\"Appearance \\u003E Background\",", "}"),
        (
            "<a class=\"load-customize hide-if-no-customize\" href=\"",
            ">Open the Customizer</a>",
        ),
        (
            " <a class=\"page-title-action hide-if-no-customize\" href=\"",
            ">Manage with Live Preview</a>",
        ),
        (
            "\t\t\t\t\t\t\t<a class=\"button button-compact button-primary load-customize hide-if-no-customize\"\n\t\t\t\t\thref=\"\"",
            ">Live Preview</a>\n",
        ),
    ] {
        page = cut(&page, start, end);
    }
    // PHP's templates assume that every compatible theme has a link: require
    // the guard around the anchors in both.
    let preview = "\t\t\t\t\t\t\t\t\t\t<a class=\"button button-compact button-primary load-customize hide-if-no-customize\"\n\t\t\t\t\t\thref=\"{{{ data.actions.customize }}}\"\n\t\t\t\t\t\taria-label=\"Live Preview {{ data.name }}\"\n\t\t\t\t\t>Live Preview</a>";
    let customize = "\t\t\t\t<a class=\"button button-compact button-primary customize load-customize hide-if-no-customize\"\n\t\t\t\t\thref=\"{{{ data.actions.customize }}}\"\n\t\t\t\t>Customize</a>";
    page = page.replace(
        preview,
        &format!("\t\t\t\t\t<# if ( data.actions.customize ) {{ #>\n{preview}\n\t\t\t\t\t<# }} #>"),
    );
    page = page.replace(
        customize,
        &format!("\t\t\t\t<# if ( data.actions.customize ) {{ #>\n{customize}\n\t\t\t\t<# }} #>"),
    );
    lone_themes(&page)
}

/// `page` with an Appearance menu left with Themes alone collapsed into its
/// top item, as `wp-admin/includes/menu.php` drops a submenu whose only item
/// is the parent's own screen.
fn lone_themes(page: &str) -> String {
    let head = "<ul class='wp-submenu wp-submenu-wrap'><li class='wp-submenu-head' aria-hidden='true'>Appearance</li>";
    let Some(top) = page.find("id=\"menu-appearance\">") else {
        return page.to_string();
    };
    let start = page
        .get(..top)
        .unwrap_or_default()
        .rfind("<li class=\"")
        .unwrap_or(top);
    let Some(list) = page
        .get(top..)
        .unwrap_or_default()
        .find(head)
        .map(|at| top + at)
    else {
        return page.to_string();
    };
    let Some(end) = page
        .get(list..)
        .unwrap_or_default()
        .find("</ul></li>")
        .map(|at| list + at + 5)
    else {
        return page.to_string();
    };
    if page
        .get(list + head.len()..end)
        .unwrap_or_default()
        .matches("<li")
        .count()
        != 1
    {
        return page.to_string();
    }
    let item = page
        .get(start..list)
        .unwrap_or_default()
        .trim_end_matches("\n\t")
        .replace(
            "wp-has-submenu wp-has-current-submenu wp-menu-open",
            "current",
        )
        .replace(
            "wp-has-submenu wp-not-current-submenu",
            "wp-not-current-submenu",
        )
        .replace(" data-ariahaspopup>", " >");
    let item = if item.starts_with("<li class=\"current") {
        item.replacen("\" ><div", "\" aria-current=\"page\"><div", 1)
    } else {
        item
    };
    let (before, after) = (
        page.get(..start).unwrap_or_default(),
        page.get(end..).unwrap_or_default(),
    );
    let page = format!("{before}{item}{after}");
    cut(&page, ",{\"label\":\"Appearance \\u003E Themes\",", "}")
}

/// `page` without each span from `start` to the next `end`, both included.
fn cut(page: &str, start: &str, end: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some((head, tail)) = rest.split_once(start) {
        out.push_str(head);
        match tail.split_once(end) {
            Some((_, after)) => rest = after,
            None => {
                out.push_str(start);
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `page` with every HyScribe version the admin's own look prints (the
/// footer, the welcome panel's release notes link and text, and the porting
/// mail's body) as `version`, so a page the oracle recorded under an
/// earlier version still compares.
pub fn hyscribe_version(page: &str, version: &str) -> String {
    let mut page = footer_version(page, version);
    for (before, after) in [
        ("https://github.com/hyscaler/HyScribe/releases/tag/v", "\""),
        ("Learn more about the ", " version."),
        ("HyScribe%20version%3A%20", "%0D"),
    ] {
        page = between(&page, before, after, version);
    }
    page
}

/// `page` with what stands between each `before` and the next `after` as
/// `with`.
fn between(page: &str, before: &str, after: &str, with: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some((head, tail)) = rest.split_once(before) {
        out.push_str(head);
        out.push_str(before);
        match tail.find(after) {
            Some(end) => {
                out.push_str(with);
                rest = tail.get(end..).unwrap_or_default();
            }
            None => rest = tail,
        }
    }
    out.push_str(rest);
    out
}

/// `page` with the HyScribe version of its admin footer as `version`, so a
/// page the oracle recorded under an earlier version still compares.
fn footer_version(page: &str, version: &str) -> String {
    const LINE: &str = "<p id=\"footer-upgrade\" class=\"alignright\">\n\t\tHyScribe ";
    match page.split_once(LINE) {
        Some((head, tail)) => {
            let rest = tail.find('\t').and_then(|end| tail.get(end..));
            let rest = rest.unwrap_or_default();
            format!("{head}{LINE}{version}{rest}")
        }
        None => page.to_string(),
    }
}

/// Path of a file or folder under the repository's `fixtures/` directory.
pub fn fixture_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(relative)
}

/// The default install the test databases hold (`db.sh up`): a fresh
/// WordPress 7.2 install with Twenty Twenty-Five active. The tests of the
/// database upgrade name `7.1.3-upgraded-7.2` (`reference/upgrade/fixture.sh`)
/// themselves, as they start from a site upgraded in place.
pub const TEST_INSTALL: &str = "7.2-twentytwentyfive";

/// WordPress versions that have a default install fixture, sorted.
pub fn default_install_versions() -> Vec<String> {
    let mut versions: Vec<String> = std::fs::read_dir(fixture_path("default-install"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("database.sql").is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    versions.sort();
    versions
}

/// The parsed default install dump for one WordPress version.
pub fn default_install(version: &str) -> Result<Dump, String> {
    let path = fixture_path(&format!("default-install/{version}/database.sql"));
    let sql = std::fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    Dump::parse(&sql)
}

/// The default install fixture database that
/// `reference/default-install/db.sh up` starts. `HYSCRIBE_TEST_DB_HOST` and
/// `HYSCRIBE_TEST_DB_PORT` move it.
pub fn fixture_database() -> hyscribe_config::Database {
    let env = |key: &str, default: &str| std::env::var(key).unwrap_or_else(|_| default.to_string());
    hyscribe_config::Database {
        host: env("HYSCRIBE_TEST_DB_HOST", "127.0.0.1"),
        port: env("HYSCRIBE_TEST_DB_PORT", "33061")
            .parse()
            .unwrap_or(33061),
        socket: None,
        name: "wordpress".into(),
        user: "wordpress".into(),
        password: hyscribe_config::Secret::new("reference-only"),
        read_user: None,
        read_password: hyscribe_config::Secret::new(""),
        prefix: hyscribe_config::Prefix::default(),
        charset: "utf8mb4".into(),
        ssl_mode: hyscribe_config::SslMode::Preferred,
        ssl_ca: None,
    }
}

/// The certificate authority of the fixture server's TLS certificate, which
/// `db.sh up` makes beside its socket.
pub fn fixture_ca() -> std::path::PathBuf {
    fixture_socket().with_file_name("ca.pem")
}

/// Whether the fixture database is MySQL (`HYSCRIBE_DB_ENGINE=mysql`, as
/// `db.sh` reads it) rather than MariaDB.
pub fn mysql() -> bool {
    std::env::var("HYSCRIBE_DB_ENGINE").as_deref() == Ok("mysql")
}

/// `SHOW CREATE TABLE`'s text in the form MariaDB and MySQL share, when
/// `mysql` says the server is MySQL: no integer display widths, numeric
/// defaults unquoted, no column collations and no `DEFAULT NULL`, which
/// MySQL leaves out of text columns.
pub fn shared_show_create(text: &str, mysql: bool) -> String {
    if !mysql {
        return text.to_string();
    }
    let lines = text.lines().map(|line| {
        let mut line = line.replace(" DEFAULT NULL", "");
        for kind in ["tinyint", "smallint", "mediumint", "bigint", "int"] {
            let open = format!(" {kind}(");
            while let Some(at) = line.find(&open) {
                let start = at + open.len();
                let rest = line.get(start..).unwrap_or_default();
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                if rest.as_bytes().get(digits) != Some(&b')') {
                    break;
                }
                line.replace_range(start - 1..start + digits + 1, "");
            }
        }
        if let Some((head, tail)) = line.split_once(" DEFAULT '") {
            let digits = tail
                .bytes()
                .take_while(|b| b.is_ascii_digit() || *b == b'-');
            let number = tail.get(..digits.count()).unwrap_or_default();
            if let Some(after) = tail.get(number.len()..).and_then(|t| t.strip_prefix('\''))
                && !number.is_empty()
            {
                line = format!("{head} DEFAULT {number}{after}");
            }
        }
        if let Some(at) = line.find(" COLLATE ").filter(|_| line.starts_with("  `")) {
            let name = line.get(at + 9..).unwrap_or_default();
            let end = at + 9 + name.find([' ', ',']).unwrap_or(name.len());
            line.replace_range(at..end, "");
        }
        line
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// The fixture database's Unix socket, which `db.sh up` puts in a folder
/// named after its port.
pub fn fixture_socket() -> std::path::PathBuf {
    let port = fixture_database().port;
    std::env::temp_dir().join(format!("hyscribe-db-{port}/mysqld.sock"))
}

/// The bytes a golden file's hex field spells. Golden files hex encode
/// their fields so any bytes survive a TSV line; a malformed pair is
/// skipped, which the comparison against PHP's output then reports.
pub fn unhex(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

/// Add Plugins' `page` as PHP prints it without the foot of each card (its
/// ratings, dates and counts), which the registry's index does not hold.
pub fn plugin_cards_cut(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some((before, after)) =
        rest.split_once("\t\t\t\t\t\t<div class=\"plugin-card-bottom\">")
    {
        out.push_str(before);
        rest = after
            .split_once("\n\t\t\t</div>\n")
            .map_or("", |(_, tail)| tail);
    }
    out + rest
}

/// The JSON of Add Plugins' live search split into what surrounds its HTML
/// and the HTML, which the JSON escapes; all of it and no HTML for an error.
pub fn live_search(json: &str) -> (String, String) {
    let Some((head, tail)) = json.split_once("\"items\":\"") else {
        return (json.to_string(), String::new());
    };
    let escaped = tail.strip_suffix("\"}}").unwrap_or(tail);
    let items = hyscribe_phpser::json_decode(format!("\"{escaped}\"").as_bytes());
    let items = items.and_then(|v| {
        v.as_bytes()
            .map(|b| String::from_utf8_lossy(b).into_owned())
    });
    (head.to_string(), items.unwrap_or_default())
}

/// A request `reference/rest/golden.sh` recorded and PHP's answer.
pub struct RestCase {
    /// `visitor` or the role of the user who asked.
    pub who: String,
    /// The HTTP method.
    pub method: String,
    /// The path and query.
    pub target: String,
    /// The flags, comma separated.
    pub flags: String,
    /// PHP's HTTP status for the request.
    pub status: u16,
    /// The headers kept, one `name: value` a line.
    pub headers: Vec<String>,
    /// The body, or for the Theme Test Data fixture its SHA-256 in hex.
    pub body: Vec<u8>,
    /// The body sent, if any.
    pub sent: Vec<u8>,
}

impl RestCase {
    /// Whether `flags` has `name`.
    pub fn flag(&self, name: &str) -> bool {
        self.flags.split(',').any(|flag| flag == name)
    }

    /// Whether PHP's answer is one HyScribe deliberately narrows for a user
    /// who may not see all of it (docs/COMPATIBILITY.md, security
    /// exceptions): a collection of posts in a status that is not public
    /// asked by an author, contributor or subscriber, who are shown their
    /// own posts alone; such a user's search, which finds no password
    /// protected post of others; and a comment search by a user who does
    /// not moderate comments, which matches no author's email or address
    /// and counts only comments they may read. Only the status is PHP's.
    pub fn kept_private(&self) -> bool {
        let (path, query) = self
            .target
            .split_once('?')
            .unwrap_or((self.target.as_str(), ""));
        let query = query.replace("%5B", "[").replace("%5D", "]");
        let param = |name: &str| -> String {
            let pairs = query.split('&').filter_map(|pair| pair.split_once('='));
            let named = pairs.filter(|(key, _)| key.trim_end_matches("[]") == name);
            let values: Vec<&str> = named.map(|(_, value)| value).collect();
            values.join(",").replace("%2C", ",")
        };
        let route = path
            .strip_prefix("/wp-json")
            .map_or_else(|| param("rest_route"), str::to_string);
        let low = matches!(self.who.as_str(), "author" | "contributor" | "subscriber");
        let posts = [
            "/wp/v2/posts",
            "/wp/v2/pages",
            "/wp/v2/blocks",
            "/wp/v2/navigation",
        ];
        let posts = posts.contains(&route.as_str()) || route == "/wp/v2/media";
        let hidden = |status: &str| {
            status
                .split(',')
                .any(|name| !matches!(name, "" | "publish" | "inherit"))
        };
        let searched = !param("search").is_empty();
        let comments = route == "/wp/v2/comments" && (low || self.who == "visitor");
        // The content query lists every status for a list of IDs or slugs.
        let listed = query.contains("[ids]") || query.contains("[slugs]");
        let content = route == "/wp-abilities/v1/abilities/core/content-query/run"
            && (hidden(&param("input[where][status]")) || listed);
        self.method == "GET"
            && (low && posts && (hidden(&param("status")) || searched)
                || low && searched && route == "/wp/v2/search"
                || low && content
                || comments && searched)
    }
}

/// The cases of a golden file of `reference/rest/golden.sh`.
pub fn rest_cases(golden: &str) -> Vec<RestCase> {
    golden
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let field = |i: usize| fields.get(i).copied().unwrap_or_default();
            let text = |i: usize| String::from_utf8_lossy(&unhex(field(i))).into_owned();
            RestCase {
                who: field(0).into(),
                method: field(1).into(),
                target: text(2),
                flags: field(3).into(),
                status: field(4).parse().unwrap_or_default(),
                headers: text(5).lines().map(String::from).collect(),
                body: unhex(field(6)),
                sent: unhex(field(7)),
            }
        })
        .collect()
}

/// The headers a REST golden keeps, as it writes them, sorted.
pub fn rest_headers(headers: &[(String, String)]) -> Vec<String> {
    let kept = |name: &str| {
        [
            "content-type",
            "x-robots-tag",
            "link",
            "location",
            "allow",
            "vary",
            "expires",
            "cache-control",
        ]
        .contains(&name)
            || name.starts_with("access-control-")
            || name.starts_with("x-wp-")
    };
    let mut headers: Vec<String> = headers
        .iter()
        .map(|(name, value)| (name.to_ascii_lowercase(), value))
        .filter(|(name, _)| kept(name))
        .map(|(name, value)| format!("{name}: {value}"))
        .collect();
    headers.sort();
    headers
}

/// What a test prints when the fixture database is not running.
pub const NO_FIXTURE_DATABASE: &str = "no fixture database: run reference/default-install/db.sh up";

#[cfg(test)]
mod tests {
    use super::*;

    /// The About tab as the oracle's look prints it, in the markup that
    /// matters, and how the tabs show it.
    #[test]
    fn about_pages_keep_wordpress_s_copy() {
        let section = "\t\t<div class=\"about__section\">\n\t\t\t<div class=\"column is-left-padding-zero is-right-padding-zero\">\n\t\t\t\t";
        let page = format!(
            "<title>About \u{2014} HyScribe</title><div class=\"wrap about__container\">\n{section}<h2>Welcome to HyScribe 7.2</h2>\n\t\t\t<div class=\"column about__image is-vertically-aligned-top is-left-padding-zero\">\n<img />\n\t\t\t</div>\n<p>The admin feels faster in HyScribe 7.2. Scripts</p><div class=\"clear\"></div></div><!-- wpbody-content --><p>HyScribe</p>"
        );
        let tab = about_copy(&page, false);
        assert_eq!(
            tab,
            page.replace("Welcome to HyScribe", "Welcome to WordPress")
                .replace("in HyScribe 7.2", "in WordPress 7.2")
        );
        let main = about_copy(&page, true);
        let note = format!(
            "{section}<p class=\"is-subheading\">HyScribe serves WordPress 7.2. The release notes below are WordPress&#8217;s own.</p>\n\t\t\t</div>\n\t\t</div>\n\n"
        );
        assert_eq!(
            main,
            format!(
                "<title>About \u{2014} HyScribe</title><div class=\"wrap about__container\">\n{note}{section}<h2>Welcome to WordPress 7.2</h2>\n<p>Scripts</p><div class=\"clear\"></div></div><!-- wpbody-content --><p>HyScribe</p>"
            )
        );
    }

    #[test]
    fn plugin_cards_lose_their_foot() {
        let foot = "\t\t\t\t\t\t<div class=\"plugin-card-bottom\">rated\n\t\t\t</div>\n";
        assert_eq!(
            plugin_cards_cut(&format!("one {foot}two {foot}end")),
            "one two end"
        );
        assert_eq!(plugin_cards_cut("no card"), "no card");
    }

    #[test]
    fn a_live_search_is_split_at_its_list() {
        let split = |head: &str, html: &str| (head.to_string(), html.to_string());
        assert_eq!(
            live_search(
                r#"{"success":true,"data":{"count":1,"items":"<b class=\"x\">\u00e9<\/b>"}}"#
            ),
            split(
                r#"{"success":true,"data":{"count":1,"#,
                "<b class=\"x\">\u{e9}</b>"
            )
        );
        assert_eq!(
            live_search("{\"success\":false}"),
            split("{\"success\":false}", "")
        );
    }

    #[test]
    fn the_privacy_tab_differs_in_its_text_only() {
        let page = |name: &str, line: &str, text: &str| {
            format!(
                "{name}<div class=\"about__header-text\">\n{line}\t\t</div>\n{name} tabs<div class=\"column is-vertically-aligned-center\">{text}\t\t</div>\n\t</div>\n\n</div>{name} end"
            )
        };
        assert_eq!(
            privacy_copy(
                &page("php", "its line", "its text"),
                &page("ours", "our line", "our text")
            ),
            page("php", "our line", "our text")
        );
    }

    #[test]
    fn php_pages_under_hs_admin_urls() {
        assert_eq!(
            hs_admin_page(
                "<div class=\"notice notice-warning update-nag inline\">n</div><a href='edit.php?x'>\
                 <a href=\"https://w.org/a.php\">'/wp-admin/css/a.css' '/wp-admin/load-styles.php?c' /wp-login.php \"url\":\"index.php\"/wp-admin/"
            ),
            "<a href='edit?x'><a href=\"https://w.org/a.php\">'/hs-admin/css/a.css' '/hs-admin/load-styles?c' /hs-login \"url\":\"index\"/hs-admin/"
        );
        assert_eq!(
            hs_admin_page("<div class=\"notice notice-warning update-nag inline\">"),
            ""
        );
        assert_eq!(hs_admin_page("plain"), "plain");
        let footer = "<p id=\"footer-upgrade\" class=\"alignright\">\n\t\tHyScribe ";
        assert_eq!(
            hs_admin_page(&format!("{footer}0.0.9\t</p>")),
            format!("{footer}{}\t</p>", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(
            footer_version(&format!("a{footer}1.2"), "%version%"),
            format!("a{footer}%version%")
        );
        assert_eq!(
            hyscribe_version(
                "<a href=\"https://github.com/hyscaler/HyScribe/releases/tag/v0.1.0\">\
                 Learn more about the 0.1.0 version. body=HyScribe%20version%3A%200.1.0%0D%0A \
                 Learn more about the",
                "2.0.0-rc.1"
            ),
            "<a href=\"https://github.com/hyscaler/HyScribe/releases/tag/v2.0.0-rc.1\">\
             Learn more about the 2.0.0-rc.1 version. body=HyScribe%20version%3A%202.0.0-rc.1%0D%0A \
             Learn more about the"
        );
        assert_eq!(
            hyscribe_version("Learn more about the 0.1.0", "%version%"),
            "Learn more about the 0.1.0"
        );
        let page = "x <a href=\"mailto:a&#064;b\">a&#64;b&#9999;&#x41;&#</a> value=\"pagegen_timestamp\" value=\"1\" y";
        assert_eq!(
            settled_page(&page.replace("value=\"pagegen", "name=\"pagegen")),
            "x <a href=\"mailto:a@b\">a@b&#9999;&#x41;&#</a> name=\"pagegen_timestamp\" value=\"%pagegen%\" y"
        );
        assert_eq!(settled_page("no links"), "no links");
        assert_eq!(
            hs_admin_page("r=%2Fwp-admin%2Fedit-tags.php%3Ft r=%2Fwp-admin%2Fx.php"),
            "r=%2Fhs-admin%2Fedit-tags%3Ft r=%2Fhs-admin%2Fx"
        );
        // ADR 0008's 2026-11-17 amendment: every `wp-admin/<file>.php`.
        for (php, hs) in [
            (
                "redirect_to=http%3A%2F%2Fh%2Fwp-admin%2Fedit.php&amp;x",
                "redirect_to=http%3A%2F%2Fh%2Fhs-admin%2Fedit&amp;x",
            ),
            (
                "/wp-admin/edit.php%3Fpost_type",
                "/hs-admin/edit%3Fpost_type",
            ),
            (
                "/wp-admin/post.php#x /wp-admin/a.php&b",
                "/hs-admin/post#x /hs-admin/a&b",
            ),
            (
                "\"http:\\/\\/h\\/wp-admin\\/admin-ajax.php\"",
                "\"http:\\/\\/h\\/hs-admin\\/admin-ajax\"",
            ),
            (
                "<form action=\"options.php\"><form action='comment.php?x'>",
                "<form action=\"options\"><form action='comment?x'>",
            ),
            (
                "/wp-admin/.php /wp-admin/a.phpx /wp-admin/a.php.b /wp-admin/a.php/b /wp-admin/a.php-",
                "/hs-admin/.php /hs-admin/a.phpx /hs-admin/a.php.b /hs-admin/a.php/b /hs-admin/a.php-",
            ),
            ("/wp-admin/a.php", "/hs-admin/a"),
            (
                "/wp-comments-post.php /xmlrpc.php action=\"/wp-cron.php\"",
                "/wp-comments-post.php /xmlrpc.php action=\"/wp-cron.php\"",
            ),
        ] {
            assert_eq!(hs_admin_page(php), hs, "{php}");
        }
    }

    #[test]
    fn the_unbuilt_screens_links_are_left_out() {
        let menu = "<li><a href='themes.php'>Themes </a></li><li><a href='site-editor.php'>Design</a></li><li class=\"hide-if-no-customize\"><a href='customize.php?return=%2Fwp-admin%2Findex.php' class=\"hide-if-no-customize\">Customize</a></li></ul>";
        assert_eq!(
            hs_admin_page(menu),
            "<li><a href='themes'>Themes </a></li></ul>"
        );
        let commands = "[{\"label\":\"Appearance \\u003E Themes\",\"url\":\"themes.php\"},{\"label\":\"Appearance \\u003E Patterns\",\"url\":\"site-editor.php?p=/pattern\"},{\"label\":\"Appearance \\u003E Customize\",\"url\":\"customize.php\"},{\"label\":\"Appearance \\u003E Header\",\"url\":\"customize.php\"},{\"label\":\"Appearance \\u003E Background\",\"url\":\"customize.php\"}]";
        assert_eq!(
            hs_admin_page(commands),
            "[{\"label\":\"Appearance \\u003E Themes\",\"url\":\"themes\"}]"
        );
        let welcome = "</p>\n\t<a class=\"load-customize hide-if-no-customize\" href=\"x\">Open the Customizer</a>\n";
        assert_eq!(hs_admin_page(welcome), "</p>\n\t\n");
        // An Appearance menu left with Themes alone collapses, as does its
        // command; with two items it does not.
        let menu = |classes: &str, items: &str| {
            format!(
                "<li class=\"{classes} menu-top\" id=\"menu-appearance\">\n\t<a href='themes.php' class=\"{classes} menu-top\" ><div>A</div></a>\n\t<ul class='wp-submenu wp-submenu-wrap'><li class='wp-submenu-head' aria-hidden='true'>Appearance</li>{items}</ul></li>,{{\"label\":\"Appearance \\u003E Themes\",\"url\":\"themes.php\"}}"
            )
        };
        let themes = "<li><a href='themes.php'>Themes</a></li>";
        let design = "<li><a href='site-editor.php'>Design</a></li>";
        assert_eq!(
            hs_admin_page(&menu(
                "wp-has-submenu wp-has-current-submenu wp-menu-open",
                &format!("{themes}{design}")
            )),
            "<li class=\"current menu-top\" id=\"menu-appearance\">\n\t<a href='themes' class=\"current menu-top\" aria-current=\"page\"><div>A</div></a></li>"
        );
        let other = menu("wp-has-submenu wp-not-current-submenu", themes)
            .replace("\" ><div", "\" data-ariahaspopup><div");
        assert_eq!(
            hs_admin_page(&other),
            "<li class=\"wp-not-current-submenu menu-top\" id=\"menu-appearance\">\n\t<a href='themes' class=\"wp-not-current-submenu menu-top\" ><div>A</div></a></li>"
        );
        let two = menu(
            "wp-has-submenu wp-not-current-submenu",
            &format!("{themes}{themes}"),
        );
        assert!(hs_admin_page(&two).contains("wp-submenu-wrap"));
        let unopened = "<li class=\"x\" id=\"menu-appearance\">";
        assert_eq!(hs_admin_page(unopened), unopened);
        let unclosed = format!(
            "{unopened}<ul class='wp-submenu wp-submenu-wrap'><li class='wp-submenu-head' aria-hidden='true'>Appearance</li>"
        );
        assert_eq!(hs_admin_page(&unclosed), unclosed);
        let preview = ">Activate</a>\n\n\t\t\t\t\t\t\t<a class=\"button button-compact button-primary load-customize hide-if-no-customize\"\n\t\t\t\t\thref=\"\"\n\t\t\t\t\taria-label=\"Live Preview {{ data.name }}\"\n\t\t\t\t>Live Preview</a>\n\t\t\t\t\t\n";
        assert_eq!(hs_admin_page(preview), ">Activate</a>\n\n\t\t\t\t\t\n");
        // A span that never ends is kept.
        let open = "<a class=\"load-customize hide-if-no-customize\" href=\"x\">Open";
        assert_eq!(hs_admin_page(open), open);
    }

    #[test]
    fn show_create_texts_meet_in_their_shared_form() {
        let mariadb = "CREATE TABLE `t` (\n  `id` bigint(20) unsigned NOT NULL DEFAULT 0,\n  \
                       `n` int(11) DEFAULT -1,\n  `w` tinyint(1 NOT NULL,\n  `m` longtext DEFAULT NULL,\n  \
                       `s` varchar(5) NOT NULL DEFAULT 'a'\n) ENGINE=InnoDB COLLATE=utf8mb4_unicode_520_ci";
        let mysql = "CREATE TABLE `t` (\n  `id` bigint unsigned NOT NULL DEFAULT '0',\n  \
                     `n` int DEFAULT '-1',\n  `w` tinyint(1 NOT NULL,\n  \
                     `m` longtext COLLATE utf8mb4_unicode_520_ci,\n  \
                     `s` varchar(5) COLLATE utf8mb4_unicode_520_ci NOT NULL DEFAULT 'a'\n\
                     ) ENGINE=InnoDB COLLATE=utf8mb4_unicode_520_ci";
        assert_eq!(shared_show_create(mariadb, false), mariadb);
        assert_eq!(
            shared_show_create(mariadb, true),
            shared_show_create(mysql, true)
        );
        assert!(
            shared_show_create(mysql, true).contains("`id` bigint unsigned NOT NULL DEFAULT 0")
        );
    }

    /// The socket is where `db.sh up` binds it for the fixture's port.
    #[test]
    fn the_socket_is_in_the_port_s_folder() {
        let port = fixture_database().port;
        let folder = std::env::temp_dir().join(format!("hyscribe-db-{port}"));
        assert_eq!(fixture_socket(), folder.join("mysqld.sock"));
        assert_eq!(fixture_ca(), folder.join("ca.pem"));
    }

    #[test]
    fn unhex_reads_pairs_and_skips_malformed_ones() {
        assert_eq!(unhex("00ff7A"), vec![0, 255, 122]);
        assert_eq!(unhex("zz41"), b"A");
        assert_eq!(unhex("\u{e9}41"), b"A");
        assert_eq!(unhex("a\u{e9}"), b"");
        assert_eq!(unhex(""), b"");
    }

    #[test]
    fn parses_rows_and_escapes() {
        let sql = b"-- comment\nCREATE TABLE `t` (x int);\n\
INSERT INTO `t` VALUES (1,'a\\'b''c\\\\\\0\\n\\r\\t\\b\\Z\\\"',NULL,-2.5e+3),(2,'',NULL,0);\n\
INSERT INTO `u` VALUES (3,'x');\n";
        let dump = Dump::parse(sql).unwrap();
        let t: Vec<_> = dump.table("t").collect();
        assert_eq!(t.len(), 2);
        assert_eq!(
            t[0],
            &[
                SqlValue::Number("1".into()),
                SqlValue::Text(b"a'b'c\\\0\n\r\t\x08\x1A\"".to_vec()),
                SqlValue::Null,
                SqlValue::Number("-2.5e+3".into()),
            ][..]
        );
        assert_eq!(t[1][1].as_text(), Some(&b""[..]));
        assert_eq!(t[1][0].as_text(), None);
        assert_eq!(dump.table("u").count(), 1);
        assert_eq!(dump.table("missing").count(), 0);
    }

    #[test]
    fn reports_malformed_statements() {
        let cases: &[(&[u8], &str)] = &[
            (b"INSERT INTO `t", "unterminated table name"),
            (b"INSERT INTO `\xff` VALUES (1);", "table name is not UTF-8"),
            (b"INSERT INTO `t` (1);", "expected VALUES"),
            (b"INSERT INTO `t` VALUES 1;", "expected '('"),
            (
                b"INSERT INTO `t` VALUES (1);x",
                "expected ',' or ';' after a row",
            ),
            (
                b"INSERT INTO `t` VALUES (1 2);",
                "expected ',' or ')' in a row",
            ),
            (b"INSERT INTO `t` VALUES (x);", "expected a value"),
            (b"INSERT INTO `t` VALUES ('abc", "unterminated string"),
        ];
        for (sql, message) in cases {
            assert_eq!(Dump::parse(sql).unwrap_err(), *message);
        }
    }

    #[test]
    fn finds_default_install_fixtures() {
        let versions = default_install_versions();
        assert!(
            versions.iter().any(|v| v.starts_with("7.0.")),
            "{versions:?}"
        );
        for version in &versions {
            let dump = default_install(version).unwrap();
            assert!(dump.table("wp_options").count() > 100);
        }
        assert!(default_install("0.0.0").unwrap_err().contains("0.0.0"));
    }

    #[test]
    fn fixture_database_matches_db_sh() {
        let db = fixture_database();
        assert_eq!(
            (db.name.as_str(), db.user.as_str()),
            ("wordpress", "wordpress")
        );
        assert_eq!(db.password.expose(), "reference-only");
        assert_eq!(db.prefix.as_str(), "wp_");
        assert!(NO_FIXTURE_DATABASE.contains("db.sh up"));
    }

    /// A file made after the umask is cleared keeps every bit it asks for.
    #[cfg(unix)]
    #[test]
    fn a_cleared_umask_takes_no_bits_away() {
        use std::os::unix::fs::PermissionsExt;
        clear_umask();
        let path = std::env::temp_dir().join(format!("hyscribe-umask-{}", std::process::id()));
        std::fs::write(&path, "").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        std::fs::remove_file(&path).unwrap();
        assert_eq!(mode, 0o666);
    }
}
