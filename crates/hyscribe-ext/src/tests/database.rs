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
        sdk: "0.10",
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
         Err(SdkError::Denied(\"[database] alter is not in the manifest, or not approved\")) Ok(())"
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
    let delta = format!("delta {{\"ext_log\", \"ext_lookup\"}} {LOG_TABLE}");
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
    let delta = format!("delta {{\"ext_log\", \"ext_lookup\"}} {LOG_TABLE}");
    let emptied = "truncate ext_log".to_string();
    assert_eq!(site.logged(), [delta, emptied, "drop ext_log".into()]);
    site.set_option("ext_hooks", "refuse");
    assert_eq!(
        request.upgrade(0, ""),
        Err(Fault::Guest("refused <b>here</b>".into()))
    );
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

/// What the test extension's `$wpdb` kept of `query`, prepared with `args`
/// when there are any.
fn sql(request: &Request, query: &str, args: &[Value]) -> String {
    let answered = request.filter("ext_sql", text(query), args);
    String::from_utf8_lossy(&answered.to_php_string()).into_owned()
}

/// The statements the site ran, each its text, values and bounds.
fn statements(site: &TestSite) -> Vec<String> {
    let logged = site.logged().into_iter();
    logged
        .filter(|line| line.starts_with("statement "))
        .collect()
}

/// A statement reaches the site checked and rebuilt, its values bound, with
/// what is left of the call's time and the default caps; its rows come back
/// as `$wpdb` keeps them.
#[test]
fn a_statement_reaches_the_site_checked_and_rebuilt() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let query = "SELECT ID, post_title FROM wp_posts WHERE post_status = %s";
    let printed = "SELECT `ID`, `post_title` FROM `wp_posts` \
                   WHERE ((`post_status` = ?) AND (NOT (`wp_posts`.`post_type` <=> ?)))";
    assert_eq!(
        sql(&request, query, &[text("publish")]),
        format!(
            "() rows=[[Some(\"1\"), Some(\"Hello\")], [Some(\"2\"), None]] error=\"\" \
             query={printed:?} id=0 affected=0 num=2"
        )
    );
    let ran = statements(&site);
    let [line] = ran.as_slice() else {
        panic!("{ran:?}");
    };
    let bound = "[\"publish\", \"user_request\"]";
    let bounds = line.strip_prefix(&format!("statement {printed} {bound} "));
    let bounds: Vec<u64> = bounds
        .unwrap_or_default()
        .split(' ')
        .filter_map(|n| n.parse().ok())
        .collect();
    let [time, rows, bytes] = bounds.as_slice() else {
        panic!("{line}");
    };
    // What is left of the 50 ms call, which has hardly run yet.
    assert!((30..=50).contains(time), "{line}");
    assert_eq!((*rows, *bytes), (10_000, 8 << 20));
    assert_eq!(request.reports(), []);
    Ok(())
}

/// A write answers its rows and the row it made; the caps follow `[limits]`.
#[test]
fn writes_and_the_caps_the_manifest_asks_for() -> Result<(), Fault> {
    let limits = Limits::asked(&[("db_rows", 20_000), ("db_mib", 16)]).map_err(Fault::Refused)?;
    let loaded = load(&["ext"], limits)?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let insert = "INSERT INTO wp_ext_log (message) VALUES (%s)";
    assert_eq!(
        sql(&request, insert, &[text("hi")]),
        "() rows=[[Some(\"1\"), Some(\"Hello\")], [Some(\"2\"), None]] error=\"\" \
         query=\"INSERT INTO `wp_ext_log` (`message`) VALUES (?)\" id=5 affected=1 num=0"
    );
    let ran = statements(&site);
    assert!(ran[0].ends_with(" 20000 16777216"), "{ran:?}");
    Ok(())
}

/// The checker's refusals reach `$wpdb->last_error`, and nothing runs.
#[test]
fn refusals_are_the_extension_s_last_error() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let refused = |query: &str, args: &[Value]| {
        let answered = sql(&request, query, args);
        let error = answered.split(" error=").nth(1).unwrap_or_default();
        error
            .split(" query=")
            .next()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(
        refused("SELECT user_pass FROM wp_users", &[]),
        "\"user_pass of users is not served\""
    );
    assert_eq!(
        refused("SELECT 1 FROM wp_termmeta", &[]),
        "\"wp_termmeta is not a table [database] grants\""
    );
    assert_eq!(
        refused("SELECT post_password FROM wp_posts", &[]),
        "\"post_password needs [database] personal\""
    );
    assert_eq!(
        refused("SELECT SLEEP(1) FROM wp_ext_log", &[]),
        "\"not allowed: the function SLEEP\""
    );
    assert_eq!(
        refused("DELETE FROM wp_posts", &[]),
        "\"wp_posts is not a table [database] grants\""
    );
    let Err(hyscribe_sqlcheck::Refused::Invalid(why)) =
        hyscribe_sqlcheck::prepare("SELECT %s, %s", &[text("a")])
    else {
        panic!("prepare took a missing argument");
    };
    assert_eq!(refused("SELECT %s, %s", &[text("a")]), format!("{why:?}"));
    let Err(hyscribe_sqlcheck::Refused::Invalid(why)) =
        hyscribe_sqlcheck::Prepared::raw("\u{e000}")
    else {
        panic!("a marker was taken");
    };
    assert_eq!(refused("\u{e000}", &[]), format!("{why:?}"));
    assert_eq!(statements(&site), Vec::<String>::new());
    // With `[database] personal`, the passwords of posts are read.
    let mut personal = grants();
    personal.database.personal = true;
    let loaded = loaded_with(personal, |_| {})?;
    let request = loaded.request(&site);
    assert_eq!(
        sql(&request, "SELECT post_password FROM wp_posts", &[]),
        "() rows=[[Some(\"1\"), Some(\"Hello\")], [Some(\"2\"), None]] error=\"\" \
         query=\"SELECT `post_password` FROM `wp_posts` WHERE (NOT (`wp_posts`.`post_type` <=> ?))\" \
         id=0 affected=0 num=2"
    );
    Ok(())
}

/// The row scoped tables read as the options, meta and users grants and
/// the reader allow (ADR 0025): the site is asked who reads once a request,
/// of an extension granted users' rows, and a site that cannot say fails
/// the call.
#[test]
fn row_scopes_follow_the_grants_and_the_reader() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let read = sql(&request, "SELECT meta_value FROM wp_usermeta", &[]);
    assert!(read.contains("error=\"\""), "{read}");
    let options = sql(&request, "SELECT option_value FROM wp_options", &[]);
    assert!(options.contains("error=\"\""), "{options}");
    let ran = statements(&site);
    assert!(
        ran[0].contains(
            "AND ((`user_id` = 1) OR (`user_id` IN (SELECT `post_author` FROM `wp_posts`"
        ),
        "{ran:?}"
    );
    // `[meta] keys` and `read`, `_ext_*` a prefix.
    assert!(
        ran[0].contains(
            "[\"_ext\", \"_thumbnail_id\", \"ext_count\", \"ext_labels\", \"ext_priority\", \"ext_unshown\", \"5F657874\""
        ),
        "{ran:?}"
    );
    assert!(ran[0].contains("\"\\\\_ext\\\\_%\""), "{ran:?}");
    // The options every extension reads, and those the manifest names.
    assert!(ran[1].contains("\"blogname\""), "{ran:?}");
    assert!(ran[1].contains("\"ext_locale\""), "{ran:?}");
    // Asked once a request, and not of an extension that reads no user.
    site.set_option("ext_sql", "users");
    assert!(sql(&request, "SELECT ID FROM wp_users", &[]).contains("error=\"\""));
    let request = loaded.request(&site);
    let failed = sql(&request, "SELECT ID FROM wp_posts", &[]);
    assert!(
        failed.contains("error=\"the database went away\""),
        "{failed}"
    );
    let mut no_users = grants();
    no_users.database.read = ["posts".to_string()].into();
    let loaded = loaded_with(no_users, |_| {})?;
    let request = loaded.request(&site);
    assert!(sql(&request, "SELECT ID FROM wp_posts", &[]).contains("error=\"\""));
    assert_eq!(statements(&site).len(), 4);
    Ok(())
}

