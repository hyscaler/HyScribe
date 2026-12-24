// SPDX-License-Identifier: AGPL-3.0-or-later

//! The page list tags of a classic theme: `wp_list_pages()` and
//! `wp_page_menu()`, over the pages list the pages widget and the menu
//! fallback print.

use hyscribe_phpser::{Key, Value, parse_str};

use super::{Classic, Scope, Unserved};
use crate::pages::{get, list_pages, wp_page_menu};
use crate::template::Renderer;

/// `wp_parse_args( $args )` of what a tag is given: an array or a query
/// string.
fn page_args(given: Option<&Value>) -> Result<Vec<(Key, Value)>, Unserved> {
    match given {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(entries)) => Ok(entries.clone()),
        Some(Value::String(query)) => match parse_str(query) {
            Value::Array(entries) => Ok(entries),
            _ => Err(Unserved),
        },
        Some(_) => Err(Unserved),
    }
}

impl Classic {
    /// `wp_list_pages( $args )`: its markup, and whether it is printed (the
    /// `echo` argument, on by default) rather than returned.
    pub(super) fn list_pages(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Vec<u8>, bool), Unserved> {
        let args = page_args(given)?;
        let echo = get(&args, "echo").is_none_or(|echo| !echo.is_empty());
        let context = Renderer::new(scope.theme, scope.site, scope.request).context;
        let markup = list_pages(&context, &args).ok_or(Unserved)?;
        Ok((markup, echo))
    }

    /// `wp_page_menu( $args )`: its markup, and whether it is printed.
    pub(super) fn page_menu(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Vec<u8>, bool), Unserved> {
        let args = page_args(given)?;
        let echo = get(&args, "echo").is_none_or(|echo| !echo.is_empty());
        let context = Renderer::new(scope.theme, scope.site, scope.request).context;
        let markup = wp_page_menu(&context, &args).ok_or(Unserved)?;
        Ok((markup, echo))
    }
}
