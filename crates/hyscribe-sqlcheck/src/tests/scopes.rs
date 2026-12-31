// SPDX-License-Identifier: AGPL-3.0-or-later

//! The row scoped tables: each read in place of its derived table of the
//! granted rows and columns, each write held to its scope.

#![allow(clippy::unwrap_used, clippy::panic)]

use super::common::{not_allowed, run, run_scoped, scopes};
use crate::{Kind, Prepared, Refused, Shown};

fn accepted(sql: &str) -> (String, Vec<String>) {
    let (_, printed, params) = run(sql, false).unwrap_or_else(|e| panic!("{sql}: {e:?}"));
    (printed, params)
}

fn with(users: Shown, logins: bool, sql: &str) -> Result<(String, Vec<String>), Refused> {
    let scopes = crate::Scopes {
        users,
        logins,
        ..scopes()
    };
    let checked = run_scoped(&Prepared::raw(sql)?, false, &scopes)?;
    Ok((checked.1, checked.2))
}

fn names_of(list: &[&str]) -> std::collections::BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

/// The condition on names `exact` and prefixes `prefixes` of `column`.
fn names(column: &str, exact: usize, prefixes: usize) -> String {
    let marks = vec!["?"; exact].join(", ");
    let mut any = Vec::new();
    if exact > 0 {
        any.push(format!(
            "(({column} IN ({marks})) AND (HEX({column}) IN ({marks})))"
        ));
    }
    for _ in 0..prefixes {
        any.push(format!("(({column} LIKE ?) AND (HEX({column}) LIKE ?))"));
    }
    any.into_iter()
        .reduce(|left, right| format!("({left} OR {right})"))
        .unwrap()
}

const OPTION_COLUMNS: &str = "`option_id`, `option_name`, `option_value`, `autoload`";
const AUTHORS: &str = "(`ID` IN (SELECT `post_author` FROM `wp_posts` WHERE \
                       ((`post_status` = ?) AND (`post_type` IN (?, ?, ?)))))";

#[test]
fn options_read_as_the_names_granted() {
    let scope = format!(
        "(SELECT {OPTION_COLUMNS} FROM `wp_options` WHERE {} LIMIT 18446744073709551615) AS `wp_options`",
        names("`option_name`", 2, 0)
    );
    // The secret `auth_key` of the grant is left out.
    let values = ["blogname", "ext", "626C6F676E616D65", "657874"];
    // The extension's own comparison is copied in after the scope.
    let compared = format!(
        "(SELECT {OPTION_COLUMNS} FROM `wp_options` WHERE ({} AND (`option_name` = ?)) LIMIT 18446744073709551615) AS `wp_options`",
        names("`option_name`", 2, 0)
    );
    assert_eq!(
        accepted("SELECT option_value FROM wp_options WHERE option_name = 'ext'"),
        (
            format!("SELECT `option_value` FROM {compared} WHERE (`option_name` = ?)"),
            strings(&[&values[..], &["ext", "ext"]].concat()),
        )
    );
    assert_eq!(
        accepted("SELECT * FROM wp_options"),
        (format!("SELECT * FROM {scope}"), strings(&values))
    );
    // By its alias, in a join, a subquery and a WITH.
    let aliased = scope.replace("AS `wp_options`", "AS `o`");
    assert_eq!(
        accepted("SELECT o.* FROM wp_options o JOIN wp_posts p ON p.post_title = o.option_value").0,
        format!(
            "SELECT `o`.* FROM {aliased} JOIN `wp_posts` AS `p` ON (`p`.`post_title` = `o`.`option_value`) WHERE (NOT (`p`.`post_type` <=> ?))"
        )
    );
    assert_eq!(
        accepted(
            "SELECT ID FROM wp_posts WHERE post_title IN (SELECT option_value FROM wp_options)"
        )
        .0,
        format!(
            "SELECT `ID` FROM `wp_posts` WHERE ((`post_title` IN (SELECT `option_value` FROM {scope})) AND (NOT (`wp_posts`.`post_type` <=> ?)))"
        )
    );
    assert_eq!(
        accepted("WITH c AS (SELECT option_name FROM wp_options) SELECT * FROM c").0,
        format!("WITH `c` AS (SELECT `option_name` FROM {scope}) SELECT * FROM `c`")
    );
}

