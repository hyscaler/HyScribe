// SPDX-License-Identifier: AGPL-3.0-or-later

//! WordPress rows as plain data: what `hyscribe-db` reads and
//! `hyscribe-render` renders (ADR 0009), and the hook points every
//! subsystem shares.

pub mod block_templates;
pub mod form_errors;
pub mod hooks;
pub mod image_sizes;
pub mod image_steps;
pub mod post_lock;

#[cfg(test)]
mod tests;

/// A row of `{prefix}posts`, with the columns rendering needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Post {
    /// `ID`.
    pub id: u64,
    /// `post_author`.
    pub author: u64,
    /// `post_date`, as stored.
    pub date: String,
    /// `post_date_gmt`, as stored.
    pub date_gmt: String,
    /// `post_content`.
    pub content: Vec<u8>,
    /// `post_title`.
    pub title: Vec<u8>,
    /// `post_excerpt`.
    pub excerpt: Vec<u8>,
    /// `post_status`.
    pub status: String,
    /// `post_password`.
    pub password: Vec<u8>,
    /// `post_name`.
    pub name: Vec<u8>,
    /// `post_modified`, as stored.
    pub modified: String,
    /// `post_modified_gmt`, as stored.
    pub modified_gmt: String,
    /// `post_parent`.
    pub parent: u64,
    /// `guid`.
    pub guid: Vec<u8>,
    /// `menu_order`.
    pub menu_order: i64,
    /// `post_type`.
    pub post_type: String,
    /// `post_mime_type`.
    pub mime_type: String,
    /// `comment_count`.
    pub comment_count: i64,
    /// `comment_status`: `open` or `closed`.
    pub comment_status: String,
    /// `ping_status`: `open` or `closed`.
    pub ping_status: String,
}

/// A term of a taxonomy, as `get_the_terms()` returns it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Term {
    /// `term_id`.
    pub id: u64,
    /// `name`.
    pub name: Vec<u8>,
    /// `slug`.
    pub slug: Vec<u8>,
    /// `description`, of the term in its taxonomy.
    pub description: Vec<u8>,
    /// `parent`: the term above it in its taxonomy, 0 for none.
    pub parent: u64,
    /// `count`: its published posts.
    pub count: u64,
}

/// What a login checks of a user: `ID`, `user_login`, `user_pass` and
/// `user_activation_key`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Credentials {
    /// `ID`.
    pub id: u64,
    /// `user_login`.
    pub login: Vec<u8>,
    /// `user_pass`, the password hash.
    pub pass: Vec<u8>,
    /// `user_activation_key`.
    pub activation_key: Vec<u8>,
}

/// The column `get_user_by()` looks a user up by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserField {
    /// `user_login`.
    Login,
    /// `user_email`.
    Email,
}

/// A row of `{prefix}users`, with the columns rendering needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct User {
    /// `ID`.
    pub id: u64,
    /// `display_name`.
    pub display_name: Vec<u8>,
    /// `user_nicename`.
    pub nicename: Vec<u8>,
    /// `user_login`.
    pub login: Vec<u8>,
    /// `user_email`, read only to hash for the avatar.
    pub email: Vec<u8>,
    /// `user_url`.
    pub url: Vec<u8>,
    /// The `first_name` user meta, or empty.
    pub first_name: Vec<u8>,
    /// The `last_name` user meta, or empty.
    pub last_name: Vec<u8>,
    /// The `description` user meta, the biography, or empty.
    pub description: Vec<u8>,
}

/// The columns `WP_User_Query::parse_orderby()` sorts by, `post_count`
/// being each user's posts.
pub const USER_ORDERBY: [&str; 8] = [
    "user_login",
    "user_nicename",
    "user_email",
    "user_url",
    "user_registered",
    "display_name",
    "ID",
    "post_count",
];

/// The columns `WP_User_Query` searches.
pub const USER_SEARCH_COLUMNS: [&str; 6] = [
    "ID",
    "user_login",
    "user_email",
    "user_url",
    "user_nicename",
    "display_name",
];