/// The server's error and an answer past the caps are the extension's to
/// read; a site that cannot run it fails the call; nothing counts a fault.
#[test]
fn errors_answer_false_with_the_reason() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let query = "SELECT ID FROM wp_posts";
    let printed =
        "query=\"SELECT `ID` FROM `wp_posts` WHERE (NOT (`wp_posts`.`post_type` <=> ?))\"";
    site.set_option("ext_sql", "server");
    assert_eq!(
        sql(&request, query, &[]),
        format!("() rows=[] error=\"Duplicate entry '1'\" {printed} id=0 affected=0 num=0")
    );
    site.set_option("ext_sql", "large");
    assert_eq!(
        sql(&request, query, &[]),
        format!(
            "() rows=[] error=\"the result was too large: more than 10000 rows or 8388608 bytes\" \
             {printed} id=0 affected=0 num=0"
        )
    );
    site.set_option("ext_sql", "fail");
    assert_eq!(
        sql(&request, query, &[]),
        "() rows=[] error=\"the database went away\" query=\"\" id=0 affected=0 num=0"
    );
    // The prefix is asked once a store: a request of its own.
    site.set_option("ext_sql", "prefix");
    let request = loaded.request(&site);
    assert_eq!(
        sql(&request, query, &[]),
        "() rows=[] error=\"the database went away\" query=\"\" id=0 affected=0 num=0"
    );
    assert_eq!(request.reports(), []);
    Ok(())
}

/// A statement cut at its limit ends the call as a timeout; the database's
/// time counts as the call's, so one that takes the call past its budget
/// ends it too, with the epoch ticker stopped as if it lagged.
#[test]
fn database_time_counts_in_the_budget() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    loaded.host.stop.store(true, Ordering::Relaxed);
    let query = "SELECT ID FROM wp_posts";
    for asked in ["cut", "slow"] {
        let site = TestSite::new();
        site.set_option("ext_sql", asked);
        let request = loaded.request(&site);
        assert_eq!(sql(&request, query, &[]), query, "{asked}");
        let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
        assert_eq!(faults, [Fault::Timeout], "{asked}");
    }
    // What the host waited for beside the statement is not the call's.
    let site = TestSite::new();
    site.set_option("ext_sql", "far");
    let request = loaded.request(&site);
    assert_ne!(sql(&request, query, &[]), query);
    assert!(request.reports().is_empty());
    Ok(())
}

/// The helpers and `get_*` calls each run one statement, as PHP builds it;
/// the prefix is asked once.
#[test]
fn helpers_build_php_s_statements() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let answered = sql(&request, "helpers", &[]);
    let lines: Vec<&str> = answered.lines().collect();
    assert_eq!(
        lines,
        [
            "Some(1) rows=[] error=\"\" query=\"INSERT INTO `wp_ext_log` (`level`, `message`) VALUES (?, ?)\" id=5 affected=1 num=0",
            "Some(1) rows=[] error=\"\" query=\"REPLACE INTO `wp_ext_log` (`id`, `message`) VALUES (1, 0)\" id=5 affected=1 num=0",
            "Some(1) rows=[] error=\"\" query=\"UPDATE `wp_ext_log` SET `level` = ? WHERE (`id` = 1)\" id=5 affected=1 num=0",
            "Some(Ok(\"1\")) rows=[] error=\"\" query=\"SELECT `message` FROM `wp_ext_log` WHERE (`message` LIKE ?)\" id=5 affected=0 num=2",
            "2 rows=[[Some(\"Hello\"), None]] error=\"\" query=\"SELECT `id`, `level` FROM `wp_ext_log`\" id=5 affected=0 num=2",
            "() rows=[[Some(\"1\"), Some(\"Hello\")]] error=\"\" query=\"SELECT `message` FROM `wp_ext_log` WHERE (`message` LIKE ?)\" id=5 affected=0 num=2",
            "Some(1) rows=[] error=\"\" query=\"DELETE FROM `wp_ext_log` WHERE (`id` = ?)\" id=5 affected=1 num=0",
            "Some(2) rows=[] error=\"\" query=\"SELECT COUNT(*) FROM `wp_ext_log`\" id=5 affected=0 num=2",
        ]
    );
    let ran = statements(&site);
    assert!(ran[3].contains("[\"%w%\"]"), "{ran:?}");
    Ok(())
}

