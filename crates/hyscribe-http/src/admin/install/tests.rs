// SPDX-License-Identifier: AGPL-3.0-or-later

//! Installing plugins from hs-admin end to end: the screens against
//! `reference/plugin-install/golden.sh`'s, the installs and the attacks.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{StatusCode, header};
use hyscribe_ext::signature::{PublicKey, sha256};
use hyscribe_testkit::minisign::{Key, key_list, sign_keys};
use hyscribe_testkit::registry::Served;
use tower::ServiceExt;

use crate::admin::saves::posts::tests::unnonced;
use crate::admin::tests::{SAVES, logged_in_at, nonce_of, page_of, send, session_nonce};
use crate::extensions::tests::{MANIFEST, guest, install as install_extension};
use crate::{BrowserInstall, Site};

/// `reference/plugin-install/golden.sh`'s answers.
const GOLDEN: &str = include_str!("../../../tests/golden/plugin-install.tsv");

/// The registry's address in the tests.
const BASE: &str = "https://pages.test/";

/// The administrator's password in the fixture.
const PASSWORD: &str = "reference-only-password";

/// `reference/plugin-delete/golden.sh`'s answers.
const DELETE_GOLDEN: &str = include_str!("../../../tests/golden/plugin-delete.tsv");

/// The recorded status and page of `request` as `variant` and `role`, the
/// page as hs-admin prints it.
fn golden(variant: &str, request: &str, role: &str) -> (String, String) {
    recorded(GOLDEN, (variant, request, role))
}

/// [`golden`] over the rows of `table`.
fn recorded(table: &str, (variant, request, role): (&str, &str, &str)) -> (String, String) {
    let start = format!("{variant}\t{request}\t{role}\t");
    let row = table.lines().find(|line| line.starts_with(&start));
    let fields: Vec<&str> = row.unwrap().split('\t').collect();
    let page = String::from_utf8(hyscribe_testkit::unhex(fields[4])).unwrap();
    (
        fields[3].to_string(),
        hyscribe_testkit::hs_admin_page(&page),
    )
}

/// The recorded status and JSON of the live search for `fields` as `variant`
/// and `role`, and with `nonce` as the request has it.
fn ajax_golden(variant: &str, fields: &str, nonce: bool, role: &str) -> (String, String) {
    let nonce = if nonce {
        "_ajax_nonce=%nonce:updates% "
    } else {
        ""
    };
    let request = format!(
        "POST admin-ajax.php action=search-install-plugins {nonce}pagenow=plugin-install tab=search {fields}"
    );
    let start = format!("{variant}\t{request}\t{role}\t");
    let row = GOLDEN.lines().find(|line| line.starts_with(&start));
    let fields: Vec<&str> = row.unwrap().split('\t').collect();
    let body = String::from_utf8(hyscribe_testkit::unhex(fields[4])).unwrap();
    (fields[3].to_string(), body)
}

/// Fails with where `ours` first differs from `php`, nonces and the time
/// aside.
fn same(php: &str, ours: &str, what: &str) {
    let (php, ours) = (unnonced(php).replace("%time%", "%nonce%"), unnonced(ours));
    let at = php.bytes().zip(ours.bytes()).position(|(a, b)| a != b);
    let at = at.unwrap_or(php.len().min(ours.len()));
    let near = |text: &str| {
        let text = text.get(at.saturating_sub(80)..).unwrap_or_default();
        text.chars().take(240).collect::<String>()
    };
    assert!(
        php == ours,
        "{what}\n  php:  {:?}\n  ours: {:?}",
        near(&php),
        near(&ours)
    );
}

/// The clock, in Unix seconds.
fn now() -> u64 {
    u64::try_from(crate::now()).unwrap()
}

/// The test extension's package.
fn package() -> Vec<u8> {
    hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", MANIFEST.as_bytes(), true),
        ("extension.wasm", guest::component(), true),
    ])
}

/// `bytes`' signature by key `seed`, for the test extension at `version`.
fn signed(bytes: &[u8], seed: u8, version: &str) -> String {
    let claim = format!(
        "hyscribe-package id=hyscribe-test version={version} sdk=0.10 sha256={} signed={}",
        sha256(bytes),
        now() - 60
    );
    Key(seed).sign(bytes, &claim)
}

/// The test extension's package at `version`.
fn package_at(version: &str, fewer: bool) -> Vec<u8> {
    let mut manifest = MANIFEST.replace("version = \"0.1.0\"", &format!("version = \"{version}\""));
    if fewer && version != "0.1.0" {
        let own = "own = [\"ext_log\", \"ext_lookup\"]";
        manifest = manifest.replace(own, "own = [\"ext_log\"]");
    }
    if version != "0.1.0" {
        manifest = manifest.replace("shortcodes = [", "shortcodes = [\"ext_new\", ");
    }
    hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest.as_bytes(), true),
        ("extension.wasm", guest::component(), true),
    ])
}

/// The test roots, keys 1 to 3.
fn roots() -> Vec<PublicKey> {
    let keys = (1..=3).map(|seed| PublicKey::parse(&Key(seed).public()));
    keys.map(Option::unwrap).collect()
}

/// Every host at the test registry's address.
struct Local(SocketAddr);

impl hyscribe_fetch::Net for Local {
    fn resolve<'a>(&'a self, _: &'a str, port: u16) -> hyscribe_fetch::Boxed<'a, Vec<SocketAddr>> {
        let address = SocketAddr::new([93, 184, 215, 14].into(), port);
        Box::pin(async move { Ok(vec![address]) })
    }

    fn dial(&self, _: SocketAddr) -> hyscribe_fetch::Boxed<'_, tokio::net::TcpStream> {
        Box::pin(tokio::net::TcpStream::connect(self.0))
    }
}