/// The columns `WP_Comment_Query::parse_orderby()` sorts by.
pub const COMMENT_ORDERBY: [&str; 15] = [
    "comment_agent",
    "comment_approved",
    "comment_author",
    "comment_author_email",
    "comment_author_IP",
    "comment_author_url",
    "comment_content",
    "comment_date",
    "comment_date_gmt",
    "comment_ID",
    "comment_karma",
    "comment_parent",
    "comment_post_ID",
    "comment_type",
    "user_id",
];

/// A row of `{prefix}comments`, with the columns rendering needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comment {
    /// `comment_ID`.
    pub id: u64,
    /// `comment_post_ID`.
    pub post_id: u64,
    /// `comment_author`.
    pub author: Vec<u8>,
    /// `comment_author_email`.
    pub author_email: Vec<u8>,
    /// `comment_author_url`.
    pub author_url: Vec<u8>,
    /// `comment_author_IP`.
    pub author_ip: Vec<u8>,
    /// `comment_date`, local time.
    pub date: String,
    /// `comment_date_gmt`.
    pub date_gmt: String,
    /// `comment_content`.
    pub content: Vec<u8>,
    /// `comment_type`: empty or `comment` for a comment, or `pingback`,
    /// `trackback` and the like.
    pub comment_type: Vec<u8>,
    /// `comment_parent`.
    pub parent: u64,
    /// `user_id`.
    pub user_id: u64,
}

/// What a list of posts is filtered by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostQuery {
    /// Post types to include, such as `post`, or `post` and `page` for a
    /// search; none means any.
    pub post_types: Vec<String>,
    /// The statuses to include; none means `publish`.
    pub statuses: Vec<StatusFilter>,
    /// Search terms; every term must appear in the title, excerpt or content.
    pub search: Vec<String>,
    /// `exact`: a term must be a whole title, excerpt or content.
    pub exact: bool,
    /// `s` as searched, which the relevance order matches as a phrase.
    pub sentence: String,
    /// `search_terms_count`: the words of `s` before any were dropped.
    pub search_count: usize,
    /// `wp_allow_query_attachment_by_filename`: a search term may match the
    /// `_wp_attached_file` meta too.
    pub filenames: bool,
    /// `is_user_logged_in()`: a search finds password protected posts too.
    pub logged_in: bool,
    /// With `logged_in`, the password protected posts a search finds: the
    /// user's own and those of the types whose others' posts they may edit.
    /// None finds them all, as `WP_Query` does, which hs-admin's lists keep.
    pub protected: Option<ProtectedPosts>,
    /// `wp_post_mime_type_where()`: `post_mime_type` is one of these, each
    /// a `LIKE` pattern when it holds a `%`; none means any.
    pub mime_types: Vec<String>,
    /// `YEAR(post_date)`.
    pub year: Option<u64>,
    /// `MONTH(post_date)`.
    pub month: Option<u64>,
    /// `DAYOFMONTH(post_date)`.
    pub day: Option<u64>,
    /// Conditions on the time and week of `post_date`.
    pub time: Vec<TimeCondition>,
    /// `post__in`: only these posts, when set.
    pub include: Option<Vec<u64>>,
    /// `post__not_in`.
    pub exclude: Vec<u64>,
    /// `author__in`: posts by any of these users; none means any author.
    pub authors: Vec<u64>,
    /// `author__not_in`: posts by none of these users.
    pub excluded_authors: Vec<u64>,
    /// `post_parent__in`: children of any of these posts; none means any
    /// parent.
    pub parents: Vec<u64>,
    /// `post_parent__not_in`.
    pub excluded_parents: Vec<u64>,
    /// `post_name__in`: posts with any of these slugs; none means any.
    pub names: Vec<String>,
    /// `menu_order`, when set.
    pub menu_order: Option<i64>,
    /// `search_columns`: the columns a search term must appear in one of;
    /// none means the title, excerpt and content.
    pub search_columns: Vec<String>,
    /// `tax_query` clauses, all of which a post must meet.
    pub terms: Vec<TermFilter>,
    /// `tax_query` clauses by `term_taxonomy_id`, which `WP_Tax_Query`
    /// reads in any taxonomy: posts with one of the IDs, or none of them
    /// when the flag is set.
    pub term_taxonomy_ids: Vec<(Vec<u64>, bool)>,
    /// The post format filter, when set.
    pub formats: Option<FormatFilter>,
    /// The sort, each column ascending when its flag is set; none means
    /// newest first.
    pub order: Vec<(OrderBy, bool)>,
    /// Sticky posts to put first, as `WP_Query` does on the first page of a
    /// home list: those the query found, in its order, then the others not
    /// excluded, newest first.
    pub sticky: Vec<u64>,
    /// How many posts.
    pub limit: u32,
    /// How many to skip.
    pub offset: u32,
    /// `post_status` `any`, or only statuses no post type registers: every
    /// status but these, in place of `statuses`.
    pub statuses_out: Option<Vec<String>>,
    /// `title`: the whole `post_title`.
    pub title: Option<String>,
    /// `meta_query`, when it has clauses.
    pub meta: Option<MetaQuery>,
    /// `has_password`: only posts with a password, or only those without.
    pub has_password: Option<bool>,
    /// A `tax_query` of an extension, its terms resolved.
    pub tax: Option<Group<TermTest>>,
    /// A `date_query` of an extension.
    pub dates: Option<Group<DateTest>>,
}