/// After a statement in an action, `dbDelta()` would wait on the locks it
/// holds: it is refused.
#[test]
fn db_delta_runs_before_any_statement() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "late");
    let request = loaded.request(&site);
    assert_eq!(
        request.activate(0),
        Err(Fault::Guest(
            "dbDelta runs before the extension's first statement".into()
        ))
    );
    Ok(())
}

/// The helpers read the columns of a table the grant names, as
/// `process_fields()` does, and answer `false` with the server's error for
/// one that is not there; a table the grant does not name is refused.
#[test]
fn helpers_read_the_columns_of_granted_tables() -> Result<(), Fault> {
    let site = TestSite::new();
    let fields = |request: &Request| {
        let args = ["v5", "abc", "-", "-", "-", "-"].map(text);
        let answered = request.filter("ext_fields", text("insert"), &args);
        String::from_utf8_lossy(&answered.to_php_string()).into_owned()
    };
    let loaded = load(&["ext"], Limits::default())?;
    assert_eq!(
        fields(&loaded.request(&site)),
        "false\tTable 'wordpress.wp_ext_fields' doesn't exist"
    );
    let mut ungranted = grants();
    ungranted.database.write.clear();
    let loaded = loaded_with(ungranted, |_| {})?;
    assert_eq!(
        fields(&loaded.request(&site)),
        "false\twp_ext_fields is not a table [database] grants"
    );
    assert_eq!(statements(&site), Vec::<String>::new());
    Ok(())
}

/// A table `[database]` grants answers whether it is there, whether it has
/// a column (whatever its case) and its indexes; a table that is not there
/// has no column and its indexes fail with the server's message; a table the
/// grant does not name is refused by each call.
#[test]
fn tables_answer_their_shape_when_granted() -> Result<(), Fault> {
    let site = TestSite::new();
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&site);
    let shape = |table: &str, column: &str| {
        let args = [text(table), text(column)];
        let answered = request.filter("ext_db", text("shape"), &args);
        String::from_utf8_lossy(&answered.to_php_string()).into_owned()
    };
    assert_eq!(
        shape("ext_log", "LEVEL"),
        "1\t1\tPRIMARY(id)U;level(level,created)N"
    );
    assert_eq!(
        shape("ext_log", "nope"),
        "1\t0\tPRIMARY(id)U;level(level,created)N"
    );
    assert_eq!(
        shape("ext_fields", "v5"),
        "0\t0\terror:Table 'wordpress.wp_ext_fields' doesn't exist"
    );
    let refused = "error:wp_terms is not a table [database] grants";
    assert_eq!(
        shape("terms", "term_id"),
        format!("{refused}\t{refused}\t{refused}")
    );
    // The site failing to answer, or to list columns of a table it has.
    let dropped = "error:the connection dropped";
    let missing = "error:Table 'wordpress.wp_posts' doesn't exist";
    assert_eq!(
        shape("posts", "ID"),
        format!("{dropped}\t{dropped}\t{missing}")
    );
    let absent = "error:Table 'wordpress.wp_postmeta' doesn't exist";
    assert_eq!(
        shape("postmeta", "meta_id"),
        format!("1\t{absent}\t{absent}")
    );
    assert_eq!(statements(&site), Vec::<String>::new());
    Ok(())
}

/// An activation asks a granted table's shape too, and a table the site
/// does not have is answered as the server does.
#[test]
fn activation_asks_the_shape_of_a_table() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "shape");
    let request = loaded.request(&site);
    assert_eq!(request.activate(0), Ok(()));
    assert_eq!(
        site.option("ext_locale"),
        Some(text(
            "0\t0\terror:Table 'wordpress.wp_ext_fields' doesn't exist"
        ))
    );
    Ok(())
}

/// What a count write outside its taxonomy's callback is refused with.
const OUTSIDE: &str =
    "counts are written by the taxonomy's own update_count_callback, of the terms it was given";

/// What the `ext_db` filter's shop round answers.
fn shop_round(request: &Request) -> String {
    let answered = request.filter("ext_db", text("shop"), &[]);
    String::from_utf8_lossy(&answered.to_php_string()).into_owned()
}

/// Term writes of its own taxonomy, `tax_input` of a new post and what
/// their grants refuse; pages outside the lifecycle fail.
#[test]
fn term_writes_and_pages_outside_the_lifecycle() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let invalid = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let failed = |why: &str| format!("Err(SdkError::Failed({why:?}))");
    let gone = failed("the database went away");
    let expected = [
        r#"Ok(Err(("term_exists", 5)))"#.to_string(),
        gone.clone(),
        invalid("parent is of another type"),
        invalid("name is not served"),
        invalid("slug is of another type"),
        invalid("the arguments are an object"),
        denied("taxonomy category is not in the manifest"),
        invalid("a taxonomy the extension registered"),
        "Ok(Ok((5, 6)))".into(),
        failed("Deleted(true) does not answer the call"),
        failed("the database went away"),
        "Ok(true)".into(),
        "Ok(false)".into(),
        failed("invalid_term"),
        failed("Set([]) does not answer the call"),
        "Ok(Ok([6]))".into(),
        r#"Ok(Err(("invalid_taxonomy", 0)))"#.into(),
        failed("Ids(5, 6) does not answer the call"),
        invalid("a term is an ID or a text"),
        denied("post type post is not in the manifest"),
        invalid("a post of a type the extension registered"),
        gone,
        invalid("a post type the extension registered"),
        denied("taxonomy post_tag is not in the manifest"),
        invalid("not JSON"),
        "Ok(Ok([6]))".into(),
        failed("the database went away"),
        "Ok(7)".into(),
        "Ok(7)".into(),
        invalid("a term of tax_input is an ID or a text"),
        invalid("a term is an ID or a text"),
        invalid("a term is an ID or a text"),
        invalid("tax_input is an object"),
        "Ok(7)".into(),
        invalid("post_author is not served"),
        failed("a page is inserted in activate and upgrade only"),
        denied(OUTSIDE),
        denied(OUTSIDE),
        failed("a page is untrashed in activate and upgrade only"),
    ];
    assert_eq!(shop_round(&request), expected.join(" "));
    let logged = site.logged();
    let own = r#"OwnTaxonomy { name: "ext_cat", hierarchical: true, object_types: ["ext_item"], counter: None, default_term: false }"#;
    let calls = [
        format!(r#"Insert({own}, [116, 97, 107, 101, 110], Array([]))"#),
        format!("Update({own}, 9, Array([]))"),
        format!("SetObject({own}, 70, [Int(5), String([83, 104, 111, 101, 115])], false)"),
        format!("SetObject({own}, 70, [Int(5)], true)"),
        format!("SetObject({own}, 70, [], false)"),
    ];
    for call in calls {
        assert!(logged.contains(&call), "{call} {logged:?}");
    }
    let kept = r#"insert {"post_type":"ext_item","tax_input":{"ext_cat":[5,"Shoes",0,"","0",-1]}} as {"public":true,"show_in_menu":false} ["ext_cat [5,\"Shoes\"]"]"#;
    assert!(logged.contains(&kept.to_string()), "{logged:?}");
    // A user who may not assign its terms inserts the post without them.
    site.set_option("ext_hooks", "visitor");
    shop_round(&request);
    let skipped = r#"insert {"post_type":"ext_item","tax_input":{"ext_cat":"Shoes"}} as {"public":true,"show_in_menu":false} []"#;
    assert!(site.logged().contains(&skipped.to_string()));
    Ok(())
}

