// SPDX-License-Identifier: AGPL-3.0-or-later

//! The write oracle's HyScribe side (docs/TESTING.md, "Write oracle"): runs
//! an action over the fixture database inside a transaction it rolls back,
//! takes the rows it changed with the masks `reference/writes/run.php`
//! applies, and compares them with the golden PHP WordPress recorded.

use std::collections::{BTreeMap, BTreeSet};
use std::time::UNIX_EPOCH;

use hyscribe_phpser::{Key, Value};
use sqlx::mysql::{MySqlConnectOptions, MySqlRow};
use sqlx::{Column as _, Connection as _, MySqlConnection, Row as _};

use Held::{Digits, TermMap, Whole};

/// How a column holds IDs.
#[derive(Clone, Copy)]
enum Held {
    /// As its whole value.
    Whole,
    /// As runs of digits.
    Digits,
    /// As the parents and children of a `{$taxonomy}_children` option.
    TermMap,
}

/// A core table: its auto increment column, its key columns, and the columns
/// holding IDs of a table.
struct Table {
    name: &'static str,
    id: Option<&'static str>,
    key: &'static [&'static str],
    ids: &'static [(&'static str, &'static str, Held)],
}

const TABLES: [Table; 12] = [
    Table {
        name: "wp_posts",
        id: Some("ID"),
        key: &["ID"],
        ids: &[
            ("ID", "wp_posts", Whole),
            ("post_parent", "wp_posts", Whole),
            ("post_author", "wp_users", Whole),
            ("guid", "wp_posts", Digits),
            ("post_name", "wp_posts", Digits),
        ],
    },
    Table {
        name: "wp_postmeta",
        id: Some("meta_id"),
        key: &["meta_id"],
        ids: &[
            ("meta_id", "wp_postmeta", Whole),
            ("post_id", "wp_posts", Whole),
        ],
    },
    Table {
        name: "wp_comments",
        id: Some("comment_ID"),
        key: &["comment_ID"],
        ids: &[
            ("comment_ID", "wp_comments", Whole),
            ("comment_parent", "wp_comments", Whole),
            ("comment_post_ID", "wp_posts", Whole),
            ("user_id", "wp_users", Whole),
        ],
    },
    Table {
        name: "wp_commentmeta",
        id: Some("meta_id"),
        key: &["meta_id"],
        ids: &[
            ("meta_id", "wp_commentmeta", Whole),
            ("comment_id", "wp_comments", Whole),
        ],
    },
    Table {
        name: "wp_terms",
        id: Some("term_id"),
        key: &["term_id"],
        ids: &[("term_id", "wp_terms", Whole), ("slug", "wp_terms", Whole)],
    },
    Table {
        name: "wp_term_taxonomy",
        id: Some("term_taxonomy_id"),
        key: &["term_taxonomy_id"],
        ids: &[
            ("term_taxonomy_id", "wp_term_taxonomy", Whole),
            ("term_id", "wp_terms", Whole),
            ("parent", "wp_terms", Whole),
        ],
    },
    Table {
        name: "wp_term_relationships",
        id: None,
        key: &["object_id", "term_taxonomy_id"],
        ids: &[
            ("object_id", "wp_posts", Whole),
            ("term_taxonomy_id", "wp_term_taxonomy", Whole),
        ],
    },
    Table {
        name: "wp_termmeta",
        id: Some("meta_id"),
        key: &["meta_id"],
        ids: &[
            ("meta_id", "wp_termmeta", Whole),
            ("term_id", "wp_terms", Whole),
        ],
    },
    Table {
        name: "wp_options",
        id: Some("option_id"),
        key: &["option_name"],
        ids: &[
            ("option_id", "wp_options", Whole),
            ("option_value", "wp_terms", TermMap),
        ],
    },
    Table {
        name: "wp_users",
        id: Some("ID"),
        key: &["ID"],
        ids: &[("ID", "wp_users", Whole)],
    },
    Table {
        name: "wp_usermeta",
        id: Some("umeta_id"),
        key: &["umeta_id"],
        ids: &[
            ("umeta_id", "wp_usermeta", Whole),
            ("user_id", "wp_users", Whole),
            // A post ID a user option keeps, as the Quick Draft's auto-draft.
            ("meta_value", "wp_posts", Whole),
        ],
    },
    Table {
        name: "wp_links",
        id: Some("link_id"),
        key: &["link_id"],
        ids: &[
            ("link_id", "wp_links", Whole),
            ("link_owner", "wp_users", Whole),
        ],
    },
];

/// A row's columns in table order, each value escaped as a golden writes
/// it. Masks find the same digits and dates in an escaped value.
type Row = Vec<(String, Vec<u8>)>;