#[test]
fn option_prefixes_read_and_write_less_the_secrets() {
    let granted = names_of(&["woocommerce_*", "ext"]);
    let prefixed = crate::Scopes {
        options_read: granted.clone(),
        options_write: granted,
        ..scopes()
    };
    let read = run_scoped(
        &Prepared::raw("SELECT option_name FROM wp_options").unwrap(),
        false,
        &prefixed,
    )
    .unwrap();
    // The exact name, then the prefix (its text and its bytes), then the
    // secrets a prefix could reach: the keys and salts, and any user_roles.
    let hexes = crate::SECRET_OPTIONS.map(|name| {
        name.bytes()
            .fold(String::new(), |all, b| format!("{all}{b:02X}"))
    });
    let mut expected = strings(&[
        "ext",
        "657874",
        "woocommerce\\_%",
        "776F6F636F6D6D657263655F%",
    ]);
    expected.extend(hexes);
    expected.push("%757365725F726F6C6573".into());
    expected.push("%5F7061757365645F657874656E73696F6E73".into());
    assert_eq!(read.2, expected);
    assert!(read.1.contains("(HEX(`option_name`) LIKE ?)"), "{}", read.1);
    // Only a prefix brings the secrets' condition.
    let exact = run_scoped(
        &Prepared::raw("SELECT option_name FROM wp_options").unwrap(),
        false,
        &crate::Scopes {
            options_read: names_of(&["ext"]),
            ..scopes()
        },
    )
    .unwrap();
    assert!(!exact.1.contains("HEX(`option_name`) LIKE"), "{}", exact.1);
    // A write by a literal under the prefix, but not of a secret or outside.
    let write = |name: &str| {
        let sql = format!("INSERT INTO wp_options (option_name) VALUES ('{name}')");
        run_scoped(&Prepared::raw(&sql).unwrap(), false, &prefixed).is_ok()
    };
    assert!(write("woocommerce_flat_rate_3_settings"));
    assert!(write("woocommerce_"));
    assert!(!write("woocommerce_wp_user_roles"));
    assert!(!write("woocommerce_abc123_paused_extensions"));
    assert!(!write("woocomme"));
    assert!(!write("blogname"));
    assert!(!write("WOOCOMMERCE_x"));
}

#[test]
fn meta_reads_take_names_and_prefixes() {
    let scope = format!(
        "(SELECT `meta_id`, `post_id`, `meta_key`, `meta_value` FROM `wp_postmeta` WHERE ({} AND (`post_id` = 1)) LIMIT 18446744073709551615) AS `pm`",
        names("`meta_key`", 2, 2)
    );
    assert_eq!(
        accepted("SELECT pm.meta_value FROM wp_postmeta pm WHERE pm.post_id = 1"),
        (
            format!("SELECT `pm`.`meta_value` FROM {scope} WHERE (`pm`.`post_id` = 1)"),
            strings(&[
                "_ext",
                "_seen",
                "5F657874",
                "5F7365656E",
                "\\_ext\\_%",
                "5F6578745F%",
                "wp\\_%",
                "77705F%",
            ]),
        )
    );
    for (table, object) in [("termmeta", "term_id"), ("commentmeta", "comment_id")] {
        let (sql, _) = accepted(&format!("SELECT meta_value FROM wp_{table}"));
        assert!(
            sql.contains(&format!("`meta_id`, `{object}`, `meta_key`, `meta_value`")),
            "{sql}"
        );
    }
    // A user's sessions, application passwords and roles are left out of
    // any prefix, and only users the reader sees read.
    let (sql, values) = with(Shown::Me(7), true, "SELECT meta_value FROM wp_usermeta").unwrap();
    assert!(
        sql.contains("`umeta_id`, `user_id`, `meta_key`, `meta_value`"),
        "{sql}"
    );
    assert!(sql.contains("(NOT (((HEX(`meta_key`) IN (?, ?, ?)) OR (HEX(`meta_key`) LIKE ?)) OR (HEX(`meta_key`) LIKE ?)))"), "{sql}");
    assert!(
        sql.ends_with("AND (`user_id` = 7)) LIMIT 18446744073709551615) AS `wp_usermeta`"),
        "{sql}"
    );
    assert_eq!(
        values[8..],
        strings(&[
            "73657373696F6E5F746F6B656E73",
            "5F6170706C69636174696F6E5F70617373776F726473",
            "5F6E65775F656D61696C",
            "%6361706162696C6974696573",
            "%757365725F6C6576656C",
        ])
    );
}