/// Comment inserts of a type the manifest names, on a post that is there,
/// with the keys and types served; what else is refused before the site.
#[test]
fn comment_inserts_and_what_their_grants_refuse() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let answered = request.filter("ext_db", text("comments"), &[]);
    let answered = String::from_utf8_lossy(&answered.to_php_string()).into_owned();
    let invalid = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let kind = |kind: &str| {
        denied(&format!(
            "comment type {kind} is not in the manifest's [comments] types"
        ))
    };
    let gone = r#"Err(SdkError::Failed("the database went away"))"#.to_string();
    let expected = [
        "Ok(9)".to_string(),
        r#"Ok(Err("comment_duplicate"))"#.into(),
        gone.clone(),
        "Ok(Ok(9))".into(),
        invalid("the comment data is an object"),
        kind("comment"),
        kind("note"),
        kind(""),
        invalid("a post that is there"),
        gone,
        invalid("a post that is there"),
        invalid("comment_ID is not served"),
        invalid("comment_content is of another type"),
        invalid("comment_post_ID is of another type"),
        invalid("comment_post_ID is of another type"),
        "Ok(9)".into(),
        "Ok(9)".into(),
        invalid("comment_approved is of another type"),
        invalid("comment_approved is of another type"),
        invalid("comment_approved is not served"),
        invalid("comment_date is of another type"),
        "Ok(9)".into(),
        invalid("comment_author is of another type"),
        invalid("comment_parent is of another type"),
        invalid("comment_post_ID is of another type"),
        invalid("comment_date is of another type"),
    ];
    assert_eq!(answered, expected.join(" "));
    let logged = site.logged();
    let calls = [
        r#"insert {"comment_post_ID":7,"comment_type":"review","comment_content":"Good","comment_author":"A"}"#,
        r#"new {"comment_post_ID":7,"comment_type":"review","comment_content":"dup"}"#,
        r#"new {"comment_post_ID":7,"comment_type":"review","comment_content":"Fine","comment_parent":0,"user_id":1}"#,
        r#"insert {"comment_post_ID":7,"comment_type":"review","comment_approved":"spam"}"#,
        r#"insert {"comment_post_ID":7,"comment_type":"review","comment_approved":0}"#,
        r#"insert {"comment_post_ID":7,"comment_type":"review","comment_date":"2026-12-01 10:00:00","comment_karma":-3}"#,
    ];
    for call in calls {
        assert!(logged.contains(&call.to_string()), "{call} {logged:?}");
    }
    assert_eq!(logged.len(), 7);
    Ok(())
}

/// `comments.set-status` asks the site for a status the host knows, only
/// under `[comments] status`, and what the site refuses reaches the
/// extension as it is.
#[test]
fn a_comment_status_follows_the_grant_and_the_site() -> Result<(), Fault> {
    let asked = |grants: Grants| -> Result<(String, Vec<String>), Fault> {
        let host = Host::new()?;
        let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
        let extension = host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: guest::component(),
            grants,
            limits: Limits::default(),
            folder: folder.path(),
        })?;
        let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
        let site = TestSite::new();
        let request = Request::new(&host, &extensions, site.clone());
        let answered = request.filter("ext_db", text("comment_status"), &[]);
        let answered = String::from_utf8_lossy(&answered.to_php_string()).into_owned();
        Ok((answered, site.logged()))
    };
    let (answered, logged) = asked(grants())?;
    let denied = r#"Err(SdkError::Denied("the user may not moderate that comment"))"#;
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let invalid = r#"Err(SdkError::Invalid("the status is hold, approve, spam or trash"))"#;
    let expected = ["Ok(true)", "Ok(true)", denied, failed, invalid];
    assert_eq!(answered, expected.join(" "));
    assert_eq!(
        logged,
        [
            "status 3 spam",
            "status 3 hold",
            "status 4 approve",
            "status 5 trash"
        ]
    );
    let (answered, logged) = asked(Grants {
        comment_status: false,
        ..grants()
    })?;
    let refusal = r#"Err(SdkError::Denied("changing a comment's status is not in the manifest's [comments] status"))"#;
    assert_eq!(answered, [refusal; 5].join(" "));
    assert!(logged.is_empty());
    Ok(())
}