/// The password protected posts a logged in user's search finds, a
/// deliberate difference from `WP_Query`, which finds every one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProtectedPosts {
    /// The user, whose own protected posts are found.
    pub author: u64,
    /// The post types whose protected posts are all found: those whose
    /// others' posts the user may edit.
    pub types: Vec<String>,
}

/// Clauses all of which a post meets, or with `any` one of them, nested as
/// `WP_Tax_Query` and `WP_Date_Query` nest them. It holds at least one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group<T> {
    /// `relation` `OR`.
    pub any: bool,
    /// The clauses in order.
    pub clauses: Vec<Clause<T>>,
}

impl<T> Group<T> {
    /// The first order clauses at any depth, in order.
    pub fn first_order(&self) -> Vec<&T> {
        let clauses = self.clauses.iter();
        clauses
            .flat_map(|clause| match clause {
                Clause::One(one) => vec![one],
                Clause::Group(group) => group.first_order(),
            })
            .collect()
    }
}

/// A clause of a [`Group`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clause<T> {
    /// A first order clause.
    One(T),
    /// A nested query.
    Group(Group<T>),
}

/// A first order clause of `WP_Tax_Query` by `term_taxonomy_id`s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermTest {
    /// `IN`: a post with one of the terms; none has one of no terms.
    In(Vec<u64>),
    /// `NOT IN`: a post with none of the terms.
    NotIn(Vec<u64>),
    /// `AND`: a post with all of the terms.
    All(Vec<u64>),
    /// `EXISTS` or, when false, `NOT EXISTS`: a post with a term of the
    /// taxonomy.
    Exists(String, bool),
}

/// A condition of `WP_Date_Query` on a date of a post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DateTest {
    /// The column compared.
    pub column: DateColumn,
    /// What it must meet.
    pub check: DateCheck,
}

/// The dates of a post `WP_Date_Query` compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateColumn {
    /// `post_date`.
    Date,
    /// `post_date_gmt`.
    DateGmt,
    /// `post_modified`.
    Modified,
    /// `post_modified_gmt`.
    ModifiedGmt,
}

/// What `WP_Date_Query` compares of a date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DateCheck {
    /// `before` or `after`: the whole date, `YYYY-MM-DD hh:mm:ss`.
    Moment(Comparison, String),
    /// A part of it, a number.
    Part(DateUnit, DateCompare),
    /// `DATE_FORMAT( column, format )` with `time`, compared as numbers.
    Formatted {
        /// Such as `%H.%i`.
        format: String,
        /// How they are compared.
        compare: Comparison,
        /// Such as `8.080000`.
        time: String,
    },
}

/// The part of a date a clause names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateUnit {
    /// `year`.
    Year,
    /// `month`.
    Month,
    /// `week`, with `(int) get_option( 'start_of_week' )`.
    Week(i64),
    /// `dayofyear`.
    DayOfYear,
    /// `day`.
    Day,
    /// `dayofweek`, 1 for Sunday.
    DayOfWeek,
    /// `dayofweek_iso`, 1 for Monday.
    DayOfWeekIso,
    /// `hour`.
    Hour,
    /// `minute`.
    Minute,
    /// `second`.
    Second,
}

