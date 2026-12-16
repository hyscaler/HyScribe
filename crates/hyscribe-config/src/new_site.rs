// SPDX-License-Identifier: AGPL-3.0-or-later

//! The answers of `hyscribe install`, which creates a new site with no
//! browser: keys of `.env` and the environment, where the wizard asks.

use std::collections::HashMap;
use std::fmt;

use crate::{ConfigError, Secret, boolean};

/// What the install screen of WordPress asks, from keys.
#[derive(Clone)]
pub struct NewSite {
    /// `INSTALL_SITE_TITLE`, which may be empty.
    pub title: String,
    /// `INSTALL_ADMIN_USER`, the first administrator's login.
    pub login: String,
    /// `INSTALL_ADMIN_EMAIL`, also the site's address for mail.
    pub email: String,
    /// `INSTALL_ADMIN_PASSWORD`. Required: a password made for the
    /// administrator would have to be printed in a deploy log.
    pub password: Secret,
    /// `INSTALL_SITE_PUBLIC`, default on: whether search engines may index
    /// the site.
    pub public: bool,
    /// `WP_HOME`, the address visitors open the site at.
    pub home: String,
}

/// Everything but the password.
impl fmt::Debug for NewSite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewSite")
            .field("title", &self.title)
            .field("login", &self.login)
            .field("email", &self.email)
            .field("public", &self.public)
            .field("home", &self.home)
            .finish_non_exhaustive()
    }
}

/// The answers `values` give; a key that is missing is named, its value
/// never.
pub fn new_site(values: &HashMap<String, String>) -> Result<NewSite, ConfigError> {
    let get = |key: &str| {
        values
            .get(key)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    };
    let required = |key: &'static str| get(key).map(String::from).ok_or(ConfigError::Missing(key));
    Ok(NewSite {
        title: get("INSTALL_SITE_TITLE").unwrap_or_default().to_string(),
        login: required("INSTALL_ADMIN_USER")?,
        email: required("INSTALL_ADMIN_EMAIL")?,
        password: Secret::new(required("INSTALL_ADMIN_PASSWORD")?),
        public: boolean(get("INSTALL_SITE_PUBLIC"), "INSTALL_SITE_PUBLIC", true)?,
        home: required("WP_HOME")?,
    })
}

#[cfg(test)]
mod tests;