#[test]
fn users_read_as_public_profiles_of_the_users_shown() {
    let profile =
        "`ID`, `user_login`, `user_nicename`, `user_url`, `user_registered`, `display_name`";
    let all = with(Shown::All, true, "SELECT * FROM wp_users").unwrap();
    assert_eq!(
        all,
        (
            format!(
                "SELECT * FROM (SELECT {profile} FROM `wp_users` WHERE TRUE LIMIT 18446744073709551615) AS `wp_users`"
            ),
            Vec::new()
        )
    );
    let me = with(Shown::Me(5), false, "SELECT COUNT(*) FROM wp_users").unwrap();
    assert_eq!(
        me.0,
        "SELECT COUNT(*) FROM (SELECT `ID`, `user_nicename`, `user_url`, `display_name` \
         FROM `wp_users` WHERE (`ID` = 5) LIMIT 18446744073709551615) AS `wp_users`"
    );
    assert_eq!(
        accepted("SELECT u.display_name FROM wp_users u"),
        (
            format!(
                "SELECT `u`.`display_name` FROM (SELECT {profile} FROM `wp_users` WHERE \
                 ((`ID` = 0) OR {AUTHORS}) LIMIT 18446744073709551615) AS `u`"
            ),
            strings(&["publish", "post", "page", "attachment"]),
        )
    );
    // Secret columns, and the sign in name and registration date without
    // `[users] logins`, are refused wherever they are named.
    for sql in [
        "SELECT user_pass FROM wp_users",
        "SELECT ID FROM wp_users WHERE user_pass LIKE '$P$%'",
        "SELECT ID FROM wp_users ORDER BY USER_EMAIL",
        "SELECT ID FROM wp_users GROUP BY user_activation_key",
        "SELECT MAX(user_status) FROM wp_users",
        "SELECT p.ID FROM wp_posts p JOIN wp_users u ON u.user_email = p.post_title",
        "SELECT ID FROM wp_posts WHERE post_author IN (SELECT ID FROM wp_users WHERE user_pass > '')",
        "SELECT x FROM (SELECT user_email AS x FROM wp_users) d",
    ] {
        assert!(matches!(run(sql, false), Err(Refused::Secret(_))), "{sql}");
    }
    assert_eq!(
        with(Shown::All, false, "SELECT user_login FROM wp_users"),
        Err(Refused::Secret("user_login".into()))
    );
    for sql in [
        "SELECT user_registered FROM wp_users",
        "SELECT ID FROM wp_users ORDER BY user_registered",
        "SELECT ID FROM wp_users WHERE USER_REGISTERED > '2026-01-01'",
    ] {
        assert!(
            matches!(with(Shown::All, false, sql), Err(Refused::Secret(_))),
            "{sql}"
        );
        assert!(with(Shown::All, true, sql).is_ok(), "{sql}");
    }
    // A column of that name in another table, read beside them, is too.
    assert_eq!(
        run(
            "SELECT l.user_email FROM wp_log l JOIN wp_users u ON u.ID = l.a",
            false
        ),
        Err(Refused::Secret("user_email".into()))
    );
    assert!(run("SELECT user_email FROM wp_log", false).is_ok());
}

/// A scoped table is never emptied, even where a policy owns it.
#[test]
fn a_scoped_table_is_never_truncated() {
    let names = |list: &[&str]| list.iter().map(|n| (*n).to_owned()).collect();
    let (own, none) = (names(&["options"]), std::collections::BTreeSet::new());
    let scopes = scopes();
    let policy = crate::Policy {
        prefix: "wp_",
        own: &own,
        read: &none,
        write: &none,
        personal: false,
        scopes: &scopes,
    };
    let truncate = Prepared::raw("TRUNCATE wp_options").unwrap();
    assert_eq!(
        crate::check(policy, &truncate),
        Err(Refused::Table("wp_options".into()))
    );
}

/// A prefix the scope's text cannot hold refuses the statement, whether it
/// breaks the text or the walk; an alias still may not take the prefix.
#[test]
fn a_scope_that_does_not_check_is_refused() {
    let names = |list: &[&str]| list.iter().map(|n| (*n).to_owned()).collect();
    let (read, none) = (names(&["options"]), std::collections::BTreeSet::new());
    let scopes = scopes();
    let at = |prefix: &str, sql: &str| {
        let policy = crate::Policy {
            prefix,
            own: &none,
            read: &read,
            write: &none,
            personal: false,
            scopes: &scopes,
        };
        crate::check(policy, &Prepared::raw(sql).unwrap())
    };
    let broken = at("wp`", "SELECT 1 FROM `wp``options`");
    assert!(
        matches!(&broken, Err(Refused::Invalid(why)) if why.starts_with("a row scope that is not a query")),
        "{broken:?}"
    );
    assert_eq!(
        at("wp x", "SELECT 1 FROM `wp xoptions`"),
        Err(not_allowed(
            "a name other than ASCII letters, digits, _ and $"
        ))
    );
    assert_eq!(
        at("wp_", "SELECT 1 FROM wp_options AS wp_o"),
        Err(not_allowed(
            "an alias or WITH name that begins with the table prefix"
        ))
    );
}

/// A scope without a name reads and writes no row.
#[test]
fn no_name_granted_is_no_row() {
    let scopes = crate::Scopes {
        meta_read: ["_p_*".to_owned()].into(),
        meta_write: Default::default(),
        ..scopes()
    };
    let read = run_scoped(
        &Prepared::raw("SELECT meta_value FROM wp_postmeta").unwrap(),
        false,
        &scopes,
    );
    assert!(
        read.unwrap()
            .1
            .contains(&format!("WHERE {}", names("`meta_key`", 0, 1))),
    );
    let written = run_scoped(
        &Prepared::raw("DELETE FROM wp_postmeta").unwrap(),
        false,
        &scopes,
    );
    assert!(
        written
            .unwrap()
            .1
            .contains("FROM `wp_postmeta` WHERE FALSE LIMIT"),
    );
}

