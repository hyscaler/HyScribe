// SPDX-License-Identifier: AGPL-3.0-or-later

//! The HTTP server (M2.1 and M3, first slice): serves a site read only from
//! its WordPress database.
//!
//! This first slice covers what the default install needs with plain
//! permalinks: the home page with the latest posts, `?p=ID` for posts and
//! `?page_id=ID` for pages, search, category and date archives, and a 404
//! for everything else, rendered through the theme's block templates.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use hyscribe_db::{Db, DbError};
use hyscribe_kses::{esc_attr, esc_html, esc_url_raw, strip_tags};
use hyscribe_model::{OrderBy, Post, PostQuery, StatusFilter, Term, TermFilter, TimeCondition};
use hyscribe_phpser::{
    Key, Value, add_query_values, is_empty_string, parse_str, php_trim, rawurlencode,
    rawurlencode_deep, remove_query_arg, urldecode, urlencode,
};
use hyscribe_render::date::{self, Zone};
use hyscribe_render::formatting::{
    CORE_SHORTCODE_TAGS, convert_chars, sanitize_title_for_query, wptexturize,
};
use hyscribe_render::head::{
    Context as TitleContext, DocumentTitle, Share, embed_page, wp_footer, wp_head,
};
use hyscribe_render::link;
use hyscribe_render::permalinks::{self, Permalinks, home_path};
use hyscribe_render::post::{body_class, is_privacy_policy};
use hyscribe_render::rewrite_rules::{page_by_path, page_path};
use hyscribe_render::site::{Archive, Request, Taxonomy};
use hyscribe_render::site_templates::{block_template, with_page_template};
use hyscribe_render::template::render_template;
use hyscribe_render::theme::{self, Theme};
use hyscribe_render::{search_count, search_terms, sticky_posts};
use tokio::net::TcpListener;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

mod admin;
mod attachment_page;
mod canonical;
mod comment_post;
mod connections;
mod customize;
mod customize_preview;
mod extensions;
pub use extensions::{Cron, cron_extensions, uninstall};
mod feed;
mod files;
mod front;
mod health;
pub use health::HealthCron;
mod loaders;
mod login;
mod mail;
mod multipart;
mod outbound;
mod page_cache;
mod post_types;
mod preview_nonce;
use preview_nonce::Entry;
pub mod query;
mod random;
mod reads;
mod redirect;
mod rest;
mod rewrite;
mod sending;
mod sitemaps;
mod trackback;
mod uploads;
mod viewer;

pub use page_cache::PageCache;
pub use uploads::{CronFiles, Uploads, sync as uploads_sync};

pub use hyscribe_admin::site_health::Install;

/// What installing plugins from hs-admin reads.
#[derive(Debug)]
pub struct BrowserInstall {
    /// The `hyscribe/` folder, whose `plugins/` the plugins install into.
    pub home: std::path::PathBuf,
    /// `EXTENSION_TRUSTED_KEYS`, which may sign an uploaded package.
    pub trusted: Vec<hyscribe_ext::signature::PublicKey>,
    /// `EXTENSION_REGISTRY`, the registry plugins are installed from by name.
    pub registry: Option<String>,
}

/// Parsers of request input that only the fuzz targets in `fuzz/` call
/// from outside.
#[doc(hidden)]
pub mod fuzzing {
    pub use crate::admin::saves::classic::attachment_links;
    pub use crate::comment_post::{address as forwarded_address, read_form};
    pub use crate::customize::menus::Menus;
    pub use crate::customize::settings::{Attachment, Core, Reads, Sanitized, core};
    pub use crate::customize_preview::partials::asked_partials;
    pub use crate::customize_preview::{
        Asked as CustomizeAsked, changeset_values, own_url, posted_values,
    };
    pub use crate::files::http_date;
    pub use crate::login::cookies;
    pub use crate::multipart::{
        boundary as multipart_boundary, comment_form as multipart_comment_form,
        disposition_filename, read as multipart_form,
    };
    pub use crate::page_cache::{Entry as PageCacheEntry, key_of as page_cache_key};
    pub use crate::redirect::{wp_sanitize_redirect, wp_validate_redirect};
    pub use crate::uploads::download::fuzz as download_range;
    pub use crate::uploads::htaccess::denies_all as htaccess_denies_all;
    pub use crate::uploads::range::fuzz as upload_range;
}

use reads::Reads;

use query::{Resolved, absint, clean_query, date_query, tax_query};

/// Headers on every response (docs/SECURITY_MODEL.md, Web).
const SECURITY_HEADERS: [(&str, &str); 3] = [
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "strict-origin-when-cross-origin"),
    ("content-security-policy", "frame-ancestors 'self'"),
];

/// The options the `WP_HOME` and `WP_SITEURL` constants replace.
const URL_CONSTANTS: [(&str, &str); 2] = [("home", "WP_HOME"), ("siteurl", "WP_SITEURL")];

/// The random rules' `build`, run where a callback of an extension on one of
/// their hooks may wait for the request's reads.
fn built_where_callbacks_may_block(
    build: &dyn Fn() -> Arc<rewrite::Rewriter>,
) -> Arc<rewrite::Rewriter> {
    let hooks = ["random_rewrite_rules", "wp_enable_random_content_redirect"];
    if hooks.into_iter().any(hyscribe_model::hooks::has_action) {
        tokio::task::block_in_place(build)
    } else {
        build()
    }
}

/// `apply_filters( $hook, $value )`, run where a callback of an extension
/// may wait for the request's reads.
fn filtered_where_callbacks_may_block<T: 'static>(hook: &str, value: T) -> T {
    if hyscribe_model::hooks::has_action(hook) {
        tokio::task::block_in_place(|| hyscribe_model::hooks::apply_filters(hook, value, &[]))
    } else {
        value
    }
}

/// What a request needs: the database and the options WordPress loads on
/// every request.
#[derive(Clone, Debug)]
pub struct Site {
    db: Db,
    /// Shared by the requests that read the same answer (ADR 0026).
    options: Arc<hyscribe_db::cache::Options>,
    home: String,
    theme: Arc<Theme>,
    /// The theme as built for the site's global styles post's content,
    /// shared by the site as reloaded, so a change rebuilds it once.
    styled: Arc<tokio::sync::Mutex<Styled>>,
    /// The global styles of the active classic theme's `theme.json` and
    /// the site's own, as built for them, shared as `styled` is.
    classic_styled: Arc<std::sync::Mutex<Option<ClassicStyled>>>,
    /// The rewrite rules of the permalink options.
    rewriter: Arc<rewrite::Rewriter>,
    /// The rules compiled for an earlier request.
    compiled: Arc<rewrite::Compiled>,
    /// The keys and salts set in the configuration.
    salts: Vec<(&'static str, hyscribe_config::Secret)>,
    /// Whether the reason of a login refused for want of a salt was
    /// already printed, so it prints once and not on every try.
    salt_warning: Arc<std::sync::atomic::AtomicBool>,
    /// The owner of WordPress's single settings_errors transient.
    settings_return: Arc<std::sync::Mutex<Option<Arc<admin::SettingsReturn>>>>,
    /// The login sessions, in primary mode only.
    sessions: Option<Arc<hyscribe_auth::sessions::Sessions>>,
    /// The gated writer, in primary mode only (ADR 0010).
    writer: Option<Arc<hyscribe_db::Writer>>,
    /// The extensions' database accounts, where the site makes them
    /// (ADR 0025).
    accounts: Option<Arc<hyscribe_db::Accounts>>,
    /// The constants of `home` and `siteurl` the configuration sets.
    defined: Vec<&'static str>,
    /// The addresses those constants set, by option name, read in place of
    /// the options so the shared map is never copied.
    urls: Vec<(&'static str, Vec<u8>)>,
    /// `REST_PUBLIC_USERS`: the public users REST endpoint is on.
    public_users: bool,
    /// `AUTHOR_ARCHIVES`: author archives are served, as WordPress serves
    /// them; off, they answer 404 (docs/SECURITY_MODEL.md).
    author_archives: bool,
    /// `USER_SWITCHING`: a person may act as another user (ADR 0042).
    user_switching: bool,
    /// The pools of post IDs random content redirects choose from.
    random_pools: random::Pools,
    /// `BEHIND_PROXY` with `TRUSTED_PROXIES`: the peers whose
    /// `X-Forwarded-For` names the client; none when not behind a
    /// proxy.
    proxies: Option<Arc<[hyscribe_config::proxies::Cidr]>>,
    /// `REQUEST_TIME_LIMIT`: how long a request may run.
    time_limit: Duration,
    /// The capability constants of the configuration.
    constants: hyscribe_config::Constants,
    /// The login rate limits and their counts, kept across reloads.
    limiter: Arc<login::limits::Limiter>,
    /// The uploads folder, where uploads are written and served from.
    uploads: Option<Arc<Uploads>>,
    /// The extensions installed in `hyscribe/plugins/` (MVP 11.3).
    extensions: Option<Arc<hyscribe_ext::Runtime>>,
    /// The registry's kept files, `hyscribe/registry/`, and the root keys
    /// they are verified against (ADR 0024).
    registry: Option<Arc<(std::path::PathBuf, Vec<hyscribe_ext::signature::PublicKey>)>>,
    /// What installing plugins from hs-admin reads, only while
    /// `EXTENSION_BROWSER_INSTALL` is on.
    browser_install: Option<Arc<BrowserInstall>>,
    /// The extensions a page view runs, once the site is loaded for it.
    running: Option<extensions::Running>,
    /// The installation as configured, which the admin shows.
    install: Arc<Install>,
    /// The outbound client, when `HTTP_OUTBOUND` is on (ADR 0019).
    fetch: Option<Arc<hyscribe_fetch::Client>>,
    /// The hosts the RSS block may fetch from (`RSS_ALLOWED_HOSTS`).
    feed_hosts: Arc<Vec<Vec<u8>>>,
    /// Where embeds may fetch from (`EMBED_ALLOWED_HOSTS`).
    embed_hosts: Arc<hyscribe_render::site::EmbedHosts>,
    /// The embeds blocks fetched lately, kept in memory.
    oembeds: Arc<hyscribe_render::site::OembedCache>,
    /// The mail transport (ADR 0016), off until [`Site::with_mail`].
    mailer: Arc<hyscribe_mail::Mailer>,
    /// The filters rendering runs, under WordPress's names: none attached
    /// until the extension runtime (M6).
    hooks: Arc<dyn hyscribe_render::site::Hooks + Send + Sync>,
    /// The page cache (ADR 0027), when `PAGE_CACHE` is on.
    page_cache: Option<Arc<PageCache>>,
    /// `CDN_CACHE_TTL`: how long a shared cache in front may keep what the
    /// page cache would keep, when set.
    cdn_ttl: Option<u32>,
    /// The values a Customizer preview lays over the options for the one
    /// request this site is made for, set once and never shared with another
    /// request (ADR 0037).
    overlay: Arc<std::sync::OnceLock<customize_preview::Overlay>>,
    /// What the one request this site is made for fetched from other sites.
    fetches: Arc<hyscribe_render::outbound::Fetches>,
    /// The queries the site's requests waited on, for the tests' budgets.
    #[cfg(test)]
    waits: Arc<std::sync::atomic::AtomicU32>,
    /// The log's lines of switches and refusals.
    #[cfg(test)]
    switches: Arc<std::sync::Mutex<Vec<String>>>,
    /// The statements each write of a personal data page may run, `usize::MAX`
    /// for all, after the number of writes let run whole first.
    #[cfg(test)]
    write_budget: Arc<(
        std::sync::atomic::AtomicUsize,
        std::sync::atomic::AtomicUsize,
    )>,
}

/// A transport that sends nothing.
fn mail_off() -> hyscribe_mail::Mailer {
    let off = hyscribe_config::Mail::default();
    hyscribe_mail::Mailer::new(&off, b"", Arc::new(hyscribe_mail::NoHooks)).0
}

/// A theme's slug, its global styles post's content if any, and the theme
/// built with them.
type Styled = (String, Option<Vec<u8>>, Arc<Theme>);

/// A classic theme's `theme.json` if it has one, and its parent's.
type ThemeJsons = (Option<Vec<u8>>, Option<Vec<u8>>);

/// A classic theme's `theme.json` if it has one and its parent's, the
/// site's global styles and its theme supports, and the global styles
/// built from them.
type ClassicStyled = (
    ThemeJsons,
    Option<Vec<u8>>,
    Vec<hyscribe_phpser::Value>,
    Arc<theme::GlobalStyles>,
);

/// The address a connection comes from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Peer(pub(crate) std::net::IpAddr);

/// Keys and salts as `wp_salt()` reads the constants.
fn constants_of<'a>(
    salts: &'a [(&'static str, hyscribe_config::Secret)],
) -> Vec<(&'static str, &'a [u8])> {
    let salts = salts.iter();
    salts
        .map(|(name, secret)| (*name, secret.expose().as_bytes()))
        .collect()
}

