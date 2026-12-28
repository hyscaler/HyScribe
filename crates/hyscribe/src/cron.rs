// SPDX-License-Identifier: AGPL-3.0-or-later

//! WP-Cron in the service (ADR 0017): a task running `wp-cron.php` once a
//! minute in primary mode, and `hyscribe cron run` for the system's cron,
//! each running the events of core's hooks and of the active extensions'.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hyscribe_config::{Config, Mode};
use hyscribe_db::Writer;
use hyscribe_write::cron::{Extensions, Ran, begun, microtime, wp_cron};

/// `WP_CRON_LOCK_TIMEOUT`: how often the task looks for due events.
pub(crate) const EVERY: Duration = Duration::from_secs(60);

/// Why nothing runs in shadow mode.
const SHADOW: &str = "cron: off in shadow mode, which writes nothing";

/// What the configuration says of cron, as the start logs it; `Err` when
/// a persistent object cache keeps PHP's lock from HyScribe.
pub(crate) fn settings(config: &Config, home: &Path) -> (Vec<String>, Result<Settings, String>) {
    let mut lines = Vec::new();
    if config.alternate_wp_cron {
        lines.push("cron: ALTERNATE_WP_CRON is ignored; HyScribe makes no loopback request".into());
    }
    let uploads = config.uploads_dir.clone();
    // An existing site's object cache sits in the `wp-content` above its uploads.
    let cache = uploads.as_ref().and_then(|dir| dir.parent());
    let cache = cache.map(|dir| dir.join("object-cache.php"));
    let off = cache.filter(|cache| cache.exists()).map(|cache| {
        format!(
            "cron: off, since {} is a persistent object cache that keeps PHP's cron lock \
             out of the database",
            cache.display()
        )
    });
    let uploads = uploads.unwrap_or_else(|| home.join("uploads"));
    // The files of the attachments the trash's emptying deletes are in the
    // store the site's uploads are: the folder, or the bucket.
    let files = match crate::storage::uploads(config, uploads.clone()) {
        Ok(store) => hyscribe_http::CronFiles::new(Arc::new(store)),
        Err(err) => return (lines, Err(format!("cron: {err}"))),
    };
    let settings = Settings {
        constants: config.constants,
        uploads,
        files,
        extensions: Arc::new(crate::extensions(config, home)),
        secret: hyscribe_http::secret_key(&config.salts),
        site: None,
        mailer: None,
        mail: config.mail.clone(),
        home_url: config.home_url.clone(),
        health: hyscribe_http::HealthCron {
            home: home.to_path_buf(),
            home_url: config.home_url.clone(),
            site_url: config.site_url.clone(),
        },
    };
    (lines, off.map_or(Ok(settings), Err))
}

/// The service's cron task's settings, its log lines first: none when
/// [`settings`] says so, in shadow mode, or with `DISABLE_WP_CRON`.
pub(crate) fn service(
    config: &Config,
    home: &Path,
    site: &Arc<hyscribe_http::Site>,
) -> (Vec<String>, Option<Settings>) {
    let (mut lines, settings) = settings(config, home);
    let settings = settings.map(|settings| Settings {
        site: Some(Arc::clone(site)),
        mailer: Some(site.mailer()),
        ..settings
    });
    let disabled = "cron: DISABLE_WP_CRON is set; run ./hyscribe cron run from the system's cron";
    let settings = settings.and_then(|settings| match (config.mode, config.disable_wp_cron) {
        (Mode::Shadow, _) => Err(SHADOW.to_string()),
        (Mode::Primary, true) => Err(disabled.to_string()),
        (Mode::Primary, false) => Ok(settings),
    });
    lines.extend(settings.as_ref().err().cloned());
    (lines, settings.ok())
}

/// What a run needs besides the writer.
pub(crate) struct Settings {
    constants: hyscribe_config::Constants,
    /// The uploads folder, which holds the personal data exports.
    uploads: PathBuf,
    /// The store of the files of the attachments a job deletes.
    files: hyscribe_http::CronFiles,
    /// The installed extensions, whose hooks' events it runs.
    extensions: Arc<hyscribe_ext::Runtime>,
    /// The configured `SECRET_KEY`, which the extensions' `wp_hash()` takes.
    secret: Option<hyscribe_config::Secret>,
    /// The site an event's extensions read; none and those calls are not
    /// served.
    site: Option<Arc<hyscribe_http::Site>>,
    /// The mail transport an event's extensions mail through; none and their
    /// mail is not served.
    mailer: Option<Arc<hyscribe_mail::Mailer>>,
    /// The mail settings, for a run with no `mailer` of the service's.
    mail: hyscribe_config::Mail,
    /// `WP_HOME`, whose host is a command-line run's default mail sender.
    home_url: Option<String>,
    /// The host of the weekly Site Health check, which reads this machine.
    health: hyscribe_http::HealthCron,
}