/// Expressions that fail per row are refused where they could fail on a
/// scoped table's rows: a REGEXP pattern made per row anywhere, a JSON
/// function beside a scoped table.
#[test]
fn no_expression_fails_per_row_over_a_scope() {
    let made = not_allowed("a REGEXP pattern other than a literal");
    assert_eq!(
        run("SELECT 1 FROM wp_log WHERE a REGEXP b", false),
        Err(made.clone())
    );
    assert_eq!(
        run("SELECT 1 FROM wp_log WHERE a RLIKE CONCAT('x', a)", false),
        Err(made)
    );
    assert!(run("SELECT 1 FROM wp_log WHERE a REGEXP ('^x')", false).is_ok());
    let json = not_allowed("a JSON function in a statement over a row scoped table");
    for sql in [
        "SELECT JSON_EXTRACT(option_value, '$') FROM wp_options",
        "SELECT 1 FROM wp_log l JOIN wp_postmeta m ON JSON_CONTAINS(l.a, '1')",
    ] {
        assert_eq!(run(sql, false), Err(json.clone()), "{sql}");
    }
    assert!(run("SELECT JSON_UNQUOTE(a) FROM wp_log", false).is_ok());
    // An index hint on a table written is refused as on one read.
    assert_eq!(
        run(
            "UPDATE wp_options USE INDEX (option_name) SET option_value = 'x'",
            false
        ),
        Err(not_allowed("an index hint on a row scoped table"))
    );
}

/// The derived table of the first scope `sql` reads, without its `LIMIT`.
fn first_scope(sql: &str) -> String {
    let (printed, _) = accepted(sql);
    let (_, scope) = printed
        .split_once("(SELECT `")
        .unwrap_or_else(|| panic!("{printed}"));
    let (scope, _) = scope.split_once(" LIMIT ").unwrap();
    format!("(SELECT `{scope}")
}

/// The extension's comparisons of a scoped column with constants are copied
/// into its derived table, each kind of them; the condition stays outside.
#[test]
fn constant_comparisons_are_copied_into_the_scope() {
    let scope = names("`meta_key`", 2, 2);
    let sql = "SELECT 1 FROM wp_postmeta pm WHERE pm.post_id = 1 AND (pm.meta_id IN (1, 2) \
               AND pm.meta_id BETWEEN 1 AND 9) AND pm.meta_value IS NULL AND pm.meta_key IS NOT NULL \
               AND pm.meta_key < 'b' AND pm.meta_value >= \"a\" AND pm.post_id <= 3 AND pm.post_id > 0 \
               AND (pm.post_id) = (1) AND pm.meta_value = NULL";
    let copies = [
        "(`post_id` = 1)",
        "(`meta_id` IN (1, 2))",
        "(`meta_id` BETWEEN 1 AND 9)",
        "(`meta_value` IS NULL)",
        "(`meta_key` IS NOT NULL)",
        "(`meta_key` < ?)",
        "(`meta_value` >= ?)",
        "(`post_id` <= 3)",
        "(`post_id` > 0)",
        "(`post_id` = 1)",
        "(`meta_value` = NULL)",
    ];
    let expected = copies
        .iter()
        .fold(scope, |left, copy| format!("({left} AND {copy})"));
    assert_eq!(
        first_scope(sql),
        format!(
            "(SELECT `meta_id`, `post_id`, `meta_key`, `meta_value` FROM `wp_postmeta` WHERE {expected}"
        )
    );
    let (printed, values) = accepted(sql);
    assert!(
        printed.contains(") AS `pm` WHERE ((((((((((`pm`.`post_id` = 1)"),
        "{printed}"
    );
    // The scope's values, the copies' and the extension's own.
    assert_eq!(values[8..], strings(&["b", "a", "b", "a"]));
    // Unqualified where the table is alone; the table's own name.
    assert!(
        first_scope("SELECT 1 FROM wp_options WHERE option_name = 'ext'")
            .ends_with(" AND (`option_name` = ?))")
    );
    assert!(
        first_scope("SELECT 1 FROM wp_options WHERE wp_options.option_id = 3")
            .ends_with(" AND (`option_id` = 3))")
    );
    // A write's own condition, inside the rows it chooses.
    let (printed, _) = accepted("DELETE FROM wp_postmeta WHERE post_id = 5 AND meta_value = 'x'");
    assert!(
        printed.contains(" AND (`post_id` = 5)) AND (`meta_value` = ?)) LIMIT "),
        "{printed}"
    );
}

/// A name or key by the start of its text, and copied comparisons joined by
/// `OR`: a branch that is no copy leaves the whole condition out.
#[test]
fn prefixes_and_alternatives_are_copied() {
    for (condition, copy) in [
        ("pm.meta_key LIKE '_ext%'", "(`meta_key` LIKE ?)"),
        (
            "pm.post_id = 1 OR pm.post_id = 2",
            "((`post_id` = 1) OR (`post_id` = 2))",
        ),
        (
            "pm.meta_key LIKE 'a_c%' OR (pm.meta_id = 2 OR pm.meta_key = 'b')",
            "((`meta_key` LIKE ?) OR ((`meta_id` = 2) OR (`meta_key` = ?)))",
        ),
    ] {
        let sql = format!("SELECT 1 FROM wp_postmeta pm WHERE {condition}");
        let scope = first_scope(&sql);
        assert!(scope.ends_with(&format!(" AND {copy})")), "{scope}");
    }
    let (_, values) =
        accepted("SELECT 1 FROM wp_postmeta pm WHERE pm.meta_key LIKE 'a_c%' OR pm.meta_key = 'b'");
    assert_eq!(values[8..10], strings(&["a_c%", "b"]));
}