/// The configured `SECRET_KEY` of `salts` where `wp_salt()` takes it.
pub fn secret_key(
    salts: &[(&'static str, hyscribe_config::Secret)],
) -> Option<hyscribe_config::Secret> {
    let key = hyscribe_auth::secret_key(&constants_of(salts))?;
    Some(hyscribe_config::Secret::new(String::from_utf8_lossy(key)))
}

/// The log line naming the missing keys and salts, `None` when nothing is
/// missing. It names them and never prints a value of any of them.
pub fn missing_salts_warning(names: &[&str]) -> Option<String> {
    (!names.is_empty()).then(|| {
        format!(
            "warning: these keys and salts are missing or unusable, in .env and in the site's options: {}. Nobody can log in until they are set in .env.",
            names.join(", ")
        )
    })
}

/// An installation before [`Site::with_install`]: `.env`'s defaults.
pub(crate) fn unconfigured() -> Arc<Install> {
    Arc::new(Install {
        binary: String::new(),
        upload_max_size: hyscribe_config::DEFAULT_UPLOAD_MAX_SIZE,
        database_user: String::new(),
        database_name: String::new(),
        charset: String::new(),
    })
}

/// An option's text through the `bloginfo` filters: `wptexturize()`,
/// `convert_chars()` and `esc_html()`.
fn bloginfo_display(text: &str) -> String {
    let text = wptexturize(text.as_bytes(), &CORE_SHORTCODE_TAGS);
    esc_html(&convert_chars(&text))
}

impl Site {
    /// Loads the autoloaded options. `home` and `siteurl` override those
    /// options, untrailingslashed, as the `WP_HOME` and `WP_SITEURL`
    /// constants do.
    pub async fn load(
        db: Db,
        home: Option<String>,
        siteurl: Option<String>,
    ) -> Result<Site, DbError> {
        let theme = Arc::new(theme::default_theme());
        let mut site = Site {
            db,
            options: Arc::default(),
            home: String::new(),
            styled: Arc::new(tokio::sync::Mutex::new((
                theme.slug().to_owned(),
                None,
                Arc::clone(&theme),
            ))),
            theme,
            classic_styled: Arc::default(),
            rewriter: Arc::default(),
            compiled: Arc::default(),
            salts: Vec::new(),
            salt_warning: Arc::default(),
            settings_return: Arc::default(),
            sessions: None,
            writer: None,
            accounts: None,
            defined: Vec::new(),
            urls: Vec::new(),
            public_users: true,
            author_archives: false,
            user_switching: false,
            random_pools: random::Pools::default(),
            proxies: None,
            time_limit: DEFAULT_TIME_LIMIT,
            constants: hyscribe_config::Constants::default(),
            limiter: Arc::new(login::limits::Limiter::new(Default::default())),
            uploads: None,
            extensions: None,
            registry: None,
            browser_install: None,
            running: None,
            install: unconfigured(),
            fetch: None,
            feed_hosts: Arc::default(),
            embed_hosts: Arc::default(),
            oembeds: Arc::default(),
            mailer: Arc::new(mail_off()),
            hooks: Arc::new(()),
            page_cache: None,
            cdn_ttl: None,
            overlay: Arc::default(),
            fetches: Arc::default(),
            #[cfg(test)]
            waits: Arc::default(),
            #[cfg(test)]
            switches: Arc::default(),
            #[cfg(test)]
            write_budget: Arc::new((usize::MAX.into(), 0.into())),
        };
        let mut urls = Vec::new();
        for ((name, constant), url) in URL_CONSTANTS.into_iter().zip([home, siteurl]) {
            if let Some(url) = url {
                let url = url.trim_end_matches(['/', '\\']);
                urls.push((name, url.to_string()));
                site.urls.push((name, url.as_bytes().to_vec()));
                site.defined.push(constant);
            }
        }
        site.db = site.db.with_urls(urls);
        site.reloaded().await
    }

    /// The site as the database has it now, which every request reads
    /// (ADR 0012): the autoloaded options in one query, as
    /// `wp_load_alloptions()` reads them, under the configured addresses.
    async fn reloaded(&self) -> Result<Site, DbError> {
        let options = self.db.autoload_options().await?;
        let found = |name: &str| self.url(name).or(options.get(name).map(Vec::as_slice));
        let home = String::from_utf8_lossy(found("home").unwrap_or_default())
            .trim_end_matches('/')
            .to_string();
        let stylesheet = options.get("stylesheet").map_or(&[][..], Vec::as_slice);
        let theme = self
            .styled_theme(theme::resolve(&String::from_utf8_lossy(stylesheet)))
            .await?;
        let mut site = self.copied(self.db.clone(), options, home, theme);
        site.build_rewriter();
        site.keep_comment_types_private();
        Ok(site)
    }

    /// The site as it is, its reads without the request's time limit: for
    /// an export, whose file is read and sent after its request has ended.
    pub(crate) fn with_long_reads(&self) -> Site {
        let (options, home) = (Arc::clone(&self.options), self.home.clone());
        let site = self.copied(self.db.unlimited(), options, home, Arc::clone(&self.theme));
        Site {
            rewriter: Arc::clone(&self.rewriter),
            ..site
        }
    }

    /// The site over `db`, `options`, `home` and `theme`, its rewrite rules
    /// still to build, the rest shared with this one.
    fn copied(
        &self,
        db: Db,
        options: Arc<hyscribe_db::cache::Options>,
        home: String,
        theme: Arc<Theme>,
    ) -> Site {
        Site {
            db,
            options,
            home,
            theme,
            styled: Arc::clone(&self.styled),
            classic_styled: Arc::clone(&self.classic_styled),
            rewriter: Arc::default(),
            compiled: Arc::clone(&self.compiled),
            salts: self.salts.clone(),
            salt_warning: Arc::clone(&self.salt_warning),
            settings_return: Arc::clone(&self.settings_return),
            sessions: self.sessions.clone(),
            writer: self.writer.clone(),
            accounts: self.accounts.clone(),
            defined: self.defined.clone(),
            urls: self.urls.clone(),
            public_users: self.public_users,
            author_archives: self.author_archives,
            user_switching: self.user_switching,
            random_pools: self.random_pools.clone(),
            proxies: self.proxies.clone(),
            time_limit: self.time_limit,
            constants: self.constants,
            limiter: Arc::clone(&self.limiter),
            uploads: self.uploads.clone(),
            extensions: self.extensions.clone(),
            registry: self.registry.clone(),
            browser_install: self.browser_install.clone(),
            running: self.running.clone(),
            install: Arc::clone(&self.install),
            fetch: self.fetch.clone(),
            feed_hosts: Arc::clone(&self.feed_hosts),
            embed_hosts: Arc::clone(&self.embed_hosts),
            oembeds: Arc::clone(&self.oembeds),
            mailer: Arc::clone(&self.mailer),
            hooks: Arc::clone(&self.hooks),
            page_cache: self.page_cache.clone(),
            cdn_ttl: self.cdn_ttl,
            overlay: Arc::default(),
            fetches: Arc::default(),
            #[cfg(test)]
            waits: Arc::clone(&self.waits),
            #[cfg(test)]
            switches: Arc::clone(&self.switches),
            #[cfg(test)]
            write_budget: Arc::clone(&self.write_budget),
        }
    }

    /// Tells the database layer which comment types the active plugins keep
    /// private (`[comments] private_types`), so every list, feed, count and
    /// query of comments leaves them out as it leaves out notes.
    fn keep_comment_types_private(&self) {
        let Some(runtime) = &self.extensions else {
            return;
        };
        let stored = self.options.get("active_plugins").map(Vec::as_slice);
        let listed = hyscribe_admin::plugins::option_array(stored).unwrap_or_default();
        let kept = runtime.private_comment_types(&extensions::files(&listed));
        if self.db.private_comment_types() != kept {
            self.db.set_private_comment_types(&kept);
        }
    }

    /// The theme `slug` with its newest published `wp_global_styles` post,
    /// as `WP_Theme_JSON_Resolver::get_user_data()` reads it.
    async fn styled_theme(&self, slug: &'static str) -> Result<Arc<Theme>, DbError> {
        let posts = self.db.theme_posts("wp_global_styles", slug).await?;
        let user = posts.into_iter().next().map(|post| post.content);
        let mut styled = self.styled.lock().await;
        if styled.0 != slug || styled.1 != user {
            let theme = Arc::new(theme::load(slug, user.as_deref()));
            *styled = (slug.to_owned(), user, theme);
        }
        Ok(Arc::clone(&styled.2))
    }

    /// The active block theme's global styles resolved again with the
    /// extensions of `running` answering the hooks, as core's resolver runs
    /// `wp_theme_json_data_theme` and `wp_theme_json_data_user` on every
    /// request: none when no extension has a callback on either, or when the
    /// theme loaded is not the active stylesheet's.
    async fn resolved_again(&self, running: &extensions::Running) -> Option<Arc<Theme>> {
        if !theme_json_filtered(running) || self.option("stylesheet") != self.theme.slug() {
            return None;
        }
        let user = self.styled.lock().await.1.clone();
        let slug = self.theme.slug();
        let dispatch = extensions::dispatch(running);
        Some(Arc::new(hyscribe_model::hooks::scoped(&dispatch, || {
            theme::load(slug, user.as_deref())
        })))
    }

    /// The site with the page cache `config` turns on in `cache`/pages/
    /// (ADR 0027), emptied as it opens and told of every committed write
    /// to the site's database, and with its `CDN_CACHE_TTL` whether the
    /// cache is on or off.
    pub fn with_page_cache_in(
        self,
        cache: &std::path::Path,
        config: hyscribe_config::PageCache,
    ) -> std::io::Result<Site> {
        let site = Site {
            cdn_ttl: config.cdn_ttl,
            ..self
        };
        if !config.on {
            return Ok(site);
        }
        let opened = PageCache::open(cache, &site.home, config.ttl, config.max_size)?;
        let page_cache = Arc::new(opened.hearing(site.db.clone()));
        let heard = Arc::downgrade(&page_cache);
        site.db.on_change(Box::new(move |changes| {
            if let Some(cache) = heard.upgrade() {
                cache.changed(changes);
            }
        }));
        Ok(Site {
            page_cache: Some(page_cache),
            ..site
        })
    }

    /// The page cache, when it is on.
    pub fn page_cache(&self) -> Option<Arc<PageCache>> {
        self.page_cache.clone()
    }

    /// The site with the keys and salts `wp_hash()` signs with.
    pub fn with_salts(self, salts: Vec<(&'static str, hyscribe_config::Secret)>) -> Site {
        Site { salts, ..self }
    }

    /// The site with the public users REST endpoint on or off.
    pub fn with_public_users(self, public_users: bool) -> Site {
        Site {
            public_users,
            ..self
        }
    }

    /// Which users the site shows its visitors.
    pub(crate) fn shown(&self) -> extensions::Shown {
        extensions::Shown {
            public_users: self.public_users,
            author_archives: self.author_archives,
        }
    }

    /// The site with author archives on or off.
    pub fn with_author_archives(self, author_archives: bool) -> Site {
        Site {
            author_archives,
            ..self
        }
    }

    /// The site with user switching on or off.
    pub fn with_user_switching(self, user_switching: bool) -> Site {
        Site {
            user_switching,
            ..self
        }
    }

    /// The site with the capability constants of the configuration.
    pub fn with_constants(self, constants: hyscribe_config::Constants) -> Site {
        Site { constants, ..self }
    }

    /// The site with the login rate limits of the configuration.
    pub fn with_login_limits(self, limits: hyscribe_config::LoginLimits) -> Site {
        Site {
            limiter: Arc::new(login::limits::Limiter::new(limits)),
            ..self
        }
    }

    /// The site with its uploads folder, or its bucket, whose public URL
    /// is the address of every upload (S3 Uploads' `baseurl`).
    pub fn with_uploads(mut self, uploads: Uploads) -> Site {
        if let Some(url) = uploads.public_url() {
            self.urls.push(("upload_url_path", url));
        }
        Site {
            uploads: Some(Arc::new(uploads)),
            ..self
        }
    }

    /// The site whose plugins are installed in `plugins` and whose themes
    /// are installed in `themes`, its extensions given no constants: for
    /// tests, the service builds its runtime with [`Site::with_runtime`].
    #[cfg(test)]
    pub(crate) fn with_extensions(
        self,
        plugins: &std::path::Path,
        themes: &std::path::Path,
    ) -> Site {
        self.with_runtime(hyscribe_ext::Runtime::new(plugins, themes))
    }

    /// The site whose extensions are run by `runtime`, which other sites
    /// of a test share: what it compiled stays compiled.
    #[cfg(test)]
    pub(crate) fn with_shared_runtime(self, runtime: Arc<hyscribe_ext::Runtime>) -> Site {
        Site {
            extensions: Some(runtime),
            ..self
        }
    }

    /// The site whose extensions `runtime` runs.
    pub fn with_runtime(self, runtime: hyscribe_ext::Runtime) -> Site {
        Site {
            extensions: Some(Arc::new(runtime)),
            ..self
        }
    }

    /// The site whose registry files are kept in `folder`, verified
    /// against `roots`; tests pass their own roots, never configuration.
    pub fn with_registry(
        self,
        folder: &std::path::Path,
        roots: Vec<hyscribe_ext::signature::PublicKey>,
    ) -> Site {
        Site {
            registry: Some(Arc::new((folder.to_path_buf(), roots))),
            ..self
        }
    }

    /// The site that installs plugins from hs-admin (ADR 0024's 2026-12-09
    /// amendment) with `install`; none while `EXTENSION_BROWSER_INSTALL` is off.
    pub fn with_browser_install(self, install: Option<BrowserInstall>) -> Site {
        Site {
            browser_install: install.map(Arc::new),
            ..self
        }
    }

    /// The site of the installation `install` describes.
    pub fn with_install(self, install: Install) -> Site {
        Site {
            install: Arc::new(install),
            ..self
        }
    }

    /// `UPLOAD_MAX_SIZE`, 0 without an uploads folder.
    fn upload_max(&self) -> u64 {
        self.uploads
            .as_ref()
            .map_or(0, |uploads| uploads.max_size())
    }

    /// The site behind a proxy, whose `X-Forwarded-For` is believed from
    /// the `trusted` peers only, or not behind one.
    pub fn with_proxy(self, trusted: Option<Vec<hyscribe_config::proxies::Cidr>>) -> Site {
        Site {
            proxies: trusted.map(Into::into),
            ..self
        }
    }

    /// The site whose requests are cut off after `limit`.
    pub fn with_time_limit(self, limit: Duration) -> Site {
        Site {
            time_limit: limit,
            ..self
        }
    }

    /// The site in primary mode, keeping login sessions in `sessions`.
    pub fn with_sessions(self, sessions: hyscribe_auth::sessions::Sessions) -> Site {
        Site {
            sessions: Some(Arc::new(sessions)),
            ..self
        }
    }

    /// The site with the outbound client, none while `HTTP_OUTBOUND` is off.
    pub fn with_fetch(self, fetch: Option<hyscribe_fetch::Client>) -> Site {
        let fetch = fetch.map(Arc::new);
        Site { fetch, ..self }
    }

    /// The site with the hosts the RSS block may fetch from.
    pub fn with_feed_hosts(self, hosts: &[String]) -> Site {
        let hosts = hosts.iter().map(|host| host.as_bytes().to_vec()).collect();
        Site {
            feed_hosts: Arc::new(hosts),
            ..self
        }
    }

    /// The site with the hosts embeds may fetch from.
    pub fn with_embed_hosts(self, providers: bool, hosts: &[String]) -> Site {
        let hosts = hosts.iter().map(|host| host.as_bytes().to_vec()).collect();
        let embed_hosts = Arc::new(hyscribe_render::site::EmbedHosts { providers, hosts });
        Site {
            embed_hosts,
            ..self
        }
    }

    /// The site with the mail transport of `mail` and `hooks`, and what
    /// the start log says of it (ADR 0016).
    pub fn with_mail(
        self,
        mail: &hyscribe_config::Mail,
        hooks: Arc<dyn hyscribe_mail::Hooks>,
    ) -> (Site, String) {
        let (mailer, line) = hyscribe_mail::Mailer::new(mail, self.home.as_bytes(), hooks);
        let mailer = Arc::new(mailer);
        (Site { mailer, ..self }, line)
    }

    /// The mail transport, which a cron event's extensions mail through.
    pub fn mailer(&self) -> Arc<hyscribe_mail::Mailer> {
        Arc::clone(&self.mailer)
    }

    /// The site with the writer `Writer::open` gave (none in shadow mode),
    /// which takes the addresses the configuration sets.
    pub fn with_writer(self, writer: Option<hyscribe_db::Writer>) -> Site {
        let urls = URL_CONSTANTS
            .into_iter()
            .filter(|(_, constant)| self.defined.contains(constant))
            .map(|(name, _)| (name, self.option(name)))
            .collect();
        let writer = writer.map(|writer| Arc::new(writer.with_urls(urls)));
        Site { writer, ..self }
    }

    /// The site whose extensions run their statements outside actions on
    /// database accounts of their own (ADR 0025): each active extension's
    /// made again for the grants approved, every other installed one's
    /// dropped. It answers the log's lines of those that failed.
    pub async fn with_accounts(self, accounts: Option<hyscribe_db::Accounts>) -> (Site, String) {
        let mut lines = String::new();
        if let (Some(accounts), Some(runtime)) = (&accounts, &self.extensions) {
            let stored = self.options.get("active_plugins").map(Vec::as_slice);
            let listed = hyscribe_admin::plugins::option_array(stored).unwrap_or_default();
            let active = extensions::files(&listed);
            for installed in hyscribe_ext::installed::list(runtime.plugins()) {
                let replaces = installed.manifest.replaces.as_ref();
                let on = replaces.is_some_and(|file| active.contains(file));
                let granted = on.then(|| hyscribe_ext::decisions::effective(&installed));
                let granted = granted.and_then(|granted| granted.ok().flatten());
                let tables = granted.map(|(grants, _)| grants.database);
                let id = &installed.manifest.id;
                let made = extensions::account(accounts, id, &tables.unwrap_or_default()).await;
                if let Err(why) = made {
                    lines.push_str(&format!("extension {id}: no database account: {why}\n"));
                }
            }
        }
        let accounts = accounts.map(Arc::new);
        (Site { accounts, ..self }, lines)
    }

    /// The writer, with the configured addresses, for the service's tasks.
    pub fn writer(&self) -> Option<Arc<hyscribe_db::Writer>> {
        self.writer.clone()
    }

    /// `blog_public`: whether search engines may index the site.
    fn public(&self) -> bool {
        !Value::String(self.raw_option("blog_public").to_vec()).is_empty()
    }

    /// `wp_salt( $scheme )`: the configured keys and salts, else `option`'s.
    fn salt(&self, scheme: &str, option: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
        hyscribe_auth::wp_salt(scheme, &self.salt_constants(), option)
    }

    /// The configured keys and salts, as `wp_salt()` reads the constants.
    fn salt_constants(&self) -> Vec<(&str, &[u8])> {
        constants_of(&self.salts)
    }

    /// The configured `SECRET_KEY` where `wp_salt()` takes it.
    fn secret_key(&self) -> Option<hyscribe_config::Secret> {
        secret_key(&self.salts)
    }

    /// The keys and salts `wp_salt()` can find neither in the configuration
    /// nor in the loaded options: the names, never a value.
    pub fn missing_salts(&self) -> Vec<&'static str> {
        hyscribe_auth::missing_salts(&self.salt_constants(), |name| {
            self.options.get(name).cloned()
        })
    }

    /// [`missing_salts`] with `option` answering the stored options, for a
    /// login refused for want of one: [`missing_salts_warning`]'s line the
    /// first time, then `None`, so the reason prints once and not on every
    /// try.
    pub(crate) fn missing_salts_once(
        &self,
        option: impl Fn(&str) -> Option<Vec<u8>>,
    ) -> Option<String> {
        let names = hyscribe_auth::missing_salts(&self.salt_constants(), option);
        missing_salts_warning(&names).filter(|_| {
            !self
                .salt_warning
                .swap(true, std::sync::atomic::Ordering::Relaxed)
        })
    }

    /// The permalink options.
    fn permalinks(&self) -> Permalinks {
        Permalinks::new(
            &self.option("permalink_structure"),
            &self.option("category_base"),
            &self.option("tag_base"),
        )
    }

    /// `home` without its folder, as `redirect_canonical()` builds a
    /// location from: a requested path already starts with the folder.
    fn origin(&self) -> &str {
        self.home
            .strip_suffix(home_path(&self.home))
            .unwrap_or(&self.home)
    }

    /// The sizes `add_image_size()` added: the active theme's, from its
    /// setup, then the extensions' from `init`, as `after_setup_theme` runs
    /// before `init`; at most 32 among them.
    pub(crate) fn added_image_sizes(&self) -> Vec<hyscribe_model::image_sizes::AddedSize> {
        let Some(running) = &self.running else {
            return Vec::new();
        };
        extensions::merged_image_sizes(running, &mut std::io::stderr())
    }

    /// Their names.
    pub(crate) fn added_image_names(&self) -> Vec<String> {
        let added = self.added_image_sizes().into_iter();
        added.map(|size| size.name).collect()
    }

    /// The rewrite rules for the permalink options as they are now, with
    /// the running extensions' own.
    fn build_rewriter(&mut self) {
        let running = self.running.as_ref();
        let registered = running.map(|running| rewrite::registered(&running.request.rewritten()));
        let registered = registered.unwrap_or_default();
        let base = hyscribe_render::rewrite_rules::random_base(self.raw_option("wp_random_base"));
        let types = running.map(|running| random::rule_types(running.request.post_types()));
        let types = types.unwrap_or_default();
        // `get_option()` runs `_wp_filter_taxonomy_base()` on both bases.
        let taxonomy = |name| hyscribe_render::rewrite_rules::taxonomy_base(self.raw_option(name));
        let (category_base, tag_base) = (taxonomy("category_base"), taxonomy("tag_base"));
        let build = || {
            let enabled = hyscribe_write::rewrite::random_enabled();
            self.compiled.rewriter(&rewrite::Settings {
                structure: &self.option("permalink_structure"),
                category_base: &category_base,
                tag_base: &tag_base,
                page_on_front: &self.option("page_on_front"),
                home_path: home_path(&self.home),
                registered: &registered,
                random_base: enabled.then_some(base.as_str()),
                random_types: &types,
            })
        };
        // The extensions' filters on the random rules run in the request's scope.
        let rewriter = match running {
            Some(running) => hyscribe_model::hooks::scoped(&extensions::dispatch(running), || {
                built_where_callbacks_may_block(&build)
            }),
            None => build(),
        };
        self.rewriter = rewriter;
    }

    fn option(&self, name: &str) -> String {
        String::from_utf8_lossy(self.raw_option(name)).into_owned()
    }

    fn raw_option(&self, name: &str) -> &[u8] {
        let stored = self.options.get(name).map(Vec::as_slice);
        self.url(name).or(stored).unwrap_or_default()
    }

    /// The option `name` as `get_option()` finds it, for a name no literal
    /// of the code gives (`{taxonomy}_children`): the loaded set, or by name
    /// where its row is stored with autoload off.
    pub(crate) async fn option_by_name(&self, name: &str) -> Result<Option<Vec<u8>>, DbError> {
        if let Some(laid) = self.previewed(name) {
            return Ok(Some(laid.to_vec()));
        }
        match self.options.get(name) {
            Some(value) => Ok(Some(value.clone())),
            None => self.db.option(name).await,
        }
    }

    /// The value a Customizer preview lays over the option `name`.
    pub(crate) fn previewed(&self, name: &str) -> Option<&[u8]> {
        self.overlay.get().and_then(|overlay| overlay.get(name))
    }

    /// The Additional CSS a preview carries, once the render began.
    pub(crate) fn previewed_css(&self) -> Option<&[u8]> {
        self.overlay.get().and_then(customize_preview::Overlay::css)
    }

    /// The menus and items a preview changes, once the render began.
    pub(crate) fn previewed_menus(&self) -> Option<&customize_preview::menus::Previewed> {
        self.overlay
            .get()
            .and_then(customize_preview::Overlay::menus)
    }

    /// Whether a preview's values are laid over the options now.
    pub(crate) fn previewed_live(&self) -> bool {
        self.overlay
            .get()
            .is_some_and(customize_preview::Overlay::is_live)
    }

    /// The site as the database has it, without the preview's values.
    pub(crate) fn without_preview(&self) -> Site {
        Site {
            overlay: Arc::default(),
            ..self.clone()
        }
    }

    /// The theme mods `stored` once the preview's values are over them.
    pub(crate) fn previewed_mods(&self, stored: &[(Key, Value)]) -> Option<Vec<(Key, Value)>> {
        self.overlay.get()?.patched_mods(stored)
    }

    /// What replaces the stored option `name` for this request: the address
    /// a configured constant sets, else the value a Customizer preview lays
    /// over it.
    fn url(&self, name: &str) -> Option<&[u8]> {
        let configured = self.urls.iter().find(|(option, _)| *option == name);
        match configured {
            Some((_, url)) => Some(url),
            None => self.previewed(name),
        }
    }

    /// The site's time zone, `wp_timezone()`.
    fn zone(&self) -> Zone {
        date::site_zone(
            self.raw_option("timezone_string"),
            self.raw_option("gmt_offset"),
        )
    }

    /// The page on the front page, if any.
    fn front_page(&self) -> Option<u64> {
        link::front_page(
            self.raw_option("show_on_front"),
            self.raw_option("page_on_front"),
        )
    }

    /// `is_front_page()` for the posts listed on the home page.
    fn posts_on_front(&self) -> bool {
        self.raw_option("show_on_front") == b"posts"
    }

    /// `page_for_posts` when the front shows a page: the page that lists
    /// the posts.
    fn posts_page(&self) -> Option<u64> {
        link::front_page(
            self.raw_option("show_on_front"),
            self.raw_option("page_for_posts"),
        )
        .filter(|&id| id != 0)
    }

    /// The site title, as `get_bloginfo( 'name', 'display' )` returns it.
    fn name(&self) -> String {
        self.bloginfo_display("blogname")
    }

    /// The site's tagline, as `get_bloginfo( 'description', 'display' )`
    /// returns it.
    fn tagline(&self) -> String {
        self.bloginfo_display("blogdescription")
    }

    /// An option as `get_bloginfo( $show, 'display' )` returns it.
    fn bloginfo_display(&self, option: &str) -> String {
        bloginfo_display(&self.option(option))
    }

    /// `get_permalink( $post )`; see [`Site::links`].
    async fn permalink(self: &Arc<Self>, post: &Post) -> String {
        self.permalink_for(post, None).await
    }

    /// `get_permalink( $post )` as `viewer` sees it: a private post or
    /// attachment they may read gets its pretty link, and an attachment's
    /// private parent is checked against them.
    async fn permalink_for(
        self: &Arc<Self>,
        post: &Post,
        viewer: Option<&Arc<viewer::Viewer>>,
    ) -> String {
        let links = self.links_for(vec![post.clone()], viewer).await;
        links.into_iter().next().unwrap_or_default()
    }

    /// `get_permalink()` of each of `posts`. Pretty links read what they
    /// name on one blocking task, as rendering reads; when a read fails,
    /// or under plain permalinks, they are the plain links, which always
    /// resolve.
    async fn links(self: &Arc<Self>, posts: Vec<Post>) -> Vec<String> {
        self.links_for(posts, None).await
    }

    async fn links_for(
        self: &Arc<Self>,
        posts: Vec<Post>,
        viewer: Option<&Arc<viewer::Viewer>>,
    ) -> Vec<String> {
        let plain: Vec<String> = posts
            .iter()
            .map(|post| {
                lossy(&link::permalink(
                    self.home.as_bytes(),
                    self.front_page(),
                    post,
                ))
            })
            .collect();
        // An extension's type's plain link is its query var's.
        let types = &self.rewriter.post_types;
        let registered = posts
            .iter()
            .any(|p| types.iter().any(|k| k.name == p.post_type));
        let needed = registered || self.permalinks().pretty();
        let viewer = viewer.cloned();
        self.read_as(needed, viewer, plain, move |reads| {
            posts
                .iter()
                .map(|post| lossy(&permalinks::permalink(reads, post)))
                .collect()
        })
        .await
    }

    /// `get_term_link()` of each of `terms` of `taxonomy`; see [`Site::links`].
    async fn term_links(self: &Arc<Self>, taxonomy: &str, terms: Vec<Term>) -> Vec<String> {
        let plain: Vec<String> = terms
            .iter()
            .map(|term| lossy(&link::term_link(self.home.as_bytes(), taxonomy, term)))
            .collect();
        let registered = self.rewriter.taxonomy(taxonomy).is_some();
        let needed = registered || self.permalinks().pretty();
        let taxonomy = taxonomy.to_string();
        self.read_if(needed, plain, move |reads| {
            terms
                .iter()
                .map(|term| lossy(&permalinks::term_link(reads, &taxonomy, term)))
                .collect()
        })
        .await
    }

    /// When an answer that starts now is no longer waited for.
    pub(crate) fn deadline(&self) -> std::time::Instant {
        std::time::Instant::now() + self.time_limit
    }

    /// What `read` gives on a blocking thread as `viewer`, whatever the
    /// permalinks, or the first database error a read met; `lost` if the task
    /// is lost.
    async fn read_through<T: Send + 'static>(
        self: &Arc<Self>,
        viewer: Option<&Arc<viewer::Viewer>>,
        lost: T,
        read: impl FnOnce(&Reads) -> T + Send + 'static,
    ) -> Result<T, DbError> {
        let (site, viewer) = (Arc::clone(self), viewer.cloned());
        tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
            let mut reads = Reads::new(&site, tokio::runtime::Handle::current());
            reads.read_as(viewer);
            let value = read(&reads);
            reads.finish().map(|()| value)
        }))
        .await
        .unwrap_or(Ok(lost))
    }

    /// `read`'s result under pretty permalinks, or `plain` without them or
    /// when a read fails.
    async fn read<T: Clone + Send + 'static>(
        self: &Arc<Self>,
        plain: T,
        read: impl FnOnce(&Reads) -> T + Send + 'static,
    ) -> T {
        self.read_if(self.permalinks().pretty(), plain, read).await
    }

    /// `read`'s result when `needed`, else `plain`, as when a read fails.
    async fn read_if<T: Clone + Send + 'static>(
        self: &Arc<Self>,
        needed: bool,
        plain: T,
        read: impl FnOnce(&Reads) -> T + Send + 'static,
    ) -> T {
        self.read_as(needed, None, plain, read).await
    }

    /// [`Site::read_if`] reading capabilities as `viewer`.
    async fn read_as<T: Clone + Send + 'static>(
        self: &Arc<Self>,
        needed: bool,
        viewer: Option<Arc<viewer::Viewer>>,
        plain: T,
        read: impl FnOnce(&Reads) -> T + Send + 'static,
    ) -> T {
        if !needed {
            return plain;
        }
        let (site, fallback) = (Arc::clone(self), plain.clone());
        tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
            let mut reads = Reads::new(&site, tokio::runtime::Handle::current());
            reads.read_as(viewer);
            let value = read(&reads);
            reads.finish().map_or(fallback, |()| value)
        }))
        .await
        .unwrap_or(plain)
    }
}

/// The router [`serve`] runs: each request sees the site as the database
/// has it now (ADR 0012).
fn live(site: Arc<Site>) -> Router {
    let limit = upload_limit(&site);
    let time = site.time_limit;
    let cache = (site.page_cache.clone(), site.cdn_ttl);
    let statics = files::Statics::new(Arc::clone(&site), files::FOLDER_TTL);
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let routes = in_turns(
        Router::new().fallback(current).with_state(site),
        requests_at_once(cpus),
    );
    let routes = cached(routes, cache);
    layered(routes, limit, time, statics)
}

/// `routes` behind the page cache, when there is one: inside the time limit,
/// before any database work; and inside it, with a `CDN_CACHE_TTL`, what
/// tells a shared cache in front which answers it may keep.
fn cached(routes: Router, (cache, cdn_ttl): (Option<Arc<PageCache>>, Option<u32>)) -> Router {
    let routes = match cdn_ttl.and_then(page_cache::shared_headers) {
        Some(headers) => routes.layer(axum::middleware::from_fn_with_state(
            headers,
            page_cache::shared,
        )),
        None => routes,
    };
    match cache {
        Some(cache) => routes.layer(axum::middleware::from_fn_with_state(
            cache,
            page_cache::serve,
        )),
        None => routes,
    }
}

/// Requests answered at once on `cpus`. Each holds its page's memory and
/// several threads, so more at once take more memory and serve no more
/// (ADR 0028, amended).
fn requests_at_once(cpus: usize) -> usize {
    cpus.saturating_mul(2).clamp(8, 64)
}

/// The most read connections one process opens for requests. Two processes
/// on one database, each with these, its unlimited pool of 2, its writer's
/// 8 and 3 for each extension's account (2 and its watchdog), take 108 with
/// four accounts each, which leaves over a quarter of a server's default
/// `max_connections` of 151 to PHP and other clients.
const MAX_READ_CONNECTIONS: u32 = 32;

/// The read connections of requests on `cpus`: one for each request
/// answered at once, at most [`MAX_READ_CONNECTIONS`].
pub fn read_connections(cpus: usize) -> u32 {
    let at_once = u32::try_from(requests_at_once(cpus));
    at_once.map_or(MAX_READ_CONNECTIONS, |n| n.min(MAX_READ_CONNECTIONS))
}

/// `routes` answering at most `limit` requests at once; the others wait
/// within their time limit, first come first served. It goes inside
/// [`cached`] and [`layered`], so that a cached page, a file or a body
/// still arriving takes no turn.
fn in_turns(routes: Router, limit: usize) -> Router {
    routes.layer(axum::middleware::from_fn_with_state(
        Arc::new(Semaphore::new(limit)),
        in_turn,
    ))
}

/// A request answered once it has a turn, which it gives back when it is
/// answered or dropped.
async fn in_turn(
    State(turns): State<Arc<Semaphore>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let _turn = turns.acquire_owned().await;
    next.run(request).await
}

/// The router for `site` as it is, whatever the database holds now.
/// With `HYSCRIBE_TEST_PAGE_CACHE=check`, every cacheable answer is stored
/// in a page cache of its own and served as read back (ADR 0027).
#[cfg(test)]
fn router(site: Arc<Site>) -> Router {
    let limit = upload_limit(&site);
    let time = site.time_limit;
    let cache = (page_cache::tests::from_env(&site), site.cdn_ttl);
    let statics = files::Statics::new(Arc::clone(&site), files::FOLDER_TTL);
    let routes = cached(Router::new().fallback(page).with_state(site), cache);
    layered(routes, limit, time, statics)
}

/// The body an upload may send: `UPLOAD_MAX_SIZE` and its form around it.
fn upload_limit(site: &Site) -> usize {
    let max = site.upload_max();
    usize::try_from(max)
        .unwrap_or(usize::MAX)
        .saturating_add(FORM_ALLOWANCE)
}

/// `router` inside the limits and headers every answer has. A static file is
/// sent before the body and time limits: it has no body to read, and the
/// site is not loaded for it.
fn layered(
    router: Router,
    upload_limit: usize,
    time_limit: Duration,
    statics: Arc<files::Statics>,
) -> Router {
    router
        .layer(axum::extract::DefaultBodyLimit::disable())
        .layer(axum::middleware::from_fn_with_state(
            time_limit,
            time_limited,
        ))
        .layer(axum::middleware::from_fn_with_state(
            (upload_limit, Turns::new(), time_limit),
            body_limit,
        ))
        .layer(axum::middleware::from_fn_with_state(statics, files::fast))
        .layer(axum::middleware::from_fn(request_line_limit))
        .layer(axum::middleware::from_fn(not_handled))
        .layer(axum::middleware::map_response(security_headers))
}

/// The title of the page a `501` without a body gets.
const NOT_HANDLED_TITLE: &str = "Not handled by HyScribe";

/// Its message, HTML.
const NOT_HANDLED: &str = "<p>HyScribe does not handle this request yet, so it changed nothing.</p><p>PHP WordPress handles it over the same database. See <a href=\"https://github.com/hyscaler/HyScribe/blob/main/docs/operators/not-supported.md\">what HyScribe does not support yet</a>.</p>";

/// The page of a request HyScribe does not handle, in `wp_die()`'s look;
/// an extension's `not_handled()` sends it too.
pub(crate) fn not_handled_page() -> Vec<u8> {
    hyscribe_admin::die::page_with_back_link(false, NOT_HANDLED_TITLE, NOT_HANDLED)
}

/// A `501` with nothing to say, the answer to what HyScribe does not
/// handle yet, as a page in `wp_die()`'s look that says so, never cached
/// (`nocache_headers()`): a browser shows it, where it saves an empty
/// answer of no type as a file. A `501` with a body or a type of its own,
/// or one a script asked for ([`for_scripts`]), is left as it is.
async fn not_handled(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    use axum::body::HttpBody;
    let scripts = for_scripts(request.uri());
    let mut response = next.run(request).await;
    // `application/octet-stream` is what axum gives bytes of no type.
    let untyped = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_none_or(|kind| kind == "application/octet-stream");
    let bare = response.body().size_hint().exact() == Some(0) && untyped;
    if scripts || response.status() != StatusCode::NOT_IMPLEMENTED || !bare {
        return response;
    }
    let page = not_handled_page();
    let headers = response.headers_mut();
    headers.remove(header::CONTENT_LENGTH);
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=UTF-8"),
    );
    *response.body_mut() = axum::body::Body::from(page);
    uncached(response, true)
}

/// Whether `uri` is one a script reads, not a page a browser shows: the
/// REST API (`/wp-json/` or `?rest_route=`), `admin-ajax.php`,
/// `async-upload.php`, XML-RPC and `wp-cron.php`.
fn for_scripts(uri: &Uri) -> bool {
    let path = uri.path();
    let file = path.rsplit('/').next().unwrap_or_default();
    let file = file.trim_end_matches(".php");
    let rest_route = uri.query().is_some_and(|query| {
        hyscribe_phpser::parse_str(query.as_bytes())
            .get_str("rest_route")
            .is_some()
    });
    rest_route
        || path.split('/').any(|part| part == "wp-json")
        || matches!(file, "admin-ajax" | "async-upload" | "xmlrpc" | "wp-cron")
}

/// What an upload's form may add to its file.
const FORM_ALLOWANCE: usize = 1 << 20;

/// The body any other request may send, axum's default.
const BODY_LIMIT: usize = 2 << 20;

/// Uploads whose bodies are read at once; more wait, so the memory bodies
/// take stays bounded.
const UPLOADS_AT_ONCE: usize = 16;

/// The KiB those bodies may come to together, by the length each names, or
/// the longest it may be. A longer one takes them all.
const UPLOAD_ROOM: u32 = 256 << 10;

/// The bytes of JSON bodies answered at once, as their values take many
/// times what they are written in; more wait. One of at most
/// [`SMALL_JSON`] waits for none.
const JSON_AT_ONCE: usize = 4 << 20;
const SMALL_JSON: usize = 64 << 10;

/// The turns bodies wait for.
#[derive(Clone)]
struct Turns {
    /// Of [`UPLOADS_AT_ONCE`].
    uploads: Arc<Semaphore>,
    /// Of [`UPLOAD_ROOM`].
    room: Arc<Semaphore>,
    /// Of [`JSON_AT_ONCE`].
    json: Arc<Semaphore>,
}

impl Turns {
    /// The turn of an upload whose body takes `len` bytes, held until it is
    /// answered.
    async fn upload(self, len: usize) -> Option<[OwnedSemaphorePermit; 2]> {
        let share = u32::try_from(len.div_ceil(1 << 10)).unwrap_or(u32::MAX);
        let turn = self.uploads.acquire_owned().await.ok()?;
        let room = self.room.acquire_many_owned(share.min(UPLOAD_ROOM));
        Some([turn, room.await.ok()?])
    }

    fn new() -> Turns {
        Turns {
            uploads: Arc::new(Semaphore::new(UPLOADS_AT_ONCE)),
            room: Arc::new(Semaphore::new(UPLOAD_ROOM as usize)),
            json: Arc::new(Semaphore::new(JSON_AT_ONCE)),
        }
    }
}