/// A registry listing `hyscribe-forms` 0.3.0 and the test extension at
/// 0.1.0, which it serves; its key list revokes packages key 13.
fn registry(newer: bool, fewer: bool) -> (Served, hyscribe_fetch::Client) {
    let served = Served::start().unwrap();
    let now = now();
    let keys = [
        (&Key(10), r#""index""#, now - 100, now + 1000),
        (&Key(11), r#""packages""#, now - 100, now + 1000),
        (&Key(13), r#""packages""#, now - 100, now + 1000),
    ];
    let list = key_list(1, now + 1000, &keys, &[&Key(13).id()]);
    let signatures = sign_keys(&list, 1, now + 1000, &[&Key(1), &Key(2)]);
    for (n, signature) in signatures.into_iter().enumerate() {
        served.put(&format!("v1/keys.json.{}.minisig", n + 1), signature);
    }
    served.put("v1/keys.json", list);
    // With `newer`, 0.2.0 is offered too, and the index's latest.
    let versions = if newer {
        vec!["0.1.0", "0.2.0"]
    } else {
        vec!["0.1.0"]
    };
    let mut entries = Vec::new();
    for version in versions {
        let bytes = package_at(version, fewer);
        let sha = sha256(&bytes);
        let name = format!("v1/packages/hyscribe-test/hyscribe-test-{version}.hyx");
        served.put(&format!("{name}.minisig"), signed(&bytes, 11, version));
        entries.push(format!(
            r#"{{"version":"{version}","sdk":"0.10","requires_hyscribe":"0.1.0","replaces":"hyscribe-test/hyscribe-test.php","replaces_versions":">=0.1","size":{},"sha256":"{sha}","released":{now},"page":"extensions/hyscribe-test/","revoked":null}}"#,
            bytes.len()
        ));
        served.put(&name, bytes);
    }
    let latest = if newer { "0.2.0" } else { "0.1.0" };
    let document = format!(
        r#"{{"id":"hyscribe-test","versions":[{}]}}"#,
        entries.join(",")
    );
    let index = format!(
        r#"{{"serial":1,"expires":{},"extensions":[{{"id":"hyscribe-forms","kind":"plugin","latest":{{"0.8":"0.3.0"}},"sha256":"{}","size":1}},{{"id":"hyscribe-test","kind":"plugin","latest":{{"0.8":"{latest}"}},"sha256":"{}","size":{}}}],"revoked":[]}}"#,
        now + 1000,
        sha256(b"x"),
        sha256(document.as_bytes()),
        document.len()
    );
    let comment = format!("hyscribe-index serial=1 expires={}", now + 1000);
    served.put(
        "v1/index.json.minisig",
        Key(10).sign(index.as_bytes(), &comment),
    );
    served.put("v1/index.json", index);
    served.put("v1/extensions/hyscribe-test.json", document);
    let net = Arc::new(Local(served.address));
    let roots = hyscribe_testkit::registry::roots();
    (
        served,
        hyscribe_fetch::Client::new(roots, net, Arc::new(())),
    )
}

/// How the test site is set up.
#[derive(Clone, Copy)]
struct Setup {
    /// `EXTENSION_BROWSER_INSTALL`, which grants the capabilities.
    on: bool,
    /// What installing from the browser reads, given with the switch.
    data: bool,
    /// The registry's keys built in.
    keys: bool,
    /// `EXTENSION_REGISTRY`.
    reach: bool,
    /// `HTTP_OUTBOUND`, the fetch client.
    outbound: bool,
    /// Its key list and index kept.
    kept: bool,
    /// The test extension installed beforehand.
    installed: bool,
    /// The registry offers version 0.2.0 of the test extension.
    newer: bool,
    /// The test theme installed beforehand.
    theme: bool,
    /// Version 0.2.0 asks for one table of its own fewer.
    fewer: bool,
}

const ON: Setup = Setup {
    on: true,
    data: true,
    keys: true,
    reach: true,
    outbound: true,
    kept: true,
    installed: false,
    newer: false,
    theme: false,
    fewer: false,
};

/// A site logged in as the administrator, set up as asked, in a folder of
/// its own.
struct Test {
    dir: tempfile::TempDir,
    site: Arc<Site>,
    cookies: String,
    _served: Served,
}

impl Test {
    async fn new(setup: Setup) -> Test {
        Test::over("wordpress", setup).await
    }

    /// The site over the database `name`.
    async fn over(name: &str, setup: Setup) -> Test {
        Test::at(name, "http://127.0.0.1:8081", setup).await
    }

    /// [`Test::over`] with `url` as the home and site URLs.
    async fn at(name: &str, url: &str, setup: Setup) -> Test {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let plugins = home.join("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        if setup.installed {
            install_extension(&plugins);
        }
        if setup.theme {
            install_theme(&home);
        }
        let (served, client) = registry(setup.newer, setup.fewer);
        let keys = if setup.keys { roots() } else { Vec::new() };
        if setup.kept {
            let remote = hyscribe_registry::remote::Remote::new(&client, BASE).unwrap();
            let kept = remote.refresh(&home.join("registry"), &keys, now()).await;
            kept.unwrap();
        }
        let (site, cookies) = logged_in_at(name, &dir.path().join("sessions"), url).await;
        let site = Arc::try_unwrap(site).ok().unwrap();
        let constants = hyscribe_config::Constants {
            browser_install: setup.on,
            ..hyscribe_config::Constants::default()
        };
        let install = BrowserInstall {
            home: home.clone(),
            trusted: vec![PublicKey::parse(&Key(7).public()).unwrap()],
            registry: setup.reach.then(|| BASE.to_string()),
        };
        let limits = hyscribe_config::ImageLimits::default();
        let uploads = crate::Uploads::new(dir.path().join("uploads"), 2 << 20, limits);
        let site = site
            .with_constants(constants)
            .with_extensions(&plugins, &home.join("themes"))
            .with_registry(&home.join("registry"), keys)
            .with_browser_install(setup.data.then_some(install))
            .with_fetch(setup.outbound.then_some(client))
            .with_uploads(uploads);
        Test {
            dir,
            site: Arc::new(site),
            cookies,
            _served: served,
        }
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    async fn get(&self, uri: &str) -> (StatusCode, String) {
        let response = send(&self.site, "GET", uri, &self.cookies, None).await;
        (response.status(), page_of(response).await)
    }

    /// The live search's request with `fields` and the nonce of `updates`.
    async fn search(&self, fields: &str) -> (StatusCode, String) {
        let nonce = self.nonce("updates").await;
        let body = format!(
            "action=search-install-plugins&_ajax_nonce={nonce}&pagenow=plugin-install&tab=search&{fields}"
        );
        let form = "application/x-www-form-urlencoded";
        self.post_body("/hs-admin/admin-ajax", form, body.into_bytes())
            .await
    }

    async fn nonce(&self, action: &str) -> String {
        session_nonce(&self.site, &self.cookies, action).await
    }

    /// A form POSTed to `uri`: each field's name, file name and value.
    async fn post(
        &self,
        uri: &str,
        fields: &[(&str, Option<&str>, &[u8])],
    ) -> (StatusCode, String) {
        let mut body = Vec::new();
        for (name, file, value) in fields {
            body.extend_from_slice(b"--B\r\nContent-Disposition: form-data; name=\"");
            body.extend_from_slice(name.as_bytes());
            if let Some(file) = file {
                body.extend_from_slice(format!("\"; filename=\"{file}").as_bytes());
            }
            body.extend_from_slice(b"\"\r\n\r\n");
            body.extend_from_slice(value);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(b"--B--\r\n");
        self.post_body(uri, "multipart/form-data; boundary=B", body)
            .await
    }

    async fn post_body(&self, uri: &str, kind: &str, body: Vec<u8>) -> (StatusCode, String) {
        let request = axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &self.cookies)
            .header(header::CONTENT_TYPE, kind);
        let request = request.body(Body::from(body)).unwrap();
        let response = crate::router(Arc::clone(&self.site)).oneshot(request).await;
        let response = response.unwrap();
        (response.status(), page_of(response).await)
    }

    /// The upload of the file `name` with `bytes` and its `signature`, if
    /// any, with a nonce of `plugin-upload`.
    async fn upload(
        &self,
        (name, bytes): (&str, &[u8]),
        signature: Option<&str>,
    ) -> (StatusCode, String) {
        self.upload_as("plugin", (name, bytes), signature).await
    }

    /// The upload of a package of `kind` (`plugin` or `theme`).
    async fn upload_as(
        &self,
        kind: &str,
        (name, bytes): (&str, &[u8]),
        signature: Option<&str>,
    ) -> (StatusCode, String) {
        let nonce = self.nonce(&format!("{kind}-upload")).await;
        let (zip, sig) = (format!("{kind}zip"), format!("{kind}sig"));
        let mut fields: Vec<(&str, Option<&str>, &[u8])> = vec![
            ("_wpnonce", None, nonce.as_bytes()),
            (&zip, Some(name), bytes),
        ];
        if let Some(signature) = signature {
            fields.push((&sig, Some("a.hyx.minisig"), signature.as_bytes()));
        }
        self.post(&format!("/hs-admin/update?action=upload-{kind}"), &fields)
            .await
    }

    /// The replacement of what is installed by the package with `sha256`.
    async fn overwrite(&self, kind: &str, sha256: &str, password: &str) -> (StatusCode, String) {
        let nonce = self.nonce(&format!("overwrite-{kind}")).await;
        let body = format!("_wpnonce={nonce}&package={sha256}&pwd={password}");
        let form = "application/x-www-form-urlencoded";
        let uri = format!("/hs-admin/update?action=overwrite-{kind}");
        self.post_body(&uri, form, body.into_bytes()).await
    }

    /// The confirmation of the package with `sha256` by `password`, with
    /// `nonce` or one of `install-confirm`.
    async fn confirm(
        &self,
        sha256: &str,
        password: &str,
        nonce: Option<&str>,
    ) -> (StatusCode, String) {
        let nonce = match nonce {
            Some(nonce) => nonce.to_string(),
            None => self.nonce("install-confirm").await,
        };
        let body = format!("_wpnonce={nonce}&package={sha256}&pwd={password}");
        let form = "application/x-www-form-urlencoded";
        self.post_body(
            "/hs-admin/update?action=install-confirm",
            form,
            body.into_bytes(),
        )
        .await
    }

    /// What the plugins and packages folders hold.
    fn files(&self) -> Vec<String> {
        let mut found = Vec::new();
        for folder in ["plugins", "packages"] {
            let entries = std::fs::read_dir(self.home().join(folder))
                .into_iter()
                .flatten();
            for entry in entries.flatten() {
                found.push(format!("{folder}/{}", entry.file_name().to_string_lossy()));
            }
        }
        found.sort();
        found
    }
}

/// The SHA-256 the confirmation names.
fn package_of(page: &str) -> String {
    let at = page.find("name=\"package\" value=\"").unwrap() + 22;
    page.get(at..at + 64).unwrap().to_string()
}

/// PHP's cards without what the index does not hold: the ratings, the
/// date and the installations.
fn cards_cut(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some((before, after)) =
        rest.split_once("\t\t\t\t\t\t<div class=\"plugin-card-bottom\">")
    {
        out.push_str(before);
        let (_, tail) = after.split_once("\n\t\t\t</div>\n").unwrap();
        rest = tail;
    }
    out + rest
}

/// The update check PHP ran while recording, which found the image's two
/// plugins up to date.
const KNOWN: &str = r#"INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('_site_transient_update_plugins', 'O:8:"stdClass":2:{s:12:"last_checked";i:1;s:9:"no_update";a:2:{s:19:"akismet/akismet.php";O:8:"stdClass":2:{s:4:"slug";s:7:"akismet";s:6:"plugin";s:19:"akismet/akismet.php";}s:9:"hello.php";O:8:"stdClass":2:{s:4:"slug";s:11:"hello-dolly";s:6:"plugin";s:9:"hello.php";}}}', 'off')"#;

/// Add Plugins in each state, the Plugins screen and the dashboard's
/// scripts answer as PHP's, but for the cards' last part.
#[tokio::test(flavor = "multi_thread")]
async fn the_screens_answer_as_php() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    hyscribe_testkit::writes::run_sql(&db, KNOWN.into())
        .await
        .unwrap();
    let test = Test::over(
        &db.name,
        Setup {
            installed: true,
            ..ON
        },
    )
    .await;
    for query in [
        "",
        "?tab=upload",
        "?tab=search&type=term&s=forms",
        "?tab=search&type=term&s=nothing",
        "?tab=search&type=tag&s=forms",
        "?tab=featured",
    ] {
        let (status, page) = test.get(&format!("/hs-admin/plugin-install{query}")).await;
        let (php_status, php) = golden(
            "x30on",
            &format!("plugin-install.php{query}"),
            "administrator",
        );
        assert_eq!(status.as_str(), php_status, "{query}");
        same(&cards_cut(&php), &page, query);
    }
    let (_, plugins) = test.get("/hs-admin/plugins").await;
    let (_, php) = golden("x30on", "plugins.php", "administrator");
    let php = php.replace("/var/www/html/wp-content/plugins", "hyscribe/plugins/");
    // Where its permissions stand, which PHP does not have.
    let mut plugins = plugins;
    while let Some((before, after)) = plugins.split_once("<div class=\"hyscribe-grants ") {
        plugins = before.to_string() + after.split_once("</div>").unwrap().1;
    }
    // The oracle's administrator may not delete: Delete is the difference.
    let bulk = "\t<option value=\"delete-selected\">Delete</option>\n";
    assert!(plugins.contains(bulk));
    let plugins = plugins.replace(bulk, "");
    let marker = "</a> | </span><span class='delete'>";
    let (head, rest) = plugins.split_once(marker).unwrap();
    let tail = rest.split_once("</span>").unwrap().1;
    let plugins = format!("{head}</a></span>{tail}");
    same(&php, &plugins, "plugins");
    let (_, dashboard) = test.get("/hs-admin/").await;
    let (_, php) = golden("x30on", "index.php", "administrator");
    let scripts = |page: &str| {
        let from = page.find("<script id=\"plugin-install-js\"").unwrap();
        let to = page.find("updates.min.js").unwrap();
        page.get(from..to).unwrap().to_string()
    };
    same(&scripts(&php), &scripts(&dashboard), "dashboard");
    let active = r#"UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}' WHERE option_name = 'active_plugins'"#;
    hyscribe_testkit::writes::run_sql(&db, active.into())
        .await
        .unwrap();
    let test = Test::over(
        &db.name,
        Setup {
            installed: true,
            ..ON
        },
    )
    .await;
    let (_, page) = test.get("/hs-admin/plugin-install").await;
    assert!(
        page.contains("button-disabled\" disabled=\"disabled\">Active</button>"),
        "{page}"
    );
    let test = Test::new(Setup {
        keys: false,
        kept: false,
        installed: true,
        ..ON
    })
    .await;
    let (_, page) = test.get("/hs-admin/plugin-install").await;
    let (_, php) = golden("x30none", "plugin-install.php", "administrator");
    same(&php, &page, "no keys");
}

/// The list says why the registry is unreachable, unfetched or unverified;
/// the search, and the arguments not ported.
#[tokio::test(flavor = "multi_thread")]
async fn the_screen_says_why_the_registry_is_not_listed() {
    let said = |page: &str| {
        let (_, rest) = page
            .split_once("<div class=\"notice inline error\"><p>")
            .unwrap();
        rest.split_once("</p>").unwrap().0.to_string()
    };
    for setup in [
        Setup { reach: false, ..ON },
        Setup {
            outbound: false,
            ..ON
        },
    ] {
        let test = Test::new(setup).await;
        let (_, page) = test.get("/hs-admin/plugin-install").await;
        assert!(
            said(&page).starts_with("Installing from the plugin registry needs HTTP_OUTBOUND=on")
        );
    }
    // Nothing kept: the index is fetched when the tab opens and kept.
    let test = Test::new(Setup { kept: false, ..ON }).await;
    assert!(!test.home().join("registry/index.json").exists());
    let (_, page) = test.get("/hs-admin/plugin-install").await;
    assert!(page.contains("hyscribe-test") && !page.contains("notice inline error"));
    assert!(test.home().join("registry/index.json").exists());
    // Nothing kept and the registry answers nothing: said, not empty.
    let test = Test::new(Setup { kept: false, ..ON }).await;
    test._served.remove("v1/index.json");
    let (_, page) = test.get("/hs-admin/plugin-install").await;
    assert!(
        said(&page).starts_with("The plugin registry&#8217;s index could not be fetched: "),
        "{page}"
    );
    let test = Test::new(ON).await;
    std::fs::write(test.home().join("registry/keys.json"), "{}").unwrap();
    let (_, page) = test.get("/hs-admin/plugin-install").await;
    assert!(
        said(&page).starts_with("The plugin registry&#8217;s kept index cannot be used: "),
        "{page}"
    );
    let test = Test::new(ON).await;
    for (query, status) in [
        ("?paged=1", 200),
        ("?paged=2", 501),
        ("?paged=x", 501),
        ("?from=import", 501),
        ("?tab[]=x", 501),
    ] {
        let (got, _) = test.get(&format!("/hs-admin/plugin-install{query}")).await;
        assert_eq!(got.as_u16(), status, "{query}");
    }
    let (_, page) = test
        .get("/hs-admin/plugin-install?tab=search&type=x&s=nothing")
        .await;
    assert!(
        page.contains("plugin-card-hyscribe-forms") && page.contains("plugin-card-hyscribe-test")
    );
    let (_, page) = test.get("/hs-admin/plugin-install?tab=search&s=TEST").await;
    assert!(
        !page.contains("plugin-card-hyscribe-forms") && page.contains("plugin-card-hyscribe-test")
    );
    assert!(page.contains("<option value=\"term\" selected='selected'>Keyword</option>"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_incompatible_upload_names_both_sdk_versions() {
    let test = Test::new(ON).await;
    let wasm = hyscribe_testkit::hyx::importing("0.11.0", "unknown");
    let bytes = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", MANIFEST.as_bytes(), true),
        ("extension.wasm", &wasm, true),
    ]);
    let signature = signed(&bytes, 7, "0.1.0");
    let (_, page) = test
        .upload(("hyscribe-test.hyx", &bytes), Some(&signature))
        .await;
    let (_, page) = test.confirm(&package_of(&page), PASSWORD, None).await;
    assert!(
        page.contains("built for SDK 0.11.0, this HyScribe supports up to SDK 0.10"),
        "{page}"
    );
    assert!(page.contains("Plugin installation failed."));
    assert!(!test.home().join("plugins/hyscribe-test").exists());
}

/// A trusted upload shows what it asks for and installs once the password
/// confirms it, on PHP's result page; a cancel removes what waits.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_installs_once_confirmed() {
    let test = Test::new(ON).await;
    let bytes = package();
    let signature = signed(&bytes, 7, "0.1.0");
    let upload = || test.upload(("hyscribe-test.hyx", &bytes), Some(&signature));
    let (status, page) = upload().await;
    assert_eq!(status, StatusCode::OK);
    let shown = "<h1>Installing plugin from uploaded file: hyscribe-test.hyx</h1><p>hyscribe-test 0.1.0 is uploaded, signed by key ";
    assert!(page.contains(shown), "{page}");
    let asks = "which this site trusts.</p>\n<p>It asks for:</p>\n<ul class=\"ul-disc\">\n<li>";
    assert!(page.contains(asks), "{page}");
    let sha = package_of(&page);
    assert_eq!(sha, sha256(&bytes));
    let staged = [
        "packages/.staged-1.hyx",
        "packages/.staged-1.hyx.from",
        "packages/.staged-1.hyx.minisig",
    ];
    assert_eq!(test.files(), staged);
    let cancel = test.nonce("install-cancel").await;
    let uri = format!("/hs-admin/update?action=install-cancel&_wpnonce={cancel}");
    let response = send(&test.site, "GET", &uri, &test.cookies, None).await;
    assert_eq!(response.status(), StatusCode::FOUND);
    let location = &response.headers()[header::LOCATION];
    assert_eq!(location, "http://127.0.0.1:8081/hs-admin/plugin-install");
    assert!(test.files().is_empty());
    let (_, page) = test.confirm(&sha, PASSWORD, None).await;
    let gone = "<p>no package waits to be installed: upload it or choose it again</p>\n<p>Plugin installation failed.</p>";
    assert!(page.contains(gone), "{page}");
    assert!(
        page.contains("<title>Plugin Installation &lsaquo;")
            && page.contains("<h1>Plugin Installation</h1>")
    );
    upload().await;
    let (status, page) = test.confirm(&sha, PASSWORD, None).await;
    assert_eq!(status, StatusCode::OK);
    let request = "POST update.php?action=upload-plugin _wpnonce=%nonce:plugin-upload% pluginzip=@%work%/hyscribe-forms.zip";
    let (_, php) = golden("x30on", request, "administrator");
    let php = php
        .replace(
            "update?action=upload-plugin",
            "update?action=install-confirm",
        )
        .replace("Upload Plugin &lsaquo;", "Plugin Installation &lsaquo;")
        .replace(
            "Installing plugin from uploaded file: hyscribe-forms.zip",
            "Installing Plugin: hyscribe-test 0.1.0",
        )
        .replace("hyscribe-forms", "hyscribe-test");
    same(&php, &page, "installed");
    let kept = [
        "packages/hyscribe-test-0.1.0.hyx",
        "packages/hyscribe-test-0.1.0.hyx.minisig",
    ];
    assert_eq!(
        test.files(),
        [
            kept[0],
            kept[1],
            "plugins/.install.lock",
            "plugins/hyscribe-test"
        ]
    );
    let origin = std::fs::read_to_string(test.home().join("plugins/hyscribe-test/origin.txt"));
    assert!(origin.unwrap().starts_with("trusted "));
    // The same version again replaces nothing.
    let (_, page) = upload().await;
    let there = "<p>hyscribe-test 0.1.0 is installed and 0.1.0 is not newer; an older version is installed only on the server</p>";
    assert!(page.contains(there), "{page}");
}

/// A registry plugin installs by name once confirmed; without the keys or
/// a way to reach the registry it stops, saying why.
#[tokio::test(flavor = "multi_thread")]
async fn a_registry_plugin_installs_once_confirmed() {
    let test = Test::new(ON).await;
    let choose = async |test: &Test, name: &str| {
        let nonce = test.nonce(&format!("install-plugin_{name}")).await;
        test.get(&format!(
            "/hs-admin/update?action=install-plugin&plugin={name}&_wpnonce={nonce}"
        ))
        .await
    };
    let (status, page) = choose(&test, "hyscribe-test").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        page.contains("<title>Plugin Installation &lsaquo;"),
        "{page}"
    );
    let shown = "<h1>Installing Plugin: hyscribe-test 0.1.0</h1><p>hyscribe-test 0.1.0 is from the plugin registry, signed by the plugin registry&#8217;s key ";
    assert!(page.contains(shown), "{page}");
    let (_, page) = test.confirm(&package_of(&page), PASSWORD, None).await;
    assert!(
        page.contains("<p>Plugin installed successfully.</p>"),
        "{page}"
    );
    let origin = std::fs::read_to_string(test.home().join("plugins/hyscribe-test/origin.txt"));
    assert!(origin.unwrap().starts_with("registry "));
    let (_, page) = choose(&test, "nothing").await;
    let missing =
        "<h1>Installing Plugin: nothing</h1><p>nothing is not a plugin in the registry</p>";
    assert!(page.contains(missing), "{page}");
    // Without keys it stops before asking the registry, though it could reach it.
    let keyless = Setup {
        keys: false,
        kept: false,
        ..ON
    };
    for (setup, why) in [
        (keyless, super::NO_KEYS),
        (Setup { reach: false, ..ON }, super::UNREACHED),
    ] {
        let test = Test::new(setup).await;
        let (_, page) = choose(&test, "hyscribe-test").await;
        assert!(
            page.contains("<p>Plugin installation failed.</p>"),
            "{page}"
        );
        assert!(page.contains(&format!("<p>{why}</p>")), "{page}");
        assert!(test.files().is_empty());
    }
}

/// The live search lists what the screen's search lists, as PHP's Ajax
/// answer does, and says why when the registry cannot be listed.
#[tokio::test(flavor = "multi_thread")]
async fn the_live_search_answers_as_php() {
    let test = Test::new(Setup {
        installed: true,
        ..ON
    })
    .await;
    for (fields, recorded) in [
        ("s=forms&type=term", "s=forms type=term"),
        ("s=FORMS&type=term", "s=FORMS type=term"),
        ("s=hyscribe&type=term", "s=hyscribe type=term"),
        ("s=nothing&type=term", "s=nothing type=term"),
        ("s=&type=term", "s= type=term"),
        ("s=forms&type=tag", "s=forms type=tag"),
        ("s=forms&type=author", "s=forms type=author"),
        ("s=forms", "s=forms"),
        // Slashes as `$_POST` has them, a term decoded again, an apostrophe.
        ("s=a%5Cb&type=term", "s=a\\b type=term"),
        ("s=%2568yscribe&type=term", "s=%68yscribe type=term"),
        ("s=it%27s&type=term", "s=it's type=term"),
    ] {
        let (status, ours) = test.search(fields).await;
        let (php_status, php) = ajax_golden("x30on", recorded, true, "administrator");
        assert_eq!((status.as_str(), php_status.as_str()), ("200", "200"));
        let (ours, php) = (
            hyscribe_testkit::live_search(&ours),
            hyscribe_testkit::live_search(&php),
        );
        assert_eq!(php.0, ours.0, "{fields}");
        let php = hyscribe_testkit::plugin_cards_cut(&hyscribe_testkit::hs_admin_page(&php.1));
        same(&php, &ours.1, fields);
    }
    // The nonce of `updates`, from the query or the form, and no other.
    let (php_status, php) = ajax_golden("x30on", "s=forms type=term", false, "administrator");
    let body = "action=search-install-plugins&pagenow=plugin-install&tab=search&s=forms&type=term";
    let form = "application/x-www-form-urlencoded";
    let (status, ours) = test
        .post_body("/hs-admin/admin-ajax", form, body.as_bytes().to_vec())
        .await;
    assert_eq!((status.as_str(), ours.as_str()), (&*php_status, &*php));
    let wrong = format!("{body}&_ajax_nonce=0123456789").into_bytes();
    let (status, ours) = test.post_body("/hs-admin/admin-ajax", form, wrong).await;
    let (php_status, php) = ajax_golden("x30on", "s=forms type=term", false, "administrator");
    assert_eq!((status.as_str(), ours.as_str()), (&*php_status, &*php));
    // The registry cannot be used: its refusal fills the list.
    let none = Test::new(Setup {
        keys: false,
        kept: false,
        installed: true,
        ..ON
    })
    .await;
    let (_, ours) = none.search("s=forms&type=term").await;
    let (_, php) = ajax_golden("x30none", "s=forms type=term", true, "administrator");
    let (ours, php) = (
        hyscribe_testkit::live_search(&ours),
        hyscribe_testkit::live_search(&php),
    );
    assert_eq!(php.0, ours.0);
    same(&hyscribe_testkit::hs_admin_page(&php.1), &ours.1, "none");
    // Without the capability: PHP's refusal, and the registry never read.
    let denied = Test::new(Setup { on: false, ..ON }).await;
    let (status, ours) = denied.search("s=forms&type=term").await;
    let (php_status, php) = ajax_golden("x30on", "s=forms type=term", true, "editor");
    let (head, items) = hyscribe_testkit::live_search(&ours);
    assert_eq!((head, items.as_str()), (php.clone(), ""));
    assert_eq!((status.as_str(), ours), (php_status.as_str(), php));
}

/// Under an HTTPS address the list pages from HTTPS, and nothing else
/// differs.
#[tokio::test(flavor = "multi_thread")]
async fn the_live_search_pages_under_the_sites_scheme() {
    let (plain, secure) = ("http://127.0.0.1:8081", "https://127.0.0.1:8081");
    let mut lists = Vec::new();
    for url in [plain, secure] {
        let test = Test::at("wordpress", url, ON).await;
        let (status, json) = test.search("s=forms&type=term").await;
        assert_eq!(status, StatusCode::OK, "{url}");
        let (_, list) = hyscribe_testkit::live_search(&json);
        assert!(list.contains(&format!("{url}/hs-admin/plugin-install?")));
        lists.push(unnonced(&list));
    }
    assert_eq!(lists[0].replace(plain, secure), lists[1]);
}

/// Without the switch, and for what the search does not read, the live
/// search answers 501.
#[tokio::test(flavor = "multi_thread")]
async fn the_live_search_reads_only_its_own_request() {
    let off = Test::new(Setup {
        on: false,
        data: false,
        ..ON
    })
    .await;
    assert_eq!(off.search("s=forms").await.0, StatusCode::NOT_IMPLEMENTED);
    let test = Test::new(ON).await;
    for fields in [
        "s=forms&paged=2",
        "s=forms&from=import",
        "s[]=forms",
        "s=forms&tab=registry",
        "pagenow=plugins",
        "s=%FF",
    ] {
        let (status, _) = test.search(fields).await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{fields}");
    }
    // The first page by its number is the list itself.
    let (status, first) = test.search("s=forms&paged=1").await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = test.search("s=forms").await;
    let found = |json: &str| hyscribe_testkit::live_search(json).0;
    assert_eq!(found(&first), found(&list));
    let nonce = test.nonce("updates").await;
    let form = "application/x-www-form-urlencoded";
    for (uri, body) in [
        (
            "/hs-admin/admin-ajax?s=forms",
            "action=search-install-plugins",
        ),
        (
            "/hs-admin/admin-ajax",
            "action=search-install-plugins&tab=search&s=forms",
        ),
        (
            "/hs-admin/admin-ajax",
            "action=search-install-plugins&pagenow=plugin-install&s=forms",
        ),
    ] {
        let sent = format!("{body}&_ajax_nonce={nonce}");
        let (status, _) = test.post_body(uri, form, sent.into_bytes()).await;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{uri} {body}");
    }
}

/// Without the switch the requests answer as before, without the
/// capabilities as PHP refuses them, and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_without_the_switch_installs_nothing() {
    let bytes = package();
    let signature = signed(&bytes, 7, "0.1.0");
    let off = Test::new(Setup {
        on: false,
        data: false,
        ..ON
    })
    .await;
    let (status, _) = off.get("/hs-admin/plugin-install").await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    let nonce = off.nonce("install-plugin_hyscribe-test").await;
    let uri =
        format!("/hs-admin/update?action=install-plugin&plugin=hyscribe-test&_wpnonce={nonce}");
    assert_eq!(off.get(&uri).await.0, StatusCode::NOT_IMPLEMENTED);
    let (status, _) = off
        .upload(("hyscribe-test.hyx", &bytes), Some(&signature))
        .await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    let (status, _) = off.confirm(&sha256(&bytes), PASSWORD, None).await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    let (_, plugins) = off.get("/hs-admin/plugins").await;
    assert!(!plugins.contains("Add Plugin</a>") && !plugins.contains("plugins-dependencies"));
    assert!(off.files().is_empty());
    let denied = Test::new(Setup { on: false, ..ON }).await;
    let (status, page) = denied.get("/hs-admin/plugin-install").await;
    let (php_status, php) = golden("x30on", "plugin-install.php", "editor");
    assert_eq!((status.as_str(), page), (php_status.as_str(), php));
    let request = "update.php?action=install-plugin&plugin=hyscribe-forms&_wpnonce=%nonce:install-plugin_hyscribe-forms%";
    let (php_status, php) = golden("x30on", request, "editor");
    let refused = (php_status.as_str(), php);
    let nonce = denied.nonce("install-plugin_hyscribe-forms").await;
    let uri =
        format!("/hs-admin/update?action=install-plugin&plugin=hyscribe-forms&_wpnonce={nonce}");
    let (status, page) = denied.get(&uri).await;
    assert_eq!((status.as_str(), page), refused.clone());
    let upload = "POST update.php?action=upload-plugin pluginzip=@%work%/hyscribe-forms.zip";
    assert_eq!(golden("x30on", upload, "editor").1, refused.1);
    let (status, page) = denied
        .upload(("hyscribe-test.hyx", &bytes), Some(&signature))
        .await;
    assert_eq!((status.as_str(), page), refused.clone());
    let (status, page) = denied.confirm(&sha256(&bytes), PASSWORD, None).await;
    assert_eq!((status.as_str(), page), refused);
    assert!(denied.files().is_empty());
    let test = Test::new(ON).await;
    for uri in ["/hs-admin/update?action=upload-plugin", "/hs-admin/update"] {
        assert_eq!(test.get(uri).await.0, StatusCode::NOT_IMPLEMENTED, "{uri}");
    }
    let form = "application/x-www-form-urlencoded";
    let (status, _) = test
        .post_body("/hs-admin/update?action=install-plugin", form, Vec::new())
        .await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    let nonce = test.nonce("updates").await;
    let body = format!("action=install-plugin&slug=hyscribe-test&_ajax_nonce={nonce}").into_bytes();
    let (status, _) = test.post_body("/hs-admin/admin-ajax", form, body).await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    let rest = test.nonce("wp_rest").await;
    let body = b"{\"slug\":\"hyscribe-test\"}".to_vec();
    let uri = format!("/wp-json/wp/v2/plugins?_wpnonce={rest}");
    let (status, _) = test.post_body(&uri, "application/json", body).await;
    assert!(!status.is_success(), "{status}");
    assert!(test.files().is_empty());
}

/// Forged requests, a session without the password, crafted names, bad
/// packages and unknown or revoked keys install nothing.
#[tokio::test(flavor = "multi_thread")]
async fn attacks_install_nothing() {
    let test = Test::new(ON).await;
    let bytes = package();
    let signature = signed(&bytes, 7, "0.1.0");
    let upload = |name, bytes, signature| test.upload((name, bytes), signature);
    // No nonce, or a wrong one: PHP's answer.
    let request = "POST update.php?action=upload-plugin pluginzip=@%work%/hyscribe-forms.zip";
    let (php_status, php) = golden("x30on", request, "administrator");
    let expired = (php_status.as_str(), php.clone());
    let fields: [(&str, Option<&str>, &[u8]); 2] = [
        ("pluginzip", Some("hyscribe-test.hyx"), &bytes),
        ("pluginsig", Some("a.minisig"), signature.as_bytes()),
    ];
    let (status, page) = test
        .post("/hs-admin/update?action=upload-plugin", &fields)
        .await;
    assert_eq!((status.as_str(), page), expired.clone());
    let request = "update.php?action=install-plugin&plugin=hyscribe-forms&_wpnonce=0123456789";
    assert_eq!(golden("x30on", request, "administrator").1, php);
    let uri = "/hs-admin/update?action=install-plugin&plugin=hyscribe-test&_wpnonce=0123456789";
    let (status, page) = test.get(uri).await;
    assert_eq!((status.as_str(), page), expired.clone());
    let (_, page) = upload("hyscribe-test.hyx", &bytes, Some(&signature)).await;
    let sha = package_of(&page);
    let (status, page) = test.confirm(&sha, PASSWORD, Some("0123456789")).await;
    assert_eq!((status.as_str(), page), expired);
    let other = test.nonce("install-cancel").await;
    assert_eq!(
        test.confirm(&sha, PASSWORD, Some(&other)).await.0,
        StatusCode::FORBIDDEN
    );
    // Only the upload is read as a form with files.
    let nonce = test.nonce("install-confirm").await;
    let fields: [(&str, Option<&str>, &[u8]); 3] = [
        ("_wpnonce", None, nonce.as_bytes()),
        ("package", None, sha.as_bytes()),
        ("pwd", None, PASSWORD.as_bytes()),
    ];
    let (status, _) = test
        .post("/hs-admin/update?action=install-confirm", &fields)
        .await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    assert!(test.home().join("packages/.staged-1.hyx").exists());
    // A stolen session without the password: refused, the package dropped.
    let wrong = "<p>the password is not yours: choose the plugin or upload it again</p>";
    let (_, page) = test.confirm(&sha, "guess", None).await;
    assert!(page.contains(wrong), "{page}");
    assert!(test.files().is_empty());
    upload("hyscribe-test.hyx", &bytes, Some(&signature)).await;
    let (_, page) = test.confirm(&sha, "", None).await;
    assert!(page.contains(wrong), "{page}");
    upload("hyscribe-test.hyx", &bytes, Some(&signature)).await;
    let (_, page) = test.confirm(&"0".repeat(64), PASSWORD, None).await;
    assert!(
        page.contains("<p>the package waiting is not the one shown"),
        "{page}"
    );
    // A crafted name is shown, never used: the package waits under HyScribe's.
    let (_, page) = upload("../../../evil/x.hyx", &bytes, Some(&signature)).await;
    assert!(
        page.contains("<h1>Installing plugin from uploaded file: x.hyx</h1>"),
        "{page}"
    );
    let (_, page) = upload("..\\..\\x<b>.HYX", &bytes, Some(&signature)).await;
    assert!(
        page.contains("<h1>Installing plugin from uploaded file: x&lt;b&gt;.HYX</h1>"),
        "{page}"
    );
    let staged = [
        "packages/.staged-1.hyx",
        "packages/.staged-1.hyx.from",
        "packages/.staged-1.hyx.minisig",
    ];
    assert_eq!(test.files(), staged);
    assert!(!test.dir.path().join("evil").exists() && !test.home().join("evil").exists());
    // Another kind of file, none, or one too large.
    let request = "POST update.php?action=upload-plugin _wpnonce=%nonce:plugin-upload% pluginzip=@%work%/hyscribe-forms.hyx";
    let (_, php) = golden("x30on", request, "administrator");
    let php = php.replace(
        "Only .zip archives may be uploaded.",
        "Only .hyx packages may be uploaded.",
    );
    let (status, page) = upload("hyscribe-test.zip", &bytes, Some(&signature)).await;
    assert_eq!((status, page), (StatusCode::INTERNAL_SERVER_ERROR, php));
    let (status, page) = upload("", b"", Some(&signature)).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(page.contains("Please select a file"), "{page}");
    let large = vec![0u8; (2 << 20) + 1];
    let (status, page) = upload("large.hyx", &large, Some(&signature)).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(page.contains("upload_max_filesize"), "{page}");
    let over = vec![b'a'; (3 << 20) + 1];
    let kind = "multipart/form-data; boundary=B";
    let (status, _) = test
        .post_body("/hs-admin/update?action=upload-plugin", kind, over)
        .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    // No signature, an empty one, one too long, a broken package, or another's signature.
    let unsigned =
        "<p>no signature was uploaded with the package: choose its .hyx.minisig file too</p>";
    let long = "x".repeat(5000);
    for signature in [None, Some(""), Some(long.as_str())] {
        let (_, page) = upload("hyscribe-test.hyx", &bytes, signature).await;
        assert!(page.contains(unsigned), "{page}");
        assert!(test.files().is_empty());
    }
    let broken = b"not a package".to_vec();
    let other = signed(&broken, 7, "0.1.0");
    let (_, page) = upload("hyscribe-test.hyx", &broken, Some(&other)).await;
    assert!(
        page.contains("<p>Plugin installation failed.</p>"),
        "{page}"
    );
    let other = signed(&bytes, 12, "0.1.0");
    let (_, page) = upload("hyscribe-test.hyx", &bytes, Some(&other)).await;
    assert!(
        page.contains(&format!("key {} is not in the key list", Key(12).id())),
        "{page}"
    );
    let other = signed(&bytes, 13, "0.1.0");
    let (_, page) = upload("hyscribe-test.hyx", &bytes, Some(&other)).await;
    assert!(
        page.contains(&format!("key {} is revoked", Key(13).id())),
        "{page}"
    );
    let other = signed(&bytes, 7, "0.2.0");
    let (_, page) = upload("hyscribe-test.hyx", &bytes, Some(&other)).await;
    assert!(
        page.contains("its signature is for hyscribe-test 0.2.0 of SDK 0.10"),
        "{page}"
    );
    assert!(test.files().is_empty());
    // The registry's packages key vouches for an upload, as for a file.
    let other = signed(&bytes, 11, "0.1.0");
    let (_, page) = upload("hyscribe-test.hyx", &bytes, Some(&other)).await;
    assert!(
        page.contains("is uploaded, signed by the plugin registry&#8217;s key "),
        "{page}"
    );
}

/// The password is refused unchecked while the client's turn is taken,
/// every check is busy, or the address is locked out.
#[tokio::test(flavor = "multi_thread")]
async fn the_password_check_keeps_the_login_limits() {
    let test = Test::new(ON).await;
    let bytes = package();
    let signature = signed(&bytes, 7, "0.1.0");
    let limiter = &test.site.limiter;
    let refused = async || {
        let (_, page) = test
            .upload(("hyscribe-test.hyx", &bytes), Some(&signature))
            .await;
        let (_, page) = test.confirm(&package_of(&page), PASSWORD, None).await;
        assert!(page.contains("the password is not yours"), "{page}");
        assert!(!test.home().join("plugins/hyscribe-test").exists());
    };
    let turn = limiter.turn(None);
    refused().await;
    drop(turn);
    let held: Vec<_> = std::iter::from_fn(|| limiter.checks.start())
        .take(4096)
        .collect();
    refused().await;
    drop(held);
    for _ in 0..100 {
        limiter.record(None, &[(1, false)], crate::now());
    }
    refused().await;
}

/// A registry key's upload is checked against the key list fetched again
/// when the site reaches the registry, however old the kept one; a site
/// that does not reach it refuses one once its kept list is a day old.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_fetches_the_key_list_first() {
    let bytes = package();
    let signature = signed(&bytes, 11, "0.1.0");
    let stale = "was not fetched in the last 24 hours and cannot be fetched now: the site does not fetch from the registry";
    for outbound in [true, false] {
        let test = Test::new(Setup { outbound, ..ON }).await;
        let checked = test.home().join("registry/checked");
        let upload = || test.upload(("hyscribe-test.hyx", &bytes), Some(&signature));
        std::fs::write(&checked, "0\n").unwrap();
        let (_, page) = upload().await;
        assert_eq!(page.contains(stale), !outbound, "{page}");
        std::fs::write(&checked, format!("{}\n", now())).unwrap();
        let (_, page) = upload().await;
        let shown = "is uploaded, signed by the plugin registry&#8217;s key ";
        assert!(page.contains(shown), "{page}");
        std::fs::write(&checked, "0\n").unwrap();
        let (_, page) = test.confirm(&package_of(&page), PASSWORD, None).await;
        assert_eq!(page.contains(stale), !outbound, "{page}");
        let installed = test.home().join("plugins/hyscribe-test").exists();
        assert_eq!(installed, outbound);
    }
}