/// A table an outer join pads with `NULL` takes no condition, as `WHERE`
/// filters the padded rows: posts without a meta key stay so.
#[test]
fn an_outer_join_s_padded_table_takes_no_condition() {
    let plain = first_scope("SELECT 1 FROM wp_postmeta pm");
    for sql in [
        "SELECT p.ID FROM wp_posts p LEFT JOIN wp_postmeta pm ON pm.post_id = p.ID AND pm.meta_key = 'k' \
         WHERE pm.post_id IS NULL",
        "SELECT p.ID FROM wp_posts p LEFT OUTER JOIN wp_postmeta pm ON pm.post_id = p.ID WHERE pm.meta_id = 1",
        "SELECT p.ID FROM wp_postmeta pm RIGHT JOIN wp_posts p ON pm.post_id = p.ID WHERE pm.post_id IS NULL",
        "SELECT p.ID FROM wp_postmeta pm JOIN wp_log l ON 1 RIGHT OUTER JOIN wp_posts p ON 1 WHERE pm.post_id = 1",
    ] {
        assert_eq!(first_scope(sql), plain, "{sql}");
    }
    let (printed, _) = accepted(
        "UPDATE wp_posts SET menu_order = 1 WHERE ID IN (SELECT p.ID FROM wp_posts p \
         LEFT JOIN wp_postmeta pm ON pm.post_id = p.ID WHERE pm.post_id IS NULL)",
    );
    assert!(printed.contains(&format!("{plain} LIMIT")), "{printed}");
    // An inner join, or the right side of a RIGHT join, still takes it.
    for sql in [
        "SELECT p.ID FROM wp_posts p JOIN wp_postmeta pm ON pm.post_id = p.ID WHERE pm.post_id = 1",
        "SELECT p.ID FROM wp_posts p RIGHT JOIN wp_postmeta pm ON pm.post_id = p.ID WHERE pm.post_id = 1",
        "SELECT p.ID FROM wp_posts p LEFT JOIN wp_log l ON 1 JOIN wp_postmeta pm ON 1 WHERE pm.post_id = 1",
    ] {
        assert!(first_scope(sql).ends_with(" AND (`post_id` = 1))"), "{sql}");
    }
}

/// Every other shape stays outside the derived table.
#[test]
fn other_conditions_stay_outside_the_scope() {
    let plain = first_scope("SELECT 1 FROM wp_postmeta pm");
    let numbers = crate::prepare(
        "SELECT 1 FROM wp_postmeta pm WHERE pm.meta_value = %d AND pm.meta_key < %F",
        &[crate::Value::Int(5), crate::Value::Int(6)],
    )
    .unwrap();
    let (_, printed, _) = super::common::run_prepared(&numbers, false).unwrap();
    assert!(
        printed.contains(&format!("{} LIMIT", plain.trim_start_matches('('))),
        "{printed}"
    );
    for condition in [
        "pm.post_id = 1 OR pm.post_id <> 2",
        "pm.post_id <> 1 OR pm.post_id = 2",
        "pm.meta_key LIKE 'a%b%'",
        "pm.meta_key LIKE 'a'",
        "pm.meta_key LIKE NULL",
        "pm.meta_key LIKE 5",
        "pm.meta_key NOT LIKE 'a%'",
        "pm.meta_key LIKE 'a%' ESCAPE '|'",
        "pm.post_id LIKE '5%'",
        "pm.nothing LIKE 'a%'",
        "NOT pm.post_id = 1",
        "NOT (pm.post_id = 1 AND pm.meta_id = 2)",
        "pm.post_id <> 1",
        "pm.post_id NOT IN (1)",
        "pm.post_id NOT BETWEEN 1 AND 2",
        "1 = pm.post_id",
        "pm.post_id = -1",
        "pm.post_id = 1 + 1",
        "pm.post_id = ABS(1)",
        "pm.post_id = CAST(1 AS SIGNED)",
        "pm.post_id = (SELECT 1)",
        "pm.post_id IN (1, pm.meta_id)",
        "pm.post_id BETWEEN 1 AND pm.meta_id",
        "pm.meta_id = pm.post_id",
        "LENGTH(pm.meta_value) = 1",
        "pm.meta_value = 1",
        "pm.meta_value IN (1)",
        "pm.meta_value BETWEEN 1 AND 2",
        "pm.meta_value = TRUE",
        "pm.meta_value LIKE 'a%'",
        "pm.meta_value REGEXP 'a'",
        "pm.meta_key = 'a' COLLATE utf8mb4_bin",
        "pm.nothing = 1",
        "pm.nothing IN (1)",
        "pm.nothing BETWEEN 1 AND 2",
        "pm.nothing IS NULL",
        "pm.nothing IS NOT NULL",
        "other.post_id = 1",
        "post_id = 1",
    ] {
        let sql = format!("SELECT 1 FROM wp_postmeta pm JOIN wp_log other ON 1 WHERE {condition}");
        assert_eq!(first_scope(&sql), plain, "{condition}");
    }
    // A column of a table its scope hides refuses the statement anyway.
    assert!(matches!(
        run("SELECT 1 FROM wp_users u WHERE u.user_email IS NULL", false),
        Err(Refused::Secret(_))
    ));
}

