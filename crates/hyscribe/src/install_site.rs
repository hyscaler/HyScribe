// SPDX-License-Identifier: AGPL-3.0-or-later

//! `hyscribe install`: a new site made from keys alone, for a platform's
//! deploy command. The tables and rows are the setup wizard's, from the same
//! [`Plan`], so they are what PHP's `wp_install()` leaves.

use std::collections::HashMap;
use std::path::Path;

use hyscribe_config::{Mode, new_site};
use hyscribe_write::install::{Answers, Plan};

/// Installs the site `env` and `.env` in `home` describe, `now` being the
/// time of the install. With `if_missing`, a database that already holds a
/// WordPress install is left alone and is not an error. The administrator's
/// password is never printed.
pub(crate) fn run(
    home: &Path,
    env: &HashMap<String, String>,
    if_missing: bool,
    now: i64,
) -> Result<String, String> {
    let values = hyscribe_config::load_values(home, env)
        .map_err(|err| err.to_string())?
        .ok_or("no configuration: set DATABASE_URL, or DB_NAME, DB_USER and DB_PASSWORD")?;
    let config = hyscribe_config::from_map(&values).map_err(|err| err.to_string())?;
    if config.mode != Mode::Primary {
        return Err("a new site is written to: set MODE=primary".into());
    }
    // Replicas must share the same salts, so they come from the platform's
    // environment and are never made, which would put them in a deploy log.
    let missing: Vec<&str> = hyscribe_config::SALT_KEYS
        .into_iter()
        .filter(|key| !config.salts.iter().any(|(set, _)| set == key))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "set the keys and salts in the environment, HyScribe does not make them: {} not set",
            missing.join(", ")
        ));
    }
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(crate::failed("cannot start the runtime".into()))
        .and_then(|runtime| {
            runtime.block_on(async {
                let database = &config.database;
                if if_missing && Plan::installed(database).await? {
                    return Ok(format!(
                        "{} already holds a WordPress install: nothing to do\n",
                        database.name
                    ));
                }
                let site = new_site::new_site(&values).map_err(|err| err.to_string())?;
                let answers = Answers {
                    title: &site.title,
                    login: &site.login,
                    password: site.password.expose(),
                    repeat: site.password.expose(),
                    email: &site.email,
                    public: site.public,
                    home: &site.home,
                };
                let installed = Plan::new(&answers, now)?.install(database).await?;
                Ok(format!(
                    "Installed the site's {} tables and first content in {}\n",
                    installed.tables.len(),
                    database.name
                ))
            })
        })
}

#[cfg(test)]
#[cfg(unix)]
mod tests;