/// Whether an upload's route reads a body of the type `kind` into values, not as a file.
fn is_form(kind: Option<&[u8]>) -> bool {
    let kind = kind.unwrap_or_default();
    let media = kind.split(|&b| b == b';').next().unwrap_or_default();
    let media = media.trim_ascii();
    media.is_empty()
        || media.eq_ignore_ascii_case(b"application/x-www-form-urlencoded")
        || hyscribe_rest::is_json_media_type(kind)
}

/// Makes room in `whole`, of at most `limit` bytes, for a piece of `piece`.
/// Past 1 MiB it is room for all the rest: a buffer that grows by doubling
/// is held twice as it is moved.
fn make_room(whole: &mut Vec<u8>, piece: usize, limit: usize) -> Option<()> {
    let held = whole.len();
    if whole.capacity() - held >= piece {
        return Some(());
    }
    let rest = match held > 1 << 20 {
        true => limit - held,
        false => piece.max(held),
    };
    let all = whole.try_reserve_exact(rest);
    all.or_else(|_| whole.try_reserve(piece)).ok()
}

/// `body` in one piece of at most `limit` bytes, `None` past them or when
/// it fails. axum's `to_bytes` holds a body twice as it joins its pieces.
async fn whole(body: axum::body::Body, limit: usize) -> Option<axum::body::Bytes> {
    use axum::body::HttpBody as _;
    use futures_util::StreamExt as _;
    let sent = body.size_hint().exact().unwrap_or(0);
    let sent = usize::try_from(sent).ok().filter(|&sent| sent <= limit)?;
    // A length the client names, so memory it cannot have is no abort.
    let mut whole = Vec::new();
    whole.try_reserve_exact(sent).ok()?;
    let mut pieces = body.into_data_stream();
    while let Some(piece) = pieces.next().await {
        let piece = piece.ok()?;
        let refused = piece.len() > limit - whole.len()
            || make_room(&mut whole, piece.len(), limit).is_none();
        if refused {
            return None;
        }
        whole.extend_from_slice(&piece);
    }
    Some(whole.into())
}

/// The body read before the route sees it, before its time limit starts:
/// an upload's, or any `multipart/form-data` body's, up to `upload_limit`,
/// one at a time of [`UPLOADS_AT_ONCE`] with room of [`UPLOAD_ROOM`]
/// (waiting at most `time_limit` for its turn, else 503), any other's up to [`BODY_LIMIT`]. A form or JSON
/// sent to an upload's route is held to PHP's default `post_max_size`. A longer
/// body is refused with 413 as soon as it passes the limit, never buffered whole.
async fn body_limit(
    State((upload_limit, turns, time_limit)): State<(usize, Turns, Duration)>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let kind = request.headers().get(header::CONTENT_TYPE);
    let kind = kind.map(HeaderValue::as_bytes);
    let multipart = kind.is_some_and(|kind| multipart::boundary(kind).is_some());
    let upload = uploads::takes_upload(request.uri()) || multipart;
    let json = kind.is_some_and(hyscribe_rest::is_json_media_type);
    let limit = match upload {
        true if !multipart && is_form(kind) => upload_limit.min(multipart::MAX_FORM),
        true => upload_limit,
        false => BODY_LIMIT,
    };
    let (parts, body) = request.into_parts();
    let named = axum::body::HttpBody::size_hint(&body).exact();
    let len = named.map_or(limit, |len| usize::try_from(len).unwrap_or(usize::MAX));
    if len > limit {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let _permit = match upload {
        true => match tokio::time::timeout(time_limit, turns.clone().upload(len)).await {
            Ok(permit) => permit,
            Err(_) => return unavailable(),
        },
        false => None,
    };
    let Some(bytes) = whole(body, limit).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let _json = match json && bytes.len() > SMALL_JSON {
        true => {
            let share = u32::try_from(bytes.len().min(JSON_AT_ONCE)).unwrap_or(u32::MAX);
            let turn = turns.json.acquire_many_owned(share);
            match tokio::time::timeout(time_limit, turn).await {
                Ok(permit) => permit.ok(),
                Err(_) => return unavailable(),
            }
        }
        false => None,
    };
    let request = axum::extract::Request::from_parts(parts, bytes.into());
    next.run(request).await
}

/// [`page`] for the site as the database has it now.
async fn current(
    State(site): State<Arc<Site>>,
    method: axum::http::Method,
    uri: Uri,
    headers: HeaderMap,
    query: Query<HashMap<String, String>>,
    peer: Option<axum::Extension<Peer>>,
    body: axum::body::Bytes,
) -> Response {
    match site.reloaded().await {
        Ok(now) => {
            let now = admin::saves::themes::checked(now).await;
            // `wp-admin/admin.php` of every screen but admin-ajax.php.
            let path = under_folder(home_path(&now.option("siteurl")), uri.path()).unwrap_or("/");
            let now = if admin::is_admin(path) && path != "/hs-admin/admin-ajax" {
                admin::next_load(now).await
            } else {
                now
            };
            extensions::upgrade(&now);
            // The extensions answer the hooks of the request's work (ADR 0022).
            let siteurl = now.option("siteurl");
            let path = under_folder(home_path(&siteurl), uri.path()).unwrap_or("/");
            let running = extensions::request(&now, path);
            if let Some(running) = &running {
                let peer = peer.as_ref().map(|axum::Extension(Peer(ip))| *ip);
                running
                    .viewer
                    .visited(extensions::Visit::of(&now, &headers, peer));
            }
            // `determine_locale()` reads the user's locale for such a query.
            let user_locale = query.get("_locale").is_some_and(|locale| locale == "user")
                && preview_nonce::json_request(&headers);
            if let Some(running) = running.as_ref().filter(|_| user_locale) {
                running.theme.ask_user_locale();
            }
            // A switch to a theme left for `set_up` while the extensions run
            // is followed up here when none of them does; for a site with no
            // extensions `checked` has done it already, and this finds nothing.
            let now = match &running {
                None => admin::saves::themes::followed_up(now).await,
                Some(_) => now,
            };
            let now = match &running {
                Some(running) => run_by(now, running).await,
                None => now,
            };
            let site = State(Arc::new(now));
            if let Some(running) = &running {
                running.theme.read_from(&site.0);
            }
            let setup = running.clone();
            let identified = page_cache::identified(&headers);
            let asked = Arc::clone(&site.0);
            let served = async move {
                let site = match setup {
                    Some(running) => {
                        extensions::after_setup_theme(&running.theme);
                        let site = with_default_terms(site, &running).await;
                        switched(site, running).await
                    }
                    None => site,
                };
                page(site, method, uri, headers, query, peer, body).await
            };
            let response =
                hyscribe_model::hooks::within(running.as_ref().map(extensions::dispatch), served)
                    .await;
            match running {
                Some(running) => {
                    extensions::log(&running.request.reports(), &mut std::io::stderr());
                    let response = sending::finished(&asked, &running, identified, response);
                    extensions::shutdown(running, asked);
                    response
                }
                None => response,
            }
        }
        Err(err) => html(database_error(&site, &err)),
    }
}

/// The site as `running`'s request serves it: a block theme's global styles
/// resolved again where an extension has a callback on the theme JSON hooks,
/// and the extensions' rules among core's.
async fn run_by(now: Site, running: &extensions::Running) -> Site {
    let theme = match now.resolved_again(running).await {
        Some(theme) => theme,
        None => Arc::clone(&now.theme),
    };
    let mut now = Site {
        db: running.db.clone(),
        running: Some(running.clone()),
        theme,
        ..now
    };
    now.build_rewriter();
    now
}

/// The site once the default terms of `running`'s taxonomies are there, read
/// again where one was written.
async fn with_default_terms(
    site: State<Arc<Site>>,
    running: &extensions::Running,
) -> State<Arc<Site>> {
    let Some(fresh) = extensions::default_terms(&site.0, running).await else {
        return site;
    };
    let fresh = State(Arc::new(run_by(fresh, running).await));
    running.theme.read_from(&fresh.0);
    fresh
}

/// The site once `check_theme_switched()` followed up a switch to an
/// installed theme, with the menus and sidebars its setup registered.
async fn switched(site: State<Arc<Site>>, running: extensions::Running) -> State<Arc<Site>> {
    let (menus, sidebars) = running.theme.registered();
    let sidebars: Vec<String> = sidebars
        .iter()
        .map(|sidebar| String::from_utf8_lossy(&sidebar.id).into_owned())
        .collect();
    let registered = hyscribe_write::themes::Registered {
        menus: &menus,
        sidebars: &sidebars,
        block_theme: !running.theme.is_classic(),
    };
    let Some(fresh) = admin::saves::themes::set_up(&site.0, registered).await else {
        return site;
    };
    let fresh = State(Arc::new(run_by(fresh, &running).await));
    running.theme.read_from(&fresh.0);
    fresh
}

/// The longest request line (method, URL and protocol with their spaces)
/// Apache serves at its default `LimitRequestLine`, so the longest PHP
/// WordPress behind it is ever asked for. It also keeps every list in a
/// query string far below the values one database query can bind.
const MAX_REQUEST_LINE: usize = 8191;

/// Apache's 414 page, without the server signature it ends with.
const URI_TOO_LONG: &str =
    "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.01//EN\" \"http://www.w3.org/TR/html4/strict.dtd\">
<html><head>
<title>414 Request-URI Too Long</title>
</head><body>
<h1>Request-URI Too Long</h1>
<p>The requested URL's length exceeds the capacity
limit for this server.<br />
</p>
</body></html>
";

/// A request line longer than [`MAX_REQUEST_LINE`] gets Apache's 414.
async fn request_line_limit(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let line = request.method().as_str().len()
        + 1
        + request.uri().to_string().len()
        + 1
        + "HTTP/1.1".len();
    if line <= MAX_REQUEST_LINE {
        return next.run(request).await;
    }
    (
        StatusCode::URI_TOO_LONG,
        [(header::CONTENT_TYPE, "text/html; charset=iso-8859-1")],
        URI_TOO_LONG,
    )
        .into_response()
}

/// Connections served at once. More wait in the listen backlog, so many
/// open connections cannot take every file descriptor, which the database
/// pool needs too.
const MAX_CONNECTIONS: usize = 1024;

/// How long a client has to send a request's headers, from when the
/// connection opens or its last response ends. hyper has this default but
/// keeps it only with a timer, which `axum::serve` does not give it.
const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// How long a client has to send a request's body once its headers are in,
/// so slow clients cannot hold connections open; Apache's `RequestReadTimeout`
/// also answers 408.
const BODY_READ_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a request may run unless `REQUEST_TIME_LIMIT` says otherwise.
const DEFAULT_TIME_LIMIT: Duration = Duration::from_secs(30);

/// Serves a request within `limit`, else answers 503. What it was doing is
/// dropped: a write's transaction, not yet committed, rolls back.
async fn time_limited(
    State(limit): State<Duration>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    match tokio::time::timeout(limit, next.run(request)).await {
        Ok(response) => response,
        Err(_) => unavailable(),
    }
}

/// The answer of a request that ran out of time.
fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CONNECTION, "close")],
        "Service Unavailable",
    )
        .into_response()
}

/// Gives a request's body [`BODY_READ_TIMEOUT`] from its first read to
/// arrive, else answers 408. Its size is the route's to bound, as it reads.
async fn body_deadline(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let expired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let request = request.map(|body| {
        axum::body::Body::new(Deadline {
            body,
            sleep: None,
            expired: Arc::clone(&expired),
        })
    });
    let response = next.run(request).await;
    match expired.load(std::sync::atomic::Ordering::Relaxed) {
        true => (StatusCode::REQUEST_TIMEOUT, [(header::CONNECTION, "close")]).into_response(),
        false => response,
    }
}

/// A body that fails once [`BODY_READ_TIMEOUT`] has passed since it was
/// first read, and says so in `expired`.
struct Deadline {
    body: axum::body::Body,
    sleep: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
    expired: Arc<std::sync::atomic::AtomicBool>,
}

impl hyper::body::Body for Deadline {
    type Data = axum::body::Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>> {
        let sleep = self
            .sleep
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(BODY_READ_TIMEOUT)));
        if sleep.as_mut().poll(cx).is_ready() {
            self.expired
                .store(true, std::sync::atomic::Ordering::Relaxed);
            return std::task::Poll::Ready(Some(Err(axum::Error::new("the body took too long"))));
        }
        std::pin::Pin::new(&mut self.body).poll_frame(cx)
    }
}

/// Serves `site` on `listener` until `shutdown` completes, then finishes the
/// requests in flight.
pub async fn serve(
    listener: TcpListener,
    site: Arc<Site>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) {
    let limits = Limits::of(site.proxies.clone());
    serve_connections(listener, live(site), limits, shutdown).await;
}

/// Serves `app` as [`serve`] serves a site, with its own headers: setup
/// mode's wizard, before there is a site.
pub async fn serve_app(
    listener: TcpListener,
    app: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) {
    serve_connections(listener, app, Limits::of(None), shutdown).await;
}

/// The connections [`serve_connections`] holds open at once.
pub(crate) struct Limits {
    /// In all.
    connections: usize,
    /// From one address that is counted.
    per_address: usize,
    /// Whether an address is shared by many clients, and not counted.
    shared: Box<dyn Fn(std::net::IpAddr) -> bool + Send + Sync>,
}

impl Limits {
    /// [`MAX_CONNECTIONS`], [`connections::PER_ADDRESS`] of them from one
    /// address but those a proxy, a container's port forwarding or one of
    /// `proxies` (`TRUSTED_PROXIES` under `BEHIND_PROXY`) share.
    fn of(proxies: Option<Arc<[hyscribe_config::proxies::Cidr]>>) -> Limits {
        Limits {
            connections: MAX_CONNECTIONS,
            per_address: connections::PER_ADDRESS,
            shared: Box::new(move |ip| connections::shared(ip, proxies.as_deref())),
        }
    }

    /// `connections` in all, [`connections::PER_ADDRESS`] from one address.
    #[cfg(test)]
    fn total(connections: usize) -> Limits {
        Limits {
            connections,
            ..Limits::of(None)
        }
    }
}

/// [`serve`] within `limits`; a connection past its address's share is
/// closed at once, and one whose client takes nothing of its answer for
/// [`connections::WRITE_TIMEOUT`] is closed then.
async fn serve_connections(
    mut listener: TcpListener,
    app: Router,
    limits: Limits,
    shutdown: impl Future<Output = ()>,
) {
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(HEADER_READ_TIMEOUT);
    let app = app.layer(axum::middleware::from_fn(body_deadline));
    let permits = Arc::new(Semaphore::new(limits.connections));
    let addresses = Arc::new(connections::Addresses::default());
    let graceful = GracefulShutdown::new();
    let mut shutdown = std::pin::pin!(shutdown);
    loop {
        // axum's accept logs and retries errors such as running out of file
        // descriptors.
        let accepted = async {
            let permit = permits.clone().acquire_owned().await.ok();
            (permit, axum::serve::Listener::accept(&mut listener).await)
        };
        let (permit, (stream, addr)) = tokio::select! {
            accepted = accepted => accepted,
            () = &mut shutdown => break,
        };
        let ip = addr.ip();
        let counted = match (limits.shared)(ip) {
            true => None,
            // Past its share it is dropped, closed before it is read.
            false => match addresses.admit(ip, limits.per_address) {
                Some(counted) => Some(counted),
                None => continue,
            },
        };
        let service = app.clone().layer(axum::Extension(Peer(ip)));
        let stream = connections::Stalling::new(stream, connections::WRITE_TIMEOUT);
        let connection = graceful
            .watch(http.serve_connection(TokioIo::new(stream), TowerToHyperService::new(service)));
        tokio::spawn(async move {
            let _ = connection.await;
            drop((permit, counted));
        });
    }
    // New clients are refused at once while the open connections finish.
    drop(listener);
    graceful.shutdown().await;
}

/// Embed pages are made to be framed by other sites, so they go without
/// `frame-ancestors`, as WordPress sends them. An extension's referrer
/// policy stands where it is as strict as the host's.
async fn security_headers(mut response: Response) -> Response {
    let headers = response.headers_mut();
    let embed = headers.contains_key("x-wp-embed");
    for (name, value) in SECURITY_HEADERS {
        let mut sent = headers.get_all(name).iter().peekable();
        let stands = name == "referrer-policy" && sent.peek().is_some() && {
            let strict = |value: &str| hyscribe_ext::strict_referrer(value);
            sent.all(|value| value.to_str().is_ok_and(strict))
        };
        if stands || embed && name == "content-security-policy" {
            continue;
        }
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    response
}

/// What a request gets: a page, or a permanent redirect to its canonical
/// URL.
enum Outcome {
    Page(Box<Page>),
    /// The feed of the page's posts or of comments.
    Feed(Box<Page>, feed::Feed),
    Redirect(String),
    /// A sitemap.
    Xml(Vec<u8>),
    /// `robots.txt`.
    Robots(Vec<u8>),
    /// `do_favicon()`.
    Favicon,
    /// `wp-trackback.php`: the post's ID, 0 for none, and the query's status.
    Trackback(i64, StatusCode),
    /// What an extension answered on `template_redirect`.
    Answered(Response),
    /// The status `error` asked for, with no body.
    Refused(StatusCode),
}

/// One page to render: the status, the document title, and the request
/// rendered with the first of the template slugs the theme has.
struct Page {
    status: StatusCode,
    title: DocumentTitle,
    candidates: Vec<String>,
    request: Request,
    /// It asks for a post visitors cannot see, whose redirects
    /// `redirect_canonical()` cancels.
    hidden: bool,
}

/// A page as sent: the status and the document.
struct Rendered {
    status: StatusCode,
    document: String,
}

async fn page(
    State(site): State<Arc<Site>>,
    method: axum::http::Method,
    uri: Uri,
    headers: HeaderMap,
    Query(mut query): Query<HashMap<String, String>>,
    peer: Option<axum::Extension<Peer>>,
    body: axum::body::Bytes,
) -> Response {
    // Before the method check, so a login form's POST is redirected too.
    let read = method == Method::GET || method == Method::HEAD;
    let siteurl = site.option("siteurl");
    // The site's own files, login and admin are answered by the path below
    // the home folder; a request outside it gets `/`, which none answers.
    let inner = below_folder(home_path(&siteurl), &uri);
    if let Some((status, location)) = admin_redirect(&site, inner.path(), inner.query(), read) {
        return (status, [(header::LOCATION, location)]).into_response();
    }
    let inner = in_place(inner);
    let uri = in_place(uri);
    let (head, post) = (method == Method::HEAD, method == Method::POST);
    let page_method = method == Method::GET || head || post;
    if !post && page_method {
        let now = now() as u64;
        let upload = uploads::serve::serve(&site, inner.path(), &headers, (now, head)).await;
        let file = upload
            .or_else(|| files::static_file(inner.path(), &headers, now))
            .or_else(|| files::installed_theme_file(&site, inner.path(), &headers, now))
            .or_else(|| {
                let active = site.options.get("active_plugins").map(Vec::as_slice);
                files::installed_plugin_file(&site, active, inner.path(), &headers, now)
            });
        if let Some(response) = file {
            return response;
        }
    }
    let peer = peer.map(|axum::Extension(Peer(ip))| ip);
    // `_show_post_preview()` runs on `init`, before the entry point's work.
    if inner.path() == login::PATH && page_method {
        if let Some(refused) =
            preview_nonce::refuse(&site, &headers, uri.query(), post, Entry::Page).await
        {
            return refused;
        }
        let form = if post {
            trackback::form(&headers, &body)
        } else {
            Value::Array(Vec::new())
        };
        let requested = uri.path_and_query().map_or("", |uri| uri.as_str());
        extensions::hold_login_superglobals(&site, (&headers, &body, peer), (requested, &method));
        let asked = login::Asked {
            post,
            query: uri.query().map(String::from),
            headers,
            form,
            peer,
        };
        return login::respond(&site, asked).await;
    }
    if under_folder(home_path(&siteurl), uri.path()) == Some(comment_post::PATH) {
        // Only a POST gets as far as loading WordPress.
        if post
            && let Some(refused) =
                preview_nonce::refuse(&site, &headers, uri.query(), post, Entry::Page).await
        {
            return refused;
        }
        let asked = uri.path_and_query().map_or("", |uri| uri.as_str());
        extensions::hold_superglobals(&site, (&headers, &body, peer), (asked, &method));
        let asked = comment_post::Asked {
            post,
            headers,
            body,
            peer,
        };
        return comment_post::respond(&site, asked).await;
    }
    // The loaders answer 410 whatever the method, as PHP's do.
    if let Some(loader) = loaders::Loader::at(inner.path()).filter(|_| page_method) {
        return loaders::gone(loader);
    }
    if admin::is_admin(inner.path()) && page_method {
        let ajax = inner.path() == "/hs-admin/admin-ajax";
        let entry = if ajax { Entry::Ajax } else { Entry::Page };
        if let Some(refused) =
            preview_nonce::refuse(&site, &headers, uri.query(), post, entry).await
        {
            return refused;
        }
        let package = admin::takes_package(&site, &inner);
        let max = match package {
            true => site.upload_max().min(hyscribe_ext::hyx::MAX_TOTAL),
            false => site.upload_max(),
        };
        // The Menus screen's forms are multipart, though they hold no file.
        let menus = inner.path() == "/hs-admin/nav-menus";
        let takes_files = uploads::takes_upload(&inner) || package || menus;
        // An editor lets go of its lock with a multipart body, of no file.
        let multipart = (takes_files || ajax)
            .then(|| uploads::form(&headers, &body, max))
            .flatten()
            .filter(|(_, files)| takes_files || files.is_empty());
        // A multipart POST to an extension's page, read as the front end's.
        let held = match (post, multipart.is_some(), admin::takes_page_form(&inner)) {
            (true, false, true) => extensions::form(&site, &headers, &body),
            _ => None,
        };
        let (form, files, held) = match (multipart, held) {
            (Some((form, files)), _) => (Some(form), files, None),
            (None, Some((form, files, uploads))) => {
                (Some(form), Vec::new(), Some((files, uploads)))
            }
            (None, None) => {
                // `$_POST`, unless the body is one only PHP reads.
                let form = if post {
                    trackback::form(&headers, &body)
                } else {
                    Value::Array(Vec::new())
                };
                let read =
                    !post || body.is_empty() || form.as_array().is_some_and(|f| !f.is_empty());
                (read.then_some(form), Vec::new(), None)
            }
        };
        return admin::respond(&site, inner, headers, (post, peer), (form, files, held)).await;
    }
    // The request as made is `$_SERVER['REQUEST_URI']` and `$_GET`.
    let original = uri.clone();
    let get = parse_str(uri.query().unwrap_or_default().as_bytes());
    arrays_in_query(&mut query, &get);
    // Before the REST API or a query.
    let rpc = under_folder(home_path(&siteurl), uri.path()) == Some("/xmlrpc.php");
    let entry = if rpc { Entry::XmlRpc } else { Entry::Page };
    if let Some(refused) = preview_nonce::refuse(&site, &headers, uri.query(), post, entry).await {
        return refused;
    }
    // `IXR_Server::serve()` refuses any other method before WordPress's own
    // canonical redirect could run, `?rsd` being `xmlrpc.php`'s own answer.
    if rpc && !post && page_method && get.get_str("rsd").is_none() {
        let kind = (header::CONTENT_TYPE, "text/plain;charset=UTF-8");
        let body = "XML-RPC server accepts POST requests only.";
        let answer = (
            StatusCode::METHOD_NOT_ALLOWED,
            [kind, (header::ALLOW, "POST")],
            body,
        );
        return answer.into_response();
    }
    let added = front::query_vars(&site);
    let (uri, query) = match pretty_request(&site, uri, query, &added).await {
        Ok(request) => request,
        Err(err) => return html(database_error(&site, &err)),
    };
    // `rest_api_loaded()`, for any method.
    match rest::route(&original, &query) {
        Some(Some(route)) => {
            let asked = rest::Asked {
                method,
                uri: original,
                headers,
                body,
                route,
                peer,
            };
            return rest::respond(&site, asked).await;
        }
        Some(None) => return StatusCode::NOT_IMPLEMENTED.into_response(),
        None if !page_method => return StatusCode::METHOD_NOT_ALLOWED.into_response(),
        None => {}
    }
    // `parse_request`, which no PHP file of WordPress's but `index.php` fires,
    // over the request's superglobals; a form posted to a page it handles is then served as a GET.
    let asked = original.path_and_query().map_or("", |uri| uri.as_str());
    extensions::hold_superglobals(&site, (&headers, &body, peer), (asked, &method));
    front::set_query_vars(&site, &query, &added);
    let mut viewer = viewer::current(&site, &headers, post).await;
    // `wp-settings.php` sets the current user before `WP::parse_request()`
    // fires its hook. The front end lists no users to anyone, but a user
    // reads their own meta.
    if let Some(running) = &site.running {
        let user = viewer.as_ref().map_or(0, |viewer| viewer.seen.user);
        running.viewer.log_in(user, false);
        if let Some(viewer) = &viewer {
            running.viewer.session(&viewer.token);
        }
    }
    // The Customizer's preview: the manager's setup, on `wp_loaded`'s heels
    // for it registers on that hook (ADR 0037).
    let previewing = match customize_preview::wanted(&query, (&headers, &body, post), &uri) {
        Some(asked) => match customize_preview::begin(&site, asked, viewer.as_ref()).await {
            customize_preview::Begun::Refused(refused) => return refused,
            customize_preview::Begun::Previewing => {
                customize_preview::go_live(&site);
                // The manager's `show_admin_bar( false )`.
                let viewers = viewer.iter_mut();
                viewers.for_each(|viewer| Arc::make_mut(viewer).toolbar = false);
                if site.running.is_some() {
                    extensions::customize_preview_init();
                }
                true
            }
            customize_preview::Begun::Ordinary => false,
        },
        None => false,
    };
    // A preview is posted to carry its values: served as a page.
    let post = post && !previewing;
    let local = original.path();
    let local = local.strip_prefix(home_path(&site.home)).unwrap_or(local);
    let index = !PHP_FILES.contains(&local);
    if post
        && index
        && let Some(running) = &site.running
    {
        running.request.front_post();
    }
    // `wp_loaded`, the end of `wp-settings.php`, before `WP::main()`.
    if let Some(answered) = front::ended(&site, "wp_loaded", &headers) {
        return answered;
    }
    let parsed = index
        .then(|| front::ended(&site, "parse_request", &headers))
        .flatten();
    if let Some(answered) = parsed {
        return answered;
    }
    // A PHP file of WordPress's other than `index.php` serves no page to post to.
    let handled = site
        .running
        .as_ref()
        .is_some_and(|r| r.request.attached("parse_request"));
    let file = trackback::is_file(uri.path());
    let routed = if file {
        let asked = Asked {
            uri: (&uri, &original),
            query: &query,
            viewer: viewer.as_ref(),
            seen: None,
        };
        let routed = trackback::outcome(&site, &asked, &headers).await;
        routed.map(|(outcome, caching)| (outcome, Vec::new(), caching))
    } else {
        outcome(
            &site,
            (&uri, &original),
            (&query, &headers),
            viewer.as_ref(),
            read,
        )
        .await
    };
    let (outcome, links, caching) = match routed {
        Ok(routed) => routed,
        Err(err) => return html(database_error(&site, &err)),
    };
    let handled_page = handled && matches!(outcome, Outcome::Page(_));
    // What the page cache may keep, a visitor's answer (ADR 0027).
    let previewed = previewing && matches!(outcome, Outcome::Page(_));
    let cacheable = viewer.is_none()
        && !page_cache::identified(&headers)
        && match &outcome {
            Outcome::Page(_) | Outcome::Xml(_) => true,
            Outcome::Feed(_, feed) => !feed.lists_comments(),
            _ => false,
        };
    let mut response = match outcome {
        // Its own headers stand over `WP::send_headers()`'s, and its status.
        Outcome::Answered(response) => {
            return sending::answered(response);
        }
        Outcome::Refused(status) => {
            let content_type = [(header::CONTENT_TYPE, "text/html; charset=UTF-8")];
            (status, content_type).into_response()
        }
        // The template loader ends a HEAD request before either.
        Outcome::Favicon | Outcome::Trackback(..) if head && !file => {
            [(header::CONTENT_TYPE, "text/html; charset=UTF-8")].into_response()
        }
        Outcome::Trackback(id, status) => {
            let form = if post {
                trackback::form(&headers, &body)
            } else {
                Value::Array(Vec::new())
            };
            trackback::respond(&site, id, status, &form).await
        }
        // Other forms are not handled yet.
        _ if post && !handled_page => StatusCode::METHOD_NOT_ALLOWED.into_response(),
        Outcome::Redirect(location) => (
            StatusCode::MOVED_PERMANENTLY,
            [(header::LOCATION, sent_location(&location)), redirect_by()],
        )
            .into_response(),
        Outcome::Feed(mut page, feed) => {
            (page.request.postpass, page.request.referer) =
                login::postpass_request(&site, &headers);
            page.request.agent = front::agent(&headers);
            let page = requested(*page, &original, &uri);
            feed::respond(site.clone(), page, feed, viewer.clone()).await
        }
        Outcome::Xml(body) => {
            let content_type = [(header::CONTENT_TYPE, "application/xml; charset=UTF-8")];
            (content_type, body).into_response()
        }
        Outcome::Robots(body) => {
            let content_type = [(header::CONTENT_TYPE, "text/plain; charset=utf-8")];
            (content_type, body).into_response()
        }
        Outcome::Favicon => {
            let reading = site.clone();
            let icon = tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
                let reads = Reads::new(&reading, tokio::runtime::Handle::current());
                let url = hyscribe_render::head::favicon_url(&reads);
                reads.finish().map(|()| url)
            }))
            .await;
            let url = match finished(&site, icon) {
                Ok(url) => url,
                Err(error) => return html(error),
            };
            let content_type = [(header::CONTENT_TYPE, "text/html; charset=UTF-8")];
            if hyscribe_phpser::is_empty_string(&url) {
                content_type.into_response()
            } else {
                let location = sent_location(&lossy(&url));
                (
                    StatusCode::FOUND,
                    content_type,
                    [(header::LOCATION, location), redirect_by()],
                )
                    .into_response()
            }
        }
        Outcome::Page(mut page) => {
            let embed = embeds(&query, &uri, page.request.singular);
            page.request.embed = embed;
            page.request.commenter = comment_post::commenter(&site, &headers);
            (page.request.postpass, page.request.referer) =
                login::postpass_request(&site, &headers);
            page.request.agent = front::agent(&headers);
            let page = requested(*page, &original, &uri);
            let partials = viewer.as_ref().filter(|_| previewed).and_then(|viewer| {
                let asked = (&page.request, &page.title);
                customize_preview::partials::answer(&site, asked, viewer)
            });
            if let Some(partials) = partials {
                return partials;
            }
            let mut rendered = render(&site, page, viewer.clone()).await;
            if previewed {
                let document = std::mem::take(&mut rendered.document);
                let dressed = viewer
                    .as_ref()
                    .map(|viewer| customize_preview::dress(&site, viewer, document));
                match dressed.transpose() {
                    Ok(dressed) => rendered.document = dressed.unwrap_or_default(),
                    Err(err) => rendered = database_error(&site, &err),
                }
            }
            let mut response = html(rendered);
            if embed {
                response
                    .headers_mut()
                    .insert("x-wp-embed", HeaderValue::from_static("true"));
            }
            // A sitemap's 404, `WP_Sitemaps::send_404()`'s.
            uncached(response, sitemaps::asked(&query))
        }
    };
    // Redirects and failures keep their own.
    let own = response.status().is_redirection() || response.status().is_server_error();
    if let Some(status) = error_status(&query).filter(|_| !own) {
        *response.status_mut() = status;
    }
    for link in links
        .into_iter()
        .filter_map(|l| HeaderValue::try_from(l).ok())
    {
        response.headers_mut().append(header::LINK, link);
    }
    // A search's first page only, marked for its own share of the cache
    // (ADR 0027's amendment); its later pages are never kept.
    let search = query.contains_key("s");
    let later = query.get("paged").is_some_and(|paged| paged != "1");
    if cacheable && !post && !(search && later) && !extensions::refuse_cache(&site) {
        response.extensions_mut().insert(page_cache::Cacheable);
        if search {
            response.extensions_mut().insert(page_cache::Search);
        }
    }
    let mut response = with_caching(response, caching);
    if previewed {
        customize_preview::mark(response.headers_mut());
    }
    response
}