/// New IDs' tokens by the table they are of and the ID.
type NewIds = BTreeMap<(&'static str, Vec<u8>), Vec<u8>>;

/// Every table of [`TABLES`] (each row tagged with its table's name) and the
/// clock, now and five seconds earlier than now or than the time `@asked`
/// says, in one round trip.
const SNAPSHOT: &str = "SELECT 'clock', UNIX_TIMESTAMP() AS unix, UTC_TIMESTAMP() AS utc, \
    CAST(COALESCE(@asked, UNIX_TIMESTAMP()) AS SIGNED) - 5 AS earlier, \
    UTC_TIMESTAMP() - INTERVAL (UNIX_TIMESTAMP() + 5 \
    - CAST(COALESCE(@asked, UNIX_TIMESTAMP()) AS SIGNED)) SECOND AS earlier_utc; \
    SELECT 'wp_posts', wp_posts.* FROM wp_posts; \
    SELECT 'wp_postmeta', wp_postmeta.* FROM wp_postmeta; \
    SELECT 'wp_comments', wp_comments.* FROM wp_comments; \
    SELECT 'wp_commentmeta', wp_commentmeta.* FROM wp_commentmeta; \
    SELECT 'wp_terms', wp_terms.* FROM wp_terms; \
    SELECT 'wp_term_taxonomy', wp_term_taxonomy.* FROM wp_term_taxonomy; \
    SELECT 'wp_term_relationships', wp_term_relationships.* FROM wp_term_relationships; \
    SELECT 'wp_termmeta', wp_termmeta.* FROM wp_termmeta; \
    SELECT 'wp_options', wp_options.* FROM wp_options; \
    SELECT 'wp_users', wp_users.* FROM wp_users; \
    SELECT 'wp_usermeta', wp_usermeta.* FROM wp_usermeta; \
    SELECT 'wp_links', wp_links.* FROM wp_links";

/// The rows of every table at one time.
struct Snapshot {
    /// The database's clock as Unix seconds and as a UTC date.
    clock: (u64, Vec<u8>),
    /// The clock five seconds earlier, where a run's times start: a test reads its
    /// request's time before [`check_writes`] connects, `wp_user_settings()` a cookie's.
    earlier: (u64, Vec<u8>),
    /// The rows of each table of [`TABLES`] by raw key.
    tables: Vec<BTreeMap<Vec<u8>, Row>>,
}

impl Snapshot {
    fn of(rows: &[MySqlRow]) -> Snapshot {
        let mut snapshot = Snapshot {
            clock: (0, Vec::new()),
            earlier: (0, Vec::new()),
            tables: TABLES.iter().map(|_| BTreeMap::new()).collect(),
        };
        for row in rows {
            // The text protocol gives every value as PHP's mysqli does.
            let mut columns = row.columns().iter().enumerate().map(|(i, column)| {
                let value = row.try_get_unchecked::<Option<Vec<u8>>, _>(i);
                let value = escape(value.ok().flatten().as_deref());
                (column.name().to_string(), value)
            });
            let tag = columns.next().map(|(_, tag)| tag).unwrap_or_default();
            let values: Row = columns.collect();
            let mut tables = TABLES.iter().zip(&mut snapshot.tables);
            if let Some((table, rows)) = tables.find(|(table, _)| table.name.as_bytes() == tag) {
                rows.insert(key(&values, table.key), values);
            } else {
                let time = |unix, utc| {
                    let seconds = number(value(&values, unix)).unwrap_or_default();
                    (seconds, value(&values, utc).to_vec())
                };
                snapshot.clock = time("unix", "utc");
                snapshot.earlier = time("earlier", "earlier_utc");
            }
        }
        snapshot
    }
}

fn sql_error(err: sqlx::Error) -> String {
    err.to_string()
}

fn value<'a>(row: &'a Row, column: &str) -> &'a [u8] {
    row.iter()
        .find(|(name, _)| name == column)
        .map_or(&[], |(_, value)| value)
}

fn key(row: &Row, columns: &[&str]) -> Vec<u8> {
    let values: Vec<&[u8]> = columns.iter().map(|column| value(row, column)).collect();
    values.join(&b","[..])
}

async fn snapshot(conn: &mut MySqlConnection) -> Result<Snapshot, String> {
    sqlx::raw_sql(SNAPSHOT)
        .fetch_all(conn)
        .await
        .map(|rows| Snapshot::of(&rows))
        .map_err(sql_error)
}

fn number(digits: &[u8]) -> Option<u64> {
    std::str::from_utf8(digits).unwrap_or_default().parse().ok()
}

/// What masks values: the times the run spans and the new IDs' tokens.
struct Masks {
    start: (u64, Vec<u8>),
    end: (u64, Vec<u8>),
    new: NewIds,
}

impl Masks {
    fn is_date(value: &[u8]) -> bool {
        value.len() == 19
            && value.iter().enumerate().all(|(i, &b)| match i {
                4 | 7 => b == b'-',
                10 => b == b' ',
                13 | 16 => b == b':',
                _ => b.is_ascii_digit(),
            })
    }

