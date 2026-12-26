// SPDX-License-Identifier: AGPL-3.0-or-later

//! Who may see and change the posts of an extension's type with capabilities
//! of its own, against PHP's answers (`reference/own-caps/golden.sh`): on
//! the front end and in its lists, and as the host answers the extension's `user_can()`,
//! `get_post()` and `set_status()`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::duplicates::logged_in;
use super::headers::active;
use super::*;
use crate::admin::tests::{SAVES, page_of};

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
            "list" => {
                let answer = live(&site, fields[2], &jars[who]).await;
                let status = answer.status();
                let page = page_of(answer).await;
                let shown = page.split("Kept ").skip(1).filter_map(|rest| rest.get(..4));
                let shown: BTreeSet<&str> = shown.filter(|id| id.starts_with("98")).collect();
                let shown: Vec<&str> = shown.into_iter().collect();
                format!("{}\t{}", status.as_str(), shown.join(","))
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
    assert_eq!(seen, 192);
}