/// The caching headers `WP::send_headers()` puts on a front end answer.
#[derive(Clone, Copy)]
pub(crate) enum Caching {
    /// None from `WP::send_headers()`.
    Open,
    /// `nocache_headers()`: a logged in user, a 404 or a protected post.
    Closed,
    /// `?unapproved=<id>&moderation-hash=<hash>` for a visitor: ten minutes
    /// for their browser alone (`class-wp.php:444`), never a shared cache.
    Unapproved,
}

impl Caching {
    /// The headers to send for `self`, empty for [`Caching::Open`].
    pub(crate) fn headers(self) -> Vec<(HeaderName, String)> {
        match self {
            Caching::Open => Vec::new(),
            Caching::Closed => login::nocache(),
            Caching::Unapproved => unapproved_headers(),
        }
    }
}

/// `! empty( $_GET['unapproved'] ) && ! empty( $_GET['moderation-hash'] )`.
fn unapproved_preview(uri: &Uri) -> bool {
    let get = parse_str(uri.query().unwrap_or_default().as_bytes());
    let given = |name| get.get_str(name).is_some_and(|value| !value.is_empty());
    given("unapproved") && given("moderation-hash")
}

/// The ten-minute caching headers of `WP::send_headers()` for an unapproved
/// comment's link (`class-wp.php:444`), kept `private` so no shared cache
/// keeps the page.
fn unapproved_headers() -> Vec<(HeaderName, String)> {
    let expires = hyscribe_render::date::format_unix(
        "D, d M Y H:i:s",
        now() + 600,
        hyscribe_render::date::Zone::Utc,
    );
    vec![
        (header::EXPIRES, expires),
        (
            header::CACHE_CONTROL,
            "private, max-age=600, must-revalidate".to_string(),
        ),
    ]
}

/// `response` with the caching headers of `caching`, so no shared cache
/// keeps a private answer.
fn with_caching(mut response: Response, caching: Caching) -> Response {
    sending::apply(response.headers_mut(), caching.headers());
    response
}

/// `response` with `nocache_headers()` when `closed`, for a user or where
/// WordPress sends them to all, so no shared cache keeps it.
fn uncached(mut response: Response, closed: bool) -> Response {
    if closed {
        sending::close(response.headers_mut());
    }
    response
}

/// The status `WP::send_headers()` sends for a set `error`: its integer,
/// when `status_header()` knows it. Informational codes, which cannot end
/// a response, are left out.
fn error_status(query: &HashMap<String, String>) -> Option<StatusCode> {
    const KNOWN: [u16; 57] = [
        200, 201, 202, 203, 204, 205, 206, 207, 226, 300, 301, 302, 303, 304, 305, 306, 307, 308,
        400, 401, 402, 403, 404, 405, 406, 407, 408, 409, 410, 411, 412, 413, 414, 415, 416, 417,
        418, 421, 422, 423, 424, 425, 426, 428, 429, 431, 451, 500, 501, 502, 503, 504, 505, 506,
        507, 510, 511,
    ];
    let code = query
        .get("error")
        .filter(|v| !is_empty_string(v.as_bytes()))
        .map(|v| Value::String(v.as_bytes().to_vec()).to_int())?;
    u16::try_from(code)
        .ok()
        .filter(|code| KNOWN.contains(code))
        .and_then(|code| StatusCode::from_u16(code).ok())
}

/// `'404' == $error`, for which `WP_Query` is a 404 whatever it finds.
fn asks_404(query: &HashMap<String, String>) -> bool {
    query.get("error").is_some_and(|v| {
        let v = Value::String(v.as_bytes().to_vec());
        v.is_numeric() && v.to_float() == 404.0
    })
}

/// WordPress's own PHP files, which the web server runs without the
/// rewrite rules.
const PHP_FILES: [&str; 12] = [
    "/wp-activate.php",
    "/wp-blog-header.php",
    "/wp-config-sample.php",
    "/wp-config.php",
    "/wp-cron.php",
    "/wp-links-opml.php",
    "/wp-load.php",
    "/wp-mail.php",
    "/wp-settings.php",
    "/wp-signup.php",
    "/wp-trackback.php",
    "/xmlrpc.php",
];

/// A request under pretty permalinks as the query it stands for
/// (`WP::parse_request()`): the path's query vars join the request's own,
/// which win, and the path becomes the home page's.
async fn pretty_request(
    site: &Site,
    uri: Uri,
    mut query: HashMap<String, String>,
    added: &HashSet<String>,
) -> Result<(Uri, HashMap<String, String>), DbError> {
    let home_path = home_path(&site.home);
    let local = uri.path().strip_prefix(home_path).unwrap_or(uri.path());
    if site.rewriter.is_empty() || reserved(uri.path()) || PHP_FILES.contains(&local) {
        return Ok((uri, query));
    }
    let parsed = rewrite::parse_request(site, &site.rewriter, home_path, uri.path()).await?;
    // The request's own `error` is dropped: a matched or empty path clears
    // it, and an unmatched one sets 404.
    query.remove("error");
    let mut raw = lossy(&remove_query_arg(
        &[b"error"],
        uri.query().unwrap_or_default().as_bytes(),
    ));
    for (name, value) in parsed.query_vars(added) {
        if query.contains_key(&name) {
            continue;
        }
        if !value.is_empty() {
            let sep = if raw.is_empty() { "" } else { "&" };
            raw.push_str(&format!("{sep}{name}={}", lossy(&urlencode(&value))));
        }
        query.insert(name, lossy(&value));
    }
    let path = format!("{home_path}/");
    let uri = if raw.is_empty() {
        path
    } else {
        format!("{path}?{raw}")
    };
    Ok((uri.parse().unwrap_or_default(), query))
}

/// What a request gets, from the route through `redirect_canonical()`,
/// sitemaps and robots.txt, and the `Link` headers `template_redirect`
/// sends after `redirect_canonical()`, which a sitemap never reaches, then
/// whether WordPress sends `nocache_headers()`: to a user, and for the 404
/// page and a post behind a password, whatever the request ends as.
async fn outcome(
    site: &Arc<Site>,
    (uri, original): (&Uri, &Uri),
    (query, headers): (&HashMap<String, String>, &HeaderMap),
    viewer: Option<&Arc<viewer::Viewer>>,
    read: bool,
) -> Result<(Outcome, Vec<String>, Caching), DbError> {
    // A redirect to random content goes out after `WP::send_headers()`,
    // whose hooks read the main query.
    let random = random::request(site, original, query, read).await?;
    let (found, random) = match random {
        Some(Outcome::Answered(redirect)) => (None, Some(redirect)),
        found => (found, None),
    };
    let (outcome, seen) = match found {
        Some(outcome) => (outcome, None),
        None => redirect_seen(site, (uri, original), query, viewer).await?,
    };
    let asked = Asked {
        uri: (uri, original),
        query,
        viewer,
        seen,
    };
    let (outcome, caching) = match begun(site, outcome, &asked, headers) {
        ControlFlow::Break((ended, caching)) => return Ok((ended, Vec::new(), caching)),
        ControlFlow::Continue(begun) => begun,
    };
    let sent = || caching.headers();
    // `wp`, after the main query and `send_headers`.
    let all = (i32::MIN, i32::MAX);
    let outcome = match redirected(site, outcome, ("wp", all), (sent(), &asked, headers)) {
        ControlFlow::Break(answered) => return Ok((answered, Vec::new(), caching)),
        ControlFlow::Continue(outcome) => outcome,
    };
    // Core adds its random redirect at 100 in `WP::main()`, after the
    // extensions' callbacks of that priority, and exits.
    let last = if random.is_some() { 100 } else { i32::MAX };
    let outcome = random.map_or(outcome, Outcome::Answered);
    // `template_redirect`, the extensions' callbacks before 10 running
    // before `redirect_canonical()`, the rest after it.
    let early = ("template_redirect", (i32::MIN, 9));
    let outcome = match redirected(site, outcome, early, (sent(), &asked, headers)) {
        ControlFlow::Break(answered) => return Ok((answered, Vec::new(), caching)),
        ControlFlow::Continue(outcome) => outcome,
    };
    let links = link_headers(
        site,
        match &outcome {
            Outcome::Page(page) | Outcome::Feed(page, _) => Some(&page.request),
            _ => None,
        },
    );
    let get = parse_str(uri.query().unwrap_or_default().as_bytes());
    let mut asked = asked;
    let outcome = match quiet(query, uri.query()) {
        Some(kind) => {
            asked.seen = shown_page(&outcome).map(|(feed, page)| (feed, page.request.clone()));
            uncanonical(kind, uri, query, outcome)
        }
        None => match preview(query, &get, outcome, preview_nonce::asked(uri.query())) {
            ControlFlow::Break(outcome) => outcome,
            ControlFlow::Continue(outcome) => {
                let outcome = if site.permalinks().pretty() {
                    canonical::pretty(site, original, query, viewer, outcome).await
                } else {
                    // A preview a visitor is not shown drops preview from redirects.
                    let strip = get.get_str("preview").is_some_and(|v| !v.is_empty());
                    cleaned(site, original, query, outcome, strip)
                };
                if read {
                    canonical::home_host(site, original, headers, outcome)
                } else {
                    outcome
                }
            }
        },
    };
    // Nothing runs after `redirect_canonical()` redirected.
    let moved = matches!(outcome, Outcome::Redirect(_)) || sitemaps::redirects(&outcome);
    let outcome = if moved {
        outcome
    } else {
        match redirected(
            site,
            outcome,
            ("template_redirect", (10, last)),
            (sent(), &asked, headers),
        ) {
            ControlFlow::Break(answered) => return Ok((answered, Vec::new(), caching)),
            ControlFlow::Continue(outcome) => canonical::admin_locations(site, original, outcome),
        }
    };
    let outcome = robots(
        site,
        (query, asked.uri.0.query()),
        sitemaps::serve(site, query, outcome).await?,
    );
    let sent = match &outcome {
        Outcome::Redirect(_) | Outcome::Xml(_) => false,
        Outcome::Feed(_, feed) => feed.redirect.is_none(),
        _ => true,
    };
    Ok((outcome, if sent { links } else { Vec::new() }, caching))
}

/// What [`found`] answers and, where it is a redirect an extension's `wp` or
/// `template_redirect` runs before, what the main query found: a 404, but
/// under an address that is only written another way.
async fn redirect_seen(
    site: &Arc<Site>,
    uris: (&Uri, &Uri),
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
) -> Result<(Outcome, Option<(bool, Request)>), DbError> {
    let hears = |r: &extensions::Running| {
        let hooks = ["wp", "template_redirect"];
        hooks.iter().any(|hook| r.request.attached(hook))
    };
    let rewritten = canonical_redirect(site, uris.0, query);
    let moved = rewritten.is_some();
    let mut beneath = None;
    let outcome = match rewritten {
        Some(location) => Outcome::Redirect(location),
        None => found(site, uris, query, viewer, &mut beneath).await?,
    };
    if !matches!(outcome, Outcome::Redirect(_)) || !site.running.as_ref().is_some_and(hears) {
        return Ok((outcome, None));
    }
    let mut feed = query.get("feed").is_some_and(|feed| !feed.is_empty());
    if moved {
        // The redirect is sent whatever its target's query finds.
        let shown = found(site, uris, query, viewer, &mut beneath).await.ok();
        let shown = shown.as_ref().and_then(shown_page);
        let shown = shown.map(|(of_feed, page)| (of_feed, page.request.clone()));
        feed = shown.as_ref().map_or(feed, |(of_feed, _)| *of_feed);
        beneath = shown.map(|(_, request)| request).or(beneath);
    }
    let seen = beneath.unwrap_or_else(|| not_found(site, false).request);
    Ok((outcome, Some((feed, seen))))
}

/// `WP::send_headers()` over what the main query found: the extensions'
/// hooks, and whether the answer carries `nocache_headers()`. It ends the
/// request for a feed the client has, a 304, and for an `error` of 403,
/// 500, 502 or 503.
fn begun(
    site: &Arc<Site>,
    outcome: Outcome,
    asked: &Asked<'_>,
    headers: &HeaderMap,
) -> ControlFlow<(Outcome, Caching), (Outcome, Caching)> {
    let missing = is_404(&outcome);
    let status = error_status(asked.query);
    let asks_404 = status == Some(StatusCode::NOT_FOUND);
    let closed = asked.viewer.is_some() || missing || asks_404 || protected(&outcome);
    let caching = if closed {
        Caching::Closed
    } else if unapproved_preview(asked.uri.1) {
        Caching::Unapproved
    } else {
        Caching::Open
    };
    let refused = status.filter(|s| matches!(s.as_u16(), 403 | 500 | 502 | 503));
    // An `error` query var comes before the conditional GET, as in PHP.
    let error = asked.query.get("error");
    let plain = error.is_none_or(|error| is_empty_string(error.as_bytes()));
    let mut outcome = outcome;
    let current = match &mut outcome {
        Outcome::Feed(_, feed) => plain && feed.current(headers),
        _ => false,
    };
    let ends = refused.is_some() || current;
    headers_sent(site, &outcome, asked, (plain, asks_404), ends);
    match refused {
        Some(status) => ControlFlow::Break((Outcome::Refused(status), caching)),
        None if current => ControlFlow::Break((outcome, caching)),
        None => ControlFlow::Continue((outcome, caching)),
    }
}

/// `is_404()` once `WP::handle_404()` ran, which leaves a feed with no posts
/// alone: only a feed PHP answers 404 for is one, whatever the query found.
fn is_404(outcome: &Outcome) -> bool {
    match outcome {
        Outcome::Page(page) => page.request.not_found,
        Outcome::Feed(_, feed) => feed.not_found,
        _ => false,
    }
}

/// Whether `outcome` is a single post behind a password.
fn protected(outcome: &Outcome) -> bool {
    match outcome {
        Outcome::Page(page) | Outcome::Feed(page, _) => {
            let post = page.request.posts.first();
            page.request.singular && post.is_some_and(|post| !post.password.is_empty())
        }
        _ => false,
    }
}

/// What a front end request asked for: the URI it routes and the URI as
/// requested, its query and who asks.
struct Asked<'a> {
    uri: (&'a Uri, &'a Uri),
    query: &'a HashMap<String, String>,
    viewer: Option<&'a Arc<viewer::Viewer>>,
    /// Whether the main query is a feed's and its request, where the
    /// favicon or a trackback answers in place of its page.
    seen: Option<(bool, Request)>,
}

impl Asked<'_> {
    /// `request` with `is_robots()`, `is_favicon()` and `is_trackback()` as
    /// `WP_Query::parse_query()` sets them. Any of them leaves the front page
    /// and the home out, and `handle_404()` never sends the first two a 404,
    /// which clears the last.
    fn kinds(&self, request: Request) -> Request {
        let uri = self.uri.0;
        let kind = quiet(self.query, uri.query());
        let cleared = cleared(self.query, uri.query());
        let robots = !cleared && asks_robots(self.query);
        let favicon = matches!(kind, Some(Quiet::Favicon));
        let served = robots || favicon;
        let get = parse_str(uri.query().unwrap_or_default().as_bytes());
        let trackback = php_set(&get, "tb") || trackback::is_file(self.uri.1.path());
        let trackback = trackback && !cleared && (served || !request.not_found);
        let front = !served && !trackback;
        Request {
            robots,
            favicon,
            trackback,
            home: request.home && front,
            front_page: request.front_page && (front || request.singular),
            singular: request.singular || (served && parsed_singular(&get)),
            not_found: request.not_found && !served,
            ..request
        }
    }
}

/// The page the main query of `outcome` found, and whether it is a feed's.
fn shown_page(outcome: &Outcome) -> Option<(bool, &Page)> {
    match outcome {
        Outcome::Page(page) => Some((false, page)),
        Outcome::Feed(page, _) => Some((true, page)),
        _ => None,
    }
}

/// Runs `run` with the extensions' `context` calls answered over the main
/// query `outcome` found.
fn over<T>(
    (site, running): (&Arc<Site>, &extensions::Running),
    outcome: &Outcome,
    asked: &Asked<'_>,
    run: impl FnOnce() -> T,
) -> T {
    let found = shown_page(outcome).map(|(feed, page)| (feed, &page.request));
    let seen = asked.seen.as_ref().map(|(feed, request)| (*feed, request));
    let _ended = running.theme.ended();
    if let Some((feed, request)) = found.or(seen) {
        let (routed, original) = asked.uri;
        let not_found = match outcome {
            Outcome::Feed(..) => is_404(outcome),
            _ => request.not_found,
        };
        let request = asked.kinds(Request {
            feed,
            not_found,
            embed: embeds(asked.query, routed, request.singular),
            ..as_requested(request, original, routed)
        });
        let viewer = asked.viewer.cloned();
        running.theme.begin_request((site, &request), viewer);
    }
    let answer = run();
    running.theme.end_request();
    answer
}

/// `WP::send_headers()` for the extensions: the `wp_headers` filter over
/// the headers of `outcome` WordPress sends there, `plain` with no `error`
/// query var and `missing` for one of 404, but the `X-Pingback` HyScribe
/// has no server for, then the `send_headers` action unless the answer
/// `ends` before it.
fn headers_sent(
    site: &Arc<Site>,
    outcome: &Outcome,
    asked: &Asked<'_>,
    (plain, missing): (bool, bool),
    ends: bool,
) {
    let attached = |r: &&extensions::Running| {
        let hooks = ["wp_headers", "send_headers"];
        hooks.iter().any(|hook| r.request.attached(hook))
    };
    let Some(running) = site.running.as_ref().filter(attached) else {
        return;
    };
    let text = |value: String| Value::String(value.into_bytes());
    let charset = site.option("blog_charset");
    let mut core: Vec<(&str, Value)> = Vec::new();
    if asked.viewer.is_some() || missing || protected(outcome) {
        for ((_, value), name) in login::nocache()
            .into_iter()
            .zip(["Expires", "Cache-Control"])
        {
            core.push((name, text(value)));
        }
        core.push(("Last-Modified", Value::Bool(false)));
    } else if unapproved_preview(asked.uri.1) {
        for ((_, value), name) in unapproved_headers()
            .into_iter()
            .zip(["Expires", "Cache-Control"])
        {
            core.push((name, text(value)));
        }
    }
    match outcome {
        // `error` leaves a feed's headers out, and any but 404 the type.
        Outcome::Feed(_, feed) if plain => {
            for (name, value) in feed.sent.clone() {
                core.retain(|(known, _)| *known != name);
                core.push((name, text(value)));
            }
        }
        _ if plain || missing => {
            let kind = site.option("html_type");
            core.push(("Content-Type", text(format!("{kind}; charset={charset}"))));
        }
        _ => {}
    }
    over((site, running), outcome, asked, || {
        tokio::task::block_in_place(|| sending::fire(running, core, ends))
    });
}