/// `compare` with its numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DateCompare {
    /// One number.
    One(Comparison, u64),
    /// `IN` or, when false, `NOT IN`.
    In(Vec<u64>, bool),
    /// `BETWEEN` or, when false, `NOT BETWEEN`.
    Between(u64, u64, bool),
}

/// The comparisons of one number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comparison {
    /// `=`.
    Equal,
    /// `!=`.
    NotEqual,
    /// `>`.
    More,
    /// `>=`.
    AtLeast,
    /// `<`.
    Less,
    /// `<=`.
    AtMost,
}

/// A `WP_Meta_Query` on post meta.
pub type MetaQuery = Group<MetaClause>;

/// A meta query clause: what a post's rows of the key `key` must meet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaClause {
    /// `key`.
    pub key: String,
    /// `compare` and `value`.
    pub test: MetaTest,
    /// `type`: what a value is read as to compare and to sort.
    pub cast: MetaCast,
}

/// The test of a [`MetaClause`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetaTest {
    /// A row of the key, whatever its value.
    Exists,
    /// `NOT EXISTS`: no row of the key.
    Missing,
    /// A row whose value compares.
    Is(MetaCompare, String),
    /// `IN` the values, at least one, or with `false` `NOT IN`.
    In(bool, Vec<String>),
    /// `BETWEEN` the two values, or with `false` `NOT BETWEEN`.
    Between(bool, [String; 2]),
}

/// A meta query clause's `compare` to one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetaCompare {
    /// `=`.
    Equal,
    /// `!=`.
    NotEqual,
    /// `>`.
    More,
    /// `>=`.
    AtLeast,
    /// `<`.
    Less,
    /// `<=`.
    AtMost,
    /// `LIKE`, the value inside `%`.
    Like,
    /// `NOT LIKE`.
    NotLike,
    /// `REGEXP` or `RLIKE`.
    Regexp,
    /// `NOT REGEXP`.
    NotRegexp,
}

/// `WP_Meta_Query::get_cast_for_type()`, as far as served.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MetaCast {
    /// `CHAR`: the text as stored.
    #[default]
    Char,
    /// `SIGNED`, and `NUMERIC`.
    Signed,
    /// `UNSIGNED`.
    Unsigned,
    /// `DATE`.
    Date,
    /// `DATETIME`.
    DateTime,
    /// `TIME`.
    Time,
    /// `DECIMAL(m,d)`, `DECIMAL` being `(10,0)`.
    Decimal(u8, u8),
}

/// A status a query selects, and the only author whose posts of it it
/// selects when given, as `WP_Query` limits private posts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusFilter {
    /// `post_status`.
    pub status: String,
    /// `post_author`, when only theirs.
    pub author: Option<u64>,
    /// `post_type`, when only of that type.
    pub post_type: Option<String>,
}

/// `wp_get_current_user()` as the front end's post queries see it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Viewer {
    /// The user's ID, 0 for a visitor.
    pub user: u64,
    /// `current_user_can( 'read' )`, which a user without a role cannot.
    pub read: bool,
    /// The post types whose `read_private_posts` capability the user has.
    pub read_private: Vec<String>,
    /// The post types whose `edit_others_posts` capability the user has.
    pub edit_others: Vec<String>,
    /// `is_admin_bar_showing()` on the page.
    pub toolbar: bool,
}

impl Viewer {
    /// The password protected posts the user's search finds; none for a
    /// visitor, whose search finds none.
    pub fn protected(&self) -> Option<ProtectedPosts> {
        (self.user != 0).then(|| ProtectedPosts {
            author: self.user,
            types: self.edit_others.clone(),
        })
    }

    /// `WP_Query`'s status clause of a list of `post_types` that names no
    /// status: for a logged in user, each type's published posts and the
    /// private ones they may read, all or their own; none, which is the
    /// published posts, for a visitor or no type.
    pub fn statuses(&self, post_types: &[String]) -> Vec<StatusFilter> {
        if self.user == 0 {
            return Vec::new();
        }
        let mut filters = Vec::new();
        for post_type in post_types {
            let readable = self.read_private.contains(post_type);
            for (status, author) in [
                ("publish", None),
                ("private", (!readable).then_some(self.user)),
            ] {
                filters.push(StatusFilter {
                    status: status.into(),
                    author,
                    post_type: Some(post_type.clone()),
                });
            }
        }
        filters
    }
}

