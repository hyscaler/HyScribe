// SPDX-License-Identifier: AGPL-3.0-or-later

//! The lists an extension asks for with arguments of WordPress's names,
//! and the users only a person who may list users is shown (`[users]
//! queries`, SDK 0.9): `WP_User_Query`'s arguments checked against the
//! extension's grants, so that neither a search nor an order tells of an
//! address, a sign in name or a registration date it may not read.

use std::time::Duration;

use hyscribe_model::{USER_SEARCH_COLUMNS, UserOrder, UserQuery};
use hyscribe_phpser::{Key, Value, is_empty_string, isset, lookup, php_trim, wp_parse_id_list};

use crate::Grants;

/// What a host call answers that this host does not serve yet.
pub const UNSERVED: &str = "not served by this host yet";

/// The most entries of a list's page.
pub const MOST: i64 = 1000;

/// The most users an `include` or an `exclude` names.
const MOST_IDS: usize = 1000;

/// The most roles a list names in one argument.
const MOST_ROLES: usize = 20;

/// The most bytes of a search: no column searched holds more.
const MOST_SEARCH: usize = 1000;

/// An argument list of a call.
type Args<'a> = &'a [(Key, Value)];

/// Whether a list's arguments are all among `served`.
pub fn only(asked: Args<'_>, served: &[&str]) -> Result<(), &'static str> {
    let known = |(key, _): &(Key, Value)| matches!(key, Key::String(key) if served.iter().any(|s| s.as_bytes() == key));
    match asked.iter().all(known) {
        true => Ok(()),
        false => Err(UNSERVED),
    }
}

/// `number` from 1 to [`MOST`], and `offset`.
pub fn page(asked: Args<'_>) -> Result<(u64, u64), &'static str> {
    let get = |name| lookup(asked, name);
    let number = match get("number") {
        Some(Value::Int(number)) if (1..=MOST).contains(number) => number.unsigned_abs(),
        _ => return Err("a list names its number, from 1 to 1000"),
    };
    let offset = match get("offset") {
        None | Some(Value::Null) => 0,
        Some(Value::Int(offset)) if *offset >= 0 => offset.unsigned_abs(),
        Some(_) => return Err(UNSERVED),
    };
    Ok((number, offset))
}

/// `WP_User_Query::parse_order()`: ascending by default, and for a string
/// reading `ASC` only.
pub fn ascending(order: Option<&Value>) -> bool {
    match order {
        None => true,
        Some(Value::String(order)) => order.eq_ignore_ascii_case(b"asc"),
        Some(_) => false,
    }
}

/// A list of users beyond those the site shows its visitors, its arguments
/// and what it tells of each user checked against the extension's grants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserList {
    /// The users, but for the site's own capabilities meta key.
    pub query: UserQuery,
    /// Whether the total is counted too: `WP_User_Query`'s own answer.
    pub counted: bool,
    /// What the list answers of each user.
    pub fields: UserFields,
    /// Whether each user's sign in name and registration date are told
    /// (`[users] logins`).
    pub login: bool,
    /// Whether each user's address is told (`[database] personal`).
    pub email: bool,
    /// The time the list may take.
    pub time: Duration,
    /// `meta_query`, or the one clause `meta_key` makes: each key one the
    /// extension reads of a user.
    pub meta: Option<Value>,
}

/// `fields` of a list of users.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserFields {
    /// `all`: each user.
    All,
    /// `all_with_meta`: each user, by ID.
    ById,
    /// A column's name: its values.
    Column(UserColumn),
    /// An array: an object of these columns for each user.
    Columns(Vec<UserColumn>),
}

/// A column of a user that a list may answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserColumn {
    /// `ID`.
    Id,
    /// `user_login`.
    Login,
    /// `user_nicename`.
    Nicename,
    /// `user_email`.
    Email,
    /// `user_url`.
    Url,
    /// `user_registered`.
    Registered,
    /// `display_name`.
    DisplayName,
}

