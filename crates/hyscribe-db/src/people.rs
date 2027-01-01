// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Comment_Query` and `WP_User_Query` as the REST API runs them.

use std::time::Duration;

use hyscribe_model::{
    CommentOrder, CommentQuery, CommentReader, CommentRow, Group, ListedUser, USER_SEARCH_COLUMNS,
    User, UserOrder, UserQuery,
};

use crate::dialect::Dialect;
use crate::record::Record;
use crate::{
    Allowance, Bind, Columns, Db, DbError, Engine, Sql, Write, comment, db_error, esc_like, like,
    list, select_comments, user,
};

/// `values` as text binds.
fn texts<'a>(values: impl IntoIterator<Item = &'a String>) -> impl Iterator<Item = Bind> {
    values.into_iter().map(|value| Bind::Text(value.clone()))
}

pub(crate) fn ints(ids: &[u64]) -> impl Iterator<Item = Bind> + '_ {
    ids.iter().copied().map(Bind::Int)
}

/// ` AND column IN (...)`, or `NOT IN`, of `values` when there are any.
fn within(sql: &mut Sql, column: &'static str, not: bool, values: Vec<Bind>) {
    if values.is_empty() {
        return;
    }
    sql.push(" AND ");
    sql.push(column);
    sql.push(if not { " NOT IN (" } else { " IN (" });
    list(sql, values.into_iter());
}

/// The `WHERE` of a comment query.
fn comment_where(sql: &mut Sql, query: &CommentQuery) {
    sql.push(" WHERE 1=1");
    if let Some(approved) = &query.approved {
        within(sql, "comment_approved", false, texts(approved).collect());
    }
    let columns: [(&'static str, bool, &[u64]); 8] = [
        ("comment_ID", false, &query.include),
        ("comment_ID", true, &query.exclude),
        ("comment_parent", false, &query.parents),
        ("comment_parent", true, &query.excluded_parents),
        ("comment_post_ID", false, &query.posts),
        ("comment_post_ID", true, &query.excluded_posts),
        ("user_id", false, &query.authors),
        ("user_id", true, &query.excluded_authors),
    ];
    for (column, not, ids) in columns {
        within(sql, column, not, ints(ids).collect());
    }
    if let Some(email) = &query.author_email {
        sql.push(" AND comment_author_email = ?");
        sql.bind(Bind::Text(String::from_utf8_lossy(email).into_owned()));
    }
    within(sql, "comment_type", false, texts(&query.types).collect());
    within(
        sql,
        "comment_type",
        true,
        texts(&query.excluded_types).collect(),
    );
    if !query.by_id {
        sql.push(" AND comment_type NOT IN ({private})");
    }
    if let Some(search) = &query.search {
        // A user who does not moderate comments searches no author's email
        // or address (docs/COMPATIBILITY.md).
        let columns: &[&'static str] = match query.reader {
            Some(_) => &["comment_author", "comment_author_url", "comment_content"],
            None => &[
                "comment_author",
                "comment_author_email",
                "comment_author_url",
                "comment_author_IP",
                "comment_content",
            ],
        };
        for (at, column) in columns.iter().copied().enumerate() {
            sql.push(if at == 0 { " AND (" } else { " OR " });
            sql.push(column);
            sql.push(" LIKE ?");
            sql.bind(Bind::Text(like(search)));
        }
        sql.push(")");
    }
    if let Some(reader) = query.reader {
        readable_comments(sql, reader);
    }
    for (fragment, date) in [
        (" AND comment_date > ?", &query.after),
        (" AND comment_date < ?", &query.before),
    ] {
        if let Some(date) = date {
            sql.push(fragment);
            sql.bind(Bind::Text(date.clone()));
        }
    }
}

/// The comments `reader`, who does not moderate them, may read, as
/// `check_read_permission()` decides it: an approved comment, not a note,
/// reaction or private type, on a post without a password (or their own)
/// that is published (or theirs, or an attachment of a published post or of
/// none); their own
/// comments on a post; and the comments on their own posts when they may
/// edit those. A deliberate difference from PHP, whose total counts every
/// comment found (docs/COMPATIBILITY.md).
fn readable_comments(sql: &mut Sql, reader: CommentReader) {
    sql.push(
        " AND ((comment_approved = '1' AND comment_type NOT IN ({hidden}) \
         AND EXISTS (SELECT 1 FROM {prefix}posts rp WHERE rp.ID = comment_post_ID \
         AND (rp.post_password = '' OR rp.post_author = ?) \
         AND (rp.post_status = 'publish' OR rp.post_author = ? \
         OR rp.post_status = 'inherit' AND NOT EXISTS (SELECT 1 FROM {prefix}posts rq \
         WHERE rq.ID = rp.post_parent AND rq.post_status <> 'publish')))) \
         OR (? > 0 AND comment_post_ID <> 0 AND user_id = ?) \
         OR (? = 1 AND EXISTS (SELECT 1 FROM {prefix}posts ro \
         WHERE ro.ID = comment_post_ID AND ro.post_author = ?)))",
    );
    let edits = u64::from(reader.edits_own);
    for value in [
        reader.user,
        reader.user,
        reader.user,
        reader.user,
        edits,
        reader.user,
    ] {
        sql.bind(Bind::Int(value));
    }
}

/// The column a comment order sorts by; none for the order of the IDs.
pub(crate) fn comment_column(order: CommentOrder) -> Option<&'static str> {
    Some(match order {
        CommentOrder::Date => "comment_date",
        CommentOrder::DateGmt => "comment_date_gmt",
        CommentOrder::Id => "comment_ID",
        CommentOrder::Post => "comment_post_ID",
        CommentOrder::Parent => "comment_parent",
        CommentOrder::Type => "comment_type",
        CommentOrder::Include => return None,
    })
}

