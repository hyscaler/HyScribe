// SPDX-License-Identifier: AGPL-3.0-or-later

//! What `wp_insert_post()`, `wp_trash_post()` and `wp_delete_post()` read
//! inside their action, and the insert with a suggested ID.

use super::{PostFields, Table, Write};
use crate::dialect::Dialect;
use crate::record::Record;
use crate::{Bind, Columns, DbError, Engine, Sql, count_sql, date_column, posts_sql, sticky};
use hyscribe_model::{Post, PostQuery, TermQuery};

fn post_fields(row: &Record) -> Result<PostFields, DbError> {
    let mut c = Columns::new(row);
    let post = PostFields {
        author: c.integer::<u64>("post_author"),
        date: c.text("post_date_text"),
        date_gmt: c.text("post_date_gmt_text"),
        content: c.bytes("post_content"),
        content_filtered: c.bytes("post_content_filtered"),
        title: c.bytes("post_title"),
        excerpt: c.bytes("post_excerpt"),
        status: c.text("post_status"),
        post_type: c.text("post_type"),
        comment_status: c.text("comment_status"),
        ping_status: c.text("ping_status"),
        password: c.bytes("post_password"),
        name: c.bytes("post_name"),
        to_ping: c.bytes("to_ping"),
        pinged: c.bytes("pinged"),
        modified: c.text("post_modified_text"),
        modified_gmt: c.text("post_modified_gmt_text"),
        parent: c.integer::<u64>("post_parent"),
        menu_order: c.integer::<i64>("menu_order_int"),
        mime_type: c.text("post_mime_type"),
        guid: c.bytes("guid"),
    };
    c.finish(post)
}