impl UserColumn {
    /// The column's name in `wp_users`.
    pub fn name(self) -> &'static str {
        match self {
            UserColumn::Id => "ID",
            UserColumn::Login => "user_login",
            UserColumn::Nicename => "user_nicename",
            UserColumn::Email => "user_email",
            UserColumn::Url => "user_url",
            UserColumn::Registered => "user_registered",
            UserColumn::DisplayName => "display_name",
        }
    }
}

/// The arguments of `name( $args )` when it lists users beyond the authors
/// of published posts, and whether it counts them: `new WP_User_Query()`,
/// and a `get_users()` without `has_published_posts`.
pub(crate) fn of_users<'a>(name: &str, args: &'a [Value]) -> Option<(Args<'a>, bool)> {
    let [Value::Array(asked)] = args else {
        return None;
    };
    match name {
        "WP_User_Query" => Some((asked, true)),
        "get_users" if lookup(asked, "has_published_posts").is_none() => Some((asked, false)),
        _ => None,
    }
}

/// Why a list of users is not made: denied, or not a list the host makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unlisted {
    Denied(String),
    Failed(&'static str),
}

impl From<&'static str> for Unlisted {
    fn from(why: &'static str) -> Unlisted {
        Unlisted::Failed(why)
    }
}

/// The arguments of a list of users the host answers.
const USER_ARGS: [&str; 16] = [
    "role",
    "role__in",
    "role__not_in",
    "include",
    "exclude",
    "search",
    "search_columns",
    "orderby",
    "order",
    "number",
    "offset",
    "meta_key",
    "meta_value",
    "meta_compare",
    "meta_query",
    "fields",
];

/// The most clauses of a list's `meta_query`.
const MOST_CLAUSES: usize = 5;

/// The meta query `asked` for: each clause names a key `grants` read of a
/// user, as what it finds tells of the value.
fn meta(asked: Args<'_>, grants: &Grants) -> Result<Option<Value>, Unlisted> {
    let get = |name| lookup(asked, name).filter(|value| !value.is_empty());
    let text = |name: &str| Key::String(name.as_bytes().to_vec());
    // `parse_query_vars()` leaves out an empty value, keeps `0`.
    let value = lookup(asked, "meta_value").filter(|value| match value {
        Value::Null => false,
        Value::String(value) => !value.is_empty(),
        Value::Array(values) => !values.is_empty(),
        _ => true,
    });
    let query = match (get("meta_key"), get("meta_query")) {
        // PHP compares the value of any key.
        (None, _) if value.is_some() || get("meta_compare").is_some() => {
            return Err(UNSERVED.into());
        }
        (None, None) => return Ok(None),
        (Some(_), Some(_)) => return Err(UNSERVED.into()),
        (Some(key), None) => {
            let fields = [
                ("key", Some(key)),
                ("value", value),
                ("compare", get("meta_compare")),
            ];
            let fields = fields
                .into_iter()
                .filter_map(|(name, value)| Some((text(name), value?.clone())));
            Value::Array(vec![(Key::Int(0), Value::Array(fields.collect()))])
        }
        (None, Some(query)) => query.clone(),
    };
    let clauses = query.as_array().ok_or(UNSERVED)?;
    let clauses = clauses.iter().filter_map(|(_, clause)| clause.as_array());
    let mut named = 0;
    for clause in clauses {
        let Some(Value::String(key)) = lookup(clause, "key") else {
            return Err(UNSERVED.into());
        };
        let key = String::from_utf8_lossy(key);
        grants.user_meta(&key).map_err(Unlisted::Denied)?;
        named += 1;
        if named > MOST_CLAUSES {
            return Err("a list compares at most 5 meta keys".into());
        }
    }
    Ok(Some(query))
}