/// `comments.delete` hands the site the manifest's own types, under
/// `[comments] delete` and, in a request, `[capabilities] post_writes`.
#[test]
fn a_comment_is_deleted_under_its_grant() -> Result<(), Fault> {
    let types = ["ext_note", "review", "comment", "pingback", "trackback"];
    let own = Grants {
        comment_types: types.map(String::from).into(),
        ..grants()
    };
    let asked = |grants: Grants, serving: Option<&str>| -> Result<_, Fault> {
        let host = Host::new()?;
        let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
        let extension = host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: guest::component(),
            grants,
            limits: Limits::default(),
            folder: folder.path(),
        })?;
        let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
        let site = TestSite::new();
        if let Some(kind) = serving {
            site.set_option("ext_serving", kind);
        }
        let request = Request::new(&host, &extensions, site.clone());
        let answered = request.filter("ext_db", text("comment_delete"), &[]);
        let answered = String::from_utf8_lossy(&answered.to_php_string()).into_owned();
        Ok((answered, site.logged()))
    };
    let (answered, logged) = asked(own.clone(), None)?;
    let denied = r#"Err(SdkError::Denied("the user may not moderate that comment"))"#;
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    assert_eq!(answered, ["Ok(true)", denied, failed].join(" "));
    assert_eq!(
        logged,
        [
            r#"status 3 delete true {"ext_note", "review"}"#,
            r#"status 4 delete false {"ext_note", "review"}"#,
            r#"status 5 delete true {"ext_note", "review"}"#,
        ]
    );
    let off = Grants {
        comment_delete: false,
        ..own.clone()
    };
    let (answered, logged) = asked(off, None)?;
    let why = "deleting a comment is not in the manifest's [comments] delete";
    let refusal = format!("Err(SdkError::Denied({why:?}))");
    assert_eq!(answered, vec![refusal; 3].join(" "));
    assert!(logged.is_empty());
    let unserved = Grants {
        post_writes: Default::default(),
        ..own
    };
    let (answered, logged) = asked(unserved, Some("rest"))?;
    assert!(
        answered.contains("not written in a rest request"),
        "{answered}"
    );
    assert!(logged.is_empty());
    Ok(())
}

/// `comments.spam` and the three beside it hand the site the manifest's
/// types and those of them it may delete, under `[comments] status` and, in
/// a request, `[capabilities] post_writes`.
#[test]
fn a_comment_is_marked_under_its_grant() -> Result<(), Fault> {
    let asked = |grants: Grants, serving: Option<&str>| -> Result<_, Fault> {
        let host = Host::new()?;
        let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
        let extension = host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: guest::component(),
            grants,
            limits: Limits::default(),
            folder: folder.path(),
        })?;
        let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
        let site = TestSite::new();
        if let Some(kind) = serving {
            site.set_option("ext_serving", kind);
        }
        let request = Request::new(&host, &extensions, site.clone());
        let answered = request.filter("ext_db", text("comment_marks"), &[]);
        let answered = String::from_utf8_lossy(&answered.to_php_string()).into_owned();
        Ok((answered, site.logged()))
    };
    let own = Grants {
        comment_types: ["comment", "review"].map(String::from).into(),
        ..grants()
    };
    let denied = r#"Err(SdkError::Denied("the user may not moderate that comment"))"#;
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let (answered, logged) = asked(own.clone(), None)?;
    assert_eq!(answered, ["Ok(true)", "Ok(true)", denied, failed].join(" "));
    let marks = ["3 Spam", "3 Unspam", "4 Trash", "5 Untrash"];
    let seen = |deletes: &str| {
        marks.map(|mark| format!(r#"status {mark} {{"comment", "review"}} {deletes}"#))
    };
    assert_eq!(logged, seen(r#"{"review"}"#));
    let kept = Grants {
        comment_delete: false,
        ..own.clone()
    };
    assert_eq!(asked(kept, None)?.1, seen("{}"));
    let off = Grants {
        comment_status: false,
        ..own.clone()
    };
    let (answered, logged) = asked(off, None)?;
    let why = "changing a comment's status is not in the manifest's [comments] status";
    let refusal = format!("Err(SdkError::Denied({why:?}))");
    assert_eq!(answered, vec![refusal; 4].join(" "));
    assert!(logged.is_empty());
    let unserved = Grants {
        post_writes: Default::default(),
        ..own
    };
    let (answered, logged) = asked(unserved, Some("rest"))?;
    assert_eq!(answered.matches("not written in a rest request").count(), 4);
    assert!(logged.is_empty());
    Ok(())
}

/// `uploads.put-file`, `delete-file` and `sideload` reach the site only for
/// a type and a folder of the manifest, with the extension's folders.
#[test]
fn public_files_follow_the_grant_and_the_site() -> Result<(), Fault> {
    let asked = |grants: Grants| -> Result<(String, Vec<String>), Fault> {
        let host = Host::new()?;
        let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
        let extension = host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: guest::component(),
            grants,
            limits: Limits::default(),
            folder: folder.path(),
        })?;
        let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
        let site = TestSite::new();
        let request = Request::new(&host, &extensions, site.clone());
        let answered = request.filter("ext_db", text("public_files"), &[]);
        let answered = String::from_utf8_lossy(&answered.to_php_string()).into_owned();
        Ok((answered, site.logged()))
    };
    let (answered, logged) = asked(grants())?;
    let html = "a.html is not a file of a type that is written: css, js, json, txt, csv, map";
    let elsewhere =
        "elsewhere/a.css is not a file of a folder the manifest's [uploads] folders names";
    let sideloaded = r#"Ok(Ok("{\"file\":\"ext_uploads\\/b.txt\",\"url\":\"http:\\/\\/x.test\\/ext_uploads\\/b.txt\",\"type\":\"text\\/plain\"}"))"#;
    let expected = [
        "Ok(true)".to_string(),
        format!("Err(SdkError::Denied({html:?}))"),
        format!("Err(SdkError::Denied({elsewhere:?}))"),
        "Ok(true)".to_string(),
        sideloaded.to_string(),
    ];
    assert_eq!(answered, expected.join(" "));
    assert_eq!(
        logged,
        [
            r#"put ext_uploads/a.css 3 ["ext-logs", "ext_uploads"]"#,
            "delete ext_uploads/a.css",
            "sideload ext_uploads b.txt 1",
        ]
    );
    let (answered, logged) = asked(Grants {
        upload_write: Default::default(),
        upload_sideload: false,
        upload_contents: false,
        ..grants()
    })?;
    assert_eq!(answered.matches("Denied").count(), 5, "{answered}");
    assert!(logged.is_empty());
    Ok(())
}

/// A taxonomy's `update_count_callback` runs the extension's action of that
/// name in an instance of its own, and may count or set the counts of the
/// term taxonomy IDs it was handed and no others.
#[test]
fn a_count_callback_counts_the_terms_it_was_handed() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let own = |counter: &str, name: &str| {
        format!(
            r#"OwnTaxonomy {{ name: "{name}", hierarchical: false, object_types: ["ext_note"], counter: Some("{counter}"), default_term: false }}"#
        )
    };
    assert!(request.term_count("ext_tally", "ext_tally_count", &[5, 6]));
    let counted = format!("Count({}, [5, 6])", own("ext_tally_count", "ext_tally"));
    assert!(site.logged().contains(&counted), "{:?}", site.logged());
    assert!(request.term_count("ext_tally_set", "ext_tally_set", &[5]));
    let set = "SetCount(5, 7)".to_string();
    assert!(site.logged().contains(&set));
    assert_eq!(
        site.option("ext_ran"),
        Some(text("ext_tally:2;ext_tally_set:1;"))
    );
    // A callback the taxonomy does not name, a taxonomy no extension has.
    assert!(!request.term_count("ext_tally", "ext_other", &[5]));
    assert!(!request.term_count("ext_cat", "ext_tally_count", &[5]));
    assert!(!request.term_count("nothing", "ext_tally_count", &[5]));
    // Only the two calls above entered a callback of the extension.
    let entered = |tag: &str| site.logged().iter().filter(|line| *line == tag).count();
    assert_eq!(entered("ext:tallied"), 1);
    assert_eq!(entered("ext:set"), 1);
    Ok(())
}