impl Write<'_> {
    /// `wp_insert_post()`'s `INSERT` with the suggested `import_id`.
    pub async fn insert_post_with_id(
        &mut self,
        id: u64,
        post: &PostFields,
    ) -> Result<u64, DbError> {
        let query = self
            .sql(
                "INSERT INTO {prefix}posts (ID, post_author, post_date, post_date_gmt, \
                 post_content, post_content_filtered, post_title, post_excerpt, post_status, \
                 post_type, comment_status, ping_status, post_password, post_name, to_ping, \
                 pinged, post_modified, post_modified_gmt, post_parent, menu_order, \
                 post_mime_type, guid) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(id);
        self.insert(Table::Posts, post.bind(query)).await
    }

    /// The columns `wp_insert_post()` writes of post `id`, as it is now in
    /// the action.
    pub async fn post(&mut self, id: u64) -> Result<Option<PostFields>, DbError> {
        self.post_row(id, "").await
    }

    /// [`Write::post`], its row locked until the action ends and read as
    /// last committed.
    pub async fn post_for_update(&mut self, id: u64) -> Result<Option<PostFields>, DbError> {
        let post = self.post_row(id, " FOR UPDATE").await?;
        self.held |= post.is_some();
        Ok(post)
    }

    async fn post_row(
        &mut self,
        id: u64,
        lock: &'static str,
    ) -> Result<Option<PostFields>, DbError> {
        let mut sql = Sql::new(
            "SELECT post_author, post_content, post_content_filtered, post_title, post_excerpt, \
             post_status, post_type, comment_status, ping_status, post_password, post_name, \
             to_ping, pinged, post_parent, post_mime_type, guid",
        );
        for date in [
            "post_date",
            "post_date_gmt",
            "post_modified",
            "post_modified_gmt",
        ] {
            date_column(&mut sql, date);
        }
        sql.push(", ");
        Engine::integer(&mut sql, |sql| sql.push("menu_order"));
        sql.push(" AS menu_order_int FROM {prefix}posts WHERE ID = ?");
        sql.bind(Bind::Int(id));
        sql.push(lock);
        let row = self.optional(sql.query(&self.writer.prefix)).await?;
        row.as_ref().map(post_fields).transpose()
    }

    /// `get_page_by_path()`'s candidates as the action sees them: the pages
    /// and attachments named one of `names`, a published one first.
    pub async fn named_pages(
        &mut self,
        names: &[Vec<u8>],
    ) -> Result<Vec<hyscribe_model::Post>, DbError> {
        let sql = crate::named_sql(names, &["page", "attachment"]);
        let rows = self.rows(sql.query(&self.writer.prefix)).await?;
        rows.iter().map(crate::post).collect()
    }

    /// `get_page_by_path( $name, OBJECT, 'post' )`'s candidates as the
    /// action sees them: the posts and attachments named one of `names`.
    pub async fn named_posts(
        &mut self,
        names: &[Vec<u8>],
    ) -> Result<Vec<hyscribe_model::Post>, DbError> {
        let sql = crate::named_sql(names, &["post", "attachment"]);
        let rows = self.rows(sql.query(&self.writer.prefix)).await?;
        rows.iter().map(crate::post).collect()
    }

    /// `wp_unique_post_slug()` for a flat type: whether another post of
    /// `post_type` has the name.
    pub async fn post_name_used(
        &mut self,
        name: &[u8],
        post_type: &str,
        id: u64,
    ) -> Result<bool, DbError> {
        let query = self.sql(
            "SELECT COUNT(*) FROM {prefix}posts WHERE post_name = ? AND post_type = ? AND ID != ?",
        );
        let name = String::from_utf8_lossy(name);
        let query = query.bind(name.as_ref()).bind(post_type).bind(id);
        Ok(self.count(query).await? > 0)
    }

    /// `wp_get_custom_css_post()`'s query: the ID of the newest `custom_css`
    /// post of any status named `name`.
    pub async fn custom_css_post_id(&mut self, name: &[u8]) -> Result<Option<u64>, DbError> {
        let query = self.sql(
            "SELECT ID FROM {prefix}posts WHERE post_name = ? AND post_type = 'custom_css' \
             ORDER BY post_date DESC LIMIT 1",
        );
        let name = String::from_utf8_lossy(name);
        Ok(self.ids(query.bind(name.as_ref())).await?.first().copied())
    }

    /// `wp_filter_wp_template_unique_post_slug()`'s query: whether another
    /// published or private post of `post_type` in the `wp_theme` term
    /// named `theme` has the name.
    pub async fn template_name_used(
        &mut self,
        name: &[u8],
        (post_type, theme): (&str, &[u8]),
        id: u64,
    ) -> Result<bool, DbError> {
        let query = self.sql(
            "SELECT COUNT(*) FROM {prefix}posts AS p INNER JOIN {prefix}term_relationships AS tr \
             ON tr.object_id = p.ID INNER JOIN {prefix}term_taxonomy AS tt \
             ON tt.term_taxonomy_id = tr.term_taxonomy_id INNER JOIN {prefix}terms AS t \
             ON t.term_id = tt.term_id WHERE p.post_name = ? AND p.post_type = ? AND p.ID != ? \
             AND p.post_status IN ('publish', 'private') AND tt.taxonomy = 'wp_theme' AND t.name = ?",
        );
        let name = String::from_utf8_lossy(name);
        let query = query
            .bind(name.as_ref())
            .bind(post_type)
            .bind(id)
            .bind(theme);
        Ok(self.count(query).await? > 0)
    }

    /// `wp_unique_post_slug()` for an attachment: whether another post of
    /// any type has the name.
    pub async fn any_post_name_used(&mut self, name: &[u8], id: u64) -> Result<bool, DbError> {
        let query = self.sql("SELECT COUNT(*) FROM {prefix}posts WHERE post_name = ? AND ID != ?");
        let name = String::from_utf8_lossy(name);
        Ok(self.count(query.bind(name.as_ref()).bind(id)).await? > 0)
    }

    /// `wp_unique_post_slug()` for a hierarchical type: whether another
    /// post of `post_type`, or an attachment, under `parent` has the name.
    pub async fn sibling_name_used(
        &mut self,
        name: &[u8],
        (post_type, parent): (&str, u64),
        id: u64,
    ) -> Result<bool, DbError> {
        let query = self.sql(
            "SELECT COUNT(*) FROM {prefix}posts WHERE post_name = ? \
             AND post_type IN (?, 'attachment') AND ID != ? AND post_parent = ?",
        );
        let name = String::from_utf8_lossy(name);
        let query = query
            .bind(name.as_ref())
            .bind(post_type)
            .bind(id)
            .bind(parent);
        Ok(self.count(query).await? > 0)
    }

    /// The trashed posts, pages and attachments named `name` but `id`,
    /// newest first, as `wp_add_trashed_suffix_to_post_name_for_trashed_posts()`
    /// finds them.
    pub async fn trashed_post_ids_named(
        &mut self,
        name: &[u8],
        id: u64,
    ) -> Result<Vec<u64>, DbError> {
        let query = self.sql(
            "SELECT ID FROM {prefix}posts WHERE post_name = ? AND ID != ? \
             AND post_type IN ('post', 'page', 'attachment') AND post_status = 'trash' \
             ORDER BY post_date DESC",
        );
        let name = String::from_utf8_lossy(name);
        self.ids(query.bind(name.as_ref()).bind(id)).await
    }

    /// The posts of `post_type` with `status`, as Empty Trash in `edit.php`
    /// reads them, in the database's order.
    pub async fn status_post_ids(
        &mut self,
        post_type: &str,
        status: &str,
    ) -> Result<Vec<u64>, DbError> {
        let query =
            self.sql("SELECT ID FROM {prefix}posts WHERE post_type = ? AND post_status = ?");
        self.ids(query.bind(post_type).bind(status)).await
    }

    /// `block_core_calendar_update_has_published_posts()`'s query.
    pub async fn published_post_exists(&mut self) -> Result<bool, DbError> {
        let query = self.sql(
            "SELECT COUNT(*) FROM {prefix}posts \
             WHERE post_type = 'post' AND post_status = 'publish'",
        );
        Ok(self.count(query).await? > 0)
    }

    /// `wp_get_post_revisions( $parent )`: newest first.
    pub async fn revision_ids(&mut self, parent: u64) -> Result<Vec<u64>, DbError> {
        let query = self.sql(
            "SELECT ID FROM {prefix}posts WHERE post_parent = ? AND post_type = 'revision' \
             AND post_status = 'inherit' ORDER BY post_date DESC, ID DESC",
        );
        self.ids(query.bind(parent)).await
    }

    /// `wp_get_post_autosave( $parent, $user )`: the newest revision of
    /// `parent` named `name` that `author` wrote.
    pub async fn autosave_id(
        &mut self,
        parent: u64,
        name: &[u8],
        author: u64,
    ) -> Result<Option<u64>, DbError> {
        let query = self.sql(
            "SELECT ID FROM {prefix}posts WHERE post_parent = ? AND post_type = 'revision' \
             AND post_status = 'inherit' AND post_name = ? AND post_author = ? \
             ORDER BY post_date DESC, ID DESC LIMIT 1",
        );
        let ids = self.ids(query.bind(parent).bind(name).bind(author)).await?;
        Ok(ids.into_iter().next())
    }

    /// The comments of `post` as `(comment_ID, comment_approved)`, in ID
    /// order, as `wp_trash_post_comments()` reads them.
    pub async fn post_comments(&mut self, post: u64) -> Result<Vec<(u64, String)>, DbError> {
        let query = self.sql(
            "SELECT comment_ID, comment_approved FROM {prefix}comments \
             WHERE comment_post_ID = ? ORDER BY comment_ID",
        );
        let rows = self.rows(query.bind(post)).await?;
        rows.iter()
            .map(|row| {
                let mut c = Columns::new(row);
                let comment = (c.integer::<u64>("comment_ID"), c.text("comment_approved"));
                c.finish(comment)
            })
            .collect()
    }

    /// The posts `query` selects as the action sees them, its sticky posts
    /// first, as [`crate::Db::posts`] selects them.
    pub async fn query_posts(&mut self, query: &PostQuery) -> Result<Vec<Post>, DbError> {
        let found = self.selected(posts_sql(query, None)).await?;
        let (posts, missing, rest) = sticky(query, found);
        let stickies = match missing {
            Some(missing) => self.selected(posts_sql(&missing, None)).await,
            None => Ok(Vec::new()),
        };
        stickies.map(|stickies| posts.into_iter().chain(stickies).chain(rest).collect())
    }

    /// `found_posts` of `query` as the action sees it, as
    /// [`crate::Db::count_posts`] counts it.
    pub async fn count_query_posts(&mut self, query: &PostQuery) -> Result<u64, DbError> {
        self.count(count_sql(query, None).query(&self.writer.prefix))
            .await
    }

    /// [`crate::Db::term_ids`] as the action sees them.
    pub async fn term_ids(&mut self, query: &TermQuery) -> Result<Vec<(u64, u64)>, DbError> {
        let query = crate::term_ids_sql(query).query(&self.writer.prefix);
        let rows = self.rows(query).await?;
        rows.iter().map(crate::term_id_pair).collect()
    }

    async fn selected(&mut self, sql: Sql) -> Result<Vec<Post>, DbError> {
        let rows = self.rows(sql.query(&self.writer.prefix)).await?;
        rows.iter().map(crate::post).collect()
    }
}