    /// A `$wp` bcrypt hash: its salt is random.
    fn is_password(value: &[u8]) -> bool {
        let salt = value.strip_prefix(b"$wp$2y$12$").unwrap_or_default();
        salt.len() == 53
            && salt
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"./".contains(b))
    }

    /// An upload's folder of the month as `%ym%`, and its sizes in bytes,
    /// which differ by image encoder (ADR 0015), as `%filesize%`.
    fn uploaded(&self, value: &[u8]) -> Vec<u8> {
        // No folder without a date to read its year and month from.
        let date = &self.start.1;
        let folder = date
            .get(..4)
            .zip(date.get(5..7))
            .map(|(year, month)| [year, b"/", month, b"/"].concat());
        let filesize = b"s:8:\"filesize\";i:";
        let mut out = Vec::new();
        let mut rest = value;
        while let Some((&first, tail)) = rest.split_first() {
            if let Some(after) = folder.as_deref().and_then(|f| rest.strip_prefix(f)) {
                out.extend_from_slice(b"%ym%/");
                rest = after;
            } else if let Some((edit, after)) = suffixed(rest) {
                out.extend_from_slice(if edit { b"-e%suffix%" } else { b"-%suffix%" });
                rest = after;
            } else if let Some(after) = rest.strip_prefix(&filesize[..]) {
                let digits = after.iter().take_while(|b| b.is_ascii_digit()).count();
                out.extend_from_slice(filesize);
                out.extend_from_slice(b"%filesize%");
                rest = after.get(digits..).unwrap_or_default();
            } else {
                out.push(first);
                rest = tail;
            }
        }
        out
    }

    /// A changeset's JSON with the time each setting was last saved, when
    /// within the run, as `%now%`.
    fn dated(&self, value: &[u8]) -> Vec<u8> {
        let marker = b"\"date_modified_gmt\": \"";
        let mut out = Vec::new();
        let mut rest = value;
        while let Some(at) = rest.windows(marker.len()).position(|w| w == marker) {
            let (head, tail) = rest.split_at(at + marker.len());
            out.extend_from_slice(head);
            let (date, after) = tail.split_at_checked(19).unwrap_or((tail, &[]));
            let ends = after.first() == Some(&b'"');
            let within = date >= &self.start.1[..] && date <= &self.end.1[..];
            if ends && Self::is_date(date) && within {
                out.extend_from_slice(b"%now%");
            } else {
                out.extend_from_slice(date);
            }
            rest = after;
        }
        out.extend_from_slice(rest);
        out
    }

    fn mask(&self, table: &Table, column: &str, value: &[u8]) -> Vec<u8> {
        let json;
        let value = if (table.name, column) == ("wp_posts", "post_content") {
            json = self.dated(value);
            &json[..]
        } else {
            value
        };
        let upload = matches!(
            (table.name, column),
            ("wp_posts", "guid" | "post_content")
                | ("wp_postmeta", "meta_value")
                | ("wp_options", "option_value")
        );
        let uploaded = upload.then(|| self.uploaded(value));
        let value = uploaded.as_deref().unwrap_or(value);
        if Self::is_password(value) {
            return b"%password%".to_vec();
        }
        let value = &fast_hashes(value)[..];
        // Such dates sort as text in time order.
        if Self::is_date(value) && value >= &self.start.1[..] && value <= &self.end.1[..] {
            return b"%now%".to_vec();
        }
        let value = digit_runs(value, |run| {
            let unix = number(run).filter(|_| run.len() == 10)?;
            (self.start.0..=self.end.0)
                .contains(&unix)
                .then(|| b"%unix%".to_vec())
        });
        let Some((_, of, held)) = table.ids.iter().find(|(name, ..)| *name == column) else {
            return value;
        };
        let token = |id: &[u8]| self.new.get(&(*of, id.to_vec())).cloned();
        match held {
            Whole => token(&value).unwrap_or(value),
            Digits => id_runs(&value, token),
            TermMap => term_map(&value, token).unwrap_or(value),
        }
    }

    /// The `cron` option with the times `wp_reschedule_event()` moves an
    /// event due during the run to, one of the core intervals on, masked.
    fn rescheduled(&self, value: &[u8]) -> Vec<u8> {
        digit_runs(value, |run| {
            let unix = number(run).filter(|_| run.len() == 10)?;
            let during = self.start.0..=self.end.0;
            let interval = [3_600, 43_200, 86_400, 604_800]
                .into_iter()
                .find(|interval| {
                    unix.checked_sub(*interval)
                        .is_some_and(|at| during.contains(&at))
                })?;
            Some(format!("%unix+{interval}%").into_bytes())
        })
    }
}