/// The test extension's plugin file and its folder's name.
const FILE: &str = "hyscribe-test/hyscribe-test.php";

/// A site over `wordpress_saves` as the default install has it, with the
/// test extension installed and approved, inactive, and a writer so that
/// its `uninstall` can run.
async fn deleting(setup: Setup, writer: bool, active: bool) -> Test {
    let option = format!(
        "UPDATE wp_options SET option_value = 'a:1:{{i:0;s:{}:\"{FILE}\";}}' WHERE option_name = 'active_plugins'",
        FILE.len()
    );
    deleting_with(setup, writer, if active { &option } else { "" }).await
}

/// [`deleting`] where `sql` is run over the default install first.
async fn deleting_with(setup: Setup, writer: bool, sql: &str) -> Test {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    if !sql.is_empty() {
        let run = hyscribe_testkit::writes::run_sql(&db, sql.to_string());
        run.await.unwrap();
    }
    let test = Test::over(&db.name, setup).await;
    if !writer {
        return test;
    }
    let primary = hyscribe_config::Mode::Primary;
    let writer = hyscribe_db::Writer::open(&db, primary).await;
    let site = Arc::try_unwrap(test.site).ok().unwrap();
    let site = site.with_writer(writer.unwrap());
    Test {
        site: Arc::new(site),
        ..test
    }
}

