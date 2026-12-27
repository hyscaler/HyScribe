// SPDX-License-Identifier: AGPL-3.0-or-later

//! `/wp/v2/entity-actions` and `/wp/v2/entity-fields` answered as PHP 7.2
//! answers them for a visitor and each role, over the default install.

#[test]
fn entities_answer_as_php() {
    let goldens = [(
        super::content::default_install(),
        include_str!("../../tests/golden/entities.tsv"),
        false,
    )];
    let (failures, not_served) = super::mismatches(&goldens, true, &|_| false);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(not_served, 0);
}

/// The script modules the editor script declares, as 7.2 lists them in the
/// import map of an editor's page: the actions the user may run and every
/// field, the attachment's after the other post types'.
#[test]
fn entity_modules_follow_the_user() {
    let oracle = super::Oracle::over(super::content::default_install(), false);
    let fields = [
        "post_type_supports",
        "page",
        "wp_block",
        "wp_template",
        "wp_template_part",
        "attachment",
        "root_site",
    ]
    .map(|module| format!("@wordpress/core-fields/{module}"));
    let modules = |user| crate::entity_script_modules(&oracle, (user, 1_700_000_000));
    let expected = |actions: &[&str]| -> Vec<String> {
        let actions = actions
            .iter()
            .map(|module| format!("@wordpress/core-actions/{module}"));
        actions.chain(fields.iter().cloned()).collect()
    };
    let administrator = expected(&["post_type_supports", "page", "wp_block", "wp_template_part"]);
    assert_eq!(modules(1), administrator);
    // Who may not set the front page or edit template parts lacks both.
    let editor = expected(&["post_type_supports", "wp_block"]);
    for user in [701, 702, 703] {
        assert_eq!(modules(user), editor, "{user}");
    }
}

/// The actions of a site whose theme HyScribe does not have are not ported.
#[test]
fn entity_actions_follow_the_theme() {
    let classic = super::changed(&[
        ("stylesheet", b"twentytwentyone"),
        ("template", b"twentytwentyone"),
    ]);
    let target = "/?rest_route=/wp/v2/entity-actions&kind=postType&name=post";
    assert_eq!(super::get(classic, "administrator", target).status, 501);
}