/// `value` with the hashes of random password reset keys (`$generic$`
/// and up to 40 bytes) masked.
fn fast_hashes(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = value;
    while let Some(at) = rest.windows(9).position(|w| w == b"$generic$") {
        let (head, _) = rest.split_at(at);
        out.extend_from_slice(head);
        out.extend_from_slice(b"%fasthash%");
        rest = rest.get(at + 49..).unwrap_or_default();
    }
    out.extend_from_slice(rest);
    out
}

/// A `{$taxonomy}_children` map, `a:n:{i:<parent>;a:m:{i:<n>;i:<child>;…}…}`,
/// with its IDs replaced as `replace` says; `None` for any other value.
fn term_map(value: &[u8], replace: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let Ok(Value::Array(parents)) = hyscribe_phpser::decode(value) else {
        return None;
    };
    let id = |id: i64| {
        let id = id.to_string().into_bytes();
        replace(&id).unwrap_or(id)
    };
    let mut out = format!("a:{}:{{", parents.len()).into_bytes();
    for (parent, children) in parents {
        let (Key::Int(parent), Value::Array(children)) = (parent, children) else {
            return None;
        };
        out.extend(b"i:");
        out.extend(id(parent));
        out.extend(format!(";a:{}:{{", children.len()).bytes());
        for (n, child) in children {
            let (Key::Int(n), Value::Int(child)) = (n, child) else {
                return None;
            };
            out.extend(format!("i:{n};i:").bytes());
            out.extend(id(child));
            out.push(b';');
        }
        out.push(b'}');
    }
    out.push(b'}');
    Some(out)
}

/// Whether `text` starts with the suffix of an image edit, `time() .
/// rand( 100, 999 )`, as `-<13 digits>` before a quote (a backup's tag) or
/// as `-e<13 digits>` before a quote, a dot or a hyphen (the name of a file
/// an edit makes, and of its sizes), and the text after it.
fn suffixed(text: &[u8]) -> Option<(bool, &[u8])> {
    let digits = text.strip_prefix(b"-")?;
    let (edit, digits) = match digits.strip_prefix(b"e") {
        Some(digits) => (true, digits),
        None => (false, digits),
    };
    let (suffix, after) = digits.split_at_checked(13)?;
    let named = suffix.iter().all(u8::is_ascii_digit);
    let ends = after.first() == Some(&b'"') || (edit && matches!(after.first(), Some(b'.' | b'-')));
    (named && ends).then_some((edit, after))
}

/// `value` with each maximal run of ASCII digits replaced as `replace` says.
fn digit_runs(value: &[u8], replace: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = value;
    while let Some(at) = rest.iter().position(u8::is_ascii_digit) {
        let (head, tail) = rest.split_at(at);
        out.extend_from_slice(head);
        let len = tail.iter().take_while(|b| b.is_ascii_digit()).count();
        let (run, tail) = tail.split_at(len);
        out.extend(replace(run).unwrap_or_else(|| run.to_vec()));
        rest = tail;
    }
    out.extend_from_slice(rest);
    out
}

/// `value` with each whole number replaced as `replace` says: a run of
/// digits in a dotted number, such as an IP address's, is left as it is.
fn id_runs(value: &[u8], replace: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Vec<u8> {
    let digit = |at: Option<usize>| {
        at.and_then(|at| value.get(at))
            .is_some_and(u8::is_ascii_digit)
    };
    let dot = |at: Option<usize>| at.and_then(|at| value.get(at)) == Some(&b'.');
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&b) = value.get(at) {
        let tail = value.get(at..).unwrap_or_default();
        let len = tail.iter().take_while(|b| b.is_ascii_digit()).count();
        if len == 0 {
            out.push(b);
            at += 1;
            continue;
        }
        let run = tail.get(..len).unwrap_or_default();
        let end = at + len;
        let before = dot(at.checked_sub(1)) && digit(at.checked_sub(2));
        let after = dot(Some(end)) && digit(Some(end + 1));
        let token = replace(run).filter(|_| !before && !after);
        out.extend(token.unwrap_or_else(|| run.to_vec()));
        at = end;
    }
    out
}

/// A value as a golden writes it: `\N` for NULL, and backslash, tab, line
/// feed and carriage return escaped, so a value stays on its line.
fn escape(value: Option<&[u8]>) -> Vec<u8> {
    let Some(value) = value else {
        return b"\\N".to_vec();
    };
    let mut out = Vec::new();
    for &byte in value {
        match byte {
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\t' => out.extend_from_slice(b"\\t"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            _ => out.push(byte),
        }
    }
    out
}