/// The column a user order sorts by; none for the order of a list.
pub(crate) fn user_column(order: UserOrder) -> Option<&'static str> {
    Some(match order {
        UserOrder::Login => "user_login",
        UserOrder::Nicename => "user_nicename",
        UserOrder::Email => "user_email",
        UserOrder::Url => "user_url",
        UserOrder::Registered => "user_registered",
        UserOrder::DisplayName => "display_name",
        UserOrder::Id => "u.ID",
        UserOrder::Include | UserOrder::Nicenames => return None,
    })
}

/// A comment with the columns the REST API reads.
pub(crate) fn comment_row(row: &Record) -> Result<CommentRow, DbError> {
    comment(row).and_then(|comment| {
        let mut c = Columns::new(row);
        let approved = c.text("comment_approved");
        let agent = c.bytes("comment_agent");
        let note_status = c.bytes("note_status");
        c.finish(CommentRow {
            comment,
            approved,
            agent,
            note_status,
        })
    })
}

/// A limit and offset, when limited.
fn limit(sql: &mut Sql, limit: Option<u64>, offset: u64) {
    if let Some(limit) = limit {
        sql.push(" LIMIT ? OFFSET ?");
        sql.bind(Bind::Int(limit));
        sql.bind(Bind::Int(offset));
    }
}

