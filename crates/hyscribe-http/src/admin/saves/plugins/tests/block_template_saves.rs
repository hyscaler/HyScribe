// SPDX-License-Identifier: AGPL-3.0-or-later

//! The site editor's saves and resets of the extension's block templates,
//! and the page template choices of Quick Edit and the page editor with a
//! page saved with one, against PHP's of the plugin it stands in for
//! (`reference/block-templates/saves.list`): each step's answer, the rows
//! it left and the pages it changed.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};
use sqlx::Connection as _;

use super::*;
use crate::admin::tests::{SAVES, nonce_of, page_of, session_nonce};

/// The `_fields` of a step's route, as `saves.php` adds them.
fn fields_of(route: &str) -> &'static str {
    if route.starts_with("/wp/v2/templates") {
        "id,slug,theme,type,source,origin,title,description,status,wp_id,has_theme_file,is_custom,author,author_text,original_source,plugin,content,deleted,previous"
    } else {
        "id,template,status"
    }
}

/// `method` of `uri`, as the user of `cookies` with the REST `nonce`, with
/// a JSON `body` or a `form`.
async fn sent(
    site: &std::sync::Arc<crate::Site>,
    (method, uri): (&str, &str),
    who: Option<(&str, &str)>,
    body: Option<(&str, String)>,
) -> axum::response::Response {
    let mut request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(axum::http::header::HOST, "127.0.0.1:8081");
    if let Some((cookies, nonce)) = who {
        request = request
            .header(axum::http::header::COOKIE, cookies)
            .header("x-wp-nonce", nonce);
    }
    let body = match body {
        Some((kind, body)) => {
            request = request.header(axum::http::header::CONTENT_TYPE, kind);
            axum::body::Body::from(body)
        }
        None => axum::body::Body::empty(),
    };
    let request = request.body(body).unwrap();
    tower::ServiceExt::oneshot(crate::live(site.clone()), request)
        .await
        .unwrap()
}

/// The page template choices of `page`, a Quick Edit list screen: the
/// options of its template select by slug, as PHP's JSON of them.
fn quick_edit_choices(page: &str) -> String {
    let start = page.find("<select name=\"page_template\">");
    let Some(start) = start else {
        return "[]".into();
    };
    let select = page.get(start..).unwrap();
    let select = select.get(..select.find("</select>").unwrap()).unwrap();
    let mut found = BTreeMap::new();
    for option in select.split("<option value='").skip(1) {
        let (slug, rest) = option.split_once("' >").unwrap();
        let title = rest.get(..rest.find("</option>").unwrap()).unwrap();
        found.insert(slug.to_string(), title.to_string());
    }
    json_of(&found)
}

/// The page template choices of the block editor's page: its settings'
/// `availableTemplates` but the default, as PHP's JSON of them.
fn editor_choices(page: &str) -> String {
    let at = page.find("\"availableTemplates\":").unwrap();
    let rest = page.get(at + "\"availableTemplates\":".len()..).unwrap();
    let object = match rest.strip_prefix('{') {
        Some(inner) => format!("{{{}}}", inner.get(..inner.find('}').unwrap()).unwrap()),
        None => "[]".into(),
    };
    let decoded = hyscribe_phpser::json_decode(object.as_bytes()).unwrap();
    let mut found = BTreeMap::new();
    for (key, title) in decoded.as_array().unwrap_or_default() {
        let slug = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        let title = String::from_utf8_lossy(&title.to_php_string()).into_owned();
        if !slug.is_empty() {
            found.insert(slug, title);
        }
    }
    json_of(&found)
}

/// `wp_json_encode()` of a list by slug: an object, or `[]` for none.
fn json_of(found: &BTreeMap<String, String>) -> String {
    if found.is_empty() {
        return "[]".into();
    }
    let pairs: Vec<String> = found
        .iter()
        .map(|(slug, title)| format!("\"{slug}\":\"{title}\""))
        .collect();
    format!("{{{}}}", pairs.join(","))
}