#[test]
fn the_secrets_by_name() {
    for key in [
        "session_tokens",
        "_application_passwords",
        "_new_email",
        "wp_capabilities",
        "x_user_level",
    ] {
        assert!(crate::secret_user_meta(key), "{key}");
    }
    for key in ["session_token", "capabilities_x", "_ext"] {
        assert!(!crate::secret_user_meta(key), "{key}");
    }
    for name in [
        "AUTH_KEY",
        "recovery_keys",
        "wp_user_roles",
        "X_USER_ROLES",
        "mailserver_pass",
    ] {
        assert!(crate::secret_option(name), "{name}");
    }
    assert!(!crate::secret_option("blogname"));
}

#[test]
fn a_scope_takes_no_index_hint() {
    assert_eq!(
        run("SELECT 1 FROM wp_options USE INDEX (option_name)", false),
        Err(not_allowed("an index hint on a row scoped table"))
    );
}

/// `IN (SELECT <name>.<id> FROM (<write scope>) AS <name> WHERE <own>)`.
fn chosen(name: &str, id: &str, scope: &str, own: &str) -> String {
    let filter = match own {
        "" => String::new(),
        own => format!(" WHERE {own}"),
    };
    // The table itself is held to the same rows first.
    let rows = scope.split_once(" WHERE ").unwrap().1;
    format!(
        "({rows} AND (`{name}`.`{id}` IN (SELECT `{name}`.`{id}` FROM ({scope} LIMIT 18446744073709551615) AS `{name}`{filter})))"
    )
}

#[test]
fn writes_choose_their_rows_from_the_scope_first() {
    // `AUTH_KEY` in the grant is a secret in any case.
    let options = format!(
        "SELECT {OPTION_COLUMNS} FROM `wp_options` WHERE ({} AND (`option_name` = ?))",
        names("`option_name`", 1, 0)
    );
    assert_eq!(
        run(
            "UPDATE wp_options SET option_value = 'v' WHERE option_name = 'ext' ORDER BY option_id LIMIT 1",
            false
        ),
        Ok((
            Kind::Update,
            format!(
                "UPDATE `wp_options` SET `option_value` = ? WHERE {} ORDER BY `option_id` LIMIT 1",
                chosen("wp_options", "option_id", &options, "(`option_name` = ?)")
            ),
            strings(&["v", "ext", "657874", "ext", "ext", "657874", "ext", "ext"]),
        ))
    );
    let meta = format!(
        "SELECT `meta_id`, `post_id`, `meta_key`, `meta_value` FROM `wp_postmeta` WHERE {}",
        names("`meta_key`", 1, 1)
    );
    assert_eq!(
        run("DELETE FROM wp_postmeta", false),
        Ok((
            Kind::Delete,
            format!(
                "DELETE FROM `wp_postmeta` WHERE {}",
                chosen("wp_postmeta", "meta_id", &meta, "")
            ),
            strings(&["_ext", "5F657874", "\\_ext\\_%", "5F6578745F%"].repeat(2)),
        ))
    );
    // By its alias; a subquery over the same table is a read's scope.
    let (sql, values) = accepted(
        "UPDATE wp_postmeta m SET m.meta_value = 'x' WHERE m.post_id IN (SELECT post_id FROM wp_postmeta)",
    );
    let start = format!(
        "UPDATE `wp_postmeta` AS `m` SET `m`.`meta_value` = ? WHERE ({} AND (`m`.`meta_id` IN \
         (SELECT `m`.`meta_id` FROM (SELECT",
        names("`meta_key`", 1, 1)
    );
    assert!(sql.starts_with(&start), "{sql}");
    let read = format!(
        "AS `m` WHERE (`m`.`post_id` IN (SELECT `post_id` FROM (SELECT `meta_id`, `post_id`, `meta_key`, \
         `meta_value` FROM `wp_postmeta` WHERE {} LIMIT 18446744073709551615) AS `wp_postmeta`)))))",
        names("`meta_key`", 2, 2)
    );
    assert!(sql.ends_with(&read), "{sql}");
    // The write scope's values, then the read scope's.
    assert_eq!(
        values[1..5],
        strings(&["_ext", "5F657874", "\\_ext\\_%", "5F6578745F%"])
    );
    assert_eq!(values[1..5], values[5..9]);
    assert_eq!(values[9..11], strings(&["_ext", "_seen"]));
    // Also when it has the written table's own name.
    let sql = "UPDATE wp_postmeta SET meta_value = 'x' WHERE post_id IN (SELECT post_id FROM wp_postmeta)";
    let (sql, values) = accepted(sql);
    let scoped =
        "IN (SELECT `post_id` FROM (SELECT `meta_id`, `post_id`, `meta_key`, `meta_value` FROM";
    assert!(sql.contains(scoped), "{sql}");
    assert_eq!(values[9..11], strings(&["_ext", "_seen"]));
    // A table that is not scoped is written as it was.
    assert_eq!(
        accepted("DELETE FROM wp_log WHERE a = 1").0,
        "DELETE FROM `wp_log` WHERE (`a` = 1)"
    );
}