/// The joins and the `WHERE` of a user query.
fn user_where(sql: &mut Sql, query: &UserQuery) {
    // A user is listed once for each row a clause of `meta_query` meets, as
    // `WP_User_Query` selects them, but `DISTINCT` with `relation` `OR`.
    let joined = query.meta.as_ref().filter(|meta| !meta.any);
    let clauses = joined.map(Group::first_order).unwrap_or_default();
    for (i, clause) in clauses.into_iter().enumerate() {
        sql.push(" INNER JOIN (SELECT mq.user_id AS holder");
        let rows = " FROM {prefix}usermeta mq WHERE mq.meta_key = ?";
        crate::meta_rows(sql, rows, clause);
        sql.push(") m");
        sql.number(i);
        sql.push(" ON m");
        sql.number(i);
        sql.push(".holder = u.ID");
    }
    sql.push(" WHERE 1=1");
    if let Some(types) = &query.published {
        sql.push(
            " AND u.ID IN (SELECT DISTINCT post_author FROM {prefix}posts \
             WHERE post_status = 'publish' AND post_type IN (",
        );
        list(
            sql,
            texts(types).chain(std::iter::once(Bind::Text(String::new()))),
        );
        sql.push(")");
    }
    let nicenames = query.nicenames.iter();
    let nicenames = nicenames.map(|name| Bind::Text(String::from_utf8_lossy(name).into_owned()));
    within(sql, "user_nicename", false, nicenames.collect());
    let logins = query.logins.iter();
    let logins = logins.map(|name| Bind::Text(String::from_utf8_lossy(name).into_owned()));
    within(sql, "user_login", false, logins.collect());
    if let Some(key) = &query.level_key {
        sql.push(
            " AND EXISTS (SELECT 1 FROM {prefix}usermeta l WHERE l.user_id = u.ID \
             AND l.meta_key = ? AND l.meta_value != '0')",
        );
        sql.bind(Bind::Text(key.clone()));
    }
    for (i, role) in query.roles.iter().enumerate() {
        sql.push(if i == 0 { " AND (" } else { " OR " });
        sql.push(
            "EXISTS (SELECT 1 FROM {prefix}usermeta r WHERE r.user_id = u.ID \
             AND r.meta_key = ? AND r.meta_value LIKE ?)",
        );
        sql.bind(Bind::Text(query.caps_key.clone()));
        sql.bind(Bind::Text(like(&format!("\"{role}\""))));
    }
    if !query.roles.is_empty() {
        sql.push(")");
    }
    let role = |role: &String| Bind::Text(like(&format!("\"{role}\"")));
    for name in &query.every_role {
        sql.push(
            " AND EXISTS (SELECT 1 FROM {prefix}usermeta r WHERE r.user_id = u.ID \
             AND r.meta_key = ? AND r.meta_value LIKE ?)",
        );
        sql.bind(Bind::Text(query.caps_key.clone()));
        sql.bind(role(name));
    }
    if !query.excluded_roles.is_empty() {
        sql.push(
            " AND EXISTS (SELECT 1 FROM {prefix}usermeta r WHERE r.user_id = u.ID \
             AND r.meta_key = ?",
        );
        sql.bind(Bind::Text(query.caps_key.clone()));
        for name in &query.excluded_roles {
            sql.push(" AND r.meta_value NOT LIKE ?");
            sql.bind(role(name));
        }
        sql.push(")");
    }
    for (i, stored) in query.only.iter().enumerate() {
        sql.push(if i == 0 { " AND (" } else { " OR " });
        sql.push(
            "EXISTS (SELECT 1 FROM {prefix}usermeta r WHERE r.user_id = u.ID \
             AND r.meta_key = ? AND r.meta_value = ?)",
        );
        sql.bind(Bind::Text(query.caps_key.clone()));
        sql.bind(Bind::Text(stored.clone()));
    }
    if !query.only.is_empty() {
        sql.push(")");
    }
    if let Some(meta) = query.meta.as_ref().filter(|meta| meta.any) {
        let rows = " FROM {prefix}usermeta mq WHERE mq.user_id = u.ID AND mq.meta_key = ?";
        sql.push(" AND ");
        crate::grouped(sql, meta, &|sql, clause| {
            crate::meta_test(sql, rows, clause);
        });
    }
    if let Some((columns, text)) = &query.search {
        let columns = columns
            .iter()
            .filter_map(|name| USER_SEARCH_COLUMNS.iter().find(|column| *column == name));
        for (i, column) in columns.enumerate() {
            sql.push(if i == 0 { " AND (" } else { " OR " });
            sql.push(column);
            if *column == "ID" {
                sql.push(" = ?");
                sql.bind(Bind::Text(text.clone()));
            } else {
                sql.push(" LIKE ?");
                let wild = |anchored| if anchored { "" } else { "%" };
                let (start, end) = (wild(query.anchored.0), wild(query.anchored.1));
                sql.bind(Bind::Text(format!("{start}{}{end}", esc_like(text))));
            }
        }
        sql.push(")");
    }
    within(sql, "u.ID", false, ints(&query.include).collect());
    within(sql, "u.ID", true, ints(&query.exclude).collect());
}