/// A term of an object, as `wp_get_object_terms()` reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermOfObject {
    /// `tt.taxonomy`.
    pub taxonomy: String,
    /// `tt.term_taxonomy_id`.
    pub taxonomy_id: u64,
    /// `tr.object_id`.
    pub object: u64,
    /// The term itself.
    pub term: Term,
}

/// The SQL part of a `WP_Term_Query` for one taxonomy: what its `WHERE`,
/// `ORDER BY` and `LIMIT` clauses say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermQuery {
    /// `tt.taxonomy`.
    pub taxonomy: String,
    /// More taxonomies a term may be in: `tt.taxonomy IN (taxonomy, ...)`.
    pub taxonomies: Vec<String>,
    /// `include`: `t.term_id IN (...)` when not empty.
    pub include: Vec<u64>,
    /// `tt.parent = n`.
    pub parent: Option<u64>,
    /// `tt.count > 0`.
    pub nonempty: bool,
    /// The order and whether it descends; none for `orderby=none`.
    pub order: Option<(TermOrder, bool)>,
    /// `LIMIT n`.
    pub limit: Option<u64>,
    /// `OFFSET n` of a limited query.
    pub offset: u64,
    /// `search`: the terms whose name or slug contains it.
    pub search: Option<String>,
    /// `name__like`: the terms whose name contains it.
    pub name_like: Option<String>,
    /// `exclude`: `t.term_id NOT IN (...)` when not empty.
    pub exclude: Vec<u64>,
    /// `slug`: `t.slug IN (...)` when not empty.
    pub slugs: Vec<Vec<u8>>,
    /// `name`: `t.name IN (...)` when not empty, compared as the column
    /// collates.
    pub names: Vec<Vec<u8>>,
    /// `term_taxonomy_id`: `tt.term_taxonomy_id IN (...)` when not empty.
    pub taxonomy_ids: Vec<u64>,
    /// `object_ids`: the terms of these objects, when not empty.
    pub objects: Vec<u64>,
}

/// What `WP_Term_Query::parse_orderby()` orders terms by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermOrder {
    /// `t.term_id`.
    TermId,
    /// `t.name`.
    Name,
    /// `t.slug`.
    Slug,
    /// `t.term_group`.
    TermGroup,
    /// `tt.count`.
    Count,
    /// `tt.parent`.
    Parent,
    /// `tt.taxonomy`.
    Taxonomy,
    /// `tt.term_taxonomy_id`.
    TermTaxonomyId,
    /// `tt.description`.
    Description,
    /// `FIELD( t.term_id, include )`.
    Include,
    /// `FIELD( t.slug, slugs )`.
    Slugs,
}

/// A `tax_query` clause on term IDs, without children.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermFilter {
    /// The taxonomy, such as `category`.
    pub taxonomy: String,
    /// `term_id`s; IDs not in the taxonomy are ignored.
    pub terms: Vec<u64>,
    /// `NOT IN`: posts with none of the terms, where `IN` wants one.
    pub exclude: bool,
}

/// A condition on `post_date` as `WP_Query` and `WP_Date_Query` write it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimeCondition {
    /// `HOUR(post_date) = n`.
    Hour(u64),
    /// `MINUTE(post_date) = n`.
    Minute(u64),
    /// `SECOND(post_date) = n`.
    Second(u64),
    /// `DATE_FORMAT(post_date, format) = time`, compared as numbers, which
    /// `build_time_query()` writes for a minute with an hour or a second.
    Formatted {
        /// Such as `%H.%i`.
        format: String,
        /// Such as `8.080000`.
        time: String,
    },
    /// `_wp_mysql_week( post_date ) = week`, its mode from `start_of_week`.
    Week {
        /// The week number.
        week: u64,
        /// `(int) get_option( 'start_of_week' )`.
        start_of_week: i64,
    },
}