/// The extension callbacks of `hook` (`wp` or `template_redirect`) of
/// `priorities`, their `context` calls answered over the main query
/// `outcome` found: an answer that ends the request, or `outcome`, the 404
/// page for `set-404`.
fn redirected(
    site: &Arc<Site>,
    outcome: Outcome,
    (hook, priorities): (&str, (i32, i32)),
    (sent, asked, headers): (Vec<(HeaderName, String)>, &Asked<'_>, &HeaderMap),
) -> ControlFlow<Outcome, Outcome> {
    let attached = site.running.as_ref();
    let Some(running) = attached.filter(|r| r.request.attached(hook)) else {
        return ControlFlow::Continue(outcome);
    };
    let answer = over((site, running), &outcome, asked, || {
        front::fire(site, hook, priorities)
    });
    let Some(mut answer) = answer else {
        return ControlFlow::Continue(outcome);
    };
    // `handle_404()` set the 404 status before the hook: an answer that
    // sets no status (0, SDK 0.9) keeps it, as PHP's `exit` does, while a
    // `status_header( 200 )` of its own stays 200 (the others reach
    // `front::response`, which reads 0 as 200 on a page that exists).
    let missing = is_404(&outcome);
    if let (true, hyscribe_ext::Answer::Sent(status @ 0, ..)) = (missing, &mut answer) {
        *status = 404;
    }
    match front::response(site, answer, sent, headers) {
        Some(response) => ControlFlow::Break(Outcome::Answered(response)),
        None => ControlFlow::Continue(Outcome::Page(Box::new(not_found(site, false)))),
    }
}

/// `rest_output_link_header()` and `wp_shortlink_header()`: the REST API
/// root, and for a page's request the REST route of what it found and a
/// singular post's shortlink.
fn link_headers(site: &Site, request: Option<&Request>) -> Vec<String> {
    let home = site.home.as_bytes();
    let links = site.permalinks();
    let (root, route) = request.map_or((link::rest_url(home, &links, "/"), None), |request| {
        link::rest_links(home, &links, request)
    });
    let mut links = vec![format!(
        "<{}>; rel=\"https://api.w.org/\"",
        lossy(&esc_url_raw(&root))
    )];
    if let Some(route) = route {
        links.push(format!(
            "<{}>; rel=\"alternate\"; title=\"JSON\"; type=\"application/json\"",
            lossy(&esc_url_raw(&route))
        ));
    }
    if let Some(shortlink) = request.and_then(|r| link::shortlink(home, site.front_page(), r)) {
        links.push(format!("<{}>; rel=shortlink", lossy(&shortlink)));
    }
    links
}

/// `is_embed()`: a set `embed` on a query `WP_Query` parses as singular
/// (or that is the page on the front), or as a 404 of its own. The
/// `attachment` var is not routed, so it is left out.
fn embeds(query: &HashMap<String, String>, uri: &Uri, singular: bool) -> bool {
    let get = parse_str(uri.query().unwrap_or_default().as_bytes());
    php_set(&get, "embed")
        && (singular || parsed_singular(&get) || bad_p(query, uri.query()) || asks_404(query))
}

/// Whether `WP_Query::parse_query()` makes the query vars `get` singular.
fn parsed_singular(get: &Value) -> bool {
    let text = |name| match get.get_str(name) {
        Some(Value::String(text)) => text.clone(),
        _ => Vec::new(),
    };
    let int = |name| Value::String(text(name)).to_int();
    int("p") > 0
        || ["page_id", "attachment_id", "subpost_id"]
            .iter()
            .any(|name| int(name) != 0)
        || ["name", "pagename"]
            .iter()
            .any(|name| !php_trim(&text(name)).is_empty())
}

/// Whether `$value` is set as `'' != $value` takes it, which an array is.
fn php_set(get: &Value, name: &str) -> bool {
    get.get_str(name)
        .is_some_and(|v| v.as_array().is_some() || !v.to_php_string().is_empty())
}

/// A preview, for which `redirect_canonical()` does nothing and the page
/// prints `wp_post_preview_js()`, or the outcome as it was to go on with.
/// `is_preview()` is a post the query previews, or a set `preview` kept
/// unless the query is a 404 or finds the published post its `p` or
/// `page_id` asks for without a preview nonce (which verified, as `nonce`
/// says it was given).
fn preview(
    query: &HashMap<String, String>,
    get: &Value,
    outcome: Outcome,
    nonce: bool,
) -> ControlFlow<Outcome, Outcome> {
    let set = php_set(get, "preview");
    let asked = ["p", "page_id", "attachment_id", "subpost_id"]
        .iter()
        .any(|k| query.get(*k).is_some_and(|v| absint(v) > 0));
    // A post or page a visitor could not see is not published.
    let unpublished = |page: &Page| {
        page.request.posts.first().is_some_and(|post| {
            matches!(post.post_type.as_str(), "post" | "page") && post.status != "publish"
        })
    };
    let dropped = |page: &Page| asked && page.request.singular && !nonce && !unpublished(page);
    let shown =
        |page: &Page| page.request.preview || set && !page.request.not_found && !dropped(page);
    match outcome {
        Outcome::Page(mut page) if shown(&page) => {
            page.request.preview = true;
            ControlFlow::Break(Outcome::Page(page))
        }
        // A feed is never a 404 unless it is paged.
        Outcome::Feed(page, mut feed)
            if shown(&page) || set && page.request.not_found && !Paging::of(query).is_paged() =>
        {
            feed.redirect = None;
            ControlFlow::Break(Outcome::Feed(page, feed))
        }
        outcome => ControlFlow::Continue(outcome),
    }
}

/// Whether `WP_Query::parse_query()` makes the query a 404 of its own, which
/// clears what it asked for: a bad `p`, a date that is none or `error=404`.
fn cleared(query: &HashMap<String, String>, raw_query: Option<&str>) -> bool {
    bad_p(query, raw_query) || query::date_query(query).invalid || asks_404(query)
}

/// A negative or array `p`.
fn bad_p(query: &HashMap<String, String>, raw_query: Option<&str>) -> bool {
    let negative = query
        .get("p")
        .is_some_and(|p| Value::String(p.as_bytes().to_vec()).to_int() < 0);
    negative
        || parse_str(raw_query.unwrap_or_default().as_bytes())
            .get_str("p")
            .is_some_and(|p| p.as_array().is_some())
}

/// The template loader's favicon and trackback, for which
/// `redirect_canonical()` does nothing.
#[derive(Clone, Copy)]
enum Quiet {
    Favicon,
    Trackback,
}

/// Which of [`Quiet`] the request is, as `WP_Query` sets its flags: the
/// favicon only without robots.txt, and neither when the query itself is
/// `error=404` (that var, a negative or array `p`, or an invalid date).
fn quiet(query: &HashMap<String, String>, raw_query: Option<&str>) -> Option<Quiet> {
    if cleared(query, raw_query) {
        return None;
    }
    let get = parse_str(raw_query.unwrap_or_default().as_bytes());
    let set = |name| get.get_str(name).is_some_and(|v: &Value| !v.is_empty());
    if set("favicon") && !set("robots") {
        Some(Quiet::Favicon)
    } else {
        php_set(&get, "tb").then_some(Quiet::Trackback)
    }
}

/// `outcome` without `redirect_canonical()`'s redirects, as the template
/// loader sends a favicon (after robots.txt) or a trackback (after feeds).
/// `handle_404()` never sends a favicon's 404; a trackback's, or a paged
/// feed's, clears the flag, so its page and redirects stand.
fn uncanonical(
    kind: Quiet,
    uri: &Uri,
    query: &HashMap<String, String>,
    outcome: Outcome,
) -> Outcome {
    let id = match (kind, outcome) {
        (Quiet::Favicon, _) => return Outcome::Favicon,
        (_, Outcome::Page(page)) if page.request.not_found => return Outcome::Page(page),
        (_, Outcome::Feed(page, feed))
            if page.request.not_found && Paging::of(query).is_paged() =>
        {
            return Outcome::Feed(page, feed);
        }
        (_, Outcome::Feed(page, mut feed)) => {
            feed.redirect = None;
            return Outcome::Feed(page, feed);
        }
        (_, Outcome::Page(page)) => trackback::post_id(uri, trackback::singular(&page.request)),
        (_, outcome) => return outcome,
    };
    Outcome::Trackback(id, StatusCode::OK)
}

/// `outcome` with the query cleaned up as `redirect_canonical()` ends: a
/// redirect's location cleaned, and a page or feed sent where its query
/// cleans up to, unless cleaning that again would change it, which
/// `redirect_canonical()` takes for a chain of redirects. A search is left
/// alone.
fn cleaned(
    site: &Site,
    original: &Uri,
    query: &HashMap<String, String>,
    outcome: Outcome,
    strip_preview: bool,
) -> Outcome {
    let tidy = |query: &str| {
        if strip_preview {
            clean_query(&lossy(&remove_query_arg(&[b"preview"], query.as_bytes())))
        } else {
            clean_query(query)
        }
    };
    if let Outcome::Page(page) | Outcome::Feed(page, _) = &outcome
        && page.hidden
    {
        return outcome;
    }
    let path = original.path();
    let raw = original.query().unwrap_or_default();
    let clean = tidy(raw);
    // Any `s` makes a search, unless a post is asked for.
    let search = query.contains_key("s") && single_post(query).is_none();
    let redirect = (!search && !reserved(path) && clean != raw && stays_clean(&clean))
        .then(|| with_query(&format!("{}{path}", site.origin()), &clean));
    match outcome {
        Outcome::Redirect(location) => {
            canonical::redirect(site, original, clean_location(&location, tidy), None)
        }
        Outcome::Feed(page, mut feed) => {
            feed.redirect = feed
                .redirect
                .map(|l| clean_location(&l, tidy))
                .filter(|l| stays_clean(l.split_once('?').map_or("", |(_, q)| q)))
                .or(redirect);
            Outcome::Feed(page, feed)
        }
        outcome => redirect.map_or(outcome, Outcome::Redirect),
    }
}

/// `! empty( $query_vars['robots'] )`.
fn asks_robots(query: &HashMap<String, String>) -> bool {
    let robots = query.get("robots");
    robots.is_some_and(|robots| !is_empty_string(robots.as_bytes()))
}

/// `outcome`, or for `robots`, robots.txt: the template loader serves it
/// in place of any page or feed that does not redirect, after sitemaps.
fn robots(
    site: &Site,
    (query, raw_query): (&HashMap<String, String>, Option<&str>),
    outcome: Outcome,
) -> Outcome {
    let asked = asks_robots(query) && !cleared(query, raw_query);
    match outcome {
        Outcome::Page(_) | Outcome::Feed(..) | Outcome::Favicon | Outcome::Trackback(..)
            if asked && !sitemaps::redirects(&outcome) =>
        {
            Outcome::Robots(sitemaps::robots(site))
        }
        outcome => outcome,
    }
}

/// Whether cleaning `query` again leaves it as it is, without which
/// `redirect_canonical()` takes a redirect for the first of a chain.
fn stays_clean(query: &str) -> bool {
    clean_query(query) == query
}

/// `location` with its query cleaned up.
fn clean_location(location: &str, tidy: impl Fn(&str) -> String) -> String {
    location.split_once('?').map_or_else(
        || location.to_string(),
        |(base, query)| with_query(base, &tidy(query)),
    )
}

/// `X-Redirect-By`, which `wp_redirect()` sends with the `x_redirect_by`
/// filter's value, `WordPress` by default.
pub(crate) fn redirect_by() -> (header::HeaderName, String) {
    (
        header::HeaderName::from_static("x-redirect-by"),
        "WordPress".into(),
    )
}

/// A redirect's `Location` as `wp_redirect()` sends it, through
/// `wp_sanitize_redirect()`, which leaves only bytes a header carries.
fn sent_location(location: &str) -> String {
    lossy(&redirect::wp_sanitize_redirect(location.as_bytes()))
}

/// `base`, then `?query` unless the query is empty.
fn with_query(base: &str, query: &str) -> String {
    if query.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{query}")
    }
}

/// `page` with the request as made, `uri`, and `vars`, the query it stands
/// for with what its path gives.
fn requested(page: Page, uri: &Uri, vars: &Uri) -> Page {
    Page {
        request: as_requested(&page.request, uri, vars),
        ..page
    }
}

/// `request` as made, `uri`, and `vars`, the query it stands for.
fn as_requested(request: &Request, uri: &Uri, vars: &Uri) -> Request {
    Request {
        uri: request_uri(uri),
        get: parse_str(uri.query().unwrap_or_default().as_bytes()),
        vars: parse_str(vars.query().unwrap_or_default().as_bytes()),
        ..request.clone()
    }
}

/// `page` rendered through its template.
async fn render(site: &Arc<Site>, page: Page, viewer: Option<Arc<viewer::Viewer>>) -> Rendered {
    let rendering = Arc::clone(site);
    let (candidates, request, title) = (
        page.candidates.clone(),
        page.request.clone(),
        page.title.clone(),
    );
    let body = tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
        render_page(&rendering, (&candidates, &request, &title), viewer)
    }))
    .await;
    rendered(site, page, body)
}

/// A rendered page as the response.
fn html(page: Rendered) -> Response {
    (
        page.status,
        [(header::CONTENT_TYPE, "text/html; charset=UTF-8")],
        page.document,
    )
        .into_response()
}

/// `page` with its rendered body, the critical error page when the theme
/// failed, or the 500 page when rendering met a database error or panicked.
fn rendered(
    site: &Site,
    page: Page,
    body: Result<Result<String, extensions::Failed>, tokio::task::JoinError>,
) -> Rendered {
    if let Ok(Err(extensions::Failed::Theme(fault))) = &body {
        return critical_error(site, fault);
    }
    match finished(site, body) {
        Ok(document) => Rendered {
            status: page.status,
            document,
        },
        Err(error) => error,
    }
}

/// What a rendering task made, or the 500 page when it met a database
/// error, the theme failed or the task panicked.
fn finished<T, E: std::fmt::Display>(
    site: &Site,
    body: Result<Result<T, E>, tokio::task::JoinError>,
) -> Result<T, Rendered> {
    match body {
        Ok(Ok(made)) => Ok(made),
        Ok(Err(err)) => Err(database_error(site, &err)),
        Err(err) => Err(database_error(site, &err)),
    }
}

/// The message of a fatal error when the site's admin is mailed about it.
pub(crate) const CRITICAL_MAILED: &str = "<p>There has been a critical error on this website. Please check your site admin email inbox for instructions. If you continue to have problems, please try the <a href=\"https://wordpress.org/support/forums/\">support forums</a>.</p><p><a href=\"https://wordpress.org/documentation/article/faq-troubleshooting/\">Learn more about troubleshooting WordPress.</a></p>";

/// `WP_Fatal_Error_Handler`'s message for a fatal error.
pub(crate) const CRITICAL: &str = "<p>There has been a critical error on this website.</p><p><a href=\"https://wordpress.org/documentation/article/faq-troubleshooting/\">Learn more about troubleshooting WordPress.</a></p>";

/// `WP_Fatal_Error_Handler::display_default_error_template()` on the front
/// end, PHP's page for a fatal error, as a theme's fault answers (ADR 0023);
/// the fault goes to the log. `wp_php_error_message` passes an array and
/// crosses to no extension.
fn critical_error(site: &Site, fault: &hyscribe_ext::Fault) -> Rendered {
    eprintln!("the theme failed: {fault:?}");
    let page = hyscribe_admin::die::page(site.public(), "WordPress &rsaquo; Error", CRITICAL);
    Rendered {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        document: lossy(&page),
    }
}

/// The 500 page, with the details in the log and never shown to visitors.
fn database_error(site: &Site, err: &dyn std::fmt::Display) -> Rendered {
    eprintln!("database error: {err}");
    Rendered {
        status: StatusCode::INTERNAL_SERVER_ERROR,
        document: layout(
            &format!(
                "<head>\n<meta charset=\"UTF-8\" />\n<title>Error &#8211; {}</title>\n</head>",
                site.name()
            ),
            "<body>\n<p>Error establishing a database connection</p>\n</body>",
        ),
    }
}

/// The template of the front page, `get_front_page_template()`'s.
const FRONT_PAGE: &str = "front-page";

/// `get_front_page_template()`'s `frontpage_template` filter of the
/// extensions, handed the file the theme has for the front page (`front-page.php`,
/// or none), the type `frontpage` and the hierarchy. An empty answer leaves the
/// front page template out, so the loader goes on to the home and index
/// templates, as PHP's `template-loader.php` does for a filter that finds
/// none; any other answer keeps the theme's own file (an extension names no
/// file to run). Whether the theme has the file is `found` out for a filter
/// alone.
fn frontpage_template(candidates: Vec<String>, found: &dyn Fn() -> bool) -> Vec<String> {
    if !candidates.iter().any(|name| name == FRONT_PAGE)
        || !hyscribe_model::hooks::has_filter("frontpage_template")
    {
        return candidates;
    }
    let text = |bytes: &[u8]| hyscribe_phpser::Value::String(bytes.to_vec());
    let located = if found() {
        b"front-page.php".to_vec()
    } else {
        Vec::new()
    };
    let hierarchy = hyscribe_phpser::Value::Array(vec![(
        hyscribe_phpser::Key::Int(0),
        text(b"front-page.php"),
    )]);
    let answer = hyscribe_model::hooks::apply_filters_taking_any(
        "frontpage_template",
        text(&located),
        || vec![text(b"frontpage"), hierarchy],
    );
    if answer.is_empty() {
        return candidates
            .into_iter()
            .filter(|name| name != FRONT_PAGE)
            .collect();
    }
    candidates
}

/// The most names one `{$type}_template_hierarchy` answer is read for.
const MOST_TEMPLATES: usize = 64;

/// The template type `get_query_template()` names for candidate `name` of
/// `request`: a single post's first names are its own template's, whatever
/// they are called.
fn template_type(request: &Request, name: &str) -> &'static str {
    match name {
        "front-page" => return "frontpage",
        "privacy-policy" => return "privacypolicy",
        "index" => return "index",
        _ => {}
    }
    if request.singular {
        let page = request.posts.first().is_some_and(|p| p.post_type == "page");
        return match name {
            "singular" => "singular",
            _ if page => "page",
            _ if request.attachment && !name.starts_with("single") => "attachment",
            _ => "single",
        };
    }
    let types = [
        "404", "search", "home", "category", "tag", "taxonomy", "author", "date",
    ];
    let named = types.into_iter().find(|kind| name.starts_with(kind));
    named.unwrap_or("archive")
}

/// `candidates` as the template loader asks for them where an extension
/// changes what is found: each type's in turn. All at once otherwise.
fn by_type<'a>(request: &Request, candidates: &'a [String]) -> Vec<&'a [String]> {
    if !hyscribe_model::hooks::has_filter(hyscribe_render::site_templates::FOUND) {
        return vec![candidates];
    }
    let kind = |name: &String| template_type(request, name);
    candidates.chunk_by(|a, b| kind(a) == kind(b)).collect()
}

/// `get_query_template()`'s `{$type}_template_hierarchy` filters over
/// `candidates`, each type's names in turn as template files, until one the
/// theme `has`, as the template loader asks them. A `block` theme's names
/// may lack their `.php`.
fn template_hierarchy(
    request: &Request,
    candidates: Vec<String>,
    block: bool,
    has: &dyn Fn(&[String]) -> bool,
) -> Vec<String> {
    use hyscribe_phpser::{Key, Value};
    let hook = |kind: &str| format!("{kind}_template_hierarchy");
    let filtered = |kind: &str| hyscribe_model::hooks::has_filter(&hook(kind));
    let types = candidates.iter().map(|name| template_type(request, name));
    if !types.into_iter().any(filtered) {
        return candidates;
    }
    let mut kept = Vec::new();
    let mut rest = candidates.as_slice();
    while let Some(first) = rest.first() {
        let kind = template_type(request, first);
        let same = |name: &&String| template_type(request, name) == kind;
        let (names, after) = rest.split_at(rest.iter().take_while(same).count());
        rest = after;
        let mut names = names.to_vec();
        if filtered(kind) {
            // `get_home_template()` names the index template too.
            names.extend((kind == "home").then(|| "index".to_string()));
            let files = names.iter().enumerate().map(|(at, name)| {
                let file = format!("{name}.php").into_bytes();
                (Key::Int(at as i64), Value::String(file))
            });
            let files = Value::Array(files.collect());
            let answer =
                hyscribe_model::hooks::apply_filters_taking_any(&hook(kind), files, Vec::new);
            let named = match answer {
                Value::Array(named) => named.into_iter().map(|(_, name)| name).collect(),
                name => vec![name],
            };
            let slug = |name: Value| {
                let name = lossy(&name.to_php_string());
                let slug = name.strip_suffix(".php").map(String::from);
                slug.or_else(|| block.then(|| name.trim_end_matches(".html").to_string()))
            };
            let slugs = named.into_iter().take(MOST_TEMPLATES).filter_map(slug);
            names = slugs.filter(|slug| !slug.is_empty()).collect();
        }
        let found = has(&names);
        kept.extend(names);
        // `frontpage_template` may still turn the front page's down.
        if found && kind != "frontpage" {
            break;
        }
    }
    kept.extend_from_slice(rest);
    kept
}

/// The document: the first template in `candidates` the theme has,
/// rendered for `request` with the database read on this thread, and the
/// head its blocks enqueued styles for; or for an embed, the embed page.
fn render_page(
    site: &Arc<Site>,
    (candidates, request, title): (&[String], &Request, &DocumentTitle),
    viewer: Option<Arc<viewer::Viewer>>,
) -> Result<String, extensions::Failed> {
    let mut reads = Reads::new(site, tokio::runtime::Handle::current());
    reads.wait_until(site.deadline());
    reads.read_as(viewer.clone());
    reads.prime(&request.posts);
    // A visitor's main query gives the posts as stored; a user's may be a
    // preview's or dated now.
    if viewer.is_none() {
        reads.keep(&request.posts);
    }
    // is_admin_bar_showing(), which an embed never shows; a classic theme's
    // page reads it from the viewer.
    let toolbar = viewer
        .clone()
        .filter(|viewer| viewer.toolbar && !request.embed);
    let running = site.running.as_ref();
    let classic = running.and_then(|running| Some((running, running.request.templates()?)));
    // What the extensions' `context` calls read on a block theme's page.
    let mut extensions_read = Ok(());
    let document = if request.embed {
        // The embed's filters ask the conditional tags of its query.
        let theme = running.map(|running| &running.theme);
        let _ended = theme.map(|theme| theme.ended());
        if let Some(theme) = theme {
            theme.begin_request((site, request), viewer);
        }
        let active = match &classic {
            Some(_) => (site.option("template"), site.option("stylesheet")),
            None => (site.theme.template_slug().into(), site.theme.slug().into()),
        };
        lossy(&embed_page(
            (&site.theme, (&active.0, &active.1)),
            &reads,
            request,
            &title.get(),
            &share(),
        ))
    } else if let Some((running, files)) = classic {
        // A classic theme's page, as the template loader includes it; a
        // theme has `index.php`, the last of every request's candidates.
        let candidates = with_page_template(&reads, request, candidates);
        let global = classic_global_styles(site, &reads, running);
        running.theme.view_as(viewer);
        // Begun first, as the filters' callbacks ask the conditional tags.
        running
            .theme
            .begin((site, request), files, (title, Some(global)));
        let has = |candidates: &[String]| hyscribe_ext::locate(candidates, files).is_some();
        let candidates = template_hierarchy(request, candidates, false, &has);
        let candidates = frontpage_template(candidates, &|| has(&[FRONT_PAGE.to_string()]));
        let file = hyscribe_ext::locate(&candidates, files).unwrap_or("index.php");
        // `template_include`: an extension's own template for a request of
        // its own post type or taxonomy, or of the page the administrator
        // approved for one of its options, read as the request stands.
        let mut queried = queried(request);
        if queried.page.is_some() {
            for name in running.request.page_options() {
                let held = hyscribe_render::site::Site::option(&reads, &name);
                queried.options.extend(held.map(|held| (name, held)));
            }
        }
        let printed = match running.request.template_include(file, &queried) {
            Some(included) => running.request.render_template(&included),
            None => running.request.render(file),
        };
        lossy(&running.theme.end(printed)?)
    } else {
        let candidates = with_page_template(&reads, request, candidates);
        // The extensions' `context` calls answer over the page (SDK 0.6).
        let theme = running.map(|running| &running.theme);
        let _ended = theme.map(|theme| theme.ended());
        if let Some(theme) = theme {
            theme.print_as(viewer.clone());
            theme.begin_blocks((site, request));
        }
        let has = |candidates: &[String]| block_template(&site.theme, &reads, candidates).is_some();
        let candidates = template_hierarchy(request, candidates, true, &has);
        let candidates = frontpage_template(candidates, &|| has(&[FRONT_PAGE.to_string()]));
        // Every block theme has an index template.
        let (slug, template) = by_type(request, &candidates)
            .into_iter()
            .find_map(|candidates| block_template(&site.theme, &reads, candidates))
            .unwrap_or_default();
        if toolbar.is_some() {
            reads.show_toolbar();
        }
        let (html, assets) = render_template(&site.theme, &reads, request, &template);
        if let Some(theme) = theme {
            theme.rendered();
        }
        let head = wp_head(&site.theme, &reads, request, &assets, title);
        let classes = body_class(
            &reads,
            request,
            (site.theme.template_slug(), site.theme.slug()),
        );
        let mut toolbar_read = Ok(());
        let bar = hyscribe_model::hooks::Core::at(0, || {
            let id = format!("{}//{}", site.theme.slug(), lossy(&slug));
            let built = toolbar.map(|viewer| admin::toolbar::toolbar(site, &viewer, request, &id));
            let built = built.transpose();
            let html = built.as_ref().ok().and_then(Option::as_ref);
            let bytes = html.map_or_else(Vec::new, |html| html.as_bytes().to_vec());
            toolbar_read = built.map(drop);
            bytes
        });
        let open = hyscribe_model::hooks::do_action_printing("wp_body_open", &[], vec![bar]);
        let bar = lossy(&open);
        let footer = wp_footer(&reads, &assets);
        extensions_read = theme
            .map_or(Ok(()), |theme| theme.finish())
            .and(toolbar_read);
        layout(
            &lossy(&head),
            &format!(
                "<body class=\"{}\">\n{bar}\n{}\n{}</body>",
                String::from_utf8_lossy(&classes),
                String::from_utf8_lossy(&html),
                String::from_utf8_lossy(&footer)
            ),
        )
    };
    let read = reads.finish().and(extensions_read);
    read.map_err(extensions::Failed::Database)?;
    Ok(document)
}

/// What the template loader's request is of, for an extension's page
/// template: the post type of a post or of a post type's archive, the
/// taxonomy of a term archive of an extension's, and the ID of a published
/// page, whose options the caller reads.
fn queried(request: &Request) -> hyscribe_ext::Queried {
    let single = request.singular.then(|| request.posts.first());
    let single = single.flatten();
    match &request.archive {
        Some(Archive::PostType(name, _)) => hyscribe_ext::Queried {
            post_type: Some(name.clone()),
            ..Default::default()
        },
        Some(Archive::Custom(taxonomy, _, _)) => hyscribe_ext::Queried {
            taxonomy: Some(taxonomy.clone()),
            ..Default::default()
        },
        _ => hyscribe_ext::Queried {
            post_type: single.map(|post| post.post_type.clone()),
            page: single
                .filter(|post| post.post_type == "page" && post.status == "publish")
                .map(|post| post.id),
            ..Default::default()
        },
    }
}

/// A classic theme's `theme.json` in its package's `public/`, and its
/// parent's when it is a child.
fn theme_jsons(themes: &std::path::Path, (stylesheet, template): (&str, &str)) -> ThemeJsons {
    let read = |slug: &str| std::fs::read(themes.join(slug).join("public/theme.json")).ok();
    let parent = if template == stylesheet {
        None
    } else {
        read(template)
    };
    (read(stylesheet), parent)
}