/// IDs in `before` or `after` that `fresh` lacks, in the order of their
/// values, as `%table:n%`.
fn new_ids(fresh: &Snapshot, before: &Snapshot, after: &Snapshot) -> NewIds {
    let mut new = NewIds::new();
    let tables = TABLES
        .iter()
        .zip(&fresh.tables)
        .zip(&before.tables)
        .zip(&after.tables);
    for (((table, fresh), before), after) in tables {
        let Some(id) = table.id else { continue };
        let ids = |rows: &BTreeMap<Vec<u8>, Row>| -> BTreeSet<u64> {
            rows.values()
                .filter_map(|row| number(value(row, id)))
                .collect()
        };
        let added: BTreeSet<u64> = ids(before).union(&ids(after)).copied().collect();
        for (n, id) in added.difference(&ids(fresh)).enumerate() {
            let token = format!("%{}:{}%", table.name, n + 1);
            new.insert(
                (table.name, id.to_string().into_bytes()),
                token.into_bytes(),
            );
        }
    }
    new
}

/// Whether `row` of `table` is a transient's timeout, whose value is the
/// time plus the transient's lifetime.
fn is_timeout(table: &Table, row: &Row) -> bool {
    let name = value(row, "option_name");
    table.name == "wp_options"
        && (name.starts_with(b"_transient_timeout_")
            || name.starts_with(b"_site_transient_timeout_"))
}

/// `value` with each serialized string of 32 hexadecimal digits masked as
/// `%hash%`: the random key of the `adminhash` option or `_new_email` meta.
fn hash_masked(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = value;
    while let Some((&first, tail)) = rest.split_first() {
        let hash = rest
            .strip_prefix(b"s:32:\"")
            .and_then(|after| after.split_at_checked(32))
            .filter(|(hash, after)| {
                after.starts_with(b"\"") && hash.iter().all(|b| b"0123456789abcdef".contains(b))
            });
        if let Some((_, after)) = hash {
            out.extend_from_slice(b"s:32:\"%hash%");
            rest = after;
        } else {
            out.push(first);
            rest = tail;
        }
    }
    out
}

/// `i:<digits>;` at the start of `text`: its digits and the text after it.
fn serialized_int(text: &[u8]) -> Option<(&[u8], &[u8])> {
    let digits = text.strip_prefix(b"i:")?;
    let len = digits.iter().take_while(|b| b.is_ascii_digit()).count();
    let (number, rest) = digits.split_at(len);
    let after = rest.strip_prefix(b";")?;
    (len > 0).then_some((number, after))
}