impl UserList {
    /// The list `asked` for by an extension holding `grants`, in `time`.
    pub(crate) fn new(
        grants: &Grants,
        (asked, counted): (Args<'_>, bool),
        time: Duration,
    ) -> Result<UserList, Unlisted> {
        grants.user_queries().map_err(Unlisted::Denied)?;
        only(asked, &USER_ARGS)?;
        let get = |name| lookup(asked, name);
        let (number, offset) = page(asked)?;
        let (include, exclude) = (ids(get("include"))?, ids(get("exclude"))?);
        let order = match get("orderby").map(Value::to_php_string).as_deref() {
            // An `include` that names no one orders by the login, as in PHP.
            None | Some(b"" | b"0" | b"login" | b"user_login") => UserOrder::Login,
            Some(b"include") if include.is_empty() => UserOrder::Login,
            Some(b"include") => UserOrder::Include,
            Some(b"nicename" | b"user_nicename") => UserOrder::Nicename,
            Some(b"email" | b"user_email") => UserOrder::Email,
            Some(b"url" | b"user_url") => UserOrder::Url,
            Some(b"registered" | b"user_registered") => UserOrder::Registered,
            Some(b"name" | b"display_name") => UserOrder::DisplayName,
            Some(b"ID" | b"id") => UserOrder::Id,
            Some(_) => return Err(UNSERVED.into()),
        };
        match order {
            UserOrder::Login => reads(grants, "user_login")?,
            UserOrder::Email => reads(grants, "user_email")?,
            UserOrder::Registered => reads(grants, "user_registered")?,
            _ => {}
        }
        let search = search(get("search"), get("search_columns"))?;
        for column in search.iter().flat_map(|search| &search.columns) {
            reads(grants, column)?;
        }
        let (search, anchored) = search.map_or((None, (false, false)), |search| {
            (Some((search.columns, search.text)), search.anchored)
        });
        let query = UserQuery {
            every_role: roles(every_role(get("role")))?,
            roles: roles(array(get("role__in")))?,
            excluded_roles: roles(array(get("role__not_in")))?,
            search,
            anchored,
            // `exclude` is read only without an `include`.
            exclude: if include.is_empty() {
                exclude
            } else {
                Vec::new()
            },
            include,
            order: (order, !ascending(get("order"))),
            limit: Some(number),
            offset,
            ..UserQuery::default()
        };
        Ok(UserList {
            fields: fields(get("fields"), grants)?,
            meta: meta(asked, grants)?,
            query,
            counted,
            login: grants.logins,
            email: grants.database.personal,
            time,
        })
    }
}

/// The column WordPress allows as `name` in `fields`; none for any other name.
fn column(name: &[u8], grants: &Grants) -> Result<Option<UserColumn>, Unlisted> {
    let column = match name {
        b"id" => UserColumn::Id,
        b"user_login" => UserColumn::Login,
        b"user_nicename" => UserColumn::Nicename,
        b"user_email" => UserColumn::Email,
        b"user_url" => UserColumn::Url,
        b"user_registered" => UserColumn::Registered,
        b"display_name" => UserColumn::DisplayName,
        b"user_pass" | b"user_activation_key" => {
            let why = "a password hash and an activation key are never told";
            return Err(Unlisted::Denied(why.into()));
        }
        b"user_status" => return Err(UNSERVED.into()),
        _ => return Ok(None),
    };
    reads(grants, column.name())?;
    Ok(Some(column))
}

/// `fields`: names in an array are read without case and once each, and a
/// name WordPress does not allow, `ID` as a string among them, answers IDs.
fn fields(asked: Option<&Value>, grants: &Grants) -> Result<UserFields, Unlisted> {
    match asked {
        None => Ok(UserFields::All),
        Some(Value::String(name)) if name == b"all" => Ok(UserFields::All),
        Some(Value::String(name)) if name == b"all_with_meta" => Ok(UserFields::ById),
        Some(Value::String(name)) => {
            let column = column(name, grants)?.unwrap_or(UserColumn::Id);
            Ok(UserFields::Column(column))
        }
        Some(names @ Value::Array(_)) => {
            let mut columns = Vec::new();
            for name in array(Some(names)) {
                let column = column(&name.to_ascii_lowercase(), grants)?;
                columns.extend(column.filter(|column| !columns.contains(column)));
            }
            if columns.is_empty() {
                columns.push(UserColumn::Id);
            }
            Ok(UserFields::Columns(columns))
        }
        Some(_) => Err(UNSERVED.into()),
    }
}

/// Whether a list may search, sort by or answer `column` of a
/// user: what it finds tells of the column as reading it would.
fn reads(grants: &Grants, column: &str) -> Result<(), Unlisted> {
    match column {
        "user_login" | "user_registered" => grants.users(true).map_err(Unlisted::Denied),
        "user_email" if !grants.database.personal => Err(Unlisted::Denied(
            "user_email needs [database] personal".into(),
        )),
        _ => Ok(()),
    }
}

/// `include` or `exclude`: none when `empty()`.
fn ids(asked: Option<&Value>) -> Result<Vec<u64>, &'static str> {
    let ids = asked.filter(|asked| !asked.is_empty());
    let ids = ids.map(wp_parse_id_list).unwrap_or_default();
    match ids.len() > MOST_IDS {
        true => Err("a list names at most 1000 users"),
        false => Ok(ids),
    }
}