/// A term handed to the count callback is counted once, however often the
/// callback passes it.
#[test]
fn a_count_callback_counts_a_term_once() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "repeat");
    let request = loaded.request(&site);
    assert!(request.term_count("ext_tally", "ext_tally_count", &[5]));
    let counts: Vec<String> = site
        .logged()
        .into_iter()
        .filter(|call| call.starts_with("Count"))
        .collect();
    assert_eq!(counts.len(), 1, "{counts:?}");
    assert!(counts[0].ends_with(", [5])"), "{counts:?}");
    Ok(())
}

/// A count callback that ends with an error did not count.
#[test]
fn a_count_callback_that_fails_did_not_run() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "page-fails");
    let request = loaded.request(&site);
    assert!(!request.term_count("ext_tally", "ext_tally_count", &[5]));
    let logged = site.logged();
    assert!(
        !logged.iter().any(|call| call.starts_with("Count")),
        "{logged:?}"
    );
    Ok(())
}

/// The callback is handed the registered taxonomy: its name, post types and
/// whether it is hierarchical, with the arguments it was registered with.
#[test]
fn a_count_callback_is_handed_the_registered_taxonomy() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "object");
    let request = loaded.request(&site);
    assert!(request.term_count("ext_tally", "ext_tally_count", &[5]));
    let expected = r#"{"update_count_callback":"ext_tally_count","name":"ext_tally","object_type":["ext_note"],"hierarchical":false}"#;
    assert_eq!(site.option("ext_locale"), Some(text(expected)));
    Ok(())
}

/// The latest registration of a taxonomy owns its counts, as PHP keeps the
/// latest, and a disabled extension owns none.
#[test]
fn the_latest_registration_of_a_taxonomy_counts_it() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext", "ext-b"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    assert!(request.term_count("ext_tally", "ext_tally_count", &[5]));
    let entered = |who: &str| site.logged().contains(&format!("{who}:tallied"));
    assert!(entered("ext-b") && !entered("ext"));
    let later = &loaded.extensions.list[1];
    later
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(request.term_count("ext_tally", "ext_tally_count", &[5]));
    assert!(entered("ext"));
    Ok(())
}

/// A count callback counts neither a term it was not handed, nor another
/// taxonomy's, nor sets the counts its own taxonomy's callback does not.
#[test]
fn a_count_callback_counts_no_other_term() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "stray");
    let request = loaded.request(&site);
    assert!(request.term_count("ext_tally", "ext_tally_count", &[5]));
    let denied = format!("Err(SdkError::Denied({OUTSIDE:?}))");
    let other = r#"Err(SdkError::Denied("taxonomy category is not in the manifest"))"#;
    // Its own taxonomy's term it was handed may be set.
    let expected = format!("[{denied}, {denied}, Ok(()), {other}]");
    assert_eq!(site.option("ext_ran"), None);
    assert!(
        !site.logged().iter().any(|call| call.starts_with("Count")),
        "{:?}",
        site.logged()
    );
    assert_eq!(site.option("ext_locale"), Some(text(&expected)));
    Ok(())
}

/// A `tax_input` taxonomy whose term writes are not ported fails the insert,
/// where an unknown one is left out.
#[test]
fn tax_input_of_an_unported_taxonomy_fails_the_insert() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let answered = loaded
        .request(&site)
        .filter("ext_db", text("unported"), &[]);
    let answered = String::from_utf8_lossy(&answered.to_php_string()).into_owned();
    assert_eq!(
        answered,
        r#"Err(SdkError::Failed("a count callback the extension did not add as an action is not ported"))"#
    );
    Ok(())
}

/// Activation adds its role with the WordPress capabilities the manifest
/// declares, creates pages and writes its terms; upgrade creates its pages
/// again, and uninstall may not.
#[test]
fn activation_opens_a_shop() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "shop");
    let request = loaded.request(&site);
    assert_eq!(request.activate(0), Ok(()));
    assert_eq!(
        site.option("ext_locale"),
        Some(text("0 true true true true"))
    );
    let logged = site.logged();
    let page = r#"insert page {"post_status":"publish","post_type":"page","post_author":1,"post_name":"shop""#;
    assert!(
        logged.iter().any(|call| call.starts_with(page)),
        "{logged:?}"
    );
    let site = TestSite::new();
    site.set_option("ext_hooks", "shop");
    let request = loaded.request(&site);
    assert_eq!(request.upgrade(0, "0.0.1"), Ok(()));
    assert!(site.logged().iter().any(|call| call.starts_with(page)));
    assert_eq!(request.uninstall(0), Ok(()));
    let refused = r#"Err(SdkError::Failed("a page is inserted in activate and upgrade only"))"#;
    assert_eq!(site.option("ext_locale"), Some(text(refused)));
    Ok(())
}