impl Test {
    /// The answer to a POST of `body`, with its headers.
    async fn post_raw(&self, uri: &str, body: String) -> axum::response::Response {
        let request = axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::COOKIE, &self.cookies)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        let request = request.body(Body::from(body)).unwrap();
        crate::router(Arc::clone(&self.site))
            .oneshot(request)
            .await
            .unwrap()
    }

    /// The deletion's link for `files`, as the screen's row prints it.
    async fn delete_link(&self, files: &str) -> String {
        let nonce = self.nonce("bulk-plugins").await;
        format!(
            "/hs-admin/plugins?action=delete-selected{files}&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
        )
    }

    /// The confirmed form for `files` with `password`.
    async fn delete_form(&self, files: &str, password: &str) -> axum::response::Response {
        let nonce = self.nonce("bulk-plugins").await;
        let body = format!(
            "_wpnonce={nonce}&verify-delete=1&action=delete-selected{files}&pwd={password}&plugin_status=all&paged=1&s="
        );
        self.post_raw("/hs-admin/plugins", body).await
    }
}

/// The location a redirect goes to.
async fn location(response: axum::response::Response) -> String {
    if response.status() != StatusCode::FOUND {
        let status = response.status();
        panic!("{status}: {}", page_of(response).await);
    }
    let to = response.headers()[header::LOCATION].to_str();
    to.unwrap().to_string()
}

/// Deleting from the Plugins screen: the row's link and the bulk action
/// exist only with the switch, the confirmation says what goes, a wrong
/// password or a link alone deletes nothing, and the right password
/// uninstalls the extension and removes it, as the command does.
#[tokio::test(flavor = "multi_thread")]
async fn plugins_are_deleted_once_confirmed() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let test = deleting(installed, true, false).await;
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let (_, screen) = test.get("/hs-admin/plugins").await;
    let link = "plugins?action=delete-selected&amp;checked%5B0%5D=hyscribe-test%2Fhyscribe-test.php&amp;plugin_status=all&amp;paged=1&amp;s&amp;_wpnonce=";
    assert!(screen.contains(link), "{screen}");
    assert!(
        screen.contains("class=\"delete\" aria-label=\"Delete HyScribe Test\">Delete</a>"),
        "{screen}"
    );
    assert!(screen.contains("<option value=\"delete-selected\">Delete</option>"));

    // The link alone asks, and says that the data goes too.
    let (status, page) = test.get(&test.delete_link(one).await).await;
    assert_eq!(status, StatusCode::OK);
    let asks = [
        "<h1>Delete Plugin</h1>",
        "<p>You are about to remove the following plugin:</p>",
        "<li><strong>HyScribe Test</strong> by <em>HyScribe</em> (will also <strong>delete its data</strong>)</li>",
        "<p>Are you sure you want to delete these files and data?</p>",
        "<input type=\"hidden\" name=\"verify-delete\" value=\"1\" />",
        "<input type=\"hidden\" name=\"checked[]\" value=\"hyscribe-test/hyscribe-test.php\" />",
        "name=\"pwd\" id=\"pass\"",
        "value=\"Yes, delete these files and data\"",
        "value=\"No, return me to the plugin list\"",
    ];
    for part in asks {
        assert!(page.contains(part), "{part}\n{page}");
    }
    assert!(test.home().join("plugins/hyscribe-test").exists());

    // No nonce, or one of another action: PHP's refusal.
    let bare = format!("/hs-admin/plugins?action=delete-selected{one}");
    assert_eq!(test.get(&bare).await.0, StatusCode::FORBIDDEN);
    let other = test.nonce("activate-plugin_x").await;
    let (status, _) = test.get(&format!("{bare}&_wpnonce={other}")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A GET with the confirmation's arguments has no password: asked again.
    let get = format!("{}&verify-delete=1", test.delete_link(one).await);
    let (status, page) = test.get(&get).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("name=\"verify-delete\""), "{page}");
    assert!(!page.contains("The password is not yours"), "{page}");
    // A wrong password, or none, deletes nothing.
    for password in ["wrong", ""] {
        let answer = test.delete_form(one, password).await;
        assert_eq!(answer.status(), StatusCode::OK);
        let page = page_of(answer).await;
        assert!(
            page.contains("The password is not yours. Nothing was deleted."),
            "{page}"
        );
    }
    assert!(test.home().join("plugins/hyscribe-test").exists());

    // The back button goes to a page of the site only.
    let nonce = test.nonce("bulk-plugins").await;
    for (referer, action) in [
        ("%2Fhs-admin%2Fplugins", "action=\"/hs-admin/plugins\""),
        (
            "http%3A%2F%2F127.0.0.1%3A8081%2Fhs-admin%2Fplugins",
            "action=\"http://127.0.0.1:8081/hs-admin/plugins\"",
        ),
        ("https%3A%2F%2Fevil.test%2F", "action=\"\""),
        ("%2F%2Fevil.test%2F", "action=\"\""),
    ] {
        let body =
            format!("_wpnonce={nonce}&action=delete-selected{one}&_wp_http_referer={referer}");
        let page = page_of(test.post_raw("/hs-admin/plugins", body).await).await;
        let back = format!(
            "{action} style=\"display:inline;\">\n<input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button\" value=\"No, return"
        );
        assert!(page.contains(&back), "{referer}\n{page}");
    }

    // The right password deletes it, uninstall included.
    let answer = test.delete_form(one, PASSWORD).await;
    let to = location(answer).await;
    assert_eq!(
        to,
        "http://127.0.0.1:8081/hs-admin/plugins?deleted=1&plugin_status=all&paged=1&s="
    );
    assert!(!test.home().join("plugins/hyscribe-test").exists());
    let (_, page) = test
        .get("/hs-admin/plugins?deleted=1&plugin_status=all&paged=1&s=")
        .await;
    assert!(
        page.contains("The selected plugin has been deleted."),
        "{page}"
    );
    let (_, page) = test.get("/hs-admin/plugins?deleted=2").await;
    assert!(
        page.contains("The selected plugins have been deleted."),
        "{page}"
    );
    // It is gone: asking again goes back to the list.
    let answer = test.delete_form(one, PASSWORD).await;
    assert!(
        location(answer)
            .await
            .ends_with("plugins?plugin_status=all&paged=1&s=")
    );
}

/// The location the deletion of `files` redirects to.
async fn go(test: &Test, files: &str) -> String {
    let nonce = test.nonce("bulk-plugins").await;
    let body =
        format!("_wpnonce={nonce}&action=delete-selected{files}&plugin_status=all&paged=1&s=");
    location(test.post_raw("/hs-admin/plugins", body).await).await
}

/// An active plugin is not deleted, an empty or crafted choice goes back to
/// the list, and an uninstall that cannot run stops the deletion.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_leaves_active_and_unknown_plugins_alone() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let test = deleting(installed, false, false).await;
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let back = |to: &str| {
        format!("http://127.0.0.1:8081/hs-admin/plugins?{to}plugin_status=all&paged=1&s=")
    };
    let redirect = |files: &'static str| go(&test, files);
    assert_eq!(redirect("").await, back(""));
    for crafted in [
        "&checked%5B%5D=..%2Fx.php",
        "&checked%5B%5D=nothing%2Felse.php",
    ] {
        assert_eq!(redirect(crafted).await, back(""), "{crafted}");
    }
    // Without a writer the extension's uninstall cannot run, and it stays.
    let answer = test.delete_form(one, PASSWORD).await;
    assert_eq!(answer.status(), StatusCode::OK);
    let page = page_of(answer).await;
    let stopped = "Plugin could not be deleted due to an error: shadow mode writes nothing, so its uninstall cannot run";
    assert!(page.contains(stopped), "{page}");
    assert!(test.home().join("plugins/hyscribe-test").exists());
    // Active, it is not offered for deletion.
    let test = deleting(installed, false, true).await;
    assert_eq!(go(&test, one).await, back("error=true&main=true&"));
    let (_, page) = test
        .get("/hs-admin/plugins?error=true&main=true&plugin_status=all")
        .await;
    let notice = "You cannot delete a plugin while it is active on the main site.";
    assert!(page.contains(notice), "{page}");
    assert!(test.home().join("plugins/hyscribe-test").exists());
}

/// Without the switch nothing is offered or done: the screen has no Delete,
/// and the action is PHP's refusal for a user who may not delete plugins.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_without_the_switch_deletes_nothing() {
    let _saves = SAVES.lock().await;
    let off = Setup {
        on: false,
        data: false,
        installed: true,
        ..ON
    };
    let test = deleting(off, false, false).await;
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let (_, screen) = test.get("/hs-admin/plugins").await;
    assert!(!screen.contains("delete-selected") && !screen.contains(">Delete</a>"));
    let (status, page) = test.get(&test.delete_link(one).await).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let message = "Sorry, you are not allowed to delete plugins for this site.";
    assert!(page.contains(message), "{page}");
    let answer = test.delete_form(one, PASSWORD).await;
    assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(test.home().join("plugins/hyscribe-test").exists());
}

/// A plugin activated after the request's own read of `active_plugins` is
/// not deleted: the option is read again before the uninstall and the
/// removal, as the command reads it.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_activated_meanwhile_is_not_deleted() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let test = deleting(installed, true, false).await;
    // The first view caches the option as it stands: inactive.
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let (_, page) = test.get(&test.delete_link(one).await).await;
    assert!(page.contains("<h1>Delete Plugin</h1>"), "{page}");
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let option = format!(
        "UPDATE wp_options SET option_value = 'a:1:{{i:0;s:{}:\"{FILE}\";}}' WHERE option_name = 'active_plugins'",
        FILE.len()
    );
    hyscribe_testkit::writes::run_sql(&db, option)
        .await
        .unwrap();
    let page = page_of(test.delete_form(one, PASSWORD).await).await;
    let why =
        "Plugin could not be deleted due to an error: hyscribe-test is active: deactivate it first";
    assert!(page.contains(why), "{page}");
    assert!(test.home().join("plugins/hyscribe-test").exists());
}