/// The global styles of the active classic theme: its `theme.json`, if its
/// package's `public/` has one, the site's own for it and its supports.
fn classic_global_styles(
    site: &Site,
    reads: &Reads<'_>,
    running: &extensions::Running,
) -> Arc<theme::GlobalStyles> {
    let stylesheet = site.option("stylesheet");
    let json = theme_jsons(&running.themes, (&stylesheet, &site.option("template")));
    let posts = reads.wait(site.db.theme_posts("wp_global_styles", &stylesheet));
    let user = posts.into_iter().next().map(|post| post.content);
    let supports = theme::THEME_SUPPORTS.map(|feature| running.theme.theme_support(feature));
    let support = |feature: &str| running.theme.theme_support(feature);
    let files = (json.0.as_deref(), json.1.as_deref());
    let build = || {
        Arc::new(theme::classic_global_styles(
            files,
            user.as_deref(),
            &support,
        ))
    };
    // What the extensions' callbacks answer is theirs to answer on every
    // request, and no other request waits while they run.
    if theme_json_filtered(running) {
        return build();
    }
    let mut built = site
        .classic_styled
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let same = |(j, u, s, _): &&ClassicStyled| (j, u, &s[..]) == (&json, &user, &supports[..]);
    if let Some((_, _, _, global)) = built.as_ref().filter(same) {
        return global.clone();
    }
    let global = build();
    *built = Some((json, user, supports.to_vec(), global.clone()));
    global
}

/// The active theme as the REST API and hs-admin read it: the package a
/// request serves, its setup run, else the embedded theme.
fn active_theme<'a>(site: &'a Site, reads: &Reads<'_>) -> &'a Theme {
    let running = site.running.as_ref();
    let Some((running, files)) =
        running.and_then(|running| Some((running, running.request.templates()?)))
    else {
        return &site.theme;
    };
    if let Some(theme) = running.packaged.get() {
        return theme;
    }
    // Built before the cell is entered: an extension's callback that led back
    // here would wait for the cell for good.
    let theme = packaged_theme(site, reads, running, files);
    running.packaged.get_or_init(|| theme)
}

/// The active theme for one call of an extension, read once the call renders.
/// While the extensions still register it is built for that call alone.
struct ThemeNow<'a, 'r> {
    site: &'a Site,
    reads: &'a Reads<'r>,
    own: OnceCell<Theme>,
}

impl<'a, 'r> ThemeNow<'a, 'r> {
    fn new(site: &'a Site, reads: &'a Reads<'r>) -> Self {
        let own = OnceCell::new();
        ThemeNow { site, reads, own }
    }
}

impl hyscribe_render::classic::ThemeSource for ThemeNow<'_, '_> {
    fn theme(&self) -> &Theme {
        let (site, reads) = (self.site, self.reads);
        let starting = site.running.as_ref();
        let starting = starting.filter(|running| running.theme.starting());
        let starting = starting.and_then(|running| {
            let files = running.request.templates();
            files.map(|files| (running, files))
        });
        match starting {
            Some((running, files)) => {
                let build = || packaged_theme(site, reads, running, files);
                self.own.get_or_init(build)
            }
            None => active_theme(site, reads),
        }
    }
}

/// The theme of the active package, whose template files are `files`.
fn packaged_theme(
    site: &Site,
    reads: &Reads<'_>,
    running: &extensions::Running,
    files: &[hyscribe_ext::TemplateFile],
) -> Theme {
    let global = classic_global_styles(site, reads, running);
    let (slug, template) = (site.option("stylesheet"), site.option("template"));
    let features = running.theme.features(!global.base_layout());
    let formats = supported_formats(&features);
    let named = files.iter().filter_map(page_template);
    let style = running.themes.join(&slug).join("public/style.css");
    let bytes = theme::headers::HEADER_BYTES as u64;
    let style = hyscribe_ext::installed::read_at_most(&style, bytes).unwrap_or_default();
    let of = (slug.as_str(), template.as_str());
    let variations = themed_files(&running.themes, of, variation_files);
    let parts = themed_files(&running.themes, of, part_files);
    theme::packaged(theme::Package {
        style: lossy(&style),
        global,
        features,
        formats,
        templates: named.collect(),
        variations,
        parts,
        registers: running.theme.registers(),
        slug,
        template,
    })
}

/// The post formats a theme's `post-formats` support lists that WordPress
/// knows: none where it has no first argument.
fn supported_formats(features: &[(String, Value)]) -> Vec<&'static str> {
    let formats = features.iter().find(|(name, _)| name == "post-formats");
    let formats = formats.and_then(|(_, formats)| formats.get(&Key::Int(0))?.as_array());
    let formats: Vec<Vec<u8>> = formats
        .unwrap_or_default()
        .iter()
        .map(|(_, format)| format.to_php_string())
        .collect();
    let known = hyscribe_render::post::POST_FORMATS.iter();
    let known: Vec<&'static str> = known.map(|(format, _)| *format).collect();
    formats
        .iter()
        .filter_map(|format| known.iter().find(|known| known.as_bytes() == format))
        .copied()
        .collect()
}

/// The file, name and post types of a template file that names itself a page
/// template: pages where it has no `Template Post Type`.
fn page_template(file: &hyscribe_ext::TemplateFile) -> Option<(String, String, Vec<String>)> {
    let name = file.name.clone()?;
    let mut types = file.post_types.clone();
    if types.is_empty() {
        types.push("page".into());
    }
    Some((file.file.clone(), name, types))
}

/// The most style variations, and the most template parts, read of a
/// package, and the most bytes of each.
const THEME_FILES: usize = 200;
const THEME_FILE_BYTES: u64 = 1 << 20;

/// The files of a package, each by its path or slug.
type ThemeFiles = Vec<(String, Vec<u8>)>;

/// The files ending in `extension` of the package `slug`'s `folder` and the
/// folders in it, by path from that one, at most [`THEME_FILES`] of them.
fn theme_files(
    themes: &std::path::Path,
    slug: &str,
    (folder, extension): (&str, &str),
) -> ThemeFiles {
    let mut found = Vec::new();
    let root = themes.join(slug).join("public").join(folder);
    let mut folders = vec![(root, String::new())];
    while let Some((folder, at)) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let path = format!("{at}{name}");
            // A link is neither: `file_type()` does not follow it.
            let kind = entry.file_type();
            if kind.as_ref().is_ok_and(std::fs::FileType::is_dir) {
                folders.push((entry.path(), format!("{path}/")));
            } else if kind.is_ok_and(|kind| kind.is_file()) && name.ends_with(extension) {
                if found.len() == THEME_FILES {
                    return found;
                }
                let read = hyscribe_ext::installed::read_at_most(&entry.path(), THEME_FILE_BYTES);
                found.extend(read.ok().map(|bytes| (path, bytes)));
            }
        }
    }
    found
}

/// The style variations of the package `slug`, by path from the themes folder.
fn variation_files(themes: &std::path::Path, slug: &str) -> ThemeFiles {
    let files = theme_files(themes, slug, ("styles", ".json")).into_iter();
    files
        .map(|(path, bytes)| (format!("{slug}/styles/{path}"), bytes))
        .collect()
}

/// The template parts of the package `slug`, by their slugs. One over the
/// size is no part, as it would be cut short.
fn part_files(themes: &std::path::Path, slug: &str) -> ThemeFiles {
    let files = theme_files(themes, slug, ("parts", ".html")).into_iter();
    files
        .filter(|(_, bytes)| bytes.len() as u64 <= THEME_FILE_BYTES)
        .filter_map(|(path, bytes)| {
            let slug = path.strip_suffix(".html");
            slug.map(|slug| (slug.to_string(), bytes))
        })
        .collect()
}

/// What reads the files of a package and of its parent, if it is a child of
/// another, with `read`.
fn themed_files(
    themes: &std::path::Path,
    (slug, template): (&str, &str),
    read: fn(&std::path::Path, &str) -> ThemeFiles,
) -> theme::ReadFiles {
    let (themes, slug, template) = (themes.to_path_buf(), slug.to_string(), template.to_string());
    Box::new(move || {
        let parent = (slug != template).then(|| read(&themes, &template));
        (read(&themes, &slug), parent.unwrap_or_default())
    })
}

/// Whether an extension has a callback on `wp_theme_json_data_theme` or
/// `wp_theme_json_data_user`, which core's resolver runs on every request.
fn theme_json_filtered(running: &extensions::Running) -> bool {
    ["wp_theme_json_data_theme", "wp_theme_json_data_user"]
        .iter()
        .any(|hook| running.request.attached(hook))
}

/// The embed sharing dialog's secret and ID suffix, as large as
/// `wp_rand()`'s: drawn from the standard library's randomly keyed hasher,
/// as they guard nothing.
fn share() -> Share {
    use std::hash::{BuildHasher, RandomState};
    Share {
        secret: hyscribe_render::head::embed_secret(),
        // Truncated to `wp_rand()`'s 32 bits.
        suffix: (RandomState::new().hash_one(1_u8) as u32).to_string(),
    }
}

/// The time relative dates are measured from, or in a test the time it pins
/// for the request it is answering.
fn now() -> i64 {
    #[cfg(test)]
    if let Ok(pinned) = tests::PINNED_NOW.try_with(|now| *now) {
        return pinned;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The canonical form of `path` with plain permalinks, as
/// `redirect_canonical()` gives it: a trailing `/index.php` goes to `/`, an
/// `/index.php/` inside it to `/`, the front page takes a trailing slash,
/// and a run of slashes becomes one; `feed=rss` in its query goes to RSS2 on
/// the way. `None` when `path` is canonical.
fn canonical_path(site: &Site, path: &str, raw_query: Option<&str>) -> Option<String> {
    let query = raw_query.map(|_| format!("?{}", rss2_query(raw_query)));
    let query = query.unwrap_or_default();
    let origin = site.origin();
    let trimmed = canonical::trim_nbsp(path);
    let stripped = canonical::strip_index(trimmed).unwrap_or_else(|| trimmed.to_string());
    let mut canonical = stripped.replace("/index.php/", "/");
    // The home page these paths show takes it only as `is_front_page()`.
    let front = site.posts_on_front() || site.front_page().is_some_and(|id| id != 0);
    if front && !canonical.ends_with('/') {
        canonical.push('/');
    }
    let canonical = permalinks::collapse_slashes(&canonical);
    (canonical != path).then(|| format!("{origin}{canonical}{query}"))
}

/// HyScribe's admin and login URLs have no `.php` (ADR 0008):
/// `/hs-login` and `/hs-admin/<screen>`. The WordPress forms redirect there
/// with the query kept: `/wp-login.php`, and `/wp-admin/<screen>.php` with
/// `index.php` as `/hs-admin/`.
///
/// Those redirects are 307: browsers do not cache them, so a site switched
/// back to PHP WordPress gets its own admin back, and a POST stays a POST.
/// `/hs-login.php` gets a permanent 308; `/hs-admin/<screen>.php` a 301 when
/// `read` (GET or HEAD), else it is served [`in_place`]. Bare `/hs-admin` gets
/// Apache's directory slash, a 301 to `/hs-admin/` for any method.
fn admin_redirect(
    site: &Site,
    path: &str,
    raw_query: Option<&str>,
    read: bool,
) -> Option<(StatusCode, String)> {
    let (status, target) = match path {
        "/wp-login.php" => (StatusCode::TEMPORARY_REDIRECT, "/hs-login".to_string()),
        "/hs-login.php" => (StatusCode::PERMANENT_REDIRECT, "/hs-login".to_string()),
        "/wp-admin" => (StatusCode::TEMPORARY_REDIRECT, "/hs-admin/".to_string()),
        // Apache's directory slash: a 301 with the query kept, for any method.
        "/hs-admin" => (StatusCode::MOVED_PERMANENTLY, "/hs-admin/".to_string()),
        _ => {
            let (status, screen) = match (
                path.strip_prefix("/wp-admin/"),
                path.strip_prefix("/hs-admin/"),
            ) {
                (Some(screen), _) => (StatusCode::TEMPORARY_REDIRECT, screen),
                (None, Some(screen)) if read && screen.ends_with(".php") => {
                    (StatusCode::MOVED_PERMANENTLY, screen)
                }
                _ => return None,
            };
            let screen = screen.strip_suffix(".php").unwrap_or(screen);
            let screen = if screen == "index" { "" } else { screen };
            (status, format!("/hs-admin/{screen}"))
        }
    };
    let query = raw_query.map(|q| format!("?{q}")).unwrap_or_default();
    Some((status, format!("{}{target}{query}", site.home)))
}

/// `path` below the site's `folder`, `None` outside it or at it: a folder is
/// a whole path segment, so `/blogs` is not in `/blog`.
fn under_folder<'a>(folder: &str, path: &'a str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder.trim_end_matches('/'))?;
    rest.starts_with('/').then_some(rest)
}

/// `uri` below the site's `folder`, with its query; `/` outside it or at it.
fn below_folder(folder: &str, uri: &Uri) -> Uri {
    let Some(path) = under_folder(folder, uri.path()) else {
        return Uri::from_static("/");
    };
    let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    format!("{path}{query}")
        .parse()
        .unwrap_or(Uri::from_static("/"))
}

/// `uri` with `/hs-admin/<screen>.php` as `/hs-admin/<screen>`: a request
/// other than a GET or HEAD is served there, as a redirect would drop its body.
fn in_place(uri: Uri) -> Uri {
    let Some(screen) = uri
        .path()
        .strip_prefix("/hs-admin/")
        .and_then(|screen| screen.strip_suffix(".php"))
    else {
        return uri;
    };
    let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    format!("/hs-admin/{screen}{query}").parse().unwrap_or(uri)
}

/// Paths no canonical redirect touches: the static trees, the login screen
/// and hs-admin.
fn reserved(path: &str) -> bool {
    is_static(path) || path == "/hs-login" || path == "/hs-admin" || path.starts_with("/hs-admin/")
}

/// Whether query var `name` leaves an author archive ported: the author
/// vars, paging, feeds, and names that are no query vars, as an `orderby`
/// given as an array is.
fn author_alone(name: &str) -> bool {
    // The sort of the list is the author archive's own to take.
    [
        "author",
        "author_name",
        "paged",
        "feed",
        "random",
        "orderby",
        "order",
    ]
    .contains(&name)
        || !rewrite::is_query_var(name)
}

/// The post a request asks for, as `(query var, ID, post type)`: a non-zero
/// `page_id` takes the place of `p`'s ID, but `p` keeps the post type, and
/// an ID of 0 asks for no post.
fn single_post(query: &HashMap<String, String>) -> Option<(&'static str, u64, &'static str)> {
    let id = |name| query.get(name).map_or(0, |value| absint(value));
    match (id("p"), id("page_id")) {
        (0, 0) => None,
        (0, page_id) => Some(("page_id", page_id, "page")),
        (p, page_id) => Some(("p", if page_id > 0 { page_id } else { p }, "post")),
    }
}

/// Static file trees: never redirected or rewritten, so their public URLs
/// stay as they are. Of them, the default theme's and `wp-includes` files
/// are served.
fn is_static(path: &str) -> bool {
    path.starts_with("/wp-content/") || path.starts_with("/wp-includes/")
}

/// The redirect of an address that is only written another way.
fn canonical_redirect(site: &Site, uri: &Uri, query: &HashMap<String, String>) -> Option<String> {
    let (path, raw_query) = (uri.path(), uri.query());
    if reserved(path) {
        return None;
    }
    // A sitemap ask is redirected by `redirect_canonical()`'s own sitemap
    // block, which runs before its trailing slash.
    canonical_path(site, path, raw_query)
        .filter(|_| quiet(query, raw_query).is_none() && !sitemaps::asked(query))
}

/// What the main query of `uri` finds, or the redirect of what it does not;
/// `original` is the request as made, a pretty path where `uri` holds the
/// query it stands for. What it found under a redirect of its own is left in `beneath`.
async fn found(
    site: &Arc<Site>,
    (uri, original): (&Uri, &Uri),
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
    beneath: &mut Option<Request>,
) -> Result<Outcome, DbError> {
    let (path, raw_query) = (uri.path(), uri.query());
    if reserved(path) {
        return Ok(Outcome::Page(Box::new(not_found(site, false))));
    }
    // `WP::query_vars`, which `handle_404()` reads, before the page on the
    // front takes its place.
    let asked = query;
    let front = front_query(site, query);
    let query = front.as_ref().unwrap_or(query);
    // The path has been parsed or is ignored. Author archives give away
    // login names, so they are off by default (docs/SECURITY_MODEL.md).
    // A structure with `%author%` names the author of a post's link, which
    // is no archive. With them on, an author with other query vars than
    // paging and feeds is not ported.
    let post_asked = ["p", "page_id", "name", "pagename"]
        .iter()
        .any(|name| query.get(*name).is_some_and(|v| !v.is_empty()));
    if (query.contains_key("author") || (query.contains_key("author_name") && !post_asked))
        && (!site.author_archives || query.keys().any(|name| !author_alone(name)))
    {
        return Ok(Outcome::Page(Box::new(not_found(site, false))));
    }
    // A negative or array `p` is `error=404` too: the 404 page with a 200
    // (where `WP::send_headers()` sends the var's own status), or where an
    // invalid date or the post of `p`, `page_id` or `attachment_id` sends it.
    let current = format!("{}{path}?{}", site.origin(), raw_query.unwrap_or_default());
    // `subpost_id`, when set, is `attachment_id`.
    let attachment = ["subpost_id", "attachment_id"]
        .iter()
        .find_map(|k| query.get(*k).filter(|v| !v.is_empty()))
        .map_or(0, |id| absint(id));
    // RSS2, Atom, RDF and RSS 0.92 feeds. `feed=rss` alone redirects to
    // RSS2, as `redirect_canonical()` rewrites only that pair.
    let flag = |name| query.get(name).is_some_and(|v| !v.is_empty() && v != "0");
    let redirect = (query.get("feed").map(String::as_str) == Some("rss"))
        .then(|| rss2_location(site, path, raw_query));
    // `do_feed()`'s feed, without the pad of underscores; any other is refused.
    let format = query.get("feed").filter(|f| !f.is_empty()).map(|f| {
        match f.replace("comments-", "").trim_start_matches('_') {
            "" | "rss2" | "feed" => feed::Format::Rss2,
            "atom" => feed::Format::Atom,
            "rdf" => feed::Format::Rdf,
            "rss" => feed::Format::Rss092,
            _ => feed::Format::Invalid,
        }
    });
    // `parse_query()` sets the error on the query. Only the original error
    // var sets the HTTP status of a feed in `WP::send_headers()`.
    let explicit = asks_404(query);
    let bad = bad_p(query, raw_query);
    let normalized;
    let query = if bad {
        let mut vars = query.clone();
        vars.remove("p");
        vars.insert("error".into(), "404".into());
        normalized = vars;
        &normalized
    } else {
        query
    };
    let error = bad || explicit;
    let id = |name| query.get(name).map_or(0, |v| absint(v));
    // The post `p`, `page_id` or `attachment_id` names; ID 0 is no post's.
    let target = id("p").max(id("page_id")).max(attachment);
    if let Some(format) = format.filter(|_| error && target > 0) {
        let post = extensions::main_query::by_id(site, query, "p", target).await?;
        // Only the redirect may use a post the main query excluded.
        let excluded = if post.is_none() && extensions::main_query::hooks(site).is_some() {
            site.db.post(target).await?
        } else {
            None
        };
        let target = post.as_ref().or(excluded.as_ref());
        let mut page = not_found(site, false);
        if let Some(location) = id_redirect(site, target, raw_query, viewer, &mut page).await
            && location != current
        {
            return Ok(Outcome::Redirect(location));
        }
        if let Some(post) = post.filter(|post| viewable(post, &["post"])) {
            page.request.post = Some(post.id);
            page.request.found_posts = 1;
            page.request.posts.push(post);
        }
        return error_404_feed(site, page, format, explicit).await;
    }
    // An empty `feed` asks for none.
    if error && format.is_none() {
        extensions::main_query::missing(site, query);
        if let Some(location) = date_redirect(site, raw_query, query) {
            return Ok(Outcome::Redirect(location));
        }
        let missing = error_404(site, false);
        let outcome = redirect_to(site, target, raw_query, viewer, &current, missing).await?;
        // `get_search_query()` reads `s` on the 404 page too.
        return Ok(match outcome {
            Outcome::Page(mut page) => {
                page.request.search_query =
                    shown_search(query).map_or_else(Vec::new, String::into_bytes);
                Outcome::Page(page)
            }
            outcome => outcome,
        });
    }
    // `attachment_id`, or `subpost_id` over it, is get_posts()'s `p`: a post
    // or page redirects to its link.
    let alone = ["p", "page_id", "name", "pagename", "feed"]
        .iter()
        .all(|k| !query.contains_key(*k));
    if alone && attachment > 0 {
        let post = extensions::main_query::by_id(site, query, "attachment_id", attachment).await?;
        if let Some(post) = post.filter(|p| p.post_type == "attachment") {
            let asked = attachment_page::Asked {
                query,
                original,
                key: "attachment_id",
            };
            return attachment_page::outcome(site, post, viewer, asked, beneath).await;
        }
        let missing = not_found(site, false);
        return redirect_to(site, attachment, raw_query, viewer, &current, missing).await;
    }
    let feeds = (format, redirect.clone());
    if let Some(outcome) =
        post_types::outcome(site, (query, raw_query), viewer, feeds, &current).await?
    {
        return Ok(outcome);
    }
    // The post a slug found, which its ID need not read again.
    let mut found = None;
    let single = match single_post(query) {
        Some(single) => Some(single),
        None => match by_slug(
            site,
            raw_query,
            query,
            viewer,
            extensions::main_query::hooks(site),
        )
        .await?
        {
            Some(Slug::Moved(location)) => return Ok(Outcome::Redirect(location)),
            Some(Slug::Attachment(post, key)) => {
                let asked = attachment_page::Asked {
                    query,
                    original,
                    key,
                };
                return attachment_page::outcome(site, *post, viewer, asked, beneath).await;
            }
            Some(Slug::Post(single, post)) => {
                found = post.map(|post| *post);
                Some(single)
            }
            None => None,
        },
    };
    // `is_posts_page`: the page for posts, by `page_id` or `pagename`, is
    // the posts listed under its title.
    let posts_page = single
        .filter(|&(name, id, _)| name != "p" && site.posts_page() == Some(id))
        .map(|(name, id, _)| (name, id));
    let single = single.filter(|_| posts_page.is_none());
    let single_requested = single.is_some();
    if let Some(format) = format.filter(|_| error && single_requested) {
        return error_404_feed(site, not_found(site, false), format, explicit).await;
    }
    let with_comments =
        query.get("feed").is_some_and(|f| f.contains("comments-")) || flag("withcomments");
    let comment_feed = with_comments || (single_requested && !flag("withoutcomments"));
    // A `cat` that only excludes makes no archive; one that includes is a
    // term archive.
    let archive = ["s", "m", "year", "monthnum", "day"]
        .iter()
        .any(|k| query.contains_key(*k));
    if let Some(format) = format.filter(|_| !single_requested) {
        // A search's or archive's comment feed lists the comments on the
        // posts it matches.
        let (post_query, terms) = main_query(site, query, true).await?;
        let post_query = viewer::listing(post_query, viewer);
        let comments = comment_feed.then(|| {
            if archive || terms.archive.is_some() {
                feed::CommentsOf::Posts(Box::new(post_query.clone()))
            } else {
                feed::CommentsOf::Site
            }
        });
        let ids = posts_page.map(|(_, id)| id);
        let (page, found) = list(site, query, true, (post_query, terms), ids).await?;
        let mut page = posts_page_titled(site, page, posts_page, found.as_ref(), Paging::of(query));
        if error {
            page.title = not_found(site, false).title;
        }
        // A paged query with nothing in it is a 404: a feed of no posts,
        // never of comments, titled as the 404 page.
        let missing = page.request.not_found && Paging::of(query).is_paged();
        let comments = comments.filter(|_| !missing && !error);
        let missing = missing || explicit;
        // The posts page, asked for by `page_id` or `pagename`, lists no
        // comments but its headers count their last change.
        let comment_time = posts_page.is_some() && !flag("withoutcomments");
        let page = std::future::ready(Ok(page));
        let comments = (comments, comment_time);
        return feed::outcome(site, page, comments, format, redirect, missing).await;
    }
    match single {
        Some((name, id, post_type)) => {
            // Slug lookups ran the hooks before deciding whether to guess a redirect.
            let by_id = matches!(name, "p" | "page_id");
            let post = if by_id {
                extensions::main_query::by_id(site, query, name, id).await?
            } else {
                found
            };
            if by_id
                && post.is_none()
                && format.is_none()
                && extensions::main_query::hooks(site).is_some()
            {
                let missing = not_found(site, false);
                return redirect_to(site, target, raw_query, viewer, &current, missing).await;
            }
            let queried = if queryable_post_type(query) == Some("attachment") {
                "attachment"
            } else {
                post_type
            };
            if format.is_none()
                && queried == "attachment"
                && let Some(post) = post.as_ref().filter(|p| p.post_type == "attachment")
            {
                let asked = attachment_page::Asked {
                    query,
                    original,
                    key: name,
                };
                return attachment_page::outcome(site, post.clone(), viewer, asked, beneath).await;
            }
            // `get_post_status()`: an attachment inherits its parent's status.
            let status = match &post {
                Some(p) => effective_status(site, p).await,
                None => String::new(),
            };
            // `redirect_canonical()` keeps a redirect to a post the user can
            // see: published, or private and theirs to read.
            let readable = match &post {
                Some(p) => viewer::private_readable(site, viewer, p.id, &status).await,
                None => false,
            };
            let hidden = post
                .as_ref()
                .is_some_and(|p| hides(p, &status, format.is_some()) && !readable);
            // An attachment or an extension's type's post is only redirected to.
            let shown_type = |p: &Post| {
                matches!(p.post_type.as_str(), "post" | "page" | "attachment")
                    || site.rewriter.viewable(&p.post_type).is_some()
            };
            let found = match post.filter(shown_type) {
                // Of the other type, it is only redirected to.
                Some(p) if p.post_type != queried => {
                    (readable || status == "publish").then_some((p, false))
                }
                Some(mut p) => {
                    p.status = status;
                    shown(site, viewer, p, raw_query).await
                }
                None => None,
            };
            let preview = found.as_ref().is_some_and(|(_, preview)| *preview);
            let post = found.map(|(post, _)| post);
            let link = match &post {
                Some(post) => site.permalink_for(post, viewer).await,
                None => String::new(),
            };
            // The feed of an attachment of no post goes to its file while
            // attachments have no pages.
            let file = match &post {
                Some(p)
                    if (p.post_type.as_str(), p.parent) == ("attachment", 0)
                        && is_empty_string(site.raw_option("wp_attachment_pages_enabled")) =>
                {
                    let id = p.id;
                    let url = site
                        .read_if(true, None, move |reads| {
                            hyscribe_render::attachment::attachment_url(reads, id)
                                .map(|url| lossy(&url))
                        })
                        .await;
                    Some(url)
                }
                _ => None,
            };
            // `?p=` for a page or attachment, or `?page_id=` for a post or attachment.
            let elsewhere = |post: &Post| {
                (post.post_type != queried).then(|| post_location(&link, post, raw_query))
            };
            Ok(match (format, post) {
                // A feed's redirect keeps the feed's headers; a preview has none.
                (Some(format), found) => {
                    let past = found
                        .as_ref()
                        .filter(|p| past_pages(asked, p))
                        .map(|_| past_pages_location(query, &link, raw_query, name));
                    // A `page` past the last that is no number.
                    let garbled = matches!(past, Some(None));
                    let redirect = found
                        .as_ref()
                        .and_then(elsewhere)
                        .or(past.flatten())
                        // Asked for by ID, a garbled `page` is a 404
                        // feed; by name, it goes to the feed by ID.
                        .or_else(|| {
                            found
                                .as_ref()
                                .filter(|_| by_id != garbled)
                                .and_then(|post| match &file {
                                    Some(url) => {
                                        url.as_ref().map(|url| tack(url, raw_query, &SINGULAR_ARGS))
                                    }
                                    None => {
                                        let link =
                                            single_feed_location(site, raw_query, post, garbled);
                                        Some(link)
                                    }
                                })
                        })
                        .filter(|location| *location != current)
                        .or(redirect.filter(|_| !hidden))
                        .filter(|_| !preview);
                    // The 404 feed lists the post, never its comments; a post
                    // the user is not shown has none listed, as ID 0 has none.
                    let feed_404 = garbled && by_id;
                    let listed = found.as_ref().map_or(0, |post| post.id);
                    let comments = (comment_feed && !feed_404)
                        .then_some(feed::CommentsOf::Post(listed, post_type == "post"));
                    let page = async {
                        Ok(found.map_or_else(
                            || Page {
                                hidden,
                                ..missing_single(site)
                            },
                            |p| {
                                let mut page = single_page(site, p, Paging::default());
                                if feed_404 {
                                    page.title = not_found(site, false).title;
                                }
                                page.request.preview = preview;
                                page
                            },
                        ))
                    };
                    return feed::outcome(
                        site,
                        page,
                        (comments, false),
                        format,
                        redirect,
                        feed_404,
                    )
                    .await;
                }
                (None, Some(post)) => match elsewhere(&post) {
                    Some(location) => Outcome::Redirect(location),
                    None => match paged_single(site, asked, query, raw_query, &link, name, post) {
                        Outcome::Page(mut page) => {
                            page.request.preview = preview;
                            Outcome::Page(page)
                        }
                        outcome => outcome,
                    },
                },
                (None, None) => Outcome::Page(Box::new(Page {
                    hidden,
                    ..not_found(site, false)
                })),
            })
        }
        None => {
            let (post_query, terms) = main_query(site, query, false).await?;
            let main = (viewer::listing(post_query, viewer), terms);
            let ids = posts_page.map(|(_, id)| id);
            let (page, found) = list(site, query, false, main, ids).await?;
            let redirect =
                posts_page_redirect(site, posts_page, &page, found.as_ref(), query, raw_query);
            if let Some(location) = redirect.await.filter(|location| *location != current) {
                return Ok(Outcome::Redirect(location));
            }
            let page = posts_page_titled(site, page, posts_page, found.as_ref(), Paging::of(query));
            // redirect_canonical() sends an invalid date on only from a 404.
            Ok(
                match date_redirect(site, raw_query, query).filter(|_| page.request.not_found) {
                    Some(location) => Outcome::Redirect(location),
                    None => Outcome::Page(Box::new(page)),
                },
            )
        }
    }
}

