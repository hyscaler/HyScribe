// SPDX-License-Identifier: AGPL-3.0-or-later

//! Who may see and change the posts of an extension's type with capabilities
//! of its own, against the answers of
//! WordPress 7.2 over `reference/own-caps/content.sql`: on the front end, and as the host answers the extension's `user_can()`.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::header;
use tower::ServiceExt;

use super::headers::{active, hooks};
use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, page_of};

/// The cookies of `login`, signed in at `/hs-login`.
async fn logged_in(site: &Arc<Site>, login: &str) -> String {
    let form = format!("log={login}&pwd=reference-only-password");
    let request = axum::http::Request::builder()
        .method("POST")
        .uri("/hs-login")
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(axum::body::Body::from(form))
        .unwrap();
    let response = crate::live(Arc::clone(site)).oneshot(request).await;
    let response = response.unwrap();
    let pairs = response.headers().get_all(header::SET_COOKIE).iter();
    let pairs = pairs.map(|c| c.to_str().unwrap().split(';').next().unwrap().to_string());
    let cookies: Vec<String> = pairs.collect();
    assert!(cookies.len() > 1, "{login} signed in");
    cookies.join("; ")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_type_s_own_capabilities_decide_as_in_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, config) = active(dir.path(), false).await;
    for sql in [
        include_str!("../../../../../../../reference/rest/users.sql"),
        include_str!("../../../../../../../reference/own-caps/content.sql"),
    ] {
        raw_sql(&config, sql).await;
    }
    hooks(&config, "tickets").await;
    hyscribe_db::cache::flush(&config);
    let site = Arc::try_unwrap(site).ok().unwrap();
    let limits = hyscribe_config::LoginLimits {
        address: 100,
        ..hyscribe_config::LoginLimits::default()
    };
    let site = Arc::new(site.with_login_limits(limits));
    let mut jars = BTreeMap::from([("-", String::new())]);
    let golden = include_str!("../../../../../tests/golden/extension-own-caps.tsv");
    let mut differ = Vec::new();
    let mut seen = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let who = fields[1];
        if !jars.contains_key(who) {
            let login = if who == "administrator" { "admin" } else { who };
            jars.insert(who, logged_in(&site, login).await);
        }
        let ours = match fields[0] {
            "view" => {
                let status = live(&site, fields[2], &jars[who]).await.status();
                status.as_str().to_string()
            }
            _ => {
                let form = format!("action=ext_may&id={}", fields[2]);
                let answer = posted(&site, "/hs-admin/admin-ajax", &jars[who], form).await;
                let status = answer.status();
                format!("{}\t{}", status.as_str(), page_of(answer).await)
            }
        };
        let php = fields[3..].join("\t");
        if ours != php {
            differ.push(format!(
                "{} {who} {}: {ours}, PHP {php}",
                fields[0], fields[2]
            ));
        }
        seen += 1;
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    assert_eq!(seen, 128);
}