/// An activation and a deletion of one plugin wait for each other: the
/// deletion that waited looks at `active_plugins` after the activation and
/// leaves the plugin alone, the activation that waited finds the plugin gone.
#[tokio::test(flavor = "multi_thread")]
async fn an_activation_and_a_deletion_take_turns() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let test = deleting(installed, true, false).await;
    let plugins = test.home().join("plugins");
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let wait = std::time::Duration::from_millis(500);
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let set_active = |value: String| {
        let option = format!(
            "UPDATE wp_options SET option_value = '{value}' WHERE option_name = 'active_plugins'"
        );
        hyscribe_testkit::writes::run_sql(&db, option)
    };

    let lock = hyscribe_ext::installed::lock_activation(&plugins).unwrap();
    let activated = async {
        tokio::time::sleep(wait).await;
        let value = format!("a:1:{{i:0;s:{}:\"{FILE}\";}}", FILE.len());
        set_active(value).await.unwrap();
        drop(lock);
    };
    let (answer, ()) = tokio::join!(test.delete_form(one, PASSWORD), activated);
    let page = page_of(answer).await;
    assert!(page.contains("hyscribe-test is active: deactivate it first"));
    assert!(plugins.join("hyscribe-test").exists());

    set_active("a:0:{}".into()).await.unwrap();
    let nonce = test.nonce(&format!("activate-plugin_{FILE}")).await;
    let activate = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&_wpnonce={nonce}"
    );
    let lock = hyscribe_ext::installed::lock_activation(&plugins).unwrap();
    let deleted = async {
        tokio::time::sleep(wait).await;
        std::fs::remove_dir_all(plugins.join("hyscribe-test")).unwrap();
        drop(lock);
    };
    tokio::join!(test.get(&activate), deleted);
    let site = &test.site;
    let active = super::super::delete::active_now(site).await;
    assert_eq!(active, Ok(vec![]));

    // An activation that cannot take its turn writes nothing.
    std::fs::remove_file(plugins.join(".activation.lock")).unwrap();
    std::fs::create_dir(plugins.join(".activation.lock")).unwrap();
    let (status, _) = test.get(&activate).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

/// The test theme package, a classic theme, in `home`'s themes folder.
fn install_theme(home: &std::path::Path) {
    let folder = home.join("themes/hyscribe-theme");
    std::fs::create_dir_all(folder.join("public")).unwrap();
    let manifest = include_str!("../../../../hyscribe-ext/guest/theme/hyscribe.ext.toml");
    std::fs::write(folder.join(hyscribe_ext::manifest::FILE), manifest).unwrap();
    std::fs::write(folder.join(hyscribe_ext::hyx::COMPONENT), guest::theme()).unwrap();
    let style = include_str!("../../../../../reference/writes/themes/hyscribe-theme/style.css");
    std::fs::write(folder.join("public/style.css"), style).unwrap();
}

/// The test extension at 0.1.0, installed as the registry's, in `test`.
fn install_from_registry(test: &Test) {
    let bytes = package();
    let signature = signed(&bytes, 11, "0.1.0");
    let key = PublicKey::parse(&Key(11).public()).unwrap();
    let vouch = hyscribe_ext::installed::Vouch::Signed(
        hyscribe_ext::origin::Signer::Registry,
        &key,
        signature.as_bytes(),
    );
    let home = test.home();
    let folders = (home.join("plugins"), home.join("packages"));
    hyscribe_ext::installed::install((&folders.0, &folders.1), &bytes, vouch).unwrap();
}

/// The version the installed test extension's manifest says.
fn version_installed(test: &Test) -> String {
    version_of(test, "plugins/hyscribe-test")
}

/// The version the manifest in `folder` says.
fn version_of(test: &Test, folder: &str) -> String {
    let manifest = std::fs::read_to_string(test.home().join(folder).join("hyscribe.ext.toml"));
    let manifest = manifest.unwrap();
    let line = manifest
        .lines()
        .find(|line| line.starts_with("version = "))
        .unwrap();
    line.trim_start_matches("version = ")
        .trim_matches('"')
        .to_string()
}

impl Test {
    /// The update's GET link for `file`, with its nonce.
    async fn upgrade_link(&self, file: &str) -> String {
        let nonce = self.nonce(&format!("upgrade-plugin_{file}")).await;
        let plugin = String::from_utf8(hyscribe_phpser::urlencode(file.as_bytes())).unwrap();
        format!("/hs-admin/update?action=upgrade-plugin&plugin={plugin}&_wpnonce={nonce}")
    }

    /// The update's form for `file` with `password`.
    async fn upgrade(&self, file: &str, password: &str) -> (StatusCode, String) {
        let link = self.upgrade_link(file).await;
        let nonce = self.nonce(&format!("upgrade-plugin_{file}")).await;
        let body = format!("_wpnonce={nonce}&pwd={password}");
        let form = "application/x-www-form-urlencoded";
        self.post_body(&link, form, body.into_bytes()).await
    }
}

/// Updating from the Plugins screen: the row offers it, the page asks for
/// the password, and the right one runs the command's own update, which
/// leaves a wrong password, an unknown plugin, a plugin of another origin
/// and a site without the switch or the registry alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_is_updated_once_confirmed() {
    let newer = Setup { newer: true, ..ON };
    let test = Test::new(newer).await;
    install_from_registry(&test);
    let found = hyscribe_ext::installed::find(&test.home().join("plugins"), FILE).unwrap();
    crate::extensions::tests::approve_every(&found);
    let (_, screen) = test.get("/hs-admin/plugins").await;
    let row = "There is a new version of HyScribe Test available. <a href=\"https://hyscribe.com/plugins/hyscribe-test/\"";
    assert!(screen.contains(row), "{screen}");
    let link =
        "update?action=upgrade-plugin&amp;plugin=hyscribe-test%2Fhyscribe-test.php&amp;_wpnonce=";
    assert!(screen.contains(link), "{screen}");
    assert!(
        screen.contains(
            "class=\"update-link\" aria-label=\"Update HyScribe Test now\">update now</a>."
        )
    );
    assert!(!screen.contains("hyscribe plugin update"));

    let (status, page) = test.get(&test.upgrade_link(FILE).await).await;
    assert_eq!(status, StatusCode::OK);
    for part in [
        "<h1>Updating Plugin: HyScribe Test 0.1.0</h1>",
        "HyScribe Test 0.1.0 is installed; 0.2.0 is available from the plugin registry.",
        "name=\"pwd\" id=\"pass\"",
        "value=\"Update Now\"",
    ] {
        assert!(page.contains(part), "{part}\n{page}");
    }
    assert_eq!(version_installed(&test), "0.1.0");

    // A link without its nonce, or with another plugin's: expired.
    let bare = "/hs-admin/update?action=upgrade-plugin&plugin=hyscribe-test%2Fhyscribe-test.php";
    assert_eq!(test.get(bare).await.0, StatusCode::FORBIDDEN);
    let other = test.nonce("upgrade-plugin_other/other.php").await;
    let (status, _) = test.get(&format!("{bare}&_wpnonce={other}")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A wrong password, then none, updates nothing.
    for password in ["wrong", ""] {
        let (_, page) = test.upgrade(FILE, password).await;
        let said =
            "<p>the password is not yours: nothing was updated</p>\n<p>Plugin update failed.</p>";
        assert!(page.contains(said), "{page}");
        assert_eq!(version_installed(&test), "0.1.0");
    }

    // An unknown plugin file is no installed extension.
    let (_, page) = test
        .get(&test.upgrade_link("nothing/nothing.php").await)
        .await;
    assert!(
        page.contains("<p>it is not an installed extension</p>"),
        "{page}"
    );

    // The right password updates it, as the command does.
    let (status, page) = test.upgrade(FILE, PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    for part in [
        "<p>Installed HyScribe Test 0.2.0 into plugins/hyscribe-test/ from the registry, signed by its key ",
        "<p>It asks for 1 new permission(s), withheld until decided with `hyscribe plugin grants hyscribe-test` or on its Permissions screen:</p>",
        "hooks.added-shortcode:ext_new: Shortcodes an update added, ext_new",
        "<p>Plugin updated successfully.</p>",
    ] {
        assert!(page.contains(part), "{part}\n{page}");
    }
    assert_eq!(version_installed(&test), "0.2.0");
    // Nothing more is offered, so the page and the form stop.
    let (_, page) = test.get(&test.upgrade_link(FILE).await).await;
    assert!(
        page.contains("<p>the registry offers no other version of it"),
        "{page}"
    );
    let (_, page) = test.upgrade(FILE, PASSWORD).await;
    assert!(page.contains("<p>Plugin update failed.</p>"), "{page}");
    let (_, screen) = test.get("/hs-admin/plugins").await;
    assert!(!screen.contains("update-link"), "{screen}");
}

/// A plugin that is not the registry's is not updated from the browser, a
/// site that cannot reach the registry says so after the password, and
/// without the switch nothing is offered or done.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_is_refused_where_the_registry_cannot_make_it() {
    // Installed from a local file: the registry offers it nothing.
    let local = Setup {
        newer: true,
        installed: true,
        ..ON
    };
    let test = Test::new(local).await;
    let (_, screen) = test.get("/hs-admin/plugins").await;
    assert!(!screen.contains("update-link"), "{screen}");
    let (_, page) = test.get(&test.upgrade_link(FILE).await).await;
    assert!(
        page.contains("a plugin installed from a local file is replaced on the server"),
        "{page}"
    );
    let (_, page) = test.upgrade(FILE, PASSWORD).await;
    assert!(page.contains("<p>Plugin update failed.</p>"));
    assert_eq!(version_installed(&test), "0.1.0");

    // No way to reach the registry: it is said after the password.
    let unreached = Setup {
        reach: false,
        newer: true,
        ..ON
    };
    let test = Test::new(unreached).await;
    install_from_registry(&test);
    let (_, page) = test.get(&test.upgrade_link(FILE).await).await;
    assert!(page.contains("value=\"Update Now\""), "{page}");
    let (_, page) = test.upgrade(FILE, PASSWORD).await;
    assert!(
        page.contains("Installing from the plugin registry needs HTTP_OUTBOUND=on"),
        "{page}"
    );
    assert_eq!(version_installed(&test), "0.1.0");

    // Without the key list there is no index to offer from.
    let keyless = Setup {
        keys: false,
        kept: false,
        newer: true,
        ..ON
    };
    let test = Test::new(keyless).await;
    install_from_registry(&test);
    let (_, page) = test.get(&test.upgrade_link(FILE).await).await;
    assert!(page.contains(super::NO_KEYS), "{page}");

    // The switch off: no link on the screen, PHP's refusal on the action.
    let off = Setup {
        on: false,
        data: false,
        newer: true,
        ..ON
    };
    let test = Test::new(off).await;
    install_from_registry(&test);
    let (_, screen) = test.get("/hs-admin/plugins").await;
    assert!(!screen.contains("update-link"), "{screen}");
    let (status, _) = test.get(&test.upgrade_link(FILE).await).await;
    assert_eq!(status, StatusCode::NOT_IMPLEMENTED);
    // The switch on for the page but not for this user's role.
    let denied = Test::new(Setup {
        on: false,
        newer: true,
        ..ON
    })
    .await;
    install_from_registry(&denied);
    let (status, page) = denied.get(&denied.upgrade_link(FILE).await).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        page.contains("Sorry, you are not allowed to update plugins for this site."),
        "{page}"
    );
    assert_eq!(version_installed(&denied), "0.1.0");
}

/// Deleting an installed theme from its link: the confirmation, the
/// password, the removal and PHP's notice; never the active theme, one
/// built into the binary or a theme the site does not have.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_is_deleted_once_confirmed() {
    let _saves = SAVES.lock().await;
    let themes = Setup { theme: true, ..ON };
    let test = deleting(themes, false, false).await;
    let (_, screen) = test.get("/hs-admin/themes").await;
    let link = "\"delete\":\"http://127.0.0.1:8081/hs-admin/themes?action=delete&amp;stylesheet=hyscribe-theme&amp;_wpnonce=";
    assert!(screen.contains(link), "{screen}");
    let nonce = test.nonce("delete-theme_hyscribe-theme").await;
    let uri = format!("/hs-admin/themes?action=delete&stylesheet=hyscribe-theme&_wpnonce={nonce}");
    let (status, page) = test.get(&uri).await;
    assert_eq!(status, StatusCode::OK);
    for part in [
        "<h1>Delete Theme</h1>",
        "name=\"pwd\" id=\"pass\"",
        "Yes, delete these files",
    ] {
        assert!(page.contains(part), "{part}\n{page}");
    }
    let folder = test.home().join("themes/hyscribe-theme");
    assert!(folder.exists());
    // No nonce, another theme's nonce: expired; a built-in theme or none: PHP's error.
    let bare = "/hs-admin/themes?action=delete&stylesheet=hyscribe-theme";
    assert_eq!(test.get(bare).await.0, StatusCode::FORBIDDEN);
    let built_in = test.nonce("delete-theme_twentytwentyfive").await;
    let uri_built_in =
        format!("/hs-admin/themes?action=delete&stylesheet=twentytwentyfive&_wpnonce={built_in}");
    let (status, page) = test.get(&uri_built_in).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        page.contains("The requested theme does not exist."),
        "{page}"
    );
    // A wrong password, or none, deletes nothing.
    for password in ["wrong", ""] {
        let body = format!("_wpnonce={nonce}&pwd={password}");
        let answer = test.post_raw(&uri, body).await;
        assert_eq!(answer.status(), StatusCode::OK);
        let page = page_of(answer).await;
        assert!(
            page.contains("The password is not yours. Nothing was deleted."),
            "{page}"
        );
        assert!(folder.exists());
    }
    // The JavaScript's Ajax answer sends the user to the confirmation.
    let updates = test.nonce("updates").await;
    let body = format!("action=delete-theme&slug=hyscribe-theme&_ajax_nonce={updates}");
    let form = "application/x-www-form-urlencoded";
    let (_, json) = test
        .post_body("/hs-admin/admin-ajax", form, body.into_bytes())
        .await;
    for part in [
        "{\"success\":false,\"data\":{\"delete\":\"theme\",\"slug\":\"hyscribe-theme\"",
        "Deleting a theme asks for your password again: ",
        "themes?action=delete",
    ] {
        assert!(json.contains(part), "{part}\n{json}");
    }
    assert!(folder.exists());
    // The right password deletes it.
    let body = format!("_wpnonce={nonce}&pwd={PASSWORD}");
    let answer = test.post_raw(&uri, body).await;
    assert_eq!(
        location(answer).await,
        "http://127.0.0.1:8081/hs-admin/themes?deleted=true"
    );
    assert!(!folder.exists());
    let (_, page) = test.get("/hs-admin/themes?deleted=true").await;
    assert!(page.contains("<p>Theme deleted.</p>"), "{page}");
}

