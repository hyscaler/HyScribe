// SPDX-License-Identifier: AGPL-3.0-or-later

//! What WordPress's functions answer an extension inside the hooks of a
//! save the host runs, against PHP's (`reference/save-reads/golden.sh`):
//! what the save has written, before it commits.

use super::headers::active;
use super::*;
use crate::admin::tests::{SAVES, session_nonce};

/// Every line of `reference/save-reads/cases.list`: PHP's status and what
/// the extension read in the save's hooks; what the site answers after is
/// the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_s_hooks_read_what_it_wrote() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins, config) = active(dir.path(), false).await;
    let on = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_inside', 'on', 'auto')";
    raw_sql(&config, on).await;
    hyscribe_db::cache::flush(&config);
    let cases = include_str!("../../../../../../../reference/save-reads/cases.list");
    let cases = cases.lines().filter(|line| !line.starts_with('#'));
    let golden = include_str!("../../../../../tests/golden/save-reads.tsv");
    let mut seen = 0;
    for (case, php) in cases.zip(golden.lines()) {
        let [action, path, fields] = case.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let [_, status, told] = php.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let nonce = session_nonce(&site, &cookies, action).await;
        let form = fields.replace("%nonce%", &nonce);
        let uri = path.replace("/wp-admin/", "/hs-admin/").replace(".php", "");
        let response = asked_live(&site, &uri, &cookies, Some(form)).await;
        assert_eq!(response.status().as_str(), status, "{path}");
        let left = "SELECT option_value FROM wp_options WHERE option_name = 'ext_inside'";
        let left = hyscribe_testkit::writes::read_sql(&config, left.into()).await;
        assert_eq!(left.unwrap(), [told], "{path}");
        seen += 1;
    }
    assert_eq!(seen, 3);
}