/// `role`: an array, or names between commas; anything else names none.
fn every_role(asked: Option<&Value>) -> Vec<Vec<u8>> {
    match asked {
        Some(Value::String(names)) if !is_empty_string(names) => names
            .split(|&b| b == b',')
            .map(|name| php_trim(name).to_vec())
            .collect(),
        Some(names @ Value::Array(_)) => array(Some(names)),
        _ => Vec::new(),
    }
}

/// `(array) $value` of a value that may be missing, each as a string.
fn array(value: Option<&Value>) -> Vec<Vec<u8>> {
    match value {
        Some(Value::Array(items)) => items.iter().map(|(_, item)| item.to_php_string()).collect(),
        value if isset(value) => value.map(Value::to_php_string).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The roles `names`, each once.
fn roles(names: Vec<Vec<u8>>) -> Result<Vec<String>, &'static str> {
    let mut roles: Vec<String> = Vec::new();
    for name in names {
        let name = String::from_utf8_lossy(&name).into_owned();
        if roles.contains(&name) {
            continue;
        }
        if roles.len() == MOST_ROLES {
            return Err("a list names at most 20 roles");
        }
        roles.push(name);
    }
    Ok(roles)
}

/// The columns `WP_User_Query` searches for any other text.
const EVERY_COLUMN: [&str; 5] = [
    "user_login",
    "user_url",
    "user_email",
    "user_nicename",
    "display_name",
];

/// What a list searches for, in which columns, and whether it is their
/// start and their end.
struct Search {
    columns: Vec<String>,
    text: String,
    anchored: (bool, bool),
}

/// `search` in `search_columns`, or in those `WP_User_Query` picks for the
/// text: `*` at an end lets anything stand there.
fn search(text: Option<&Value>, columns: Option<&Value>) -> Result<Option<Search>, &'static str> {
    let text = text.map(Value::to_php_string).unwrap_or_default();
    let text = php_trim(&text);
    if is_empty_string(text) {
        return Ok(None);
    }
    if text.len() > MOST_SEARCH {
        return Err("a search is at most 1000 bytes");
    }
    let anchored = (!text.starts_with(b"*"), !text.ends_with(b"*"));
    let mut text = text;
    while let Some(rest) = text.strip_prefix(b"*").or(text.strip_suffix(b"*")) {
        text = rest;
    }
    let named = match columns.filter(|columns| !columns.is_empty()) {
        None => Vec::new(),
        Some(columns @ Value::Array(_)) => array(Some(columns)),
        Some(_) => return Err(UNSERVED),
    };
    let known = USER_SEARCH_COLUMNS.iter().copied();
    let known: Vec<&str> = known
        .filter(|column| named.iter().any(|name| name == column.as_bytes()))
        .collect();
    let columns: &[&str] = if !known.is_empty() {
        &known
    } else if text.contains(&b'@') {
        &["user_email"]
    } else if Value::String(text.to_vec()).is_numeric() {
        &["user_login", "ID"]
    } else if text.starts_with(b"http://") || text.starts_with(b"https://") {
        &["user_url"]
    } else {
        &EVERY_COLUMN
    };
    Ok(Some(Search {
        columns: columns.iter().map(|column| (*column).to_string()).collect(),
        text: String::from_utf8_lossy(text).into_owned(),
        anchored,
    }))
}

#[cfg(test)]
mod tests;