/// `redirect_canonical()` for the page for posts, `found` when it exists,
/// asked for by `page_id` or `pagename`. With posts listed, a `page` is a
/// 404 (it has no `<!--nextpage-->` pages) sent to the page found by
/// `pagename`, else to the first post. Another 404 by `page_id` goes to the
/// page; `page_id` stays when the page's link names it.
async fn posts_page_redirect(
    site: &Arc<Site>,
    asked: Option<(&str, u64)>,
    page: &Page,
    found: Option<&Post>,
    query: &HashMap<String, String>,
    raw_query: Option<&str>,
) -> Option<String> {
    let (by, _) = asked?;
    let paged = !page.request.posts.is_empty()
        && query
            .get("page")
            .is_some_and(|v| !is_empty_string(v.as_bytes()));
    let post = match by {
        "page_id" if paged => page.request.posts.first(),
        _ if paged || by == "page_id" && page.request.not_found => found,
        _ => None,
    }
    // Only to a post a visitor is shown.
    .filter(|post| viewable(post, &["post", "page"]))?;
    let link = site.permalink(post).await;
    let drop: Vec<&str> = [
        ("page", paged),
        ("page_id", by == "page_id" && site.permalinks().pretty()),
    ]
    .into_iter()
    .filter_map(|(arg, dropped)| dropped.then_some(arg))
    .collect();
    Some(tack(&link, raw_query, &drop))
}

/// `page` as the page for posts, `found` when it exists, lists the posts:
/// that page queried and its title first in the document's. A 404 keeps
/// its title, and the page only as `pagename` (`by`) found it.
fn posts_page_titled(
    site: &Site,
    mut page: Page,
    asked: Option<(&str, u64)>,
    found: Option<&Post>,
    paging: Paging,
) -> Page {
    let Some((by, id)) = asked else {
        return page;
    };
    if page.request.not_found {
        if by == "pagename" {
            page.request.queried_object_id = id;
        }
        return page;
    }
    if let Some(post) = found {
        page.request.queried_object_id = id;
        page.title = document_title(site, single_post_title(post), paging, false);
    }
    page
}

/// The `paged` and `page` query vars, as `WP_Query` casts them.
#[derive(Clone, Copy, Default)]
struct Paging {
    paged: u64,
    page: u64,
}

impl Paging {
    fn of(query: &HashMap<String, String>) -> Paging {
        let var = |name, trim: &[char]| query.get(name).map_or(0, |v| absint(v.trim_matches(trim)));
        Paging {
            paged: var("paged", &[]),
            page: var("page", &['/']),
        }
    }

    fn is_paged(self) -> bool {
        self.paged > 1
    }

    /// `wp_get_document_title()`'s page part.
    fn title(self) -> Option<String> {
        let page = self.paged.max(self.page);
        (page >= 2).then(|| format!("Page {page}"))
    }
}

/// `single_post_title()`: the title through its filters.
fn single_post_title(post: &Post) -> String {
    term_title(&post.title)
}

/// `single_term_title()`: a category's or a tag's name through the
/// `single_cat_title` and `single_tag_title` filters (`wptexturize()` and
/// `strip_tags()`), the filters `single_post_title` has too. A post format's name has no filter, and is a plain word
/// they leave as it is.
fn term_title(name: &[u8]) -> String {
    lossy(&strip_tags(&wptexturize(name, &CORE_SHORTCODE_TAGS)))
}

/// What `wp_get_document_title()` builds a title from: `title`, the page
/// part, and on the front page the tagline, elsewhere the site's name.
fn document_title(site: &Site, title: String, paging: Paging, front: bool) -> DocumentTitle {
    DocumentTitle {
        title,
        page: paging.title(),
        context: if front {
            TitleContext::Tagline(site.tagline())
        } else {
            TitleContext::Site(site.name())
        },
    }
}

/// A singular page with the `page` var: the page if `(int)` of it is within
/// the post's pages, else a redirect dropping it, or a 404 for no number.
fn paged_single(
    site: &Site,
    asked: &HashMap<String, String>,
    query: &HashMap<String, String>,
    raw_query: Option<&str>,
    link: &str,
    name: &str,
    post: Post,
) -> Outcome {
    if !past_pages(asked, &post) {
        Outcome::Page(Box::new(single_page(site, post, Paging::of(query))))
    } else if let Some(location) = past_pages_location(query, link, raw_query, name) {
        Outcome::Redirect(location)
    } else {
        Outcome::Page(Box::new(not_found(site, false)))
    }
}

/// `handle_404()` for a singular post: a `page` asked for that is not one
/// of its `<!--nextpage-->` pages.
fn past_pages(asked: &HashMap<String, String>, post: &Post) -> bool {
    let Some(page) = asked.get("page").filter(|v| !v.is_empty() && *v != "0") else {
        return false;
    };
    let breaks = post
        .content
        .windows(15)
        .filter(|w| *w == b"<!--nextpage-->")
        .count();
    let number = hyscribe_phpser::Value::String(page.trim_matches('/').into()).to_int();
    !(breaks > 0 && number <= i64::try_from(breaks).unwrap_or(i64::MAX) + 1)
}

/// Where `redirect_canonical()` sends a post's 404 for a page past its
/// last, a number: the post's `link` without `page`. Asked for by `p` or
/// `page_id` (`name`), the singular vars `link` has no value for go too
/// (`_remove_qs_args_if_not_in_url()`).
fn past_pages_location(
    query: &HashMap<String, String>,
    link: &str,
    raw_query: Option<&str>,
    name: &str,
) -> Option<String> {
    if Paging::of(query).page == 0 {
        return None;
    }
    let in_link = parse_str(link.split_once('?').map_or("", |(_, q)| q).as_bytes());
    let absent = SINGULAR_ARGS
        .into_iter()
        .filter(|arg| matches!(name, "p" | "page_id") && in_link.get_str(arg).is_none());
    let drop: Vec<&str> = ["page"].into_iter().chain(absent).collect();
    Some(tack(link, raw_query, &drop))
}

/// A post or page on its own, with its type's template hierarchy.
fn single_page(site: &Site, post: Post, paging: Paging) -> Page {
    let name = lossy(&post.name);
    // `is_front_page()`: the page on the front, which `front-page` shows.
    let front = post.post_type == "page" && site.front_page() == Some(post.id);
    let mut candidates = if post.post_type == "page" {
        vec![
            format!("page-{name}"),
            format!("page-{}", post.id),
            "page".into(),
            "singular".into(),
            "index".into(),
        ]
    } else {
        let kind = &post.post_type;
        let mut candidates = Vec::new();
        if kind == "attachment" {
            // `get_attachment_template()`, whose names no block theme has.
            let (kind, subtype) = post
                .mime_type
                .split_once('/')
                .unwrap_or((&post.mime_type, ""));
            if !subtype.is_empty() {
                candidates.push(format!("{kind}-{subtype}"));
                candidates.push(subtype.to_string());
            }
            candidates.push(kind.to_string());
            candidates.push("attachment".into());
        }
        let kind = &post.post_type;
        candidates.extend([
            format!("single-{kind}-{name}"),
            format!("single-{kind}"),
            "single".into(),
            "singular".into(),
            "index".into(),
        ]);
        candidates
    };
    let policy = site.option("wp_page_for_privacy_policy");
    if is_privacy_policy(policy.as_bytes(), &post) {
        candidates.insert(0, "privacy-policy".into());
    }
    if front {
        candidates.insert(0, "front-page".into());
    }
    let request = Request {
        singular: true,
        front_page: front,
        queried_object_id: post.id,
        post: Some(post.id),
        paged: paging.paged,
        // A singular query has no limit: it found its one post.
        found_posts: 1,
        page: paging.page,
        now: now(),
        ..Request::default()
    };
    Page {
        status: StatusCode::OK,
        title: if front {
            document_title(site, site.name(), paging, true)
        } else {
            document_title(site, single_post_title(&post), paging, false)
        },
        candidates,
        request: Request {
            posts: vec![post],
            ..request
        },
        hidden: false,
    }
}

/// `WP_Query::parse_query()` with a page on the front: a query of nothing
/// but `preview`, `page`, `paged` and `cpage` (an `embed` and an empty
/// `pagename` aside) asks for that page, with `paged` as its `page`. The
/// request stays `is_paged()`.
fn front_query(site: &Site, query: &HashMap<String, String>) -> Option<HashMap<String, String>> {
    let front = site.front_page().filter(|&id| id != 0)?;
    let paging = ["preview", "page", "paged", "cpage", "embed"];
    if query.iter().any(|(name, value)| {
        rewrite::is_query_var(name)
            && !paging.contains(&name.as_str())
            && !(name == "pagename" && value.is_empty())
    }) {
        return None;
    }
    let mut query = query.clone();
    query.insert("page_id".into(), front.to_string());
    if let Some(paged) = query
        .get("paged")
        .filter(|p| !is_empty_string(p.as_bytes()))
        .cloned()
    {
        query.insert("page".into(), paged);
    }
    Some(query)
}

/// The query of a list page and the term archive its tax query makes.
async fn main_query(
    site: &Site,
    query: &HashMap<String, String>,
    feed: bool,
) -> Result<(PostQuery, Resolved), DbError> {
    let tax = tax_query(query);
    let (slugs, ids) = tax.lookups();
    let terms = if slugs.is_empty() && ids.is_empty() {
        Vec::new()
    } else {
        site.db.find_terms(&slugs, &ids).await?
    };
    let hierarchy = site.options.get("category_children");
    let mut resolved = tax.resolve(&terms, hierarchy.map_or(&[][..], Vec::as_slice));
    // An author with other archive vars is turned down in `route()`.
    let authors = match query::authors(query) {
        Some(authors) => Some(author_archive(site, &authors, &mut resolved).await?),
        None => None,
    };
    let term_archive = resolved.archive.is_some();
    let mut post_query = post_query(site, query, feed, resolved.filters.clone(), term_archive);
    if let Some((included, excluded)) = authors {
        match included {
            Some(included) => post_query.authors = included,
            None => post_query.include = Some(Vec::new()),
        }
        post_query.excluded_authors = excluded;
    }
    Ok((post_query, resolved))
}

/// `is_author()`'s archive of `authors` into `resolved`, and the posts'
/// `author__in` (none for no post) and `author__not_in`: `author`'s IDs,
/// then the `author_name` user's, which `get_posts()` also requires.
async fn author_archive(
    site: &Site,
    authors: &query::Authors,
    resolved: &mut Resolved,
) -> Result<(Option<Vec<u64>>, Vec<u64>), DbError> {
    let (excluded, included): (Vec<i64>, Vec<i64>) = authors.ids.iter().partition(|&&id| id <= 0);
    let mut excluded: Vec<u64> = excluded.iter().map(|id| id.unsigned_abs()).collect();
    excluded.sort_unstable();
    let mut included: Vec<u64> = included.iter().map(|id| id.unsigned_abs()).collect();
    if !excluded.is_empty() {
        included.clear();
    }
    // `(int) get_query_var( 'author' )`, and whether it is one number:
    // `author_name` makes it the ID of the user it names, or 0.
    let mut id = authors.ids.first().copied().unwrap_or_default();
    let mut numeric = authors.ids.len() == 1;
    let mut matched = Some(included);
    if let Some(name) = &authors.name {
        let asked = hyscribe_model::UserQuery {
            nicenames: vec![name.clone()],
            ..hyscribe_model::UserQuery::default()
        };
        let user = site.db.user_query(&asked).await?.into_iter().next();
        let user_id = user.map_or(0, |user| user.id);
        matched = matched.filter(|ids| ids.is_empty() || ids.contains(&user_id));
        matched = matched.map(|_| vec![user_id]);
        id = i64::try_from(user_id).unwrap_or_default();
        numeric = true;
    }
    // A user exists only for a positive ID.
    let user = match u64::try_from(id) {
        Ok(id) => site.db.user(id).await?,
        Err(_) => None,
    };
    resolved.author_exists = numeric && user.is_some();
    resolved.archive = Some(Archive::Author(id, user));
    Ok((matched, excluded))
}

/// Where [`arrays_in_query`] keeps an `orderby` given as an array. Its own
/// name holds a NUL, which no query var of the site has, and it is removed
/// from the request's query first, so only that function sets it.
const ORDERBY_LIST: &str = "orderby\0list";

/// What the request's query as a map cannot hold, from `$_GET` as PHP reads
/// it: `WP_Query::parse_query()` empties a search given as an array, still a
/// search, and an `orderby` given as an array (`orderby[title]=asc`) goes to
/// [`ORDERBY_LIST`] as `key=asc` or `key=desc` pairs in the order sent.
pub(crate) fn arrays_in_query(query: &mut HashMap<String, String>, get: &Value) {
    if get.get_str("s").is_some_and(|s| s.as_array().is_some()) {
        query.insert("s".into(), String::new());
    }
    query.remove(ORDERBY_LIST);
    if let Some(list) = get.get_str("orderby").and_then(Value::as_array) {
        // parse_order(): only the string `ASC`, in any case, is ascending.
        let pairs: Vec<String> = list
            .iter()
            .map(|(key, order)| {
                let asc = matches!(order, Value::String(o) if o.eq_ignore_ascii_case(b"asc"));
                let name: String = key
                    .to_php_string()
                    .iter()
                    .map(|b| format!("%{b:02X}"))
                    .collect();
                format!("{name}={}", if asc { "asc" } else { "desc" })
            })
            .collect();
        query.remove("orderby");
        query.insert(ORDERBY_LIST.into(), pairs.join("&"));
    }
}

/// The most sorting keys a request's `orderby` may name: each column counts
/// once, as a repeated one sorts nothing more.
const MAX_ORDER_KEYS: usize = 16;

/// `orderby` and `order` as `WP_Query::get_posts()` reads them from a
/// visitor's query vars: only the names `parse_orderby()` allows reach the
/// SQL, as the same words of a block's query.
fn visitor_order(
    query: &HashMap<String, String>,
    posts: &PostQuery,
) -> Option<Vec<(OrderBy, bool)>> {
    let ascending = query
        .get("order")
        .is_some_and(|order| order.eq_ignore_ascii_case("asc"));
    let by = match query.get(ORDERBY_LIST) {
        Some(list) => parse_str(list.as_bytes()),
        None => match query
            .get("orderby")
            .filter(|by| !is_empty_string(by.as_bytes()))
        {
            Some(by) => Value::String(by.clone().into_bytes()),
            // Without a sort the default order takes the direction asked,
            // after a search's relevance.
            None => {
                return ascending.then(|| {
                    let relevance = posts
                        .order
                        .iter()
                        .take_while(|(by, _)| *by == OrderBy::Relevance);
                    relevance.copied().chain([(OrderBy::Date, true)]).collect()
                });
            }
        },
    };
    if by.as_bytes() == Some(b"none") {
        return None;
    }
    Some(distinct(hyscribe_render::order_by(&by, ascending, posts)))
}

/// Each column of `order` once, at most [`MAX_ORDER_KEYS`] of them.
fn distinct(mut order: Vec<(OrderBy, bool)>) -> Vec<(OrderBy, bool)> {
    let mut seen = Vec::new();
    order.retain(|(column, _)| {
        let fresh = !seen.contains(column);
        seen.push(*column);
        fresh
    });
    order.truncate(MAX_ORDER_KEYS);
    order
}

/// The search, as parse_search() leaves it: without line breaks.
fn shown_search(query: &HashMap<String, String>) -> Option<String> {
    // `parse_query()` empties a search over 1600 bytes.
    query.get("s").map(|s| {
        if s.len() > 1600 {
            String::new()
        } else {
            s.replace(['\r', '\n'], "")
        }
    })
}

/// The owner's `posts_per_page` or `posts_per_rss` setting: `-1` lists every
/// post in WordPress, capped here at 1000, and any other value as `WP_Query`
/// reads it up to 1000.
fn owner_per_page(setting: &str) -> u64 {
    match Value::String(setting.as_bytes().to_vec()).to_int() {
        -1 => 1000,
        n => n.unsigned_abs().clamp(1, 1000),
    }
}

/// The query of a list page with the tax query's `terms`; a feed lists
/// `posts_per_rss` posts.
fn post_query(
    site: &Site,
    query: &HashMap<String, String>,
    feed: bool,
    terms: Vec<TermFilter>,
    term_archive: bool,
) -> PostQuery {
    let search = shown_search(query);
    let ranked = search
        .as_ref()
        .is_some_and(|s| !is_empty_string(s.as_bytes()));
    let flag = |name| {
        query
            .get(name)
            .is_some_and(|v| !is_empty_string(v.as_bytes()))
    };
    let exact = flag("exact");
    let date = date_query(query);
    let per_page = owner_per_page(&site.option(if feed {
        "posts_per_rss"
    } else {
        "posts_per_page"
    }));
    // The home list's first page puts sticky posts first.
    let home = search.is_none() && !feed && !date.archive && !term_archive;
    let paged = Paging::of(query).paged;
    let sticky = if home && paged <= 1 {
        sticky_posts(
            site.options
                .get("sticky_posts")
                .map_or(&[][..], Vec::as_slice),
        )
    } else {
        vec![]
    };
    let mut posts = PostQuery {
        // _post_format_request() sets the post format's post types over any
        // other; `WP::parse_request()` keeps a publicly queryable one, which
        // lists only its published posts; a search covers every type not
        // excluded from it.
        post_types: match queryable_post_type(query) {
            _ if query.contains_key("post_format") => vec!["post".into()],
            Some(post_type) => vec![post_type.into()],
            None if search.is_some() => {
                let own = site.rewriter.post_types.iter();
                let own = own.filter(|own| !own.exclude_from_search);
                let core = ["post", "page", "attachment"].map(String::from).into_iter();
                core.chain(own.map(|own| own.name.clone())).collect()
            }
            None => vec!["post".into()],
        },
        // `sentence` makes the whole search one term.
        // `parse_search()` runs for a search of any length, `0` too.
        search: match &search {
            Some(s) if flag("sentence") && !s.is_empty() => vec![s.clone()],
            Some(s) => search_terms(s),
            None => Vec::new(),
        },
        exact,
        sentence: search.clone().unwrap_or_default(),
        search_count: match &search {
            Some(_) if flag("sentence") => 1,
            Some(s) => search_count(s),
            None => 1,
        },
        // WordPress sorts a search not `empty()` by relevance, then date,
        // except in feeds and exact searches.
        order: if ranked && !feed && !exact {
            vec![(OrderBy::Relevance, false), (OrderBy::Date, false)]
        } else {
            vec![]
        },
        terms,
        sticky,
        year: date.year,
        month: date.month,
        day: date.day,
        time: date
            .time
            .into_iter()
            .chain(date.week.map(|week| TimeCondition::Week {
                week,
                start_of_week: Value::String(site.option("start_of_week").into()).to_int(),
            }))
            .collect(),
        // Two dates for one part match nothing.
        include: date.conflicting.then(Vec::new),
        limit: u32::try_from(per_page).unwrap_or(10),
        offset: u32::try_from(offset(paged, per_page)).unwrap_or(u32::MAX),
        ..PostQuery::default()
    };
    if let Some(order) = visitor_order(query, &posts) {
        posts.order = order;
    }
    let asked = query.get("orderby").map(|by| urldecode(by.as_bytes()));
    if ranked && asked.as_deref() == Some(b"relevance") {
        let titled = posts.search.iter().any(|term| !term.starts_with('-'));
        if titled && !exact {
            posts.order.insert(0, (OrderBy::Relevance, false));
        } else {
            // `WP_Query` has no term to rank by then, and writes an order
            // that is not SQL.
            posts.include = Some(Vec::new());
        }
    }
    posts
}

/// Where `redirect_canonical()` sends an invalid date: its month's or
/// year's `m`, with the request's own `m` in its place, then the other
/// arguments.
fn date_redirect(
    site: &Site,
    raw_query: Option<&str>,
    query: &HashMap<String, String>,
) -> Option<String> {
    let link = format!("{}/?{}", site.home, date_query(query).canonical?);
    Some(tack(&link, raw_query, &["year", "monthnum", "day"]))
}

/// `error=404`: the 404 page, which `handle_404()` sends with a 200.
fn error_404(site: &Site, feed: bool) -> Page {
    let mut page = not_found(site, feed);
    page.status = StatusCode::OK;
    page
}

/// `WP_Query`'s offset of page `paged`: past the integers, PHP's product is
/// a float, which `absint()` wraps.
fn offset(paged: u64, per_page: u64) -> u64 {
    let skipped = paged.max(1) - 1;
    skipped.checked_mul(per_page).unwrap_or_else(|| {
        let product = skipped as f64 * per_page as f64;
        hyscribe_phpser::absint(&hyscribe_phpser::Value::Float(
            hyscribe_phpser::Float::from_f64(product),
        ))
    })
}