#[test]
fn a_write_of_several_tables_touches_no_scoped_one() {
    let several = not_allowed("a multiple-table UPDATE or DELETE of a row scoped table");
    for sql in [
        "UPDATE wp_postmeta m JOIN wp_postmeta r ON r.post_id = m.post_id SET m.meta_value = r.meta_value",
        "UPDATE wp_posts p JOIN wp_options o ON 1 SET p.post_title = o.option_value",
        "UPDATE wp_log l JOIN (SELECT 1 AS a) d ON 1 JOIN wp_options m ON 1 SET m.option_value = 'x'",
        "DELETE m FROM wp_postmeta m JOIN wp_posts p ON p.ID = m.post_id",
        "DELETE m FROM wp_postmeta m",
        "DELETE FROM wp_commentmeta USING wp_commentmeta JOIN wp_comments c",
        "DELETE FROM wp_log USING wp_log JOIN wp_options",
        "DELETE FROM wp_log, wp_termmeta",
    ] {
        assert_eq!(run(sql, false), Err(several.clone()), "{sql}");
    }
    // Several tables none of them scoped, or a scoped one read in a
    // subquery, are written as before.
    assert!(
        run(
            "UPDATE wp_log l JOIN wp_shared s ON 1 SET s.a = (SELECT 1 FROM wp_options LIMIT 1)",
            false
        )
        .is_ok()
    );
}

#[test]
fn writes_never_move_a_row_out_of_its_scope() {
    let moved = not_allowed("a change to a row scoped table's name, key, object or id");
    for sql in [
        "UPDATE wp_options SET option_name = 'auth_key'",
        "UPDATE wp_options SET OPTION_ID = 1",
        "UPDATE wp_postmeta SET meta_key = 'x'",
        "UPDATE wp_postmeta SET post_id = 2",
        "UPDATE wp_postmeta SET meta_id = 2",
        "UPDATE wp_termmeta SET term_id = 2",
    ] {
        assert_eq!(run(sql, false), Err(moved.clone()), "{sql}");
    }
    // The forms a target is named in that are refused as before.
    for (sql, refusal) in [
        ("UPDATE wp_log.x SET a = 1", "a qualified or computed name"),
        ("UPDATE wp_log SET (a, b) = (1, 2)", "a tuple assignment"),
        (
            "UPDATE (SELECT 1 AS a) d SET d.a = 2",
            "a write to a derived table, a WITH name or an unknown alias",
        ),
    ] {
        assert_eq!(run(sql, false), Err(not_allowed(refusal)), "{sql}");
    }
    // Neither `users` nor `usermeta` is written by SQL.
    for (sql, table) in [
        ("UPDATE wp_users SET display_name = 'x'", "wp_users"),
        ("DELETE FROM wp_usermeta", "wp_usermeta"),
        (
            "INSERT INTO wp_usermeta (user_id, meta_key) VALUES (1, '_ext')",
            "wp_usermeta",
        ),
        ("UPDATE wp_users u SET u.user_pass = ''", "wp_users"),
    ] {
        assert_eq!(run(sql, false), Err(Refused::Table(table.into())), "{sql}");
    }
}

/// An option inserted under a prefix is one no other spelling reaches: the
/// collation would find the roles by the second, padded or accented.
#[test]
fn an_inserted_option_has_a_plain_name() {
    let scopes = crate::Scopes {
        options_write: names_of(&["acme_*"]),
        ..scopes()
    };
    let writable = |name: &str| crate::scope::writable(&scopes, "options", name);
    assert!(writable("acme_a b"));
    for name in [
        "acme_user_roles",
        "acme_user_rol\u{e9}s",
        "acme_user_roles ",
        "acme_\u{1}x",
        "acme_a\\b",
        "acme",
    ] {
        assert!(!writable(name), "{name:?}");
    }
}

