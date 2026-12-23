// SPDX-License-Identifier: AGPL-3.0-or-later

//! The weekly `wp_site_health_scheduled_check` (ADR 0017): the host's side
//! of [`cron::SiteHealth`], which the service's cron runs. The checks are
//! the Status tab's own, and the counts are stored exactly as the tab's
//! save stores them, so the Dashboard's widget and the tab agree.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use hyscribe_admin::site_health::{Environment, cron_counts};
use hyscribe_db::Write;
use hyscribe_phpser::Value;
use hyscribe_write::cron::SiteHealth;
use hyscribe_write::options::{get_option, set_transient};

use crate::admin::environment;

/// What the weekly Site Health check reads besides the database.
pub struct HealthCron {
    /// The `hyscribe/` folder, measured at each run as the tab measures it.
    pub home: PathBuf,
    /// `WP_HOME`, which overrides the `home` option.
    pub home_url: Option<String>,
    /// `WP_SITEURL`, which overrides the `siteurl` option.
    pub site_url: Option<String>,
}

impl HealthCron {
    /// The machine now. `hyscribe cron run` is a process of its own, so the
    /// service counts as running when the pid file names one that does.
    fn environment(&self) -> Environment {
        let found = environment(&self.home.join("hyscribe").display().to_string());
        Environment {
            pid: found.service_pid.unwrap_or(found.pid),
            ..found
        }
    }
}

impl SiteHealth for HealthCron {
    fn check<'a>(
        &'a self,
        write: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Result<(), hyscribe_write::Error>> + 'a>> {
        Box::pin(async move {
            let server = write.server_version().await?;
            let home = address(write, "home", self.home_url.as_ref()).await?;
            let site = address(write, "siteurl", self.site_url.as_ref()).await?;
            let counts = cron_counts(self.environment(), &server, &home, &site);
            // The counts are integers under ASCII keys, so
            // `wp_json_encode()` of them always gives bytes.
            let json = hyscribe_phpser::json_encode(&counts).unwrap_or_default();
            set_transient(
                write,
                "health-check-site-status-result",
                &Value::String(json),
                0,
            )
            .await?;
            Ok(())
        })
    }
}

/// The option `name`, or the address `.env` sets in its place.
async fn address(
    write: &mut Write<'_>,
    name: &str,
    set: Option<&String>,
) -> Result<String, hyscribe_write::Error> {
    if let Some(url) = set {
        return Ok(url.clone());
    }
    let stored = get_option(write, name).await?.to_php_string();
    Ok(String::from_utf8_lossy(&stored).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyscribe_config::{Database, Mode};
    use hyscribe_db::Writer;
    use hyscribe_testkit::fixture_database;

    /// The default install afresh in `wordpress_saves`.
    async fn saves() -> Writer {
        let db = Database {
            name: hyscribe_testkit::saves::name().into(),
            ..fixture_database()
        };
        hyscribe_testkit::writes::load_default_install(&db)
            .await
            .unwrap();
        Writer::open(&db, Mode::Primary).await.unwrap().unwrap()
    }

    /// The counts a run of `health` stores: good, recommended, critical.
    async fn stored(writer: &Writer, health: &HealthCron) -> [i64; 3] {
        let mut write = writer.begin().await.unwrap();
        health.check(&mut write).await.unwrap();
        let name = "_transient_health-check-site-status-result";
        let json = write.option_value(name).await.unwrap().unwrap();
        write.commit().await.unwrap();
        let counts = hyscribe_phpser::json_decode(&json).unwrap();
        ["good", "recommended", "critical"].map(|key| counts.get_str(key).unwrap().to_int())
    }

    /// Each run measures the folder and the addresses as they are then, and
    /// stores the counts under the tab's own transient.
    #[tokio::test]
    async fn the_weekly_check_stores_the_tab_s_counts() {
        let _saves = crate::admin::tests::SAVES.lock().await;
        let writer = saves().await;
        let folder = tempfile::tempdir().unwrap();
        let mut health = HealthCron {
            home: folder.path().to_path_buf(),
            home_url: None,
            site_url: None,
        };
        let plain = stored(&writer, &health).await;
        assert_eq!(plain.iter().sum::<i64>(), 6, "{plain:?}");
        // The fixture's addresses are plain HTTP; HTTPS ones make one more
        // check good, and only with both set.
        health.home_url = Some("https://example.org".into());
        let half = stored(&writer, &health).await;
        assert_eq!(half[0], plain[0], "{half:?}");
        health.site_url = Some("https://example.org".into());
        let https = stored(&writer, &health).await;
        assert_eq!(https[0], plain[0] + 1, "{https:?}");
        // A running service counts, whichever process does the check.
        let paths = hyscribe_service::Paths::new(folder.path());
        let claimed = hyscribe_service::claim(&paths).unwrap();
        let running = stored(&writer, &health).await;
        assert_eq!(running[0], https[0] + 1, "{running:?}");
        drop(claimed);
    }

    /// A database failure at any statement of the check fails it, and a
    /// failed check stores no counts, so the tab keeps what it showed.
    #[tokio::test]
    async fn a_database_failure_fails_the_weekly_check_and_stores_nothing() {
        let _saves = crate::admin::tests::SAVES.lock().await;
        let writer = saves().await;
        let folder = tempfile::tempdir().unwrap();
        let health = HealthCron {
            home: folder.path().to_path_buf(),
            home_url: None,
            site_url: None,
        };
        let name = "_transient_health-check-site-status-result";
        let mut budget = 0;
        loop {
            let mut write = writer.begin().await.unwrap();
            write.fail_after(budget);
            let checked = health.check(&mut write).await;
            drop(write);
            if checked.is_ok() {
                break;
            }
            let mut write = writer.begin().await.unwrap();
            assert!(
                write.option_value(name).await.unwrap().is_none(),
                "{budget}"
            );
            budget += 1;
        }
        // The server, both addresses and the counts are four statements or
        // more, each of which was failed in turn.
        assert!(budget >= 4, "{budget}");
    }
}