/// A `_wp_trash_meta_children` value with the ID of each reply that is a
/// comment of the action, the second integer of each `i:<key>;i:<ID>;` pair,
/// as its token.
fn replies_masked(value: &[u8], token: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&byte) = value.get(at) {
        let tail = value.get(at..).unwrap_or_default();
        let opens = at
            .checked_sub(1)
            .and_then(|prev| value.get(prev))
            .is_some_and(|prev| matches!(prev, b'{' | b';'));
        let pair = serialized_int(tail).and_then(|(_, after_key)| {
            let (id, after_id) = serialized_int(after_key)?;
            let (key, _) = tail.split_at(tail.len() - after_key.len());
            Some((key, id, tail.len() - after_id.len()))
        });
        match pair {
            Some((key, id, used)) if opens => {
                out.extend_from_slice(key);
                out.extend_from_slice(b"i:");
                out.extend(token(id).unwrap_or_else(|| id.to_vec()));
                out.push(b';');
                at += used;
            }
            _ => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// `value`, a serialized option, with each integer that is a menu of the
/// action as its token.
fn menus_masked(value: &[u8], token: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = value;
    while let Some((byte, after)) = rest.split_first() {
        let word = out.last().is_some_and(|b: &u8| b.is_ascii_alphanumeric());
        let menu = serialized_int(rest)
            .filter(|_| !word)
            .and_then(|(id, after)| Some((token(id)?, after)));
        if let Some((token, after)) = menu {
            out.extend([b"i:", &token[..], b";"].concat());
            rest = after;
        } else {
            out.push(*byte);
            rest = after;
        }
    }
    out
}

/// `value`, a theme's mods, with the ID of its `custom_css` post as the token
/// of the post if the action made it.
fn css_masked(value: &[u8], token: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Vec<u8> {
    let marker = b"s:18:\"custom_css_post_id\";";
    let Some(at) = value.windows(marker.len()).position(|w| w == marker) else {
        return value.to_vec();
    };
    let (head, tail) = value.split_at(at + marker.len());
    let Some((id, after)) = serialized_int(tail) else {
        return value.to_vec();
    };
    let Some(token) = token(id) else {
        return value.to_vec();
    };
    [head, b"i:", &token[..], b";", after].concat()
}

/// Whether `option` holds the IDs of classic menus.
fn holds_menus(option: &[u8]) -> bool {
    option == b"nav_menu_options" || option.starts_with(b"theme_mods_")
}

/// Rows of `table` masked, by masked key.
fn masked(masks: &Masks, table: &Table, rows: &BTreeMap<Vec<u8>, Row>) -> BTreeMap<Vec<u8>, Row> {
    rows.values()
        .map(|row| {
            let timeout = is_timeout(table, row);
            let option = (table.name == "wp_options").then(|| value(row, "option_name"));
            let meta_key = value(row, "meta_key");
            let new_email = table.name == "wp_usermeta" && meta_key == b"_new_email";
            let replies = table.name == "wp_commentmeta" && meta_key == b"_wp_trash_meta_children";
            let linked = [
                &b"_thumbnail_id"[..],
                b"_menu_item_menu_item_parent",
                b"_menu_item_object_id",
            ];
            let linked = table.name == "wp_postmeta" && linked.contains(&meta_key);
            let edited = table.name == "wp_usermeta" && meta_key == b"nav_menu_recently_edited";
            let id_of = |of, id: Vec<u8>| masks.new.get(&(of, id.clone())).cloned().unwrap_or(id);
            let post = |id| id_of("wp_posts", id);
            let row: Row = row
                .iter()
                .map(|(column, value)| {
                    let masked = masks.mask(table, column, value);
                    let masked = match (column.as_str(), option) {
                        ("option_value", _) if timeout => b"%expiry%".to_vec(),
                        ("option_value", Some(b"adminhash")) => hash_masked(&masked),
                        ("option_value", Some(b"cron")) => masks.rescheduled(&masked),
                        // `send_confirmation_on_profile_email()`'s random key.
                        ("meta_value", _) if new_email => hash_masked(&masked),
                        // A new privacy policy page's ID, and a post's thumbnail or a
                        // menu item's links among the posts of the action.
                        ("option_value", Some(b"wp_page_for_privacy_policy")) => post(masked),
                        ("meta_value", _) if linked => post(masked),
                        ("meta_value", _) if edited => id_of("wp_terms", masked),
                        ("option_value", Some(option)) if holds_menus(option) => {
                            let masked = css_masked(&masked, |id| {
                                masks.new.get(&("wp_posts", id.to_vec())).cloned()
                            });
                            menus_masked(&masked, |id| {
                                masks.new.get(&("wp_terms", id.to_vec())).cloned()
                            })
                        }
                        // The replies a note was trashed with, among the comments of the action.
                        ("meta_value", _) if replies => replies_masked(&masked, |id| {
                            masks.new.get(&("wp_comments", id.to_vec())).cloned()
                        }),
                        _ => masked,
                    };
                    (column.clone(), masked)
                })
                .collect();
            (key(&row, table.key), row)
        })
        .collect()
}

/// The golden lines for the change from `before` to `after`.
fn lines(masks: &Masks, before: &Snapshot, after: &Snapshot) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    for ((table, before), after) in TABLES.iter().zip(&before.tables).zip(&after.tables) {
        let old = masked(masks, table, before);
        let now = masked(masks, table, after);
        let line = |key: &[u8], op: &str, column: &str, values: &[&[u8]]| {
            let mut line = format!("{}\t", table.name).into_bytes();
            line.extend_from_slice(key);
            line.extend(format!("\t{op}\t{column}").bytes());
            for value in values {
                line.push(b'\t');
                line.extend_from_slice(value);
            }
            line
        };
        for (key, row) in &now {
            let Some(was) = old.get(key) else {
                lines.extend(
                    row.iter()
                        .map(|(column, value)| line(key, "+", column, &[value])),
                );
                continue;
            };
            for ((column, value), (_, was)) in row.iter().zip(was) {
                if was != value {
                    lines.push(line(key, "~", column, &[was, value]));
                }
            }
        }
        for (key, row) in old.iter().filter(|(key, _)| !now.contains_key(*key)) {
            for (column, value) in row {
                lines.push(line(key, "-", column, &[value]));
            }
        }
    }
    lines
}

/// Runs `setup` and then `action` on `conn` inside a transaction that is
/// rolled back, and gives the golden lines of the rows `action` changed.
async fn changed_rows<T>(
    conn: &mut MySqlConnection,
    setup: impl AsyncFnOnce(&mut MySqlConnection) -> Result<T, String>,
    action: impl AsyncFnOnce(&mut MySqlConnection, T) -> Result<(), String>,
) -> Result<Vec<Vec<u8>>, String> {
    // Dropping `tx` rolls it back. Errors are combined at the end rather than
    // returned early, so no early return is left untested.
    let mut tx = conn.begin().await.map_err(sql_error)?;
    let fresh = snapshot(&mut tx).await;
    let state = setup(&mut tx).await?;
    let before = snapshot(&mut tx).await;
    action(&mut tx, state).await?;
    let after = snapshot(&mut tx).await;
    lines_of(fresh, before, after)
}

/// As [`changed_rows`], but `setup` runs on `conn` before the transaction
/// and its changes stay: the site a request reads over other connections
/// sees them, and the caller takes them away.
async fn changed_rows_after_kept<T>(
    conn: &mut MySqlConnection,
    setup: impl AsyncFnOnce(&mut MySqlConnection) -> Result<T, String>,
    action: impl AsyncFnOnce(&mut MySqlConnection, T) -> Result<(), String>,
) -> Result<Vec<Vec<u8>>, String> {
    let fresh = snapshot(conn).await;
    let state = setup(conn).await?;
    let mut tx = conn.begin().await.map_err(sql_error)?;
    let before = snapshot(&mut tx).await;
    action(&mut tx, state).await?;
    let after = snapshot(&mut tx).await;
    lines_of(fresh, before, after)
}

/// The golden lines of what changed between `before` and `after`, new IDs
/// counted from `fresh`.
fn lines_of(
    fresh: Result<Snapshot, String>,
    before: Result<Snapshot, String>,
    after: Result<Snapshot, String>,
) -> Result<Vec<Vec<u8>>, String> {
    fresh.and_then(|fresh| {
        before.and_then(|before| {
            after.map(|after| {
                let new = new_ids(&fresh, &before, &after);
                let (start, end) = (fresh.earlier, after.clock.clone());
                lines(&Masks { start, end, new }, &before, &after)
            })
        })
    })
}

/// The differences between a golden and the lines HyScribe wrote, one a
/// line by table, column and key; empty when they match.
fn differences(golden: &[u8], ours: &[Vec<u8>]) -> Vec<String> {
    let theirs: Vec<&[u8]> = golden
        .split(|&b| b == b'\n')
        .filter(|line| !line.is_empty() && !line.starts_with(b"#"))
        .collect();
    let (php, ours) = (
        cells(theirs),
        cells(ours.iter().map(Vec::as_slice).collect()),
    );
    let all: BTreeSet<&Cell> = php.keys().chain(ours.keys()).collect();
    let show = |values: Option<&String>| {
        values.map_or("nothing".to_string(), |v| {
            format!("{:?}", v.replace('\t', " -> "))
        })
    };
    all.into_iter()
        .filter(|cell| php.get(*cell) != ours.get(*cell))
        .map(|(table, column, key, op)| {
            let cell = (table.clone(), column.clone(), key.clone(), op.clone());
            let (php, ours) = (show(php.get(&cell)), show(ours.get(&cell)));
            format!("{table} {column} ({op} {key}): PHP {php}, HyScribe {ours}")
        })
        .collect()
}

/// A golden line's table, column, key and change.
type Cell = (String, String, String, String);

/// Golden lines' values by their cells.
fn cells(lines: Vec<&[u8]>) -> BTreeMap<Cell, String> {
    lines
        .into_iter()
        .map(|line| {
            let text = String::from_utf8_lossy(line);
            let mut fields = text.splitn(5, '\t');
            let mut field = || fields.next().unwrap_or_default().to_string();
            let (table, key, op, column, values) = (field(), field(), field(), field(), field());
            ((table, column, key, op), values)
        })
        .collect()
}

/// The checks take turns: two rolled back actions inserting into one table
/// at once can deadlock.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The turn of a test that writes in a transaction of its own over the fixture
/// database: MySQL ends the whole transaction a deadlock picks, savepoints
/// and all. A test calling [`check_writes`] never holds it.
pub async fn turn() -> tokio::sync::MutexGuard<'static, ()> {
    TURN.lock().await
}

/// When the first check of the process began: the clocks its tests read
/// count from there.
static FIRST: std::sync::OnceLock<u64> = std::sync::OnceLock::new();

/// Runs an action as [`changed_rows`] does, over a new connection to `db`
/// (normally [`crate::fixture_database`]), and compares its rows with the
/// golden of the action `golden` that `reference/writes/golden.sh`
/// recorded. The error lists the differences.
pub async fn check_writes<T>(
    db: &hyscribe_config::Database,
    golden: &str,
    setup: impl AsyncFnOnce(&mut MySqlConnection) -> Result<T, String>,
    action: impl AsyncFnOnce(&mut MySqlConnection, T) -> Result<(), String>,
) -> Result<(), String> {
    check(db, golden, false, setup, action).await
}

/// As [`check_writes`], with `setup` kept in the database, which the
/// caller cleans: for a request that reads the site over connections of its
/// own and so cannot see what a rolled back setup wrote.
pub async fn check_writes_after_kept<T>(
    db: &hyscribe_config::Database,
    golden: &str,
    setup: impl AsyncFnOnce(&mut MySqlConnection) -> Result<T, String>,
    action: impl AsyncFnOnce(&mut MySqlConnection, T) -> Result<(), String>,
) -> Result<(), String> {
    check(db, golden, true, setup, action).await
}

async fn check<T>(
    db: &hyscribe_config::Database,
    golden: &str,
    kept: bool,
    setup: impl AsyncFnOnce(&mut MySqlConnection) -> Result<T, String>,
    action: impl AsyncFnOnce(&mut MySqlConnection, T) -> Result<(), String>,
) -> Result<(), String> {
    let path = format!(
        "{}/tests/golden/writes/{golden}.tsv",
        env!("CARGO_MANIFEST_DIR")
    );
    let php = std::fs::read(&path).map_err(|err| format!("{path}: {err}"))?;
    let mut conn = MySqlConnection::connect_with(&options(db))
        .await
        .map_err(|err| format!("{}: {err}", crate::NO_FIXTURE_DATABASE))?;
    // A test may read its clock once for several checks, each waiting its turn.
    // Unset, the run's start counts.
    let first = FIRST.get_or_init(|| UNIX_EPOCH.elapsed().map_or(0, |since| since.as_secs()));
    let asked = sqlx::query("SET @asked = ?").bind(*first);
    asked.execute(&mut conn).await.ok();
    let turn = turn().await;
    let ours = if kept {
        changed_rows_after_kept(&mut conn, setup, action).await?
    } else {
        changed_rows(&mut conn, setup, action).await?
    };
    drop(turn);
    let differences = differences(&php, &ours);
    if differences.is_empty() {
        Ok(())
    } else {
        Err(format!("{golden}:\n{}", differences.join("\n")))
    }
}

pub(crate) fn options(db: &hyscribe_config::Database) -> MySqlConnectOptions {
    MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose())
        .charset(&db.charset)
}

