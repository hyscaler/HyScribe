// SPDX-License-Identifier: AGPL-3.0-or-later

//! WordPress's core write functions, ported from 7.1.3 over `hyscribe-db`'s
//! `Writer` (ADRs 0010 and 0012), each checked row for row by the write oracle.
//!
//! An action stops at its first database error and returns it, so it is
//! never committed: the terms, comments and users ports run their
//! statements through `steps::Steps`, the options, meta and posts
//! functions return it with `?`. Every area's error tests spend
//! `Write::fail_after` budgets.

use hyscribe_db::{DbError, Write};
use hyscribe_kses::wp_specialchars;
use hyscribe_phpser::{addslashes, stripslashes};
use hyscribe_render::date::{Zone, site_zone};
use hyscribe_render::formatting::sanitize_text_field;
use hyscribe_render::kses::wp_kses_data;

pub mod actions;
pub mod caps;
pub mod comments;
pub mod cron;
pub mod install;
pub mod menus;
pub mod options;
pub mod posts;
pub mod privacy;
pub mod rewrite;
pub mod roles;
mod steps;
pub mod terms;
pub mod themes;
pub mod upgrade;
pub mod users;
pub mod widgets;

/// Why a write function stopped.
#[derive(Debug)]
pub enum Error {
    /// The database failed or refused the write.
    Db(DbError),
    /// What PHP refuses: its `WP_Error` code, or why it would `wp_die()`.
    Refused(&'static str),
    /// `wpdb::process_fields()` refused a row whose text is not valid
    /// UTF-8: its `$last_error`, which names the columns.
    InvalidText(String),
    /// A PHP function this write needs is not ported yet.
    Unported(&'static str),
    /// The kernel's random source failed, so no password was hashed.
    Random(std::io::Error),
    /// The sessions of a user could not be ended.
    Sessions(std::io::Error),
}

impl From<DbError> for Error {
    fn from(err: DbError) -> Error {
        Error::Db(err)
    }
}

/// `wp_filter_kses()`: kses over the unslashed text, slashed again.
pub(crate) fn wp_filter_kses(text: &[u8], kses: fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    addslashes(&kses(&stripslashes(text)))
}

/// The default filters of a slashed name (`pre_term_name`,
/// `pre_comment_author_name`, `pre_user_*`), slashed: `sanitize_text_field()`,
/// `wp_filter_kses()` and `_wp_specialchars()`.
pub(crate) fn name_filters(name: &[u8]) -> Vec<u8> {
    wp_specialchars(&wp_filter_kses(&sanitize_text_field(name), wp_kses_data))
}

/// The rows visible to an extension, including an action's own changes.
pub enum Read<'a, 'w> {
    /// The read connection of a site without a writer.
    Shadow(&'a hyscribe_db::Db),
    /// The transaction in which the extension is running.
    Action(&'a mut Write<'w>),
}

impl Read<'_, '_> {
    /// `$wpdb->prefix`.
    pub fn prefix(&self) -> &str {
        match self {
            Self::Shadow(db) => db.prefix(),
            Self::Action(write) => write.prefix(),
        }
    }

    fn configured(&self, name: &str) -> Option<&str> {
        match self {
            Self::Shadow(db) => db.configured(name),
            Self::Action(write) => write.configured(name),
        }
    }

    async fn option_value(&mut self, name: &str) -> Result<Option<Vec<u8>>, DbError> {
        match self {
            Self::Shadow(db) => db.option(name).await,
            Self::Action(write) => write.option_value(name).await,
        }
    }

    async fn user_exists(&mut self, user: u64) -> Result<bool, DbError> {
        Ok(match self {
            Self::Shadow(db) => db.user(user).await?.is_some(),
            Self::Action(write) => write.user(user).await?.is_some(),
        })
    }

    /// Posts selected by the extension's query, including sticky posts.
    pub async fn posts(
        &mut self,
        query: &hyscribe_model::PostQuery,
    ) -> Result<Vec<hyscribe_model::Post>, DbError> {
        match self {
            Self::Shadow(db) => db.posts(query).await,
            Self::Action(write) => write.query_posts(query).await,
        }
    }

    /// The post `id`, of any type and status.
    pub async fn post(&mut self, id: u64) -> Result<Option<hyscribe_model::Post>, DbError> {
        let query = hyscribe_model::PostQuery {
            include: Some(vec![id]),
            statuses_out: Some(Vec::new()),
            limit: 1,
            ..hyscribe_model::PostQuery::default()
        };
        match self {
            Self::Shadow(db) => db.post(id).await,
            Self::Action(write) => Ok(write.query_posts(&query).await?.into_iter().next()),
        }
    }

    /// The same selection without the page limit.
    pub async fn count_posts(&mut self, query: &hyscribe_model::PostQuery) -> Result<u64, DbError> {
        match self {
            Self::Shadow(db) => db.count_posts(query).await,
            Self::Action(write) => write.count_query_posts(query).await,
        }
    }

    /// [`Read::posts`] for an extension's query, which fails past `allowance`
    /// rather than answer a part of the posts.
    pub async fn posts_by(
        &mut self,
        query: &hyscribe_model::PostQuery,
        allowance: &mut hyscribe_db::Allowance,
    ) -> Result<Vec<hyscribe_model::Post>, DbError> {
        match self {
            Self::Shadow(db) => db.posts_by(query, allowance).await,
            Self::Action(write) => write.query_posts_by(query, allowance).await,
        }
    }

    /// [`Read::count_posts`] under `allowance`, as [`Read::posts_by`].
    pub async fn count_posts_by(
        &mut self,
        query: &hyscribe_model::PostQuery,
        allowance: &mut hyscribe_db::Allowance,
    ) -> Result<u64, DbError> {
        match self {
            Self::Shadow(db) => db.count_posts_by(query, allowance).await,
            Self::Action(write) => write.count_query_posts_by(query, allowance).await,
        }
    }

    /// The `term_id` and `term_taxonomy_id` of the terms `query` selects.
    pub async fn term_ids(
        &mut self,
        query: &hyscribe_model::TermQuery,
    ) -> Result<Vec<(u64, u64)>, DbError> {
        match self {
            Self::Shadow(db) => db.term_ids(query).await,
            Self::Action(write) => write.term_ids(query).await,
        }
    }

    /// The table prefix and SQL character set clause for this site.
    pub fn database(&self) -> (String, String) {
        let collate = match self {
            Self::Shadow(db) => db.charset_collate(),
            Self::Action(write) => write.writer().charset_collate(),
        };
        (self.prefix().to_string(), collate)
    }

    /// The site's time zone from the same session as its options.
    pub async fn timezone(&mut self) -> Result<Zone, DbError> {
        let name = self.option_value("timezone_string").await?;
        let offset = self.option_value("gmt_offset").await?;
        Ok(site_zone(
            &name.unwrap_or_default(),
            &offset.unwrap_or_default(),
        ))
    }
}

/// The date format the database stores, PHP's `'Y-m-d H:i:s'`.
pub(crate) const MYSQL: &str = "Y-m-d H:i:s";

/// `wp_timezone()`, from the site's options inside the action.
pub async fn wp_timezone(write: &mut Write<'_>) -> Result<Zone, DbError> {
    Read::Action(write).timezone().await
}

/// PHP's `time()`.
pub(crate) fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

#[cfg(test)]
mod tests;

/// `convert_invalid_entities()`: the numeric references to the C1 controls
/// `&#128;` to `&#159;` become the Windows-1252 characters they meant.
pub(crate) fn convert_invalid_entities(content: &[u8]) -> Vec<u8> {
    const WINDOWS_1252: [&[u8]; 32] = [
        b"&#8364;", b"", b"&#8218;", b"&#402;", b"&#8222;", b"&#8230;", b"&#8224;", b"&#8225;",
        b"&#710;", b"&#8240;", b"&#352;", b"&#8249;", b"&#338;", b"", b"&#381;", b"", b"",
        b"&#8216;", b"&#8217;", b"&#8220;", b"&#8221;", b"&#8226;", b"&#8211;", b"&#8212;",
        b"&#732;", b"&#8482;", b"&#353;", b"&#8250;", b"&#339;", b"", b"&#382;", b"&#376;",
    ];
    let mut out = Vec::with_capacity(content.len());
    let mut at = 0;
    while let Some(byte) = content.get(at) {
        let reference = content.get(at..at + 6).and_then(|entity| match entity {
            [
                b'&',
                b'#',
                b'1',
                tens @ b'0'..=b'9',
                ones @ b'0'..=b'9',
                b';',
            ] => {
                let n = usize::from(tens - b'0') * 10 + usize::from(ones - b'0');
                WINDOWS_1252.get(n.checked_sub(28)?)
            }
            _ => None,
        });
        if let Some(replacement) = reference {
            out.extend_from_slice(replacement);
            at += 6;
        } else {
            out.push(*byte);
            at += 1;
        }
    }
    out
}
