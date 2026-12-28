// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's own tables changed and dropped (`[database] alter`, ADR
//! 0025): in activation, in an upgrade, whose refusal is kept, and by a
//! person's action once its checks passed.

use super::duplicates::post;
use super::*;
use crate::admin::tests::{SAVES, location, page_of, session_nonce};

#[tokio::test(flavor = "multi_thread")]
async fn own_tables_change_with_the_grant_and_the_checks() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        "DROP TABLE IF EXISTS wp_ext_log; \
         INSERT INTO wp_options (option_name, option_value) VALUES ('ext_hooks', 'altered')",
    )
    .await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, plugins) =
        served(hyscribe_testkit::saves::name(), writer.unwrap(), dir.path()).await;
    let folder = plugins.path().join("hyscribe-test");
    let manifest = folder.join(hyscribe_ext::manifest::FILE);
    let text = std::fs::read_to_string(&manifest).unwrap();
    let act = async |action: &str| {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-plugin_{FILE}")).await;
        let uri = format!(
            "/hs-admin/plugins?action={action}&plugin=hyscribe-test%2Fhyscribe-test.php&_wpnonce={nonce}"
        );
        live(&site, &uri, &cookies).await
    };
    // Not in the manifest, the activation dies with the extension's words;
    // not decided, it is sent to the Permissions screen before it runs.
    let withheld = act("activate").await;
    assert_eq!(withheld.status(), 500);
    let said = page_of(withheld).await;
    assert!(said.contains("[database] alter is not in the manifest, or not approved"));
    std::fs::write(&manifest, format!("{text}alter = true\n")).unwrap();
    let undecided = act("activate").await;
    assert_eq!(undecided.status(), 302);
    assert!(location(&undecided).contains("/hs-admin/plugin-permissions?"));
    let found = installed::find(plugins.path(), FILE).unwrap();
    crate::extensions::tests::approve_every(&found);
    // Refused after a statement the server failed, its own words are shown,
    // bounded.
    let hooks = async |state: &str, constraint: &str| {
        let set = "UPDATE wp_options SET option_value = '{}' WHERE option_name = 'ext_hooks'";
        let sql = format!(
            "{}; ALTER TABLE wp_options {constraint}",
            set.replace("{}", state)
        );
        raw_sql(&config, &sql).await;
    };
    let stop = "ADD CONSTRAINT ext_stop CHECK (option_name <> 'ext_active')";
    hooks("refuse-late", stop).await;
    let refused = act("activate").await;
    assert_eq!(refused.status(), 500);
    let said = page_of(refused).await;
    let kept = "x".repeat(hyscribe_ext::upgrades::MAX_REASON - "<b>late</b> true ".len());
    assert!(said.contains(&format!("&lt;b&gt;late&lt;/b&gt; true {kept}<")));
    hooks("altered", "DROP CONSTRAINT ext_stop").await;
    let activated = act("activate").await;
    assert!(location(&activated).contains("activate=true"));
    let made = log_table(&config).await;
    assert!(made.contains("KEY `by_level` (`level`(5),`id`)"), "{made}");
    assert!(!made.contains("KEY `level`"), "{made}");
    // The server refuses the upgrade's change: its words reach the
    // Plugins screen, and the table is as it was.
    let upgraded = folder.join(hyscribe_ext::installed::UPGRADED);
    std::fs::write(&upgraded, "0.0.1\n").unwrap();
    let served = page_of(live(&site, "/", "").await).await;
    let refused = "there can be only one auto column";
    assert!(!served.contains(refused));
    let row = page_of(live(&site, "/hs-admin/plugins", &cookies).await).await;
    assert!(row.contains("Its upgrade to version 0.1.0 failed once, "));
    assert!(row.contains(refused), "{row}");
    assert_eq!(log_table(&config).await, made);
    // A person's action, without their nonce and with it.
    let (_, denied) = post(&site, &cookies, ("ext_staff", "op=alter & nonce=no")).await;
    assert_eq!(
        denied.matches("a nonce and a capability").count(),
        2,
        "{denied}"
    );
    assert_eq!(log_table(&config).await, made);
    let nonce = session_nonce(&site, &cookies, "ext_staff").await;
    let form = format!("op=alter & nonce={nonce}");
    let (_, done) = post(&site, &cookies, ("ext_staff", &form)).await;
    assert_eq!(done, r#"{"answer":"Ok(()) Ok(())"}"#);
    let left = rows_of(&config, "SHOW TABLES LIKE 'wp_ext_log'").await;
    assert!(left.is_empty(), "{left:?}");
}