/// Loads the default install fixture afresh into `db`, as
/// `wordpress_saves`, the scratch database of the tests whose requests
/// really write (`reference/default-install/db.sh` makes it): the fixture
/// `db.sh up` loads and the goldens are recorded on.
pub async fn load_default_install(db: &hyscribe_config::Database) -> Result<(), sqlx::Error> {
    let dump = include_str!("../../../fixtures/default-install/7.2-twentytwentyfive/database.sql");
    run_sql(db, portable(dump)).await
}

/// Loads the install of WordPress `version` (a folder of
/// `fixtures/default-install`) afresh into `db`: the sites a database
/// upgrade starts from.
pub async fn load_install(db: &hyscribe_config::Database, version: &str) -> Result<(), String> {
    let path = crate::fixture_path(&format!("default-install/{version}/database.sql"));
    let dump =
        std::fs::read_to_string(&path).map_err(|err| format!("{}: {err}", path.display()))?;
    run_sql(db, portable(&dump))
        .await
        .map_err(|err| err.to_string())
}

/// Runs `sql` on `db` as HyScribe's writer never would, then empties the
/// object cache of `db`'s site, also after a failure, as part may have run:
/// how a test changes the database itself.
pub async fn run_sql(db: &hyscribe_config::Database, sql: String) -> Result<(), sqlx::Error> {
    let ran = match MySqlConnection::connect_with(&options(db)).await {
        Ok(mut conn) => {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .execute(&mut conn)
                .await
        }
        Err(err) => Err(err),
    };
    hyscribe_db::cache::flush(db);
    ran.map(drop)
}

