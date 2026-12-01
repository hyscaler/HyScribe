// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `db` interface and the lifecycle exports of SDK 0.7 (ADR 0025), over
//! the test extension.

use super::*;

const LOG_TABLE: &str = "CREATE TABLE wp_ext_log (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n  \
     created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n  \
     level varchar(20) NOT NULL DEFAULT 'info',\n  message longtext NOT NULL,\n  \
     PRIMARY KEY  (id),\n  KEY level (level)\n) DEFAULT CHARACTER SET utf8mb4;";

/// The test extension loaded alone with `grants`, and an extension's own
/// view of what it exports changed by `exports`.
fn loaded_with(grants: Grants, exports: impl FnOnce(&mut Extension)) -> Result<Loaded, Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let mut extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.7",
        slug: "ext",
        wasm: guest::component(),
        grants,
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    exports(&mut extension);
    Ok(Loaded {
        host,
        extensions: Arc::new(Extensions::new(vec![Arc::new(extension)])),
        folders: vec![folder],
    })
}

/// Outside a lifecycle export the prefix, the collation and emptying an
/// own table are served; `dbDelta()` and dropping are not, and a table not
/// its own is not emptied.
#[test]
fn db_calls_outside_a_lifecycle() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    assert_eq!(
        round(&request, "ext_db"),
        "Ok(\"wp_\") Ok(\"DEFAULT CHARACTER SET utf8mb4\") \
         Err(SdkError::Failed(\"dbDelta runs in activate, upgrade and uninstall only\")) \
         Err(SdkError::Failed(\"a table is dropped in uninstall only\")) Ok(())"
    );
    assert_eq!(site.logged(), ["truncate ext_log"]);
    let other = request.filter("ext_db", text("other"), &[]);
    assert!(
        String::from_utf8_lossy(&other.to_php_string())
            .ends_with("Err(SdkError::Denied(\"other is not in the manifest's [database] own\"))")
    );
    assert_eq!(request.reports(), []);
    Ok(())
}

/// Activation makes the own table through the site's `dbDelta()`, with the
/// prefix and collation the site gives; deactivation leaves it.
#[test]
fn activation_makes_the_own_table() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "table");
    let request = loaded.request(&site);
    assert_eq!(request.activate(0), Ok(()));
    assert_eq!(request.deactivate(0), Ok(()));
    let delta = format!("delta {{\"ext_log\"}} {LOG_TABLE}");
    assert_eq!(site.logged(), [delta]);
    site.set_option("ext_fail", "1");
    assert_eq!(
        request.activate(0),
        Err(Fault::Guest("the database went away".into()))
    );
    Ok(())
}

/// `upgrade` is told the version that ran before; `uninstall` drops the own
/// table; either may fail as `activate` does.
#[test]
fn upgrade_and_uninstall() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    assert_eq!(request.upgrade(0, "0.0.9"), Ok(()));
    assert_eq!(site.option("ext"), Some(text("0.0.9")));
    assert_eq!(request.uninstall(0), Ok(()));
    assert_eq!(site.logged(), Vec::<String>::new());
    site.set_option("ext_hooks", "table");
    assert_eq!(request.upgrade(0, ""), Ok(()));
    assert_eq!(request.uninstall(0), Ok(()));
    let delta = format!("delta {{\"ext_log\"}} {LOG_TABLE}");
    let emptied = "truncate ext_log".to_string();
    assert_eq!(site.logged(), [delta, emptied, "drop ext_log".into()]);
    site.set_option("ext_hooks", "refuse");
    assert_eq!(request.upgrade(0, ""), Err(Fault::Guest("refused".into())));
    assert_eq!(request.uninstall(0), Err(Fault::Guest("refused".into())));
    let hooks: Vec<_> = request.reports().into_iter().map(|r| r.hook).collect();
    assert_eq!(hooks, ["upgrade", "uninstall"]);
    assert_eq!(
        request.upgrade(1, ""),
        Err(Fault::Refused("no such extension".into()))
    );
    Ok(())
}

/// A delta the site refuses is the guest's `invalid`, and one without an
/// own table in the manifest is denied.
#[test]
fn deltas_the_site_refuses_and_the_grant_denies() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "invalid");
    let request = loaded.request(&site);
    assert_eq!(
        request.uninstall(0),
        Err(Fault::Guest("no statement".into()))
    );
    let ungranted = Grants {
        database: Tables::default(),
        ..grants()
    };
    let loaded = loaded_with(ungranted, |_| {})?;
    site.set_option("ext_hooks", "table");
    let request = loaded.request(&site);
    assert_eq!(
        request.activate(0),
        Err(Fault::Guest("[database] own is not in the manifest".into()))
    );
    Ok(())
}

/// An extension of an earlier SDK has no `upgrade` or `uninstall`: both
/// run nothing.
#[test]
fn earlier_sdks_upgrade_and_uninstall_nothing() -> Result<(), Fault> {
    let loaded = loaded_with(grants(), |extension| extension.exports.schema = None)?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    assert_eq!(request.upgrade(0, "0.0.9"), Ok(()));
    assert_eq!(request.uninstall(0), Ok(()));
    assert_eq!(site.option("ext"), None);
    Ok(())
}