/// Activation takes a page out of the trash, as an installer reuses the
/// page it made; no page of that ID answers false.
#[test]
fn activation_untrashes_a_page() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    for (probe, answer) in [("45", "true"), ("46", "false")] {
        let site = TestSite::new();
        site.set_option("ext_hooks", "untrash");
        site.set_option("ext_probe", probe);
        assert_eq!(loaded.request(&site).activate(0), Ok(()));
        assert_eq!(site.option("ext_locale"), Some(text(answer)));
        let logged = site.logged();
        assert_eq!(
            logged.contains(&"UntrashPage 45".to_string()),
            answer == "true",
            "{logged:?}"
        );
    }
    Ok(())
}

/// Activation takes core's `fresh_site` callback off both publish hooks
/// before it publishes its page, for the request it runs in.
#[test]
fn activation_keeps_the_site_fresh() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "fresh");
    let request = loaded.request(&site);
    let fresh = "_delete_option_fresh_site";
    assert!(!request.core_removed("publish_page", fresh, 0));
    assert_eq!(request.activate(0), Ok(()));
    assert!(request.core_removed("publish_page", fresh, 0));
    assert!(request.core_removed("publish_post", fresh, 0));
    assert!(!request.core_removed("publish_post", fresh, 10));
    let logged = site.logged();
    assert!(
        logged.iter().any(|call| call.starts_with("insert page")),
        "{logged:?}"
    );
    Ok(())
}

/// What a page refuses in the lifecycle: a page neither a draft nor
/// published, an author that is no user's ID, keys and meta not served.
#[test]
fn what_pages_refuse_in_activation() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "page-refusals");
    let request = loaded.request(&site);
    assert_eq!(request.activate(0), Ok(()));
    let invalid = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let failed = |why: &str| format!("Err(SdkError::Failed({why:?}))");
    let refused = [
        invalid("a page is a draft or published"),
        invalid("post_author is a user's ID"),
        invalid("post_author is a user's ID"),
        failed("the database went away"),
        invalid("tax_input is not served"),
        denied("meta key _other is not in the manifest"),
    ];
    let kept = format!("[{}] Ok(7)", refused.join(", "));
    assert_eq!(site.option("ext_locale"), Some(text(&kept)));
    Ok(())
}

/// The log without the statements' texts.
fn steps(site: &TestSite) -> Vec<String> {
    let logged = site.logged().into_iter();
    logged
        .map(|line| match line.starts_with("statement ") {
            true => "statement".into(),
            false => line,
        })
        .collect()
}

/// A transaction is committed when its work answers, and rolled back when it
/// answers an error, traps, runs out of time or returns without ending it.
#[test]
fn a_transaction_ends_with_its_call() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let committed = ["begin ext", "statement", "commit Transaction"];
    let undone = ["begin ext", "statement", "rollback Transaction"];
    let cases = [
        ("keep", "Ok(Begun::Transaction)", committed, None),
        ("error", "Err(SdkError::Invalid(\"undone\"))", undone, None),
        ("left", "Ok(Begun::Transaction)", undone, None),
        ("loop", "transaction", undone, Some(Fault::Timeout)),
        (
            "nested",
            "Err(SdkError::Invalid(\"the extension's transaction is open already\"))",
            undone,
            None,
        ),
        (
            "truncate",
            "Err(SdkError::Invalid(\"a table is not dropped or emptied in a transaction\"))",
            undone,
            None,
        ),
        (
            "statement",
            "Err(SdkError::Invalid(\"a table is not dropped or emptied in a transaction\"))",
            undone,
            None,
        ),
    ];
    for (how, answered, ran, fault) in cases {
        let site = TestSite::new();
        let request = loaded.request(&site);
        assert_eq!(
            sql(&request, "transaction", &[text(how)]),
            answered,
            "{how}"
        );
        assert_eq!(steps(&site), ran, "{how}");
        let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
        // A machine that hardly runs the loop ends it at its wall time ceiling.
        let ended = faults.iter().map(|f| match f {
            Fault::Stalled => &Fault::Timeout,
            other => other,
        });
        assert!(ended.eq(&fault), "{how}: {faults:?}");
    }
    let site = TestSite::new();
    let request = loaded.request(&site);
    assert_eq!(sql(&request, "transaction", &[text("trap")]), "transaction");
    assert_eq!(steps(&site), undone);
    Ok(())
}

/// What ends no open transaction is refused, and the next call of the same
/// instance opens one again.
#[test]
fn a_transaction_is_ended_once() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let none = "Err(SdkError::Invalid(\"no transaction is open\"))";
    assert_eq!(sql(&request, "transaction", &[text("twice")]), none);
    assert_eq!(sql(&request, "transaction", &[text("back")]), none);
    sql(&request, "transaction", &[text("left")]);
    let again = sql(&request, "transaction", &[text("keep")]);
    assert_eq!(again, "Ok(Begun::Transaction)");
    Ok(())
}

/// Past its page's time an extension is stopped at its next host call,
/// whichever it is, and its open transaction is rolled back: nothing it
/// reads is answered by default and nothing it writes is kept. The stop is
/// the page's, so it counts as no fault.
#[test]
fn an_extension_stops_with_its_page() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let cases: [(&'static str, &str, &[&str]); 6] = [
        ("", "transaction", &[]),
        (
            "begin",
            "transaction",
            &["begin ext", "rollback Transaction"],
        ),
        (
            "statement",
            "transaction",
            &["begin ext", "statement", "rollback Transaction"],
        ),
        ("", "ext_mail", &[]),
        ("", "ext_options", &[]),
        ("", "ext_db", &[]),
    ];
    for (over, hook, ran) in cases {
        let site = TestSite::new();
        *held(&site.over_after) = Some(over);
        let request = loaded.request(&site);
        match hook {
            "transaction" => drop(sql(&request, hook, &[text("keep")])),
            _ => assert_eq!(request.filter(hook, text("kept"), &[]), text("kept")),
        }
        assert_eq!(steps(&site), ran, "{over} {hook}");
        assert_eq!(site.option("ext"), None, "{over} {hook}");
        // It is not run again for the page.
        assert_eq!(request.filter("ext_echo", text("kept"), &[]), text("kept"));
        let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
        assert_eq!(faults, [Fault::Stalled], "{over} {hook}");
    }
    assert_eq!(loaded.record(0), Some(Record::default()));
    Ok(())
}