/// The first column of each row the `SELECT`s of `sql` answer, one after
/// another, as text.
pub async fn read_sql(
    db: &hyscribe_config::Database,
    sql: String,
) -> Result<Vec<String>, sqlx::Error> {
    let mut conn = MySqlConnection::connect_with(&options(db)).await?;
    let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .fetch_all(&mut conn)
        .await?;
    let text = |row: &MySqlRow| {
        let bytes = row.try_get_unchecked::<Vec<u8>, _>(0);
        bytes.map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
    };
    rows.iter().map(text).collect()
}

/// A MariaDB dump without its MariaDB only lines (`/*M!...*/;`), which MySQL
/// reads as empty statements.
fn portable(dump: &str) -> String {
    dump.lines()
        .filter(|line| !line.starts_with("/*M!"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where `reference/theme-test-data/build.sh` leaves the Theme Test Data
/// fixture's dump (its data is not ours to commit).
pub const THEME_TEST_DATA: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../target/fixtures/theme-test-data/7.2-twentytwentyfive/database.sql"
);

/// Loads the Theme Test Data fixture's `dump` afresh into `db`, as
/// `wordpress_saves`, with the terms of one name told apart
/// (`reference/pages/ttd-ties.sql`): the page goldens of
/// `reference/pages/golden.sh ttd` are recorded over the same.
pub async fn load_theme_test_data(
    db: &hyscribe_config::Database,
    dump: &str,
) -> Result<(), sqlx::Error> {
    let ties = include_str!("../../../reference/pages/ttd-ties.sql");
    run_sql(db, portable(&[dump, ties].concat())).await
}

/// The Theme Test Data in `db` with its RSS blocks reading the test site of
/// `reference/url-details` (`reference/pages/ttd-feeds.sql`), as the
/// page goldens of `reference/pages/golden.sh ttd` are recorded over it.
pub async fn point_feeds_at_test_site(db: &hyscribe_config::Database) -> Result<(), sqlx::Error> {
    let feeds = include_str!("../../../reference/pages/ttd-feeds.sql");
    run_sql(db, feeds.to_string()).await
}

#[cfg(test)]
mod tests;