/// A list page: the home page, a search, a term or a date archive; for
/// a feed, its posts, and no 404.
async fn list(
    site: &Site,
    query: &HashMap<String, String>,
    feed: bool,
    (mut post_query, terms): (PostQuery, Resolved),
    posts_page: Option<u64>,
) -> Result<(Page, Option<Post>), DbError> {
    let term_archive = terms.archive;
    // The page for posts is the blog: a search or the date vars only
    // filter its posts.
    let blog = posts_page.is_some();
    let search = shown_search(query).filter(|_| !blog);
    let search = search.as_ref();
    let date = date_query(query);
    let dated = date.archive && !blog;
    let paging = Paging::of(query);
    let flags = extensions::main_query::Flags {
        feed,
        posts_page: blog,
        search: search.is_some(),
        paged: paging.is_paged(),
        front: site.posts_on_front(),
        date: dated,
        archive: term_archive.is_some(),
        kinds: archive_kinds(
            term_archive.as_ref(),
            dated.then_some(date.kind.as_ref()).flatten(),
        ),
    };
    let clauses = extensions::main_query::change(site, query, &flags, &mut post_query).await?;
    // `error=404`: the 404 page, but `handle_404()` sends no 404 for it; the
    // query's hooks have run first, as PHP's `get_posts()` runs them.
    if date.invalid {
        return Ok((error_404(site, feed), None));
    }
    let posts_page = async {
        match posts_page {
            Some(id) => site.db.post(id).await,
            None => Ok(None),
        }
    };
    let (posts, found, posts_page) = tokio::join!(
        site.db.main_posts(&post_query, clauses.as_ref()),
        site.db.count_main_posts(&post_query, clauses.as_ref()),
        posts_page
    );
    let (posts, found, posts_page) = posts
        .and_then(|posts| found.and_then(|found| posts_page.map(|page| (posts, found, page))))?;
    let term = match &term_archive {
        Some(Archive::Term(_, term)) => term.as_ref(),
        _ => None,
    };
    // An archive with nothing in it is a 404 unless it is of a term or an
    // author that exists, a search only when paged.
    let is_archive = dated || term_archive.is_some();
    // An extension's type or term is the queried object.
    let registered = matches!(
        term_archive,
        Some(Archive::PostType(..) | Archive::Custom(..))
    );
    let empty_404 = paging.is_paged()
        || is_archive && search.is_none() && term.is_none() && !registered && !terms.author_exists;
    if empty_404 && posts.is_empty() {
        let mut page = not_found(site, feed && !paging.is_paged());
        page.request.search_query = search.map_or_else(Vec::new, |s| s.as_bytes().to_vec());
        return Ok((page, posts_page));
    }
    let first_date = posts.first().map_or("", |post| post.date.as_str());
    let heading = if let Some(s) = search {
        Some(format!(
            "Search Results for &#8220;{}&#8221;",
            esc_attr(s.as_bytes())
        ))
    } else if let Some(Archive::Author(_, user)) = &term_archive {
        Some(
            user.as_ref()
                .map_or_else(String::new, |user| esc_html(&user.display_name)),
        )
    } else if let Some(Archive::PostType(_, object)) = &term_archive {
        Some(term_title(&object.label))
    } else if let Some(Archive::Custom(_, _, term)) = &term_archive {
        Some(
            term.as_ref()
                .map_or_else(String::new, |term| term_title(&term.name)),
        )
    } else if term_archive.is_some() {
        Some(
            term_archive
                .as_ref()
                .and_then(Archive::term)
                .map_or_else(String::new, |(_, term)| term_title(&term.name)),
        )
    } else {
        // A week's or a time's archive has no title of its own.
        dated.then(|| {
            date.kind.as_ref().map_or_else(String::new, |kind| {
                let format = match kind {
                    Archive::Day => site.option("date_format"),
                    Archive::Month => "F Y".to_string(),
                    _ => "Y".to_string(),
                };
                date::format(&format, first_date, site.zone())
            })
        })
    };
    let front = site.posts_on_front();
    let title = match heading {
        // A term or date archive without a title has the site's name alone.
        Some(heading) => document_title(site, heading, paging, false),
        // A feed is never `is_home()`, and posts away from the front have
        // no title of their own but the posts page's.
        None if feed || !front => document_title(site, String::new(), paging, false),
        None => document_title(site, site.name(), paging, true),
    };
    let mut candidates = list_templates(
        &terms.kinds,
        term_archive.as_ref(),
        search.is_some(),
        dated,
        query.contains_key("post_format"),
    );
    candidates.retain(|name| front || name != "front-page");
    // An author's ID, which `get_queried_object_id()` gives the blocks
    // that compare it with posts' as well.
    let queried_object_id = match &term_archive {
        Some(Archive::Author(id, _)) => u64::try_from(*id).unwrap_or_default(),
        Some(Archive::Custom(_, _, term)) => term.as_ref().map_or(0, |term| term.id),
        _ => term.map_or(0, |term| term.id),
    };
    let archive = term_archive.or(dated.then(|| date.kind.clone().unwrap_or(Archive::Date)));
    // The home page lists the latest posts, the default install's setting;
    // a feed is never `is_home()`.
    let home = archive.is_none() && search.is_none() && !feed;
    let request = Request {
        front_page: home && front,
        home,
        post: posts.first().map(|post| post.id),
        queried_object_id,
        archive,
        date: dated,
        search: search.map(|s| s.as_bytes().to_vec()),
        search_query: search.map_or_else(Vec::new, |s| s.as_bytes().to_vec()),
        paged: paging.paged,
        page: paging.page,
        max_pages: found.div_ceil(u64::from(post_query.limit)),
        found_posts: found,
        now: now(),
        posts,
        ..Request::default()
    };
    let page = Page {
        status: StatusCode::OK,
        title,
        candidates,
        request,
        hidden: false,
    };
    Ok((page, posts_page))
}

/// The conditional tags of an archive's own kind: `is_category`, `is_tag`,
/// `is_tax` or `is_author`, and of a date archive's `is_year`, `is_month`
/// or `is_day`.
fn archive_kinds(term_archive: Option<&Archive>, date: Option<&Archive>) -> Vec<&'static str> {
    let kind = |archive: &Archive| match archive {
        Archive::Term(Taxonomy::Category, _) => Some("is_category"),
        Archive::Term(Taxonomy::Tag, _) => Some("is_tag"),
        Archive::Term(Taxonomy::Format, _) => Some("is_tax"),
        Archive::Author(..) => Some("is_author"),
        Archive::Year => Some("is_year"),
        Archive::Month => Some("is_month"),
        Archive::Day => Some("is_day"),
        Archive::PostType(..) => Some("is_post_type_archive"),
        Archive::Custom(..) => Some("is_tax"),
        Archive::Date => None,
    };
    term_archive
        .into_iter()
        .chain(date)
        .filter_map(kind)
        .collect()
}

/// The templates the template loader tries for a list page, in its order:
/// a search's; those of the taxonomies in `kinds`, each from the queried
/// term of `term_archive`; an author's; a date archive's; then the
/// archive's, of posts first where a post format sets the `post` post type,
/// or the home page's.
fn list_templates(
    kinds: &[Taxonomy],
    term_archive: Option<&Archive>,
    search: bool,
    date: bool,
    post_format: bool,
) -> Vec<String> {
    let mut templates: Vec<String> = Vec::new();
    if search {
        templates.push("search".into());
    } else {
        let queried = term_archive.and_then(Archive::term);
        for kind in kinds {
            // get_taxonomy_template() names the queried term's taxonomy.
            let prefix = match (kind, queried) {
                (Taxonomy::Category, _) => "category".to_string(),
                (Taxonomy::Tag, _) => "tag".to_string(),
                (Taxonomy::Format, Some((taxonomy, _))) => format!("taxonomy-{}", taxonomy.name()),
                (Taxonomy::Format, None) => String::new(),
            };
            if let Some((_, term)) = queried {
                templates.push(format!("{prefix}-{}", lossy(&term.slug)));
                templates.push(format!("{prefix}-{}", term.id));
                if *kind == Taxonomy::Format {
                    templates.push(prefix.clone());
                }
            }
            if *kind == Taxonomy::Format {
                templates.push("taxonomy".into());
            } else {
                templates.push(prefix);
            }
        }
        // get_author_template().
        if let Some(Archive::Author(_, user)) = term_archive {
            if let Some(user) = user {
                templates.push(format!("author-{}", lossy(&user.nicename)));
                templates.push(format!("author-{}", user.id));
            }
            templates.push("author".into());
        }
        // get_post_type_archive_template() and get_taxonomy_template().
        match term_archive {
            Some(Archive::PostType(kind, _)) => templates.push(format!("archive-{kind}")),
            Some(Archive::Custom(taxonomy, _, term)) => {
                templates.extend(
                    term.as_ref()
                        .map(|term| format!("taxonomy-{taxonomy}-{}", lossy(&term.slug))),
                );
                templates.extend([format!("taxonomy-{taxonomy}"), "taxonomy".into()]);
            }
            _ => {}
        }
        if date {
            templates.push("date".into());
        }
        if term_archive.is_some() || date {
            if post_format {
                templates.push("archive-post".into());
            }
            templates.push("archive".into());
        } else {
            templates.extend(["front-page".into(), "home".into()]);
        }
    }
    templates.push("index".into());
    templates
}

/// `redirect_canonical()` for `feed=rss`: the same request with `feed=rss2`.
fn rss2_location(site: &Site, path: &str, raw_query: Option<&str>) -> String {
    format!("{}{path}?{}", site.origin(), rss2_query(raw_query))
}

/// `raw_query` with `feed=rss` as `feed=rss2`.
fn rss2_query(raw_query: Option<&str>) -> String {
    raw_query
        .unwrap_or_default()
        .split('&')
        .map(|pair| {
            if pair == "feed=rss" {
                "feed=rss2"
            } else {
                pair
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// `post`, of the type a singular query asks for, as `get_posts()` gives
/// it to the user (see [`viewer::seen`]), and whether it is previewed.
async fn shown(
    site: &Arc<Site>,
    viewer: Option<&Arc<viewer::Viewer>>,
    post: Post,
    raw_query: Option<&str>,
) -> Option<(Post, bool)> {
    let seen = viewer::seen(site, viewer, &post).await;
    if seen == viewer::Seen::Hidden {
        return None;
    }
    let preview = php_set(
        &parse_str(raw_query.unwrap_or_default().as_bytes()),
        "preview",
    );
    let asked = (preview, preview_nonce::asked(raw_query));
    let post = viewer::previewed(site, viewer, (post, seen), asked).await;
    Some((post, seen == viewer::Seen::Preview))
}

/// Whether a visitor sees `post`: published, and of one of `post_types`.
fn viewable(post: &Post, post_types: &[&str]) -> bool {
    post.status == "publish" && post_types.contains(&post.post_type.as_str())
}

/// `get_post_status( $post )`: an attachment's status comes from its parent
/// when `inherit`, else the post's own; a failed read leaves `post.status`
/// (`inherit`), which is never viewable.
async fn effective_status(site: &Arc<Site>, post: &Post) -> String {
    let wanted = post.clone();
    site.read_if(
        post.post_type == "attachment",
        post.status.clone(),
        move |reads| hyscribe_render::attachment::post_status(reads, &wanted),
    )
    .await
}

/// Whether `redirect_canonical()` cancels its redirects for `post`, one
/// visitors cannot see: always for a feed's `p`, and for a 404's ID unless
/// its type is not public or it is an auto-draft.
fn hides(post: &Post, status: &str, feed: bool) -> bool {
    let public = matches!(post.post_type.as_str(), "post" | "page" | "attachment");
    !(public && status == "publish") && (feed || public && post.status != "auto-draft")
}

async fn error_404_feed(
    site: &Site,
    page: Page,
    format: feed::Format,
    explicit: bool,
) -> Result<Outcome, DbError> {
    feed::outcome(
        site,
        std::future::ready(Ok(page)),
        (None, false),
        format,
        None,
        explicit,
    )
    .await
}

/// On a 404, `redirect_canonical()` reads the post by ID outside the main query.
async fn redirect_to(
    site: &Arc<Site>,
    id: u64,
    raw_query: Option<&str>,
    viewer: Option<&Arc<viewer::Viewer>>,
    current: &str,
    mut missing: Page,
) -> Result<Outcome, DbError> {
    let post = site.db.post(id).await?;
    let location = id_redirect(site, post.as_ref(), raw_query, viewer, &mut missing).await;
    Ok(match location {
        Some(location) if location != current => Outcome::Redirect(location),
        _ => Outcome::Page(Box::new(missing)),
    })
}

async fn id_redirect(
    site: &Arc<Site>,
    target: Option<&Post>,
    raw_query: Option<&str>,
    viewer: Option<&Arc<viewer::Viewer>>,
    missing: &mut Page,
) -> Option<String> {
    let post = target?;
    // `redirect_canonical()` sends a 404's `p` to any public type's post.
    let public = matches!(post.post_type.as_str(), "post" | "page" | "attachment")
        || site.rewriter.viewable(&post.post_type).is_some();
    let status = effective_status(site, post).await;
    if public
        && (status == "publish" || viewer::private_readable(site, viewer, post.id, &status).await)
    {
        let link = site.permalink_for(post, viewer).await;
        Some(post_location(&link, post, raw_query))
    } else {
        missing.hidden = hides(post, &status, false);
        None
    }
}

/// The `post_type` `WP::parse_request()` keeps: a publicly queryable one.
fn queryable_post_type(query: &HashMap<String, String>) -> Option<&str> {
    query
        .get("post_type")
        .map(String::as_str)
        .filter(|t| matches!(*t, "post" | "attachment"))
}

/// What `name` or `pagename` asks for.
enum Slug {
    /// The post found, as `(query var, ID, post type)`, ID 0 when none is.
    Post((&'static str, u64, &'static str), Option<Box<Post>>),
    /// The attachment found, and the query var that found it.
    Attachment(Box<Post>, &'static str),
    /// Where `redirect_guess_404_permalink()` sends a miss.
    Moved(String),
}

/// The post a `name` (a post) or a `pagename` (a page, by its path of
/// names) asks for, as `WP_Query` finds it, or for a miss the guess of
/// `redirect_guess_404_permalink()`: the first published post or page
/// whose name starts with the one asked for.
async fn by_slug(
    site: &Arc<Site>,
    raw_query: Option<&str>,
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
    hooks: Option<&hyscribe_ext::Request>,
) -> Result<Option<Slug>, DbError> {
    let var = |name| query.get(name).map(|v| v.trim()).filter(|v| !v.is_empty());
    let queryable = queryable_post_type(query);
    let feed = query.get("feed").is_some_and(|f| !f.is_empty());
    let feed_404 = feed && asks_404(query);
    // A post the user may not see is not found, as for a visitor.
    let visible = async |post: Option<Post>| match post {
        Some(post) if viewer::seen(site, viewer, &post).await != viewer::Seen::Hidden => Some(post),
        _ => None,
    };
    let (key, post_type, path) = if let Some(name) = var("name") {
        ("name", "post", name)
    } else if let Some(path) = var("pagename") {
        ("pagename", "page", path)
    } else if let Some(attachment) = ["subpost", "attachment"]
        .iter()
        .find_map(|k| query.get(*k).filter(|v| !v.is_empty()))
    {
        ("attachment", "attachment", attachment.as_str())
    } else {
        return Ok(None);
    };
    let name = if key == "name" {
        sanitize_title_for_query(path.as_bytes())
    } else {
        sanitize_title_for_query(&hyscribe_phpser::wp_basename(path.as_bytes()))
    };
    // The page for posts leaves name unset even on a 404. Its hooks and
    // filters belong to the list, and there is no slug to guess.
    let pages;
    let lookup = key == "pagename" && queryable.is_none();
    let page = if lookup && (!feed_404 || site.posts_page().is_some()) {
        let parts = page_path(path);
        pages = site.db.named_pages(&parts).await?;
        page_by_path(&parts, &pages)
    } else {
        None
    };
    if let Some(page) = page.filter(|p| site.posts_page() == Some(p.id)) {
        return Ok(Some(Slug::Post((key, page.id, post_type), None)));
    }
    let found = if feed_404 {
        // The guess uses the slug even if the main query would find a row.
        extensions::main_query::missing(site, query);
        Ok(None)
    } else {
        let name = String::from_utf8_lossy(&name);
        let kind = match key {
            "name" => queryable.unwrap_or("post"),
            _ => post_type,
        };
        let attachment = kind == "attachment";
        let post = match hooks {
            Some(request) => {
                let mut lookup = PostQuery {
                    post_types: vec![kind.into()],
                    statuses_out: Some(Vec::new()),
                    limit: 1,
                    ..PostQuery::default()
                };
                if key == "pagename" {
                    lookup.include = Some(vec![page.map_or(0, |p| p.id)]);
                    // `get_page_by_path()` also finds an attachment, which then
                    // is the query's type.
                    if let Some(page) = page {
                        lookup.post_types = vec![page.post_type.clone()];
                    }
                } else {
                    lookup.names.push(name.into_owned());
                }
                extensions::main_query::one(site, request, query, key, lookup).await?
            }
            None if key == "pagename" => page.cloned(),
            None if attachment || viewer.is_some() => site.db.newest_by_name(&name, kind).await?,
            None => site.db.post_by_name(&name).await?,
        };
        let found_attachment = post.as_ref().is_some_and(|p| p.post_type == "attachment");
        let (post, viewer) = if attachment || found_attachment {
            (post, None)
        } else {
            (visible(post).await, viewer)
        };
        narrowed(site, query, post, viewer).await
    };
    match found {
        Ok(None) => {}
        found => {
            return found.map(|post| {
                post.map(|post| match post.post_type.as_str() {
                    "attachment" => Slug::Attachment(Box::new(post), key),
                    _ => Slug::Post((key, post.id, post_type), Some(Box::new(post))),
                })
            });
        }
    }
    // `wp_old_slug_redirect()` runs on `template_redirect` before
    // `redirect_canonical()`, which does the guessing.
    if key == "name" && !feed {
        let name = String::from_utf8_lossy(&name);
        match old_slug(site, query, viewer, &name).await {
            Ok(None) => {}
            moved => return moved.map(|location| location.map(Slug::Moved)),
        }
    }
    let post_types = queryable.map_or(vec!["post", "page", "attachment"], |t| vec![t]);
    let date = |name| query.get(name).map(|v| absint(v)).filter(|&v| v > 0);
    // A guess past page 1 would only redirect again where a plain link
    // cannot name the page.
    let links = site.permalinks();
    let paged = date("page").filter(|&page| page > 1);
    let guess = if feed && !feed_404 || name.is_empty() || paged.is_some() && !links.pretty() {
        None
    } else {
        let name = String::from_utf8_lossy(&name);
        let parts = (date("year"), date("monthnum"), date("day"));
        site.db.guess_post(&name, &post_types, parts).await?
    };
    let Some(post) = guess else {
        return Ok(Some(Slug::Post((key, 0, post_type), None)));
    };
    if feed_404 {
        return Ok(Some(Slug::Moved(single_feed_location(
            site, raw_query, &post, true,
        ))));
    }
    // `redirect_guess_404_permalink()` keeps the page asked for.
    let mut link = site.permalink(&post).await;
    if let Some(page) = paged {
        link = links.under(&link, &page.to_string());
    }
    let mut drop = vec!["page", "feed"];
    drop.extend(singular_args_but(id_var(&post)));
    Ok(Some(Slug::Moved(tack(&link, raw_query, &drop))))
}

/// `wp_old_slug_redirect()` for a 404 of the post `name`: where the post
/// that once had the slug (or, on a date, the old date) is now, with the
/// page or embed asked for, as the filters `old_slug_redirect_post_id` and
/// `old_slug_redirect_url` leave it. PHP's lookup ignores the post's
/// status, and sends a visitor to a draft's `?p=` link too, which tells that
/// the draft exists: a post the user may not see gets no redirect here.
/// The address goes where the site's own links go.
async fn old_slug(
    site: &Arc<Site>,
    query: &HashMap<String, String>,
    viewer: Option<&Arc<viewer::Viewer>>,
    name: &str,
) -> Result<Option<String>, DbError> {
    let var = |name| query.get(name).filter(|v| !v.is_empty());
    // The post type as PHP guesses it from the query vars; a page is
    // hierarchical, which is left to the guess, and so is any other type.
    let post_type = match (var("post_type"), var("attachment"), var("pagename")) {
        (Some(post_type), ..) => post_type.as_str(),
        (None, Some(_), _) => "attachment",
        (None, None, Some(_)) => return Ok(None),
        _ => "post",
    };
    if name.is_empty() || !matches!(post_type, "post" | "attachment") {
        return Ok(None);
    }
    let date = |name| query.get(name).map(|v| absint(v)).filter(|&v| v > 0);
    let parts = (date("year"), date("monthnum"), date("day"));
    let id = match site.db.old_slug_post(name, post_type, parts).await {
        Ok(0) => site.db.old_date_post(name, post_type, parts).await,
        found => found,
    }?;
    let id = filtered_where_callbacks_may_block("old_slug_redirect_post_id", id);
    if id == 0 {
        return Ok(None);
    }
    let post = match site.db.post(id).await {
        Ok(Some(post)) if viewer::seen(site, viewer, &post).await != viewer::Seen::Hidden => post,
        found => return found.map(|_| None),
    };
    let links = site.permalinks();
    let mut link = site.permalink(&post).await;
    if let Some(paged) = date("paged").filter(|&paged| paged > 1) {
        link = links.under(&link, &format!("page/{paged}"));
    } else if var("embed").is_some() {
        link = links.under(&link, "embed");
    }
    let sent = filtered_where_callbacks_may_block("old_slug_redirect_url", link.clone());
    if sent.is_empty() {
        return Ok(None);
    }
    Ok(Some(redirect::wp_safe_redirect(
        site,
        sent.as_bytes(),
        &link,
    )))
}

/// `post` if it is one the query's date vars and search also match, as
/// `WP_Query` adds them to a slug's query; its taxonomy vars are ignored.
/// A logged in user's post may be in any status.
async fn narrowed(
    site: &Site,
    query: &HashMap<String, String>,
    post: Option<Post>,
    viewer: Option<&Arc<viewer::Viewer>>,
) -> Result<Option<Post>, DbError> {
    let date = date_query(query);
    // An invalid date still adds its conditions, which nothing meets.
    let dated = date.archive || date.invalid;
    let checked = |post: &Post| post.status == "publish" || viewer.is_some();
    match post {
        Some(post) if checked(&post) && (query.contains_key("s") || dated) => {
            let all = post_query(site, query, false, Vec::new(), false);
            let only = PostQuery {
                post_types: vec![post.post_type.clone()],
                // A singular query has no status clause: the post's own.
                statuses: vec![StatusFilter {
                    status: post.status.clone(),
                    ..StatusFilter::default()
                }],
                logged_in: viewer.is_some(),
                protected: viewer.and_then(|viewer| viewer.seen.protected()),
                // Conflicting dates already include nothing.
                include: all.include.or(Some(vec![post.id])),
                ..all
            };
            let count = site.db.count_posts(&only).await;
            count.map(|count| (count > 0).then_some(post))
        }
        post => Ok(post),
    }
}

/// The verbose page rules' check: `get_page_by_path()` finds a page or
/// attachment at `path` in a status other than the hidden internal ones.
async fn page_exists(site: &Site, path: &[u8]) -> Result<bool, DbError> {
    let parts = page_path(&String::from_utf8_lossy(path));
    let mut names = parts.clone();
    names.sort();
    names.dedup();
    let pages = site.db.named_pages(&names).await?;
    Ok(page_by_path(&parts, &pages).is_some_and(|page| matchable_status(&page.status)))
}

/// A status other than the internal ones hidden from searches, which
/// verbose page rules pass over.
fn matchable_status(status: &str) -> bool {
    !matches!(
        status,
        "trash"
            | "auto-draft"
            | "request-pending"
            | "request-confirmed"
            | "request-failed"
            | "request-completed"
    )
}

/// The arguments `redirect_canonical()` drops when it sends a request for
/// one post to that post's link.
const SINGULAR_ARGS: [&str; 6] = [
    "p",
    "page_id",
    "attachment_id",
    "pagename",
    "name",
    "post_type",
];

/// The comments feed link a post's feed redirects to, as
/// `redirect_canonical()` builds it: `?feed=` and the var that asks for the
/// post by ID first, then the request's other arguments, encoded again,
/// `page` among them unless it is dropped.
fn single_feed_location(
    site: &Site,
    raw_query: Option<&str>,
    post: &Post,
    drop_page: bool,
) -> String {
    let name = match post.post_type.as_str() {
        "page" => "page_id",
        "attachment" if post.parent == 0 => "attachment_id",
        _ => "p",
    };
    // The request's own `feed` takes the place of the empty one.
    let link = format!("{}/?feed=&{name}={}", site.home, post.id);
    let mut drop = singular_args_but(name);
    drop.extend(drop_page.then_some("page"));
    tack(&link, raw_query, &drop)
}

/// A post's link, where `redirect_canonical()` sends a request for it.
fn post_location(link: &str, post: &Post, raw_query: Option<&str>) -> String {
    // Only a plain link that names its post by ID keeps that argument.
    let kept = match post.post_type.as_str() {
        "post" | "page" | "attachment" if link.contains('?') => id_var(post),
        _ => "",
    };
    tack(link, raw_query, &singular_args_but(kept))
}

/// The query var that asks for `post` by ID.
fn id_var(post: &Post) -> &'static str {
    match post.post_type.as_str() {
        "page" => "page_id",
        "attachment" => "attachment_id",
        _ => "p",
    }
}

/// [`SINGULAR_ARGS`] but `name`, the one a post's link has.
fn singular_args_but(name: &str) -> Vec<&'static str> {
    SINGULAR_ARGS
        .into_iter()
        .filter(|arg| *arg != name)
        .collect()
}

/// `redirect_canonical()`'s tacking of the request's arguments onto `link`:
/// `drop` and `preview` removed, the rest parsed and encoded again, those
/// `link` has taking its values in place, the others after it.
fn tack(link: &str, raw_query: Option<&str>, drop: &[&str]) -> String {
    tack_with(link, raw_query, drop, true)
}

/// [`tack`], where a `name` goes only with `unset_name`: unless empty or in
/// the link, where a plain permalink never has one. A link with no query
/// at all, a file's, keeps it.
fn tack_with(link: &str, raw_query: Option<&str>, drop: &[&str], unset_name: bool) -> String {
    let named = unset_name
        && parse_str(raw_query.unwrap_or_default().as_bytes())
            .get_str("name")
            .is_some_and(|name| !name.is_empty());
    let drop: Vec<&[u8]> = drop
        .iter()
        .chain(&["preview"])
        .chain(named.then_some(&"name"))
        .map(|arg| arg.as_bytes())
        .collect();
    let query = remove_query_arg(&drop, rss2_query(raw_query).as_bytes());
    let args: Vec<(Key, Value)> = rawurlencode_deep(parse_str(&query))
        .as_array()
        .unwrap_or_default()
        .iter()
        .map(|(key, value)| {
            (
                Key::from_php_string(rawurlencode(&key.to_php_string())),
                value.clone(),
            )
        })
        .collect();
    String::from_utf8_lossy(&add_query_values(&args, link.as_bytes())).into_owned()
}

/// A feed's missing post or page: a singular query with nothing in it.
fn missing_single(site: &Site) -> Page {
    let mut page = not_found(site, true);
    page.request.singular = true;
    page
}

/// The 404 page; for a feed, an empty one titled with the site's name.
fn not_found(site: &Site, feed: bool) -> Page {
    let request = Request {
        not_found: true,
        now: now(),
        ..Request::default()
    };
    Page {
        status: StatusCode::NOT_FOUND,
        // A feed is no 404 to `wp_get_document_title()`.
        title: if feed {
            document_title(site, String::new(), Paging::default(), false)
        } else {
            document_title(site, "Page not found".into(), Paging::default(), false)
        },
        candidates: vec!["404".into(), "index".into()],
        request,
        hidden: false,
    }
}

/// `$_SERVER['REQUEST_URI']`.
pub(crate) fn request_uri(uri: &Uri) -> Vec<u8> {
    uri.path_and_query()
        .map_or(uri.path(), |p| p.as_str())
        .as_bytes()
        .to_vec()
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The document around the head and body.
fn layout(head: &str, body: &str) -> String {
    format!("<!DOCTYPE html>\n<html lang=\"en-US\">\n{head}\n\n{body}\n</html>\n")
}

#[cfg(test)]
mod tests;