/// The site's answer is the guest's: a savepoint in a transaction open
/// already, a transaction that does not open and one that is not kept.
#[test]
fn a_transaction_answers_as_the_site_does() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let failed = "Err(SdkError::Failed(\"the database went away\"))";
    let cases: [(&str, &str, &[&str]); 3] = [
        (
            "savepoint",
            "Ok(Begun::Savepoint)",
            &["begin ext", "statement", "commit Savepoint"],
        ),
        ("begin", failed, &["begin ext"]),
        (
            "commit",
            failed,
            &["begin ext", "statement", "commit Transaction"],
        ),
    ];
    for (asked, answered, ran) in cases {
        let site = TestSite::new();
        site.set_option("ext_sql", asked);
        let request = loaded.request(&site);
        let ended = sql(&request, "transaction", &[text("keep")]);
        assert_eq!(ended, answered, "{asked}");
        assert_eq!(steps(&site), ran, "{asked}");
    }
    Ok(())
}

/// The time a transaction takes to open is the call's, and one opened past
/// it is rolled back.
#[test]
fn a_transaction_s_time_counts_in_the_budget() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    loaded.host.stop.store(true, Ordering::Relaxed);
    let site = TestSite::new();
    site.set_option("ext_sql", "slow-begin");
    let request = loaded.request(&site);
    sql(&request, "transaction", &[text("keep")]);
    let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
    assert_eq!(faults, [Fault::Timeout]);
    assert_eq!(steps(&site), ["begin ext", "rollback Transaction"]);
    Ok(())
}

/// A transaction needs a table the manifest lets it write.
#[test]
fn a_transaction_needs_a_table_to_write() -> Result<(), Fault> {
    let tables = |own: &str, write: &str| Tables {
        own: guest::names(own),
        write: guest::names(write),
        ..guest::grants().database
    };
    let opened = |database| {
        let loaded = loaded_with(
            Grants {
                database,
                ..guest::grants()
            },
            |_| {},
        )?;
        let site = TestSite::new();
        let answered = sql(&loaded.request(&site), "transaction", &[text("twice")]);
        Ok::<_, Fault>((answered, steps(&site)))
    };
    let (answered, ran) = opened(tables("", ""))?;
    assert_eq!(
        answered,
        "Err(SdkError::Denied(\"[database] own and write are not in the manifest\"))"
    );
    assert_eq!(ran, Vec::<String>::new());
    for tables in [tables("ext_log", ""), tables("", "postmeta")] {
        assert_eq!(opened(tables)?.1, ["begin ext", "commit Transaction"]);
    }
    Ok(())
}

/// A declared index is added in `activate` and `upgrade` and dropped in
/// `uninstall`, before any statement; nothing else is.
#[test]
fn declared_indexes_follow_the_lifecycle() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "index");
    let request = loaded.request(&site);
    assert_eq!(request.activate(0), Ok(()));
    assert_eq!(site.option("ext"), Some(Value::Bool(true)));
    assert_eq!(request.upgrade(0, "0.1.0"), Ok(()));
    assert_eq!(request.deactivate(0), Ok(()));
    assert_eq!(request.uninstall(0), Ok(()));
    let call = "index comments ext_idx_type [\"comment_type\", \"comment_post_ID\"]";
    let calls = [true, true, false].map(|add| format!("{call} {add}"));
    assert_eq!(site.logged(), calls);
    site.set_option("ext_fail", "1");
    assert_eq!(
        request.uninstall(0),
        Err(Fault::Guest("the database went away".into()))
    );
    let refused = [
        (
            "index-other",
            "comments.other is not in the manifest's [database] indexes",
        ),
        (
            "index-late",
            "an index is added or dropped before the extension's first statement",
        ),
        (
            "index-early",
            "an index is added in activate and upgrade, and dropped in uninstall, only",
        ),
    ];
    for (asked, why) in refused {
        let site = TestSite::new();
        site.set_option("ext_hooks", asked);
        let request = loaded.request(&site);
        assert_eq!(
            request.activate(0),
            Err(Fault::Guest(why.into())),
            "{asked}"
        );
        assert!(!site.logged().iter().any(|line| line.starts_with("index")));
    }
    // A write to WordPress's tables holds locks an index build would wait on.
    for written in ["page", "term", "edit", "trash", "option"] {
        let site = TestSite::new();
        site.set_option("ext_hooks", &format!("index-after-{written}"));
        let request = loaded.request(&site);
        let why =
            "an index is added or dropped before the extension's first write to WordPress's tables";
        assert_eq!(
            request.activate(0),
            Err(Fault::Guest(why.into())),
            "{written}"
        );
        assert!(!site.logged().iter().any(|line| line.starts_with("index")));
    }
    // A transaction that did not open holds nothing.
    let site = TestSite::new();
    site.set_option("ext_hooks", "index-unopened");
    site.set_option("ext_sql", "begin");
    let request = loaded.request(&site);
    assert_eq!(request.activate(0), Ok(()));
    assert_eq!(site.logged(), ["begin ext".into(), format!("{call} true")]);
    let site = TestSite::new();
    site.set_option("ext_hooks", "held");
    let request = loaded.request(&site);
    assert_eq!(
        request.uninstall(0),
        Err(Fault::Guest(
            "a table is not dropped or emptied in a transaction".into()
        ))
    );
    assert_eq!(site.logged(), ["begin ext", "rollback Transaction"]);
    Ok(())
}

/// The post statuses an extension registers in `init` are the request's to
/// know, and no others.
#[test]
fn registered_post_statuses_are_known_to_the_request() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    let names: Vec<&str> = extension
        .post_statuses()
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names, ["ext_hold", "ext_closed"]);
    let request = loaded.request(&TestSite::new());
    assert!(request.post_status_registered("ext_hold"));
    assert!(request.post_status_registered("ext_closed"));
    assert!(!request.post_status_registered("publish"));
    // The types' writes read them, and a disabled extension's are left out.
    let own = request.own_types();
    assert!(own.iter().all(|kind| {
        kind.statuses
            .iter()
            .map(|s| &*s.name)
            .eq(["ext_hold", "ext_closed"])
    }));
    extension
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let off = loaded.request(&TestSite::new()).own_types();
    assert!(off.iter().all(|kind| kind.statuses.is_empty()));
    Ok(())
}