/// The lines of `rows.sql` after a step, each `row<TAB>label<TAB>line`.
async fn rows_of(config: &hyscribe_config::Database) -> Vec<String> {
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .database(&config.name)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let mut lines = Vec::new();
    let queries = include_str!("../../../../../../../reference/block-templates/rows.sql");
    for query in queries.lines() {
        let (label, sql) = query.split_once('\t').unwrap();
        let found = sqlx::query_scalar::<_, Vec<u8>>(sqlx::AssertSqlSafe(sql.to_string()))
            .fetch_all(&mut conn)
            .await
            .unwrap();
        for row in found {
            lines.push(format!("row\t{label}\t{}", String::from_utf8(row).unwrap()));
        }
    }
    lines
}

/// Quick Edit's form of the sample page with `template`, as `saves.php`
/// sends it.
fn quick_form(template: &str, nonce: &str) -> String {
    let fields = [
        ("post_title", "Sample Page"),
        ("post_name", "sample-page"),
        ("mm", "10"),
        ("jj", "27"),
        ("aa", "2026"),
        ("hh", "08"),
        ("mn", "08"),
        ("ss", "15"),
        ("hidden_mm", "10"),
        ("hidden_jj", "27"),
        ("hidden_aa", "2026"),
        ("hidden_hh", "08"),
        ("hidden_mn", "08"),
        ("post_author", "1"),
        ("post_password", ""),
        ("_status", "publish"),
        ("screen", "edit-page"),
        ("post_view", "list"),
        ("action", "inline-save"),
        ("post_type", "page"),
        ("post_ID", "2"),
        ("edit_date", "true"),
        ("post_status", ""),
        ("post_parent", "0"),
        ("menu_order", "0"),
        ("page_template", template),
        ("_inline_edit", nonce),
    ];
    let pairs: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name}={}", value.replace(' ', "+")))
        .collect();
    pairs.join("&")
}