/// The `ORDER BY` of a user query.
fn user_order(sql: &mut Sql, query: &UserQuery) {
    let (order, descending) = query.order;
    sql.push(" ORDER BY ");
    match (user_column(order), order) {
        (Some(column), _) => sql.push(column),
        (None, UserOrder::Include) => {
            let ids = ints(&query.include).chain(std::iter::once(Bind::Int(0)));
            Engine::list_order(sql, "u.ID", ids);
        }
        (None, _) => {
            // PHP writes `FIELD( user_nicename, '' )` for no names.
            let names = query.nicenames.iter();
            let names = names.map(|name| String::from_utf8_lossy(name).into_owned());
            let mut names: Vec<String> = names.collect();
            if names.is_empty() {
                names.push(String::new());
            }
            Engine::list_order(sql, "user_nicename", names.into_iter().map(Bind::Text));
        }
    }
    sql.push(if descending { " DESC" } else { " ASC" });
}

/// The statements [`Db::listed_users`] answers from: the users, then with
/// `counted` how many there are.
fn users_sql(query: &UserQuery, counted: bool) -> Vec<Sql> {
    let mut sql =
        Sql::new("SELECT ID, display_name, user_nicename, user_login, user_email, user_url, ");
    Engine::date_text(&mut sql, "user_registered");
    sql.push(
        " AS registered, COALESCE((SELECT meta_value FROM {prefix}usermeta WHERE user_id = u.ID \
         AND meta_key = ? ORDER BY umeta_id LIMIT 1), '') AS capabilities FROM {prefix}users u",
    );
    sql.bind(Bind::Text(query.caps_key.clone()));
    user_where(&mut sql, query);
    user_order(&mut sql, query);
    sql.push(", u.ID ASC");
    limit(&mut sql, query.limit, query.offset);
    let mut selections = vec![sql];
    if counted {
        let mut sql = Sql::new("SELECT COUNT(*) AS found FROM {prefix}users u");
        user_where(&mut sql, query);
        selections.push(sql);
    }
    selections
}

/// The answers of [`users_sql`].
fn users_of(answers: Vec<Vec<Record>>) -> Result<(Vec<ListedUser>, u64), DbError> {
    let mut answers = answers.into_iter();
    let rows = answers.next().unwrap_or_default();
    let users: Result<_, DbError> = rows.iter().map(listed_user).collect();
    let found = answers
        .flatten()
        .map(|row| crate::integer::<u64>(&row, "found"));
    let found = found.sum::<Result<u64, _>>().map_err(db_error);
    users.and_then(|users| found.map(|found| (users, found)))
}

impl Write<'_> {
    /// [`Db::listed_users`] with the action's own writes; past `time` the
    /// action goes on.
    pub async fn listed_users(
        &mut self,
        query: &UserQuery,
        counted: bool,
        time: Duration,
    ) -> Result<(Vec<ListedUser>, u64), DbError> {
        let mut allowance = Allowance { time, until: None };
        let mut answers = Vec::new();
        for sql in users_sql(query, counted) {
            answers.push(self.timed_selection(sql, &mut allowance).await?);
        }
        users_of(answers)
    }
}

/// A row of [`Db::listed_users`].
fn listed_user(row: &Record) -> Result<ListedUser, DbError> {
    let mut c = Columns::new(row);
    let user = ListedUser {
        id: c.integer("ID"),
        display_name: c.bytes("display_name"),
        nicename: c.bytes("user_nicename"),
        login: c.bytes("user_login"),
        email: c.bytes("user_email"),
        url: c.bytes("user_url"),
        registered: c.text("registered"),
        capabilities: c.bytes("capabilities"),
    };
    c.finish(user)
}

impl Db {
    /// The comments `query` selects, in its order.
    pub async fn comment_query(&self, query: &CommentQuery) -> Result<Vec<CommentRow>, DbError> {
        let mut sql = select_comments(
            ", comment_approved, comment_agent, COALESCE((SELECT meta_value FROM {prefix}commentmeta m \
             WHERE m.comment_id = {prefix}comments.comment_ID AND m.meta_key = '_wp_note_status' \
             ORDER BY m.meta_id LIMIT 1), '') AS note_status FROM {prefix}comments",
        );
        comment_where(&mut sql, query);
        self.limit_comments(&mut sql);
        for (i, (order, descending)) in query.order.iter().enumerate() {
            sql.push(if i == 0 { " ORDER BY " } else { ", " });
            if let Some(column) = comment_column(*order) {
                sql.push(column);
            } else {
                let ids = ints(&query.include).chain(std::iter::once(Bind::Int(0)));
                Engine::list_order(&mut sql, "comment_ID", ids);
            }
            sql.push(if *descending { " DESC" } else { " ASC" });
        }
        limit(&mut sql, query.limit, query.offset);
        let rows = self.all(sql).await?;
        rows.iter().map(comment_row).collect()
    }