/// The cookies of `login`, signed in at `/hs-login`.
async fn signed_in(site: &Arc<Site>, login: &str) -> String {
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!("log={login}&pwd={PASSWORD}")));
    let response = crate::router(Arc::clone(site)).oneshot(request.unwrap());
    let response = response.await.unwrap();
    let cookies = response.headers().get_all(header::SET_COOKIE).iter();
    let cookies: Vec<&str> = cookies
        .map(|cookie| cookie.to_str().unwrap().split(';').next().unwrap())
        .collect();
    assert!(cookies.len() > 1, "{login}");
    cookies.join("; ")
}

/// Only a deletion past its own checks deletes: neither the nonce of the
/// Screen Options form, a role the Themes screen is shown to without its
/// actions, nor a missing or wrong nonce does, whosever password is sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_answers_to_its_own_checks() {
    let _saves = SAVES.lock().await;
    let both = Setup {
        installed: true,
        theme: true,
        ..ON
    };
    let mut test = deleting(both, true, false).await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    // `uninstall` drops the table; user 701 may edit theme options only.
    let state = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'table', 'off'); \
         DROP TABLE IF EXISTS wp_ext_log; CREATE TABLE wp_ext_log (id int); \
         UPDATE wp_usermeta SET meta_value = 'a:2:{s:6:\"editor\";b:1;s:18:\"edit_theme_options\";b:1;}' WHERE umeta_id = 701";
    let users = include_str!("../../../../../reference/rest/users.sql");
    for sql in [users, state] {
        let run = hyscribe_testkit::writes::run_sql(&db, sql.to_string());
        run.await.unwrap();
    }
    let table = "SELECT COUNT(*) FROM information_schema.TABLES WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'wp_ext_log'";
    let folders = ["plugins/hyscribe-test", "themes/hyscribe-theme"].map(|f| test.home().join(f));
    let plugin =
        "verify-delete=1&action=delete-selected&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let theme = "/hs-admin/themes?action=delete&stylesheet=hyscribe-theme";
    let administrator = test.cookies.clone();
    for (login, id) in [("admin", 1), ("editor", 701), ("subscriber", 704)] {
        test.cookies = signed_in(&test.site, login).await;
        let own = async |action: &str| nonce_of(&test.site, &test.cookies, id, action).await;
        let options = own("screen-options-nonce").await;
        let options = format!(
            "wp_screen_options[option]=plugins_per_page&wp_screen_options[value]=5&screenoptionnonce={options}"
        );
        let mut nonces = vec![
            options.clone(),
            format!("{options}&_wpnonce={}", own("bulk-plugins").await),
            format!(
                "{options}&_wpnonce={}",
                own("delete-theme_hyscribe-theme").await
            ),
            String::new(),
            format!("_wpnonce={}", own("delete-theme_x").await),
        ];
        // The right nonces, for who may not delete.
        if id != 1 {
            nonces.push(format!("_wpnonce={}", own("bulk-plugins").await));
            nonces.push(format!(
                "_wpnonce={}",
                own("delete-theme_hyscribe-theme").await
            ));
        }
        for nonce in nonces {
            for (uri, form) in [("/hs-admin/plugins", plugin), (theme, "")] {
                let body = format!("{form}&{nonce}&pwd={PASSWORD}");
                let answer = test.post_raw(uri, body).await;
                let to = answer.headers().get(header::LOCATION);
                let to = to.map_or("", |to| to.to_str().unwrap());
                assert!(!to.contains("deleted="), "{login} {uri} {nonce}: {to}");
                assert!(folders.iter().all(|f| f.exists()), "{login} {uri} {nonce}");
                assert_eq!(granted_rows(&db, table).await, 1, "{login} {uri} {nonce}");
            }
        }
    }
    // The administrator's own deletion runs the `uninstall`.
    test.cookies = administrator;
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let to = location(test.delete_form(one, PASSWORD).await).await;
    assert!(to.contains("deleted=1"), "{to}");
    assert!(!folders[0].exists());
    assert_eq!(granted_rows(&db, table).await, 0);
}

/// The active theme and its parent are not deleted, and PHP's notice says
/// so; the switch off leaves the link and the action to PHP's refusal.
#[tokio::test(flavor = "multi_thread")]
async fn the_active_theme_is_not_deleted() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let themes = Setup { theme: true, ..ON };
    // The theme as the active one, as its child's parent, and as a child.
    for (stylesheet, template) in [
        ("hyscribe-theme", "hyscribe-theme"),
        ("twentytwentyfive", "hyscribe-theme"),
        ("hyscribe-theme", "twentytwentyfive"),
    ] {
        let set = format!(
            "UPDATE wp_options SET option_value = '{stylesheet}' WHERE option_name = 'stylesheet'; \
             UPDATE wp_options SET option_value = '{template}' WHERE option_name = 'template'"
        );
        hyscribe_testkit::writes::run_sql(&db, set).await.unwrap();
        let test = Test::over(&db.name, themes).await;
        let nonce = test.nonce("delete-theme_hyscribe-theme").await;
        let uri =
            format!("/hs-admin/themes?action=delete&stylesheet=hyscribe-theme&_wpnonce={nonce}");
        let body = format!("_wpnonce={nonce}&pwd={PASSWORD}");
        let answer = test.post_raw(&uri, body).await;
        assert_eq!(
            location(answer).await,
            "http://127.0.0.1:8081/hs-admin/themes?delete-active-child=true",
            "{stylesheet} {template}"
        );
        assert!(test.home().join("themes/hyscribe-theme").exists());
    }
    let test = Test::over(&db.name, themes).await;
    let (_, page) = test.get("/hs-admin/themes?delete-active-child=true").await;
    assert!(
        page.contains("You cannot delete a theme while it has an active child theme."),
        "{page}"
    );
    // Without the switch: PHP's refusal for a user who may not delete themes.
    let off = Setup {
        on: false,
        data: false,
        theme: true,
        ..ON
    };
    let test = Test::over(&db.name, off).await;
    let nonce = test.nonce("delete-theme_hyscribe-theme").await;
    let uri = format!("/hs-admin/themes?action=delete&stylesheet=hyscribe-theme&_wpnonce={nonce}");
    let (status, page) = test.get(&uri).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        page.contains("Sorry, you are not allowed to delete this item."),
        "{page}"
    );
    let (_, screen) = test.get("/hs-admin/themes").await;
    assert!(!screen.contains("action=delete"), "{screen}");
}

/// The notice with `id` of `page`, as printed.
fn notice(page: &str, id: &str) -> String {
    let at = page.find(&format!("id=\"{id}\"")).unwrap();
    let from = page
        .get(..at)
        .unwrap()
        .rfind("<div class=\"notice")
        .unwrap();
    let to = page.get(at..).unwrap().find("</div>").unwrap();
    page.get(from..at + to + 6).unwrap().to_string()
}

/// Where deletion is allowed, the Plugins screen, PHP's confirmation of a
/// deletion and the notices of the arguments a deletion sends back answer as
/// PHP's (`reference/plugin-delete/golden.sh`); the password field and a
/// built-in theme's Delete are the differences, as PHP asks for neither.
#[tokio::test(flavor = "multi_thread")]
async fn the_deletion_screens_answer_as_php() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let test = deleting(installed, false, false).await;
    let php = |request: &str| recorded(DELETE_GOLDEN, ("x30del", request, "administrator"));
    // The list, as PHP prints it with its Delete links and bulk action.
    let (_, php_list) = php("plugins.php");
    let php_list = php_list.replace("/var/www/html/wp-content/plugins", "hyscribe/plugins/");
    let (_, mut ours) = test.get("/hs-admin/plugins").await;
    while let Some((before, after)) = ours.split_once("<div class=\"hyscribe-grants ") {
        ours = before.to_string() + after.split_once("</div>").unwrap().1;
    }
    same(&php_list, &ours, "plugins");
    // The notices of a deletion's redirect.
    for (request, query) in [
        ("plugins.php?deleted=1", "deleted=1"),
        ("plugins.php?error=true&main=true", "error=true&main=true"),
    ] {
        let (_, php_page) = php(request);
        let (_, page) = test.get(&format!("/hs-admin/plugins?{query}")).await;
        assert_eq!(
            notice(&php_page, "message"),
            notice(&page, "message"),
            "{request}"
        );
    }
    // The confirmation up to the plugin's name and author, whitespace aside;
    // what follows says its data goes too, which PHP's page has no word for.
    let (_, php_page) = php(
        "plugins.php?action=delete-selected&checked[]=hyscribe-test/hyscribe-test.php&_wpnonce=%nonce:bulk-plugins%",
    );
    let (_, page) = test
        .get(
            &test
                .delete_link("&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php")
                .await,
        )
        .await;
    let head = |page: &str| {
        let from = page.find("<h1>Delete Plugin</h1>").unwrap();
        let to = page.get(from..).unwrap().find("</em>").unwrap();
        let text = page.get(from..from + to).unwrap();
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert_eq!(head(&php_page), head(&page));
    // Themes: PHP's notices of a deletion.
    let (_, php_themes) = php("themes.php?deleted=true");
    let (_, themes) = test.get("/hs-admin/themes?deleted=true").await;
    assert_eq!(notice(&php_themes, "message3"), notice(&themes, "message3"));
    let (_, php_themes) = php("themes.php?delete-active-child=true");
    let (_, themes) = test.get("/hs-admin/themes?delete-active-child=true").await;
    assert_eq!(notice(&php_themes, "message4"), notice(&themes, "message4"));
    // The refusals: a bad nonce expires the page, an editor is refused.
    for (request, role) in [
        (
            "plugins.php?action=delete-selected&checked[]=hyscribe-test/hyscribe-test.php&_wpnonce=0123456789",
            "administrator",
        ),
        (
            "themes.php?action=delete&stylesheet=twentytwentyfive&_wpnonce=0123456789",
            "administrator",
        ),
    ] {
        let (status, _) = recorded(DELETE_GOLDEN, ("x30del", request, role));
        assert_eq!(status, "403", "{request}");
    }
    let uri = "/hs-admin/themes?action=delete&stylesheet=twentytwentyfive&_wpnonce=0123456789";
    assert_eq!(test.get(uri).await.0, StatusCode::FORBIDDEN);
}

/// An update settles the extension's database account as the command does
/// (ADR 0025): kept as it was where the tables it runs with are the same,
/// made again where the update no longer asks for one it was approved for.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_settles_the_extension_s_account() {
    let _saves = SAVES.lock().await;
    for fewer in [false, true] {
        let root = hyscribe_config::Database {
            user: "root".into(),
            password: hyscribe_config::Secret::new("reference-only"),
            name: hyscribe_testkit::saves::name().into(),
            ..hyscribe_testkit::fixture_database()
        };
        let setup = Setup {
            newer: true,
            fewer,
            ..ON
        };
        let test = deleting(setup, false, true).await;
        install_from_registry(&test);
        let found = hyscribe_ext::installed::find(&test.home().join("plugins"), FILE).unwrap();
        crate::extensions::tests::approve_every(&found);
        let writer = hyscribe_db::Writer::open(&root, hyscribe_config::Mode::Primary).await;
        let writer = writer.unwrap().unwrap();
        let accounts = writer.accounts(&root).await.unwrap();
        let name = accounts.name("hyscribe-test");
        let site = Arc::try_unwrap(test.site).ok().unwrap();
        let site = site.with_writer(Some(writer));
        let (site, unmade) = site.with_accounts(Some(accounts)).await;
        assert_eq!(unmade, "");
        let test = Test {
            site: Arc::new(site),
            ..test
        };
        let on = |table: &str| {
            let sql = format!(
                "SELECT COUNT(*) FROM information_schema.TABLE_PRIVILEGES WHERE GRANTEE = '''{name}''@''%''' AND TABLE_NAME = 'wp_{table}'"
            );
            let root = root.clone();
            async move { granted_rows(&root, &sql).await > 0 }
        };
        assert!(
            on("ext_lookup").await && on("ext_log").await,
            "made at start"
        );
        let secret = format!(
            "SELECT CAST(CRC32(authentication_string) AS SIGNED) FROM mysql.user WHERE User = '{name}'"
        );
        let password = granted_rows(&root, &secret).await;
        let (_, page) = test.upgrade(FILE, PASSWORD).await;
        assert!(
            page.contains("<p>Plugin updated successfully.</p>"),
            "{page}"
        );
        assert!(
            on("ext_log").await,
            "the account stays for what is approved"
        );
        assert_eq!(on("ext_lookup").await, !fewer, "fewer tables: {fewer}");
        let kept = granted_rows(&root, &secret).await == password;
        assert_eq!(kept, !fewer, "the account's password, fewer: {fewer}");
    }
}

/// The number the one-value query `sql` answers, in the database `config`
/// names.
async fn granted_rows(config: &hyscribe_config::Database, sql: &str) -> i64 {
    use sqlx::Connection as _;
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .database(&config.name)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let count = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql.to_string()));
    count.fetch_one(&mut conn).await.unwrap()
}

/// The test theme's package at `version`, with `style`, signed by key 7.
fn theme_at(version: &str, style: &str) -> (Vec<u8>, String) {
    let manifest = include_str!("../../../../hyscribe-ext/guest/theme/hyscribe.ext.toml")
        .replace("version = \"0.1.0\"", &format!("version = \"{version}\""));
    let bytes = hyscribe_testkit::hyx::zip(&[
        ("hyscribe.ext.toml", manifest.as_bytes(), true),
        ("extension.wasm", guest::theme(), true),
        ("public/", b"", false),
        ("public/style.css", style.as_bytes(), false),
    ]);
    let signature = signed(&bytes, 7, version).replace("hyscribe-test", "hyscribe-theme");
    // The comment is signed, so it is made again for the theme's id.
    let claim = signature
        .lines()
        .find_map(|line| line.strip_prefix("trusted comment: "));
    let signature = Key(7).sign(&bytes, claim.unwrap());
    (bytes, signature)
}

/// Installs a package signed by the trusted key 7, as the commands do.
fn install_trusted(test: &Test, kind: hyscribe_ext::manifest::Kind, package: &(Vec<u8>, String)) {
    use hyscribe_ext::installed;
    let key = PublicKey::parse(&Key(7).public()).unwrap();
    let signer = hyscribe_ext::origin::Signer::Trusted;
    let vouch = installed::Vouch::Signed(signer, &key, package.1.as_bytes());
    let home = test.home();
    let packages = home.join("packages");
    match kind {
        hyscribe_ext::manifest::Kind::Plugin => {
            installed::install((&home.join("plugins"), &packages), &package.0, vouch)
        }
        hyscribe_ext::manifest::Kind::Theme => {
            installed::install_theme((&home.join("themes"), &packages), &package.0, vouch, &[])
        }
    }
    .unwrap();
}

/// The part of `page` between two marks.
fn between<'a>(page: &'a str, from: &str, to: &str) -> &'a str {
    let (_, rest) = page.split_once(from).unwrap();
    rest.split_once(to).unwrap().0
}