/// Posts with any of these post formats.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatFilter {
    /// `standard`: posts without a format.
    pub standard: bool,
    /// Format term slugs, such as `post-format-aside`.
    pub slugs: Vec<String>,
}

/// A column `WP_Query` sorts by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderBy {
    /// `post_date`.
    Date,
    /// `post_title`.
    Title,
    /// `post_modified`.
    Modified,
    /// `post_name`.
    Name,
    /// `post_author`.
    Author,
    /// `post_parent`.
    Parent,
    /// `post_type`.
    Type,
    /// `ID`.
    Id,
    /// `menu_order`.
    MenuOrder,
    /// `comment_count`.
    CommentCount,
    /// A search's relevance: titles containing the whole search first.
    Relevance,
    /// `RAND()`.
    Random,
    /// `RAND(seed)`, an order the seed repeats.
    Seeded(u64),
    /// `post__in`: the order of the query's `include`.
    Included,
    /// `post_parent__in`: the order of the query's `parents`.
    Parents,
    /// `post_name__in`: the order of the query's `names`.
    Names,
    /// `meta_value`, a meta key or a named clause: the value the meta
    /// query's clause of this place takes, counted in depth.
    Meta(usize),
    /// `meta_value_num`: that value as a number.
    MetaNumber(usize),
}

/// A period `wp_get_archives()` groups published posts by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Period {
    /// `yearly`.
    Year,
    /// `monthly`.
    Month,
    /// `daily`.
    Day,
    /// `weekly`, with weeks from the `start_of_week` day.
    Week(i64),
}

/// A period with published posts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DateCount {
    /// `YEAR(post_date)`.
    pub year: u64,
    /// `MONTH(post_date)`, 0 for a year.
    pub month: u64,
    /// `DAYOFMONTH(post_date)`, 0 for a year or month.
    pub day: u64,
    /// The week of the year, as `_wp_mysql_week()` numbers it; 0 but for
    /// a week, whose month and day are those of its latest post.
    pub week: u64,
    /// How many posts.
    pub posts: u64,
}

/// What `get_calendar()` reads of a month: the months with posts before
/// and after it, as `(year, month)`, and its days with posts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarMonth {
    /// The month of the latest post before the month.
    pub previous: Option<(u64, u64)>,
    /// The month of the earliest post after the month.
    pub next: Option<(u64, u64)>,
    /// The days of the month with posts.
    pub days: Vec<u64>,
}

/// A comment with the columns only the REST API reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommentRow {
    /// The comment.
    pub comment: Comment,
    /// `comment_approved`.
    pub approved: String,
    /// `comment_agent`.
    pub agent: Vec<u8>,
    /// The first `_wp_note_status` comment meta, empty for none.
    pub note_status: Vec<u8>,
}

/// Who reads a [`CommentQuery`] without moderating comments: an approved
/// comment on a published post without a password, or the user's own
/// post, their own comments, and the comments on their own posts when
/// they may edit those.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommentReader {
    /// The user, 0 for a visitor.
    pub user: u64,
    /// Whether they may edit their own posts (`edit_posts`).
    pub edits_own: bool,
}

/// The SQL of a `WP_Comment_Query`: what its `WHERE`, `ORDER BY` and
/// `LIMIT` clauses say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommentQuery {
    /// `comment_approved IN (...)`; none for any.
    pub approved: Option<Vec<String>>,
    /// `comment_type IN (...)` when not empty.
    pub types: Vec<String>,
    /// `comment_type NOT IN (...)` when not empty.
    pub excluded_types: Vec<String>,
    /// `comment__in`, when not empty.
    pub include: Vec<u64>,
    /// `get_comment()` of `include`, no query of comments: the types the
    /// extensions keep private are found too.
    pub by_id: bool,
    /// `comment__not_in`.
    pub exclude: Vec<u64>,
    /// `parent__in`, when not empty.
    pub parents: Vec<u64>,
    /// `parent__not_in`.
    pub excluded_parents: Vec<u64>,
    /// `post__in`, when not empty.
    pub posts: Vec<u64>,
    /// `post__not_in`.
    pub excluded_posts: Vec<u64>,
    /// `author__in`: `user_id IN (...)` when not empty.
    pub authors: Vec<u64>,
    /// `author__not_in`.
    pub excluded_authors: Vec<u64>,
    /// `comment_author_email = %s`.
    pub author_email: Option<Vec<u8>>,
    /// The comments with this in their author, email, URL, IP or content.
    pub search: Option<String>,
    /// A user who does not moderate comments: `search` looks in no
    /// author's email or address, and only the comments they may read are
    /// found and counted.
    pub reader: Option<CommentReader>,
    /// `comment_date > %s`, local time.
    pub after: Option<String>,
    /// `comment_date < %s`, local time.
    pub before: Option<String>,
    /// The order, each column descending when its flag is set.
    pub order: Vec<(CommentOrder, bool)>,
    /// `LIMIT n`.
    pub limit: Option<u64>,
    /// `OFFSET n` of a limited query.
    pub offset: u64,
}

