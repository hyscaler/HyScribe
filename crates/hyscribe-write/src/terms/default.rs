// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `default_term` of a taxonomy an extension registers, which
//! `register_taxonomy()` creates and keeps in `default_term_<name>`.

use hyscribe_db::{Db, DbError, Write};
use hyscribe_model::{TermOrder, TermQuery};
use hyscribe_phpser::{Value, php_trim, stripslashes};
use hyscribe_render::formatting::sanitize_title;

use super::edit::insert;
use super::objects::TermRef;
use super::{
    Registered, TaxonomyRef, TermArgs, TermError, TermIds, existing, exists_slug, sanitize_name,
};
use crate::options::update_option;
use crate::steps::{Steps, step};

/// The most characters `wp_terms.name` holds; PHP's database class refuses
/// to insert a longer name.
const NAME_CHARS: usize = 200;

/// The `default_term` argument as `WP_Taxonomy::set_props()` reads it, its
/// texts read as slashed ones, as `wp_insert_term()` does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefaultTerm {
    /// `name`.
    pub name: Vec<u8>,
    /// `slug`.
    pub slug: Vec<u8>,
    /// `description`.
    pub description: Vec<u8>,
}

impl DefaultTerm {
    /// The default term `args` of `register_taxonomy()` give: a name, or an
    /// array of the three texts. None where it is empty, or where its name
    /// is one no term can have.
    pub fn of(args: &Value) -> Option<DefaultTerm> {
        let given = args.get_str("default_term")?;
        let text = |key| given.get_str(key).map(Value::to_php_string);
        let default = match given {
            Value::Array(_) => DefaultTerm {
                name: text("name").unwrap_or_default(),
                slug: text("slug").unwrap_or_default(),
                description: text("description").unwrap_or_default(),
            },
            given if given.is_empty() => return None,
            name => DefaultTerm {
                name: name.to_php_string(),
                ..DefaultTerm::default()
            },
        };
        let name = sanitize_name(&default.name);
        let chars = String::from_utf8_lossy(&name).chars().count();
        (!php_trim(&name).is_empty() && chars <= NAME_CHARS).then_some(default)
    }

    /// Whether `stored`, the option `default_term_<taxonomy>`, already names
    /// the term registering would keep in it, so it writes nothing.
    pub async fn is_kept(
        &self,
        db: &Db,
        taxonomy: &str,
        stored: Option<&[u8]>,
    ) -> Result<bool, DbError> {
        let Some(stored) = stored else {
            return Ok(false);
        };
        let name = stripslashes(&self.name);
        let first = |slugs: Vec<Vec<u8>>, names: Vec<Vec<u8>>| TermQuery {
            taxonomy: taxonomy.to_string(),
            slugs,
            names,
            order: Some((TermOrder::TermId, false)),
            limit: Some(1),
            ..TermQuery::default()
        };
        // A name of punctuation only has no slug, and finds the first term.
        let slug = exists_slug(php_trim(&name)).map(String::into_bytes);
        let by_slug = first(slug.into_iter().collect(), Vec::new());
        let mut found = db.term_query(&by_slug).await?;
        if found.is_empty() {
            let by_name = first(Vec::new(), vec![sanitize_name(php_trim(&name))]);
            found = db.term_query(&by_name).await?;
        }
        if found.is_empty() {
            let by_id = TermQuery {
                include: vec![term_id(stored)],
                ..first(Vec::new(), Vec::new())
            };
            found = db.term_query(&by_id).await?;
            found.retain(|term| self.names(&term.name));
        }
        Ok(matches!(&found[..], [term] if term.id.to_string().as_bytes() == stored))
    }

    /// Whether `name` is the one a term inserted as this has. `term_exists()`
    /// takes the slashes off once more than that and can miss the term, on
    /// which PHP inserts another on every request.
    fn names(&self, name: &[u8]) -> bool {
        sanitize_name(&self.name) == name
    }

    /// `register_taxonomy()`'s "Add default term": the term found by its
    /// name or inserted, and the option that keeps its ID. Whether it wrote:
    /// another request may have since [`DefaultTerm::is_kept`] was asked.
    pub async fn keep(
        &self,
        write: &mut Write<'_>,
        taxonomy: &Registered,
    ) -> Result<bool, TermError> {
        let option = format!("default_term_{}", taxonomy.name);
        let mut steps = Steps::new(write);
        let stored = step!(steps, option_value(&option));
        let found = self.found_or_inserted(&mut steps, taxonomy, stored.as_deref());
        let found = found.await;
        let id = steps.finish(found)?.term_id;
        if stored == Some(id.to_string().into_bytes()) {
            return Ok(false);
        }
        update_option(write, &option, &Value::Int(id.cast_signed()), None).await?;
        Ok(true)
    }

    async fn found_or_inserted(
        &self,
        steps: &mut Steps<'_, '_, TermError>,
        taxonomy: &Registered,
        stored: Option<&[u8]>,
    ) -> Result<TermIds, TermError> {
        let taxonomy = TaxonomyRef::from(taxonomy);
        if let Some(term) = existing(steps, taxonomy, TermRef::Text(&self.name)).await {
            return Ok(TermIds::from(&term));
        }
        if let Some(stored) = stored {
            let kept = step!(steps, term_in(taxonomy.name(), term_id(stored)));
            if let Some(term) = kept.filter(|term| self.names(&term.name)) {
                return Ok(TermIds::from(&term));
            }
        }
        let args = TermArgs {
            slug: Some(&sanitize_title(&self.slug)),
            description: Some(&self.description),
            ..TermArgs::default()
        };
        insert(steps, taxonomy, &self.name, &args).await
    }
}

/// The term ID an option holds.
fn term_id(stored: &[u8]) -> u64 {
    let id = Value::String(stored.to_vec()).to_int();
    id.unsigned_abs()
}

#[cfg(test)]
mod tests;