/// A plugin's newer package shows PHP's comparison, asks for the password
/// and replaces the installed one; its cancel removes what waits.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_replaces_a_plugin_once_confirmed() {
    let test = Test::new(ON).await;
    let old = package();
    let signature = signed(&old, 7, "0.1.0");
    install_trusted(
        &test,
        hyscribe_ext::manifest::Kind::Plugin,
        &(old, signature),
    );
    let bytes = package_at("0.2.0", false);
    let signature = signed(&bytes, 7, "0.2.0");
    let upload = || test.upload(("hyscribe-test.hyx", &bytes), Some(&signature));
    let (status, page) = upload().await;
    assert_eq!(status, StatusCode::OK);
    let request = "POST update.php?action=upload-plugin _wpnonce=%nonce:plugin-upload% pluginzip=@%work%/forms-0.4.0.zip";
    let (_, php) = golden("x30over", request, "administrator");
    let marks = (
        "<h2 class=\"update-from-upload-heading\">",
        "<tr><td class=\"name-label\">Plugin name",
    );
    assert_eq!(
        between(&page, marks.0, marks.1),
        between(&php, marks.0, marks.1)
    );
    let marks = ("<p class=\"update-from-upload-notice\">", "</p>");
    assert_eq!(
        between(&page, marks.0, marks.1),
        between(&php, marks.0, marks.1)
    );
    for part in [
        "<h1>Installing plugin from uploaded file: hyscribe-test.hyx</h1>",
        "<tr><td class=\"name-label\">Plugin name</td><td>HyScribe Test</td><td>HyScribe Test</td></tr>",
        "<tr><td class=\"name-label\">Version</td><td>0.1.0</td><td>0.2.0</td></tr>",
        "<tr><td class=\"name-label\">Author</td><td>HyScribe</td><td>HyScribe</td></tr></tbody></table>",
        "<p>hyscribe-test 0.2.0 is uploaded, signed by key ",
        "<p>It asks for:</p>",
        "name=\"pwd\" id=\"pass\"",
        "value=\"Replace current with uploaded\"",
        "action=upload-plugin-cancel-overwrite&#038;_wpnonce=",
    ] {
        assert!(page.contains(part), "{part}\n{page}");
    }
    assert_eq!(version_installed(&test), "0.1.0");
    let sha = package_of(&page);

    // The new plugin's confirmation does not replace.
    let (_, page) = test.confirm(&sha, PASSWORD, None).await;
    assert!(
        page.contains("<p>hyscribe-test is already installed; "),
        "{page}"
    );
    assert_eq!(version_installed(&test), "0.1.0");

    upload().await;
    let nonce = test.nonce("plugin-upload-cancel-overwrite").await;
    let uri = format!("/hs-admin/update?action=upload-plugin-cancel-overwrite&_wpnonce={nonce}");
    let response = send(&test.site, "GET", &uri, &test.cookies, None).await;
    let to = location(response).await;
    assert_eq!(to, "http://127.0.0.1:8081/hs-admin/plugin-install");
    let (_, page) = test.overwrite("plugin", &sha, PASSWORD).await;
    let gone = "<p>no package waits to be installed: upload it or choose it again</p>\n<p>Plugin update failed.</p>";
    assert!(page.contains(gone), "{page}");

    // A wrong password drops what waits.
    for password in ["wrong", ""] {
        upload().await;
        let (_, page) = test.overwrite("plugin", &sha, password).await;
        let said = "<p>the password is not yours: nothing was updated, upload the package again</p>\n<p>Plugin update failed.</p>";
        assert!(page.contains(said), "{page}");
        let (_, page) = test.overwrite("plugin", &sha, PASSWORD).await;
        assert!(page.contains(gone), "{page}");
    }
    assert_eq!(version_installed(&test), "0.1.0");

    upload().await;
    let (status, page) = test.overwrite("plugin", &sha, PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    let request = "update.php?action=upload-plugin&package=%package%&overwrite=update-plugin&_wpnonce=%nonce:plugin-upload%";
    let (_, php) = golden("x30over", request, "administrator");
    let done = "<p>Updating the plugin&#8230;</p>\n<p>Removing the current plugin&#8230;</p>\n<p>Plugin updated successfully.</p>";
    assert!(php.contains(done), "{php}");
    assert!(page.contains(done), "{page}");
    assert!(
        page.contains("<h1>Updating Plugin: hyscribe-test 0.2.0</h1>"),
        "{page}"
    );
    assert_eq!(version_installed(&test), "0.2.0");
}

/// A theme's newer package, from the Themes screen's link to the page after:
/// PHP's comparison, the password, and the kept pages dropped.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_replaces_a_theme_once_confirmed() {
    use hyscribe_ext::manifest::Kind;
    // A write to the shared fixture by another test would empty this cache.
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let test = Test::over(&db.name, ON).await;
    let (_, screen) = test.get("/hs-admin/themes").await;
    assert!(!screen.contains("upgrade-theme"), "{screen}");
    let style = "/*\nTheme Name: HyScribe Theme\n*/";
    install_trusted(&test, Kind::Theme, &theme_at("0.1.0", style));
    let site = Arc::try_unwrap(test.site).ok().unwrap();
    let config = hyscribe_config::PageCache {
        on: true,
        ttl: 60,
        max_size: 1 << 20,
        cdn_ttl: None,
    };
    let kept = test.dir.path().join("cache");
    let site = site.with_page_cache_in(&kept, config).unwrap();
    let test = Test {
        site: Arc::new(site),
        ..test
    };
    let (_, screen) = test.get("/hs-admin/themes").await;
    let (_, link) = screen
        .split_once("update?action=upgrade-theme&#038;_wpnonce=")
        .unwrap();
    let (nonce, rest) = link.split_once('"').unwrap();
    assert!(
        rest.starts_with(" class=\"page-title-action\">Update Theme</a>"),
        "{rest}"
    );
    let (status, form) = test
        .get(&format!(
            "/hs-admin/update?action=upgrade-theme&_wpnonce={nonce}"
        ))
        .await;
    assert_eq!(status, StatusCode::OK);
    for part in [
        "<title>Update Theme &lsaquo;",
        "<h1>Update Theme</h1>",
        "update?action=upload-theme\">",
        "name=\"themezip\"",
        "name=\"themesig\"",
    ] {
        assert!(form.contains(part), "{part}\n{form}");
    }

    let new = style.replace("*/", "Author: <b>Us</b>\n*/");
    let (bytes, signature) = theme_at("0.2.0", &new);
    let upload = || test.upload_as("theme", ("t.hyx", &bytes), Some(&signature));
    let (status, page) = upload().await;
    assert_eq!(status, StatusCode::OK);
    let request = "POST update.php?action=upload-theme _wpnonce=%nonce:theme-upload% themezip=@%work%/theme-0.2.0.zip";
    let (_, php) = golden("x30over", request, "administrator");
    let marks = (
        "<h2 class=\"update-from-upload-heading\">",
        "<tr><td class=\"name-label\">Version",
    );
    assert_eq!(
        between(&page, marks.0, marks.1),
        between(&php, marks.0, marks.1)
    );
    let marks = ("<p class=\"update-from-upload-notice\">", "</p>");
    assert_eq!(
        between(&page, marks.0, marks.1),
        between(&php, marks.0, marks.1)
    );
    for part in [
        "<title>Upload Theme &lsaquo;",
        "<h1>Installing theme from uploaded file: t.hyx</h1>",
        "<td>0.1.0</td><td>0.2.0</td>",
        "<tr><td class=\"name-label\">Author</td><td>-</td><td class=\"warning\">&lt;b&gt;Us&lt;/b&gt;</td></tr>",
        "value=\"Replace installed with uploaded\"",
        "wp-menu-open menu-top menu-icon-appearance",
    ] {
        assert!(page.contains(part), "{part}\n{page}");
    }
    let sha = package_of(&page);
    let nonce = test.nonce("theme-upload-cancel-overwrite").await;
    let uri = format!("/hs-admin/update?action=upload-theme-cancel-overwrite&_wpnonce={nonce}");
    let response = send(&test.site, "GET", &uri, &test.cookies, None).await;
    let to = location(response).await;
    assert_eq!(to, "http://127.0.0.1:8081/hs-admin/themes");
    let (_, page) = test.overwrite("theme", &sha, PASSWORD).await;
    let failed = "again</p>\n<p>Theme update failed.</p>\n<p><a href=\"http://127.0.0.1:8081/hs-admin/themes\">Go to Themes page</a></p>";
    assert!(page.contains(failed), "{page}");
    upload().await;
    let (_, page) = test.overwrite("theme", &sha, "wrong").await;
    assert!(page.contains("<p>Theme update failed.</p>"), "{page}");
    assert_eq!(version_of(&test, "themes/hyscribe-theme"), "0.1.0");

    // The parent stays the one the site switched to.
    let (other, by) = theme_at("0.2.0", &style.replace("*/", "Template: other\n*/"));
    let (_, page) = test.upload_as("theme", ("t.hyx", &other), Some(&by)).await;
    let said = "<p>hyscribe-theme 0.2.0 has another parent theme, so it is installed only on the server</p>";
    assert!(page.contains(said), "{page}");

    upload().await;
    std::fs::write(kept.join("pages/kept"), "a page of 0.1.0").unwrap();
    let (status, page) = test.overwrite("theme", &sha, PASSWORD).await;
    assert_eq!(status, StatusCode::OK);
    let request = "update.php?action=upload-theme&package=%package%&overwrite=update-theme&_wpnonce=%nonce:theme-upload%";
    let (_, php) = golden("x30over", request, "administrator");
    let done = "<p>Updating the theme&#8230;</p>\n<p>Removing the old version of the theme&#8230;</p>\n<p>Theme updated successfully.</p>";
    assert!(php.contains(done), "{php}");
    assert!(page.contains(done), "{page}");
    assert!(
        page.contains("target=\"_parent\">Go to Themes page</a>"),
        "{page}"
    );
    assert_eq!(version_of(&test, "themes/hyscribe-theme"), "0.2.0");
    assert!(!kept.join("pages/kept").exists(), "the kept pages go");
    assert!(test.files().iter().all(|file| !file.contains(".staged-")));
}

/// Each action that updates asks for its own nonce and capability where it
/// acts: PHP's refusals, and nothing staged or replaced.
#[tokio::test(flavor = "multi_thread")]
async fn a_replacement_is_refused_without_its_nonce_or_capability() {
    use hyscribe_ext::manifest::Kind;
    let (bytes, signature) = theme_at("0.2.0", "/*\nTheme Name: T\n*/");
    let form = "application/x-www-form-urlencoded";
    let actions = [
        (
            "overwrite-plugin",
            true,
            "Sorry, you are not allowed to update plugins for this site.",
        ),
        (
            "overwrite-theme",
            true,
            "Sorry, you are not allowed to update themes for this site.",
        ),
        (
            "upgrade-theme",
            false,
            "Sorry, you are not allowed to update themes for this site.",
        ),
        (
            "upload-plugin-cancel-overwrite",
            false,
            "Sorry, you are not allowed to install plugins on this site.",
        ),
        (
            "upload-theme-cancel-overwrite",
            false,
            "Sorry, you are not allowed to install themes on this site.",
        ),
    ];
    let nonces = [
        "overwrite-plugin",
        "overwrite-theme",
        "upgrade-theme",
        "plugin-upload-cancel-overwrite",
        "theme-upload-cancel-overwrite",
    ];
    for on in [true, false] {
        let test = Test::new(Setup { on, ..ON }).await;
        install_trusted(
            &test,
            Kind::Theme,
            &theme_at("0.1.0", "/*\nTheme Name: T\n*/"),
        );
        if on {
            let (_, page) = test
                .upload_as("theme", ("t.hyx", &bytes), Some(&signature))
                .await;
            assert!(page.contains("Replace installed with uploaded"), "{page}");
        }
        let staged = test.files();
        let ask = async |action: &str, post: bool, nonce: &str| {
            let uri = format!("/hs-admin/update?action={action}");
            if !post {
                return test.get(&format!("{uri}&_wpnonce={nonce}")).await;
            }
            let body = format!("_wpnonce={nonce}&package={}&pwd={PASSWORD}", sha256(&bytes));
            test.post_body(&uri, form, body.into_bytes()).await
        };
        for (n, (action, post, denied)) in actions.into_iter().enumerate() {
            if on {
                // Another action's nonce, and none.
                let other = test.nonce(nonces[(n + 1) % nonces.len()]).await;
                for nonce in [other.as_str(), ""] {
                    let (status, page) = ask(action, post, nonce).await;
                    assert_eq!(status, StatusCode::FORBIDDEN, "{action}");
                    assert!(
                        page.contains("The link you followed has expired."),
                        "{page}"
                    );
                }
            } else {
                let nonce = test.nonce(nonces[n]).await;
                let (status, page) = ask(action, post, &nonce).await;
                assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{action}");
                assert!(page.contains(denied), "{action}\n{page}");
            }
            // The other method is none of the action's.
            let nonce = test.nonce(nonces[n]).await;
            let (status, _) = ask(action, !post, &nonce).await;
            assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{action}");
        }
        assert_eq!(test.files(), staged);
        assert_eq!(version_of(&test, "themes/hyscribe-theme"), "0.1.0");
        let (status, page) = match on {
            true => {
                let fields: [(&str, Option<&str>, &[u8]); 1] =
                    [("themezip", Some("t.hyx"), &bytes)];
                test.post("/hs-admin/update?action=upload-theme", &fields)
                    .await
            }
            false => {
                test.upload_as("theme", ("t.hyx", &bytes), Some(&signature))
                    .await
            }
        };
        let (request, role) = match on {
            true => (
                "POST update.php?action=upload-theme themezip=@%work%/theme-0.2.0.zip",
                "administrator",
            ),
            false => (
                "POST update.php?action=upload-theme _wpnonce=%nonce:theme-upload% themezip=@%work%/theme-0.2.0.zip",
                "editor",
            ),
        };
        let (php_status, php) = golden("x30over", request, role);
        assert_eq!((status.as_str(), page), (php_status.as_str(), php));
        if !on {
            continue;
        }
        let request = "POST update.php?action=upload-theme _wpnonce=%nonce:theme-upload% themezip=@%work%/hyscribe-forms.hyx";
        let (php_status, php) = golden("x30over", request, "administrator");
        let php = php.replace("Only .zip archives", "Only .hyx packages");
        let (status, page) = test
            .upload_as("theme", ("t.zip", &bytes), Some(&signature))
            .await;
        assert_eq!((status.as_str(), page), (php_status.as_str(), php));
        // A theme's upload never installs a new one, nor a plugin.
        std::fs::remove_dir_all(test.home().join("themes/hyscribe-theme")).unwrap();
        let (_, page) = test
            .upload_as("theme", ("t.hyx", &bytes), Some(&signature))
            .await;
        assert!(
            page.contains("<p>hyscribe-theme is not installed: "),
            "{page}"
        );
        assert!(page.contains("<p>Theme update failed.</p>"), "{page}");
        assert!(!test.home().join("themes/hyscribe-theme").exists());
    }
}