/// What a `WP_Comment_Query` orders comments by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentOrder {
    /// `comment_date`.
    Date,
    /// `comment_date_gmt`.
    DateGmt,
    /// `comment_ID`.
    Id,
    /// `comment_post_ID`.
    Post,
    /// `comment_parent`.
    Parent,
    /// `comment_type`.
    Type,
    /// `FIELD( comment_ID, include )`.
    Include,
}

/// The SQL of a `WP_User_Query`: what its `WHERE`, `ORDER BY` and `LIMIT`
/// clauses say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserQuery {
    /// The `{prefix}capabilities` meta key.
    pub caps_key: String,
    /// `role__in`: users whose capabilities meta names any of these.
    pub roles: Vec<String>,
    /// `role`: users whose capabilities meta names each of these.
    pub every_role: Vec<String>,
    /// `role__not_in`: users whose capabilities meta names none of these; a
    /// user without that meta is not among them, as in PHP.
    pub excluded_roles: Vec<String>,
    /// Users whose capabilities meta is exactly one of these, when not
    /// empty: one role and nothing else, as WordPress stores it.
    pub only: Vec<String>,
    /// `meta_query` of first order clauses, on user meta.
    pub meta: Option<MetaQuery>,
    /// `who=authors`: users whose `{prefix}user_level` is not `0`.
    pub level_key: Option<String>,
    /// `has_published_posts`: authors of published posts of these types.
    pub published: Option<Vec<String>>,
    /// `nicename__in`, when not empty.
    pub nicenames: Vec<Vec<u8>>,
    /// `login__in`, when not empty.
    pub logins: Vec<Vec<u8>>,
    /// `get_search_sql()` of the REST API's `*text*`: the columns of
    /// `USER_SEARCH_COLUMNS`, `ID` equal to the text and the others
    /// containing it.
    pub search: Option<(Vec<String>, String)>,
    /// Whether what `search` finds starts and ends with its text: a search
    /// without a `*` at that end.
    pub anchored: (bool, bool),
    /// `include`, when not empty.
    pub include: Vec<u64>,
    /// `exclude`, without an `include`.
    pub exclude: Vec<u64>,
    /// The order, descending when its flag is set.
    pub order: (UserOrder, bool),
    /// `LIMIT n`.
    pub limit: Option<u64>,
    /// `OFFSET n` of a limited query.
    pub offset: u64,
}

/// A user as a list for who may list users reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListedUser {
    /// `ID`.
    pub id: u64,
    /// `display_name`.
    pub display_name: Vec<u8>,
    /// `user_nicename`.
    pub nicename: Vec<u8>,
    /// `user_login`.
    pub login: Vec<u8>,
    /// `user_email`.
    pub email: Vec<u8>,
    /// `user_url`.
    pub url: Vec<u8>,
    /// `user_registered`.
    pub registered: String,
    /// The `{prefix}capabilities` meta, which names the roles, or empty.
    pub capabilities: Vec<u8>,
}

/// What a `WP_User_Query` orders users by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UserOrder {
    /// `user_login`.
    #[default]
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
    /// `ID`.
    Id,
    /// `FIELD( ID, include )`.
    Include,
    /// `FIELD( user_nicename, nicenames )`.
    Nicenames,
}