/// The steps of `saves.list` answer and write as PHP's do, and the page
/// template choices list the extension's templates that name the type and
/// the site's saved ones, also once the extension is deactivated.
#[tokio::test(flavor = "multi_thread")]
async fn saved_reset_and_chosen_block_templates_are_php_s() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    let golden = include_str!("../../../../../tests/golden/block-templates-saves.tsv");
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let execute = |sql: &'static str| crate::tests::private_views::execute(&config, sql);
    execute(include_str!(
        "../../../../../../../reference/rest/users.sql"
    ))
    .await;
    execute(include_str!(
        "../../../../../../../reference/catalog/content.sql"
    ))
    .await;
    execute(include_str!(
        "../../../../../../../reference/block-templates/content.sql"
    ))
    .await;
    execute(concat!(
        "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_templates', '1', 'auto');",
        "ALTER TABLE wp_posts AUTO_INCREMENT = 2001;",
        "ALTER TABLE wp_postmeta AUTO_INCREMENT = 2001;",
        "ALTER TABLE wp_terms AUTO_INCREMENT = 2001;",
        "ALTER TABLE wp_term_taxonomy AUTO_INCREMENT = 2001;",
    ))
    .await;
    hyscribe_db::cache::flush(&config);
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), writer, dir.path()).await;
    let activate = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={activate}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let editor = crate::tests::private_views::logged_in(&site, "editor").await;
    let rest = [
        (
            "administrator",
            &cookies,
            session_nonce(&site, &cookies, "wp_rest").await,
        ),
        (
            "editor",
            &editor,
            nonce_of(&site, &editor, 701, "wp_rest").await,
        ),
    ];
    let quick = session_nonce(&site, &cookies, "inlineeditnonce").await;
    let pages: Vec<&str> =
        include_str!("../../../../../../../reference/block-templates/saves-pages.list")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect();
    let list = include_str!("../../../../../../../reference/block-templates/saves.list");
    let mut failures = Vec::new();
    let mut steps = 0;
    for line in list.lines().filter(|line| !line.starts_with('#')) {
        let [step, who, kind, method, route, body, flags] =
            line.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        steps += 1;
        let mut ours: Vec<String> = Vec::new();
        let (_, as_who, nonce) = rest.iter().find(|(name, ..)| *name == who).unwrap();
        match kind {
            "rest" => {
                let (path, query) = route.split_once('?').unwrap_or((route, ""));
                let mut params = vec![format!("rest_route={path}")];
                params.extend(
                    query
                        .split('&')
                        .filter(|part| !part.is_empty())
                        .map(String::from),
                );
                params.push(format!("_fields={}", fields_of(route)));
                let uri = format!("/?{}", params.join("&"));
                let json = (body != "-").then(|| ("application/json", body.to_string()));
                let response = sent(
                    &site,
                    (method, &uri),
                    Some((as_who.as_str(), nonce.as_str())),
                    json,
                )
                .await;
                let status = response.status().as_u16();
                let answer = page_of(response).await;
                if flags == "ours501" {
                    assert_eq!(status, 501, "{step}");
                } else {
                    ours.push(format!("answer\t{status}\t{answer}"));
                }
            }
            "quick" => {
                let form = quick_form(route, &quick);
                let form = Some(("application/x-www-form-urlencoded", form));
                let response = sent(
                    &site,
                    ("POST", "/hs-admin/admin-ajax"),
                    Some((as_who.as_str(), nonce.as_str())),
                    form,
                )
                .await;
                assert_eq!(response.status(), 200, "{step}");
            }
            // The product type's list screen is not compared.
            "choices" if route == "ext_product" => {}
            "choices" => {
                let uri = match route {
                    "page" => "/hs-admin/edit?post_type=page",
                    _ => "/hs-admin/edit",
                };
                let page = page_of(live(&site, uri, as_who).await).await;
                ours.push(format!("choices\t{route}\t{}", quick_edit_choices(&page)));
            }
            _ => {
                // Deactivating the extension, as the SQL of PHP's step does.
                assert!(route.contains("active_plugins"), "{step}");
                let nonce =
                    session_nonce(&site, &cookies, &format!("deactivate-plugin_{FILE}")).await;
                let uri = format!(
                    "/hs-admin/plugins?action=deactivate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
                );
                assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
            }
        }
        if kind != "choices" && flags != "ours501" {
            ours.extend(rows_of(&config).await);
        }
        if flags == "pages" {
            for path in &pages {
                let response = sent(&site, ("GET", path), None, None).await;
                let status = response.status().as_str().to_string();
                let header = response.headers().get("content-type");
                let type_ = header
                    .map_or("", |value| value.to_str().unwrap())
                    .to_string();
                let page = crate::tests::as_wordpress(page_of(response).await);
                let digest: String = Sha256::digest(page.as_bytes())
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                ours.push(format!("page\t{path}\t{status}\t{type_}\tsha256:{digest}"));
            }
        }
        let prefix = format!("{step}\t");
        let php: Vec<&str> = golden
            .lines()
            .filter_map(|line| line.strip_prefix(&prefix))
            .filter(|_| flags != "ours501")
            .filter(|line| !line.starts_with("choices\text_product\t"))
            .collect();
        if php != ours {
            let first = php.iter().zip(&ours).find(|(php, ours)| php != ours);
            let at = first.map_or_else(
                || format!("{} lines, not {}", ours.len(), php.len()),
                |(php, ours)| crate::tests::first_difference(php, ours),
            );
            failures.push(format!("{step}: {at}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert!(steps > 30, "{steps}");
    // The page editor lists the same, as the last steps left the site.
    for (post, kind) in [(2, "page"), (1, "post")] {
        let uri = format!("/hs-admin/post?post={post}&action=edit");
        let page = page_of(live(&site, &uri, &cookies).await).await;
        let step = if kind == "page" {
            "choices-kept-page"
        } else {
            "choices-kept-post"
        };
        let wanted = format!("{step}\tchoices\t{kind}\t");
        let php = golden
            .lines()
            .find_map(|line| line.strip_prefix(&wanted))
            .unwrap();
        assert_eq!(editor_choices(&page), php, "{kind}");
    }
}