#[test]
fn inserts_take_rows_of_granted_keys() {
    assert_eq!(
        run("INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, '_ext', 'a'), (2, \"_ext_b\", 'b')", false),
        Ok((
            Kind::Insert,
            "INSERT INTO `wp_postmeta` (`post_id`, `meta_key`, `meta_value`) VALUES (1, ?, ?), (2, ?, ?)".into(),
            strings(&["_ext", "a", "_ext_b", "b"]),
        ))
    );
    assert!(
        run(
            "INSERT IGNORE INTO wp_options SET option_name = 'ext', option_value = '1'",
            false
        )
        .is_ok()
    );
    assert!(
        run(
            "INSERT INTO wp_postmeta (post_id, meta_key) VALUES (1, ('_ext'))",
            false
        )
        .is_ok()
    );
    let ungranted = not_allowed("a row scoped table's row with a key the grants do not cover");
    for sql in [
        "INSERT INTO wp_postmeta (post_id, meta_key) VALUES (1, '_ext'), (1, '_seen')",
        "INSERT INTO wp_postmeta (post_id, meta_key) VALUES (1, CONCAT('_ext', ''))",
        "INSERT INTO wp_postmeta (post_id, meta_key) VALUES (1, 5)",
        "INSERT INTO wp_postmeta (post_id, meta_value) VALUES (1, 'x')",
        "INSERT INTO wp_postmeta VALUES (1, 1, '_ext', 'x')",
        "INSERT INTO wp_options (option_name) VALUES ('auth_key')",
        "INSERT INTO wp_options (option_name) VALUES ('AUTH_KEY')",
        "INSERT INTO wp_options (option_name) VALUES ('blogname')",
        "INSERT INTO wp_options SET option_value = 'x'",
        "INSERT INTO wp_options SET option_name = 'wp_user_roles'",
    ] {
        assert_eq!(run(sql, false), Err(ungranted.clone()), "{sql}");
    }
    let id = not_allowed("a row scoped table's id set by INSERT");
    for sql in [
        "INSERT INTO wp_options (option_id, option_name) VALUES (1, 'ext')",
        "INSERT INTO wp_postmeta SET META_ID = 1, meta_key = '_ext'",
    ] {
        assert_eq!(run(sql, false), Err(id.clone()), "{sql}");
    }
    let replaced = not_allowed("REPLACE or ON DUPLICATE KEY UPDATE into a row scoped table");
    for sql in [
        "REPLACE INTO wp_options (option_name) VALUES ('ext')",
        "INSERT INTO wp_options (option_name) VALUES ('ext') ON DUPLICATE KEY UPDATE option_value = 'x'",
    ] {
        assert_eq!(run(sql, false), Err(replaced.clone()), "{sql}");
    }
    assert_eq!(
        accepted("INSERT INTO wp_postmeta (post_id, meta_key) SELECT ID, '_ext' AS k FROM wp_posts"),
        (
            "INSERT INTO `wp_postmeta` (`post_id`, `meta_key`) SELECT `ID`, ? AS `k` FROM `wp_posts` WHERE (NOT (`wp_posts`.`post_type` <=> ?))".into(),
            strings(&["_ext", "user_request"]),
        )
    );
    for sql in [
        "INSERT INTO wp_postmeta (post_id, meta_key) SELECT ID, '_seen' FROM wp_posts",
        "INSERT INTO wp_postmeta (post_id, meta_key) SELECT ID, post_title FROM wp_posts",
        "INSERT INTO wp_postmeta (post_id, meta_key) SELECT '_ext', post_title FROM wp_posts",
        "INSERT INTO wp_postmeta (post_id, meta_key) SELECT *, '_ext' FROM wp_posts",
        "INSERT INTO wp_postmeta (post_id, meta_key) SELECT p.*, '_ext' FROM wp_posts p",
        "INSERT INTO wp_postmeta (post_id, meta_key) SELECT ID, '_ext', 1 FROM wp_posts",
        "INSERT INTO wp_postmeta (post_id, meta_key) SELECT ID FROM wp_posts",
        "INSERT INTO wp_postmeta (post_id, meta_value) SELECT ID, '_ext' FROM wp_posts",
        "INSERT INTO wp_postmeta SELECT 1, ID, '_ext', 'x' FROM wp_posts",
    ] {
        assert_eq!(run(sql, false), Err(ungranted.clone()), "{sql}");
    }
    assert_eq!(
        run(
            "INSERT INTO wp_postmeta (meta_id, meta_key) SELECT ID, '_ext' FROM wp_posts",
            false
        ),
        Err(id)
    );
    assert_eq!(
        run(
            "INSERT INTO wp_postmeta (post_id, meta_key) SELECT 1, '_ext' UNION SELECT 2, '_seen'",
            false
        ),
        Err(not_allowed("INSERT ... UNION into a row scoped table"))
    );
}

#[test]
fn statements_tell_whether_they_name_a_row_scoped_table() {
    let none = std::collections::BTreeSet::new();
    let read = ["posts", "options"].map(String::from).into();
    let scopes = scopes();
    let policy = crate::Policy {
        prefix: "wp_",
        own: &none,
        read: &read,
        write: &none,
        personal: false,
        scopes: &scopes,
    };
    let scoped = |sql| {
        crate::check(policy, &Prepared::raw(sql).unwrap())
            .unwrap()
            .scoped()
    };
    assert!(!scoped("SELECT ID FROM wp_posts"));
    assert!(scoped("SELECT option_value FROM wp_options"));
    assert!(scoped(
        "SELECT ID FROM wp_posts WHERE ID IN (SELECT option_id FROM wp_options)"
    ));
}

/// A statement says whether it names a core table, row scoped or whole.
#[test]
fn a_statement_tells_core_tables_from_the_extension_s_own() {
    let tables = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
    let (own, read, none) = (
        tables(&["ext_log"]),
        tables(&["posts", "options"]),
        tables(&[]),
    );
    let scopes = scopes();
    let policy = crate::Policy {
        prefix: "wp_",
        own: &own,
        read: &read,
        write: &none,
        personal: false,
        scopes: &scopes,
    };
    for (sql, core) in [
        ("SELECT ID FROM wp_posts", true),
        ("SELECT option_value FROM wp_options", true),
        ("SELECT id FROM wp_ext_log", false),
        (
            "SELECT l.id FROM wp_ext_log l JOIN wp_posts p ON p.ID = l.id",
            true,
        ),
    ] {
        let checked = crate::check(policy, &Prepared::raw(sql).unwrap()).unwrap();
        assert_eq!(checked.core(), core, "{sql}");
    }
}