/// The extensions active as the begun `write` reads `active_plugins` now;
/// none when it does not read, which the run then reports.
async fn active(
    write: Result<hyscribe_db::Write<'_>, hyscribe_db::DbError>,
    settings: &Settings,
) -> Option<hyscribe_http::Cron> {
    let mut write = write.ok()?;
    let given = (
        settings.constants,
        settings.secret.clone(),
        settings.mailer.clone(),
    );
    let runtime = settings.extensions.clone();
    let cron = hyscribe_http::cron_extensions(&mut write, runtime, given)
        .await
        .ok()?
        .over(settings.site.clone());
    // A run of the command line has no site's transport: its own is made.
    Some(match settings.mailer {
        Some(_) => cron,
        None => cron.mailed_by(&settings.mail, settings.home_url.as_deref()),
    })
}

/// One run at the time `clock` gives, its log lines written to `out`. An
/// event whose job fails is left for the rest of this run only, and tried
/// again by the next, as PHP's `wp-cron.php` does.
async fn once(writer: &Writer, settings: &Settings, clock: &dyn Fn() -> f64, out: &mut dyn Write) {
    let mut failed = Vec::new();
    let extensions = active(writer.begin().await, settings).await;
    let extensions = extensions.as_ref().map(|cron| cron as &dyn Extensions);
    let health: &dyn hyscribe_write::cron::SiteHealth = &settings.health;
    let uploads = hyscribe_write::cron::Uploads {
        exports: settings.uploads.as_path(),
        files: Some(&settings.files),
    };
    let run = (settings.constants, uploads, extensions, Some(health));
    let ran = wp_cron(&|| begun(writer.begin()), run, clock, &mut failed).await;
    let lines = match ran {
        Ok(Ran::Idle) => Vec::new(),
        Ok(Ran::Locked) => vec!["cron: another process holds the lock; waiting".to_string()],
        Ok(Ran::Done { events, stolen }) => {
            let mut lines: Vec<String> = events
                .into_iter()
                .map(|(hook, result)| match result {
                    Ok(()) => format!("cron: {} ran", hook.name()),
                    Err(err) => format!(
                        "cron: {} failed and is tried again in the next run; its events stay: {err:?}",
                        hook.name()
                    ),
                })
                .collect();
            if stolen {
                lines.push("cron: another process took the lock; stopped".into());
            }
            lines
        }
        Err(err) => vec![format!("cron: stopped by a database error: {err:?}")],
    };
    for line in lines {
        // Log lines are best effort, as the server's are.
        let _ = writeln!(out, "{line}");
    }
    let _ = out.flush();
}

/// The service's task: a run every `period`, the first at once, until
/// `stop` is notified; a run under way ends first.
pub(crate) async fn task(
    writer: &Writer,
    settings: &Settings,
    (period, stop): (Duration, &tokio::sync::Notify),
    out: &mut dyn Write,
) {
    let mut ticks = tokio::time::interval(period);
    // A run longer than the period is not followed by a burst of runs.
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = ticks.tick() => once(writer, settings, &microtime, out).await,
            () = stop.notified() => return,
        }
    }
}

/// The site of `config` as an event's extensions read it, which serves no
/// request.
async fn site(config: &Config, home: &Path) -> Result<hyscribe_http::Site, String> {
    let db = hyscribe_db::Db::connect(&config.database).await;
    let db = db.map_err(|err| format!("cannot connect to the database: {err}"))?;
    let (home_url, site_url) = (config.home_url.clone(), config.site_url.clone());
    let site = hyscribe_http::Site::load(db, home_url, site_url).await;
    let site = site.map_err(|err| format!("cannot read the site options: {err}"))?;
    Ok(site
        .with_salts(config.salts.clone())
        .with_public_users(config.rest_public_users)
        .with_author_archives(config.author_archives)
        .with_constants(config.constants)
        .with_uploads(crate::storage::uploads(
            config,
            crate::uploads_dir(config, home),
        )?)
        .with_runtime(crate::extensions(config, home)))
}

/// `hyscribe cron run`: the due events once, then exit.
pub(crate) fn run(config: &Config, home: &Path, out: &mut dyn Write) -> Result<String, String> {
    let (lines, settings) = settings(config, home);
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
    let mut settings = settings?;
    // An extension's event runs its callbacks on a thread of their own.
    let runtime = crate::runtime().map_err(crate::failed("cannot start the runtime".into()));
    runtime.and_then(|runtime| {
        runtime.block_on(async {
            let writer = Writer::open(&config.database, config.mode).await;
            let writer = writer.map_err(|err| format!("cannot open the writer: {err}"))?;
            let Some(writer) = writer else {
                return Err(SHADOW.to_string());
            };
            settings.site = Some(Arc::new(site(config, home).await?));
            once(&writer, &settings, &microtime, out).await;
            Ok(String::new())
        })
    })
}

#[cfg(test)]
#[cfg(unix)]
mod tests;
