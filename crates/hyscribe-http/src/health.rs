// SPDX-License-Identifier: AGPL-3.0-or-later

//! The weekly `wp_site_health_scheduled_check` (ADR 0017): the host's side
//! of [`cron::SiteHealth`], which the service's cron runs. The checks are
//! the Status tab's own, and the counts are stored exactly as the tab's
//! save stores them, so the Dashboard's widget and the tab agree.

use std::future::Future;
use std::pin::Pin;

use hyscribe_admin::site_health::{Environment, cron_counts};
use hyscribe_db::Write;
use hyscribe_phpser::Value;
use hyscribe_write::cron::SiteHealth;
use hyscribe_write::options::{get_option, set_transient};

use crate::admin::environment;

/// The machine the weekly Site Health check reads, taken once from the
/// folder of the binary HyScribe runs as.
pub struct HealthCron {
    environment: Environment,
}

/// The check's host for the `hyscribe/` folder the binary at `binary`
/// stands in, as [`crate::admin`] measures it for the Info tab.
pub fn health_cron(binary: &str) -> HealthCron {
    HealthCron {
        environment: environment(binary),
    }
}

impl SiteHealth for HealthCron {
    fn check<'a>(
        &'a self,
        write: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Result<(), hyscribe_write::Error>> + 'a>> {
        Box::pin(async move {
            let server = write.server_version().await?;
            let home = get_option(write, "home").await?.to_php_string();
            let site = get_option(write, "siteurl").await?.to_php_string();
            let counts = cron_counts(
                self.environment,
                &server,
                &String::from_utf8_lossy(&home),
                &String::from_utf8_lossy(&site),
            );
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

#[cfg(test)]
mod tests {
    use super::*;
    use hyscribe_admin::site_health::EnvFile;
    use hyscribe_config::{Database, Mode};
    use hyscribe_db::Writer;
    use hyscribe_testkit::fixture_database;

    /// The default install afresh in `wordpress_saves`.
    async fn saves() -> Writer {
        let db = Database {
            name: "wordpress_saves".into(),
            ..fixture_database()
        };
        hyscribe_testkit::writes::load_default_install(&db)
            .await
            .unwrap();
        Writer::open(&db, Mode::Primary).await.unwrap().unwrap()
    }

    /// The weekly run stores the tab's counts under the tab's own
    /// transient, in the form its save stores them; the counts themselves
    /// are `hyscribe_admin`'s, counted there.
    #[tokio::test]
    async fn the_weekly_check_stores_the_tab_s_transient() {
        let writer = saves().await;
        let health = HealthCron {
            environment: Environment {
                env_file: EnvFile::Missing,
                disk_free: None,
                service_pid: None,
                pid: 1,
            },
        };
        let mut write = writer.begin().await.unwrap();
        health.check(&mut write).await.unwrap();
        write.commit().await.unwrap();
        let mut write = writer.begin().await.unwrap();
        let stored = write
            .option_value("_transient_health-check-site-status-result")
            .await
            .unwrap();
        // An option keeps a string as it is, so the stored bytes are the
        // JSON of the counts; the fixture's own server and addresses decide
        // the figures, so the test checks the form: the JSON counts all six
        // checks.
        let text = String::from_utf8(stored.unwrap()).unwrap();
        let total = ["good", "recommended", "critical"]
            .iter()
            .map(|key| {
                let (_, rest) = text.split_once(&format!("\"{key}\":")).unwrap();
                let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
                number.parse::<u64>().unwrap()
            })
            .sum::<u64>();
        assert!(text.starts_with("{\"good\":"), "{text}");
        assert_eq!(total, 6, "{text}");
    }

    /// The host built from a binary path reads that folder as it is: the
    /// builder only measures, so any path gives a usable host.
    #[test]
    fn the_host_is_the_machine_beside_the_binary() {
        let health = health_cron("/nonexistent/hyscribe");
        assert_eq!(health.environment.env_file, EnvFile::Missing);
        assert_eq!(health.environment.service_pid, None);
    }
}