/// An update the registry cannot make says why: no kept index to offer
/// from, a package that cannot be fetched, and a registry that is gone.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_that_cannot_be_made_says_why() {
    let newer = Setup { newer: true, ..ON };
    // Nothing kept: no update is offered.
    let test = Test::new(Setup {
        kept: false,
        ..newer
    })
    .await;
    install_from_registry(&test);
    let (_, page) = test.get(&test.upgrade_link(FILE).await).await;
    let said = "kept index cannot be used, so no update is offered";
    assert!(page.contains(said), "{page}");
    // A package that is not there stops the update, and the version stays.
    let test = Test::new(newer).await;
    install_from_registry(&test);
    let package = "v1/packages/hyscribe-test/hyscribe-test-0.2.0.hyx";
    test._served.remove(package);
    let (_, page) = test.upgrade(FILE, PASSWORD).await;
    assert!(page.contains("error: "), "{page}");
    assert!(page.contains("<p>Plugin update failed.</p>"), "{page}");
    assert_eq!(version_installed(&test), "0.1.0");
    // A registry that no longer has its key list answers with that.
    test._served.remove("v1/keys.json");
    let (_, page) = test.upgrade(FILE, PASSWORD).await;
    assert!(page.contains("v1/keys.json is not there"), "{page}");
    assert!(page.contains("<p>Plugin update failed.</p>"), "{page}");
    assert_eq!(version_installed(&test), "0.1.0");
}

/// An update whose database account cannot be settled, from the registry or
/// from an upload, says which and leaves the rest to the command.
#[tokio::test(flavor = "multi_thread")]
async fn an_update_says_when_its_account_cannot_be_settled() {
    let _saves = SAVES.lock().await;
    let root = hyscribe_config::Database {
        user: "root".into(),
        password: hyscribe_config::Secret::new("reference-only"),
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let unreachable = hyscribe_config::Database {
        port: 1,
        ..root.clone()
    };
    let setup = Setup {
        newer: true,
        fewer: true,
        ..ON
    };
    for upload in [false, true] {
        let test = deleting(setup, false, true).await;
        if upload {
            let old = package();
            let signature = signed(&old, 7, "0.1.0");
            let package = (old, signature);
            install_trusted(&test, hyscribe_ext::manifest::Kind::Plugin, &package);
        } else {
            install_from_registry(&test);
        }
        let found = hyscribe_ext::installed::find(&test.home().join("plugins"), FILE).unwrap();
        crate::extensions::tests::approve_every(&found);
        let writer = hyscribe_db::Writer::open(&root, hyscribe_config::Mode::Primary).await;
        let writer = writer.unwrap().unwrap();
        // Accounts that cannot log in fail where an update makes one again.
        let broken = writer.accounts(&unreachable).await.unwrap();
        let site = Arc::try_unwrap(test.site).ok().unwrap();
        let (site, _) = site
            .with_writer(Some(writer))
            .with_accounts(Some(broken))
            .await;
        let test = Test {
            site: Arc::new(site),
            ..test
        };
        let page = if upload {
            let bytes = package_at("0.2.0", true);
            let signature = signed(&bytes, 7, "0.2.0");
            let (_, page) = test
                .upload(("hyscribe-test.hyx", &bytes), Some(&signature))
                .await;
            let sha = package_of(&page);
            test.overwrite("plugin", &sha, PASSWORD).await.1
        } else {
            test.upgrade(FILE, PASSWORD).await.1
        };
        let said = "its database account could not be settled";
        assert!(page.contains(said), "{upload}: {page}");
        let run = "Run hyscribe plugin update hyscribe-test on the server to settle them.";
        assert!(page.contains(run), "{upload}: {page}");
        assert_eq!(version_installed(&test), "0.2.0", "{upload}");
    }
}

/// A site that runs no extensions deletes no plugin, and one whose
/// `active_plugins` is missing or holds no file names none active.
#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_reads_the_active_plugins_as_the_command_does() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let to = "http://127.0.0.1:8081/hs-admin/plugins?plugin_status=all&paged=1&s=";
    // No extensions run: nothing is listed, so nothing is deleted.
    let test = deleting_with(installed, true, "").await;
    let site = Arc::try_unwrap(test.site).ok().unwrap();
    let test = Test {
        site: Arc::new(crate::Site {
            extensions: None,
            ..site
        }),
        ..test
    };
    assert_eq!(go(&test, one).await, to);
    assert!(test.home().join("plugins/hyscribe-test").exists());
    // No option, or a list of no file name, leaves no plugin active.
    for sql in [
        "DELETE FROM wp_options WHERE option_name = 'active_plugins'",
        "UPDATE wp_options SET option_value = 'a:1:{i:0;i:5;}' WHERE option_name = 'active_plugins'",
    ] {
        let test = deleting_with(installed, true, sql).await;
        let to = location(test.delete_form(one, PASSWORD).await).await;
        assert!(to.contains("deleted=1"), "{sql}: {to}");
        assert!(!test.home().join("plugins/hyscribe-test").exists(), "{sql}");
    }
}

/// A deletion that cannot be made says why and leaves the plugin: an
/// `active_plugins` that is no list, an `uninstall` that fails, a lock that
/// cannot be taken and a table that cannot be read.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_that_cannot_be_made_says_why() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let refuse = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'refuse', 'off')";
    let no_list =
        "UPDATE wp_options SET option_value = 's:3:\"abc\";' WHERE option_name = 'active_plugins'";
    for (sql, lock, said) in [
        (refuse, "", "cannot run its uninstall: its uninstall failed"),
        (
            no_list,
            "",
            "active_plugins is not a list, so no plugin can be told inactive",
        ),
        ("", ".activation.lock", "cannot lock "),
        ("", ".install.lock", "cannot lock "),
    ] {
        let test = deleting_with(installed, true, sql).await;
        if !lock.is_empty() {
            let link = test.home().join("plugins").join(lock);
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink("nowhere", link).unwrap();
        }
        let page = page_of(test.delete_form(one, PASSWORD).await).await;
        let said = format!("Plugin could not be deleted due to an error: {said}");
        assert!(page.contains(&said), "{said}\n{page}");
        assert!(test.home().join("plugins/hyscribe-test").exists());
    }
    // Where its accounts are made, the extension's goes with it.
    let root = hyscribe_config::Database {
        user: "root".into(),
        password: hyscribe_config::Secret::new("reference-only"),
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let test = deleting_with(installed, false, "").await;
    let writer = hyscribe_db::Writer::open(&root, hyscribe_config::Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let accounts = writer.accounts(&root).await.unwrap();
    let site = Arc::try_unwrap(test.site).ok().unwrap();
    let (site, _) = site
        .with_writer(Some(writer))
        .with_accounts(Some(accounts))
        .await;
    let test = Test {
        site: Arc::new(site),
        ..test
    };
    let to = location(test.delete_form(one, PASSWORD).await).await;
    assert!(to.contains("deleted=1"), "{to}");
}

/// A theme's deletion that cannot be made says why, and the Ajax answer
/// names what the user may not do.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_deletion_that_cannot_be_made_says_why() {
    let _saves = SAVES.lock().await;
    let themes = Setup { theme: true, ..ON };
    let uri = |nonce: &str| {
        format!("/hs-admin/themes?action=delete&stylesheet=hyscribe-theme&_wpnonce={nonce}")
    };
    let test = deleting_with(themes, false, "").await;
    let _ = std::fs::remove_file(test.home().join("themes/.install.lock"));
    std::os::unix::fs::symlink("nowhere", test.home().join("themes/.install.lock")).unwrap();
    let nonce = test.nonce("delete-theme_hyscribe-theme").await;
    let body = format!("_wpnonce={nonce}&pwd={PASSWORD}");
    let page = page_of(test.post_raw(&uri(&nonce), body.clone()).await).await;
    let said = "Theme could not be deleted due to an error: cannot lock ";
    assert!(page.contains(said), "{page}");
    assert!(test.home().join("themes/hyscribe-theme").exists());
    // The Ajax answers for no slug, and a slug of other characters than a slug's.
    let updates = test.nonce("updates").await;
    let form = "application/x-www-form-urlencoded";
    for (slug, said) in [
        ("", "No theme specified."),
        ("a%21b%3F", "stylesheet=ab&amp;_wpnonce="),
        ("a_b-c", "stylesheet=a_b-c&amp;_wpnonce="),
    ] {
        let body = format!("action=delete-theme&slug={slug}&_ajax_nonce={updates}");
        let (_, json) = test
            .post_body("/hs-admin/admin-ajax", form, body.into_bytes())
            .await;
        assert!(json.contains(said), "{slug}: {json}");
    }
    // A user who may not delete themes is told so.
    let users = include_str!("../../../../../reference/rest/users.sql");
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::run_sql(&db, users.to_string())
        .await
        .unwrap();
    let mut test = Test::over(&db.name, themes).await;
    test.cookies = signed_in(&test.site, "editor").await;
    let updates = nonce_of(&test.site, &test.cookies, 701, "updates").await;
    let body = format!("action=delete-theme&slug=hyscribe-theme&_ajax_nonce={updates}");
    let (_, json) = test
        .post_body("/hs-admin/admin-ajax", form, body.into_bytes())
        .await;
    let said = "Sorry, you are not allowed to delete themes on this site.";
    assert!(json.contains(said), "{json}");
}

/// A plugin named twice is deleted once, and the second time is told to be
/// gone, as a deletion that ran meanwhile leaves it.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_named_twice_is_deleted_once() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let test = deleting(installed, true, false).await;
    let twice = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php".repeat(2);
    let page = page_of(test.delete_form(&twice, PASSWORD).await).await;
    let said = "Plugin could not be deleted due to an error: it is not installed";
    assert!(page.contains(said), "{page}");
    assert!(!test.home().join("plugins/hyscribe-test").exists());
}

/// Where the active plugins or the active theme cannot be read when a
/// deletion begins, it says so and leaves what it would delete.
#[tokio::test(flavor = "multi_thread")]
async fn a_deletion_that_cannot_read_what_is_active_deletes_nothing() {
    use crate::admin::{Admin, delete};
    let _saves = SAVES.lock().await;
    let setup = Setup {
        installed: true,
        theme: true,
        ..ON
    };
    let test = deleting(setup, false, false).await;
    let other = deleting(setup, false, false).await;
    // The same users in a database that has no options.
    let saves = hyscribe_testkit::saves::name();
    let root = hyscribe_config::Database {
        user: "root".into(),
        password: hyscribe_config::Secret::new("reference-only"),
        name: saves.into(),
        ..hyscribe_testkit::fixture_database()
    };
    let partial = format!("{saves}_partial");
    let made = format!(
        "DROP DATABASE IF EXISTS {partial}; CREATE DATABASE {partial}; \
         CREATE TABLE {partial}.wp_users LIKE {saves}.wp_users; \
         INSERT INTO {partial}.wp_users SELECT * FROM {saves}.wp_users;"
    );
    hyscribe_testkit::writes::run_sql(&root, made)
        .await
        .unwrap();
    let config = hyscribe_config::Database {
        name: partial.clone(),
        ..root.clone()
    };
    let home = other.home();
    let site = Arc::try_unwrap(other.site).ok().unwrap();
    let broken = Site {
        db: hyscribe_db::Db::connect(&config).await.unwrap(),
        ..site
    };
    let whole = Arc::clone(&test.site);
    let handle = tokio::runtime::Handle::current();
    let answers = tokio::task::spawn_blocking(move || {
        let reads = crate::login::LoginReads::new(&whole, handle.clone(), crate::now());
        let user = handle.block_on(whole.db.user(1)).unwrap().unwrap();
        let admin = Admin::new(&reads, &broken, user);
        let install = broken.browser_install.as_deref().unwrap();
        let browser = hyscribe_admin::admin_bar::Browser {
            user_agent: b"",
            mobile_hint: None,
            isolated: false,
        };
        let request = hyscribe_admin::page::Request {
            canonical: "http://127.0.0.1:8081/hs-admin/plugins",
            origin: "http://127.0.0.1:8081",
            uri: "/hs-admin/plugins",
            browser: &browser,
        };
        let ask = |get: &str, action: &str, theme: bool| {
            let nonce = hyscribe_admin::page::PageSite::nonce(&admin, action);
            let read = |text: String| hyscribe_phpser::parse_str(text.as_bytes());
            let get = read(format!("{get}&_wpnonce={nonce}"));
            let post = read(format!("verify-delete=1&pwd={PASSWORD}"));
            let asked = hyscribe_admin::actions::Asked {
                get: get.as_array().unwrap(),
                post: post.as_array().unwrap(),
                referer: None,
                uri: b"/hs-admin/plugins",
                home: "http://127.0.0.1:8081",
                user: 1,
                now: crate::now(),
                ip: b"127.0.0.1",
                agent: b"",
                form: None,
            };
            let run = if theme {
                delete::theme
            } else {
                delete::plugins
            };
            run(&admin, install, (&asked, true), &request, None)
        };
        let plugins = format!("action=delete-selected&checked[]={FILE}");
        let theme = "action=delete&stylesheet=hyscribe-theme";
        [
            ask(&plugins, "bulk-plugins", false),
            ask(theme, "delete-theme_hyscribe-theme", true),
        ]
    });
    let [plugins, theme] = answers.await.unwrap();
    let dropped = format!("DROP DATABASE {partial};");
    hyscribe_testkit::writes::run_sql(&root, dropped)
        .await
        .unwrap();
    assert_eq!(plugins.status(), StatusCode::OK);
    let page = page_of(plugins).await;
    let said = "Plugin could not be deleted due to an error: cannot read active_plugins: ";
    assert!(page.contains(said), "{page}");
    assert!(home.join("plugins/hyscribe-test").exists());
    assert_eq!(theme.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let page = page_of(theme).await;
    assert!(page.contains("cannot read stylesheet: "), "{page}");
    assert!(home.join("themes/hyscribe-theme").exists());
}

/// A plugin made for an SDK without `uninstall` is deleted with nothing run:
/// no writer is needed.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_of_an_older_sdk_is_deleted_without_an_uninstall() {
    let _saves = SAVES.lock().await;
    let installed = Setup {
        installed: true,
        ..ON
    };
    let one = "&checked%5B%5D=hyscribe-test%2Fhyscribe-test.php";
    let test = deleting(installed, false, false).await;
    let folder = test.home().join("plugins/hyscribe-test");
    let page = page_of(test.delete_form(one, PASSWORD).await).await;
    assert!(page.contains("shadow mode writes nothing"), "{page}");
    assert!(folder.exists());
    let older = r#"[extension]
kind = "plugin"
id = "hyscribe-test"
version = "0.1.0"
sdk = "0.6"
replaces = "hyscribe-test/hyscribe-test.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "Apache-2.0 OR MIT"
name = "HyScribe Test"
description = "An older one."
author = "HyScribe"
"#;
    std::fs::write(folder.join(hyscribe_ext::manifest::FILE), older).unwrap();
    let to = location(test.delete_form(one, PASSWORD).await).await;
    assert!(to.contains("deleted=1"), "{to}");
    assert!(!folder.exists());
}