    /// How many comments `query` selects, without its limit.
    pub async fn count_comment_query(&self, query: &CommentQuery) -> Result<u64, DbError> {
        let mut sql = Sql::new("SELECT COUNT(*) AS found FROM {prefix}comments");
        comment_where(&mut sql, query);
        self.limit_comments(&mut sql);
        self.count(sql).await
    }

    /// The users `query` selects, in its order.
    pub async fn user_query(&self, query: &UserQuery) -> Result<Vec<User>, DbError> {
        let mut sql = Sql::new(concat!(user_columns!(), " FROM {prefix}users u"));
        user_where(&mut sql, query);
        user_order(&mut sql, query);
        limit(&mut sql, query.limit, query.offset);
        let rows = self.all(sql).await?;
        rows.iter().map(user).collect()
    }

    /// The users `query` selects, in its order and by ID where that leaves
    /// them equal, and with `counted` how many it selects without its limit:
    /// `WP_User_Query` for who may list users, in `time` at most, past which
    /// the server stops the statement.
    pub async fn listed_users(
        &self,
        query: &UserQuery,
        counted: bool,
        time: Duration,
    ) -> Result<(Vec<ListedUser>, u64), DbError> {
        let answers = self.timed(users_sql(query, counted), time).await?;
        users_of(answers)
    }

    /// How many users `query` selects, without its limit.
    pub async fn count_user_query(&self, query: &UserQuery) -> Result<u64, DbError> {
        let mut sql = Sql::new("SELECT COUNT(*) AS found FROM {prefix}users u");
        user_where(&mut sql, query);
        self.count(sql).await
    }

    /// The user's `user_registered`, empty for no such user.
    pub async fn user_registered(&self, id: u64) -> Result<String, DbError> {
        let mut sql = Sql::new("SELECT ");
        Engine::date_text(&mut sql, "user_registered");
        sql.push(" AS registered FROM {prefix}users WHERE ID = ?");
        sql.bind(Bind::Int(id));
        let row = self.optional(sql).await?;
        row.map_or(Ok(String::new()), |row| {
            let mut c = Columns::new(&row);
            let registered = c.text("registered");
            c.finish(registered)
        })
    }

    /// How many posts `author` has of any of `types`, published, or private
    /// too where a type's flag is set: `count_user_posts()`.
    pub async fn count_user_posts(
        &self,
        author: u64,
        types: &[(String, bool)],
    ) -> Result<u64, DbError> {
        let mut sql = Sql::new(
            "SELECT COUNT(*) AS found FROM {prefix}posts WHERE post_author = ? AND (1 = 0",
        );
        sql.bind(Bind::Int(author));
        for (post_type, private) in types {
            sql.push(" OR (post_type = ? AND (post_status = 'publish' OR (? = 1 AND post_status = 'private')))");
            sql.bind(Bind::Text(post_type.clone()));
            sql.bind(Bind::Int(u64::from(*private)));
        }
        sql.push(")");
        self.count(sql).await
    }

    /// Whether `author` has posts of any of `types`, published, or private
    /// too where a type's flag is set: `count_user_posts() > 0`.
    pub async fn has_posts(&self, author: u64, types: &[(String, bool)]) -> Result<bool, DbError> {
        self.count_user_posts(author, types)
            .await
            .map(|found| found > 0)
    }

    /// The `found` of a `COUNT(*)`.
    async fn count(&self, sql: Sql) -> Result<u64, DbError> {
        let row = self.one(sql).await?;
        crate::integer(&row, "found").map_err(db_error)
    }
}
