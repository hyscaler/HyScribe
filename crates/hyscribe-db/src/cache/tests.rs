// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::fixture_config;

#[test]
fn tables_are_named_as_wordpress_names_them() {
    for table in Table::ALL {
        assert_eq!(Table::named(table.name()), Some(table));
    }
    assert_eq!(Table::named("term_taxonomy"), Some(Table::TermTaxonomy));
    assert_eq!(Table::named("hyscribe_log"), None);
}

#[test]
fn a_set_holds_the_tables_added() {
    let set = Tables::NONE.with(Table::Posts).with(Table::Links);
    assert!(set.contains(Table::Posts) && set.contains(Table::Links));
    assert!(!set.contains(Table::Postmeta));
    assert!(!set.is_empty() && Tables::NONE.is_empty());
    assert_eq!(
        set.tables().collect::<Vec<_>>(),
        [Table::Posts, Table::Links]
    );
    let other = Tables::NONE.with(Table::Options);
    assert_eq!(set.union(other).tables().count(), 3);
    assert_eq!(Tables::ALL.tables().collect::<Vec<_>>(), Table::ALL);
}

#[test]
fn changes_note_each_name_once() {
    let mut changes = Changes::default();
    changes.option("blogname");
    changes.option("blogname");
    changes.meta_key(Table::Postmeta, "_edit_lock");
    changes.meta_key(Table::Postmeta, "_edit_lock");
    changes.meta_key(Table::Usermeta, "_edit_lock");
    changes.unnamed(Table::Posts);
    assert_eq!(
        changes,
        Changes {
            tables: Tables::NONE
                .with(Table::Options)
                .with(Table::Postmeta)
                .with(Table::Usermeta)
                .with(Table::Posts),
            unnamed: Tables::NONE.with(Table::Posts),
            options: vec!["blogname".into()],
            meta_keys: vec![
                (Table::Postmeta, "_edit_lock".into()),
                (Table::Usermeta, "_edit_lock".into())
            ],
            loud: false,
        }
    );
    changes.loud();
    assert_eq!(
        (changes.tables, changes.unnamed),
        (Tables::ALL, Tables::ALL)
    );
    assert!(changes.loud);
    assert_eq!(changes.options, ["blogname"]);
    let everything = Changes::everything();
    assert_eq!(
        (everything.tables, everything.unnamed),
        (Tables::ALL, Tables::ALL)
    );
    assert!(everything.loud && everything.options.is_empty());
}

#[test]
fn a_change_moves_the_generations_of_its_tables_and_is_heard() {
    let site = Site::new();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&heard);
    site.listen(Box::new(move |changes| {
        kept.lock().unwrap().push(changes.clone());
    }));
    let posts = Tables::NONE.with(Table::Posts);
    let options = Tables::NONE.with(Table::Options);
    let both = posts.union(options);
    assert_eq!(site.generation(both), 0);
    let mut changes = Changes::default();
    changes.unnamed(Table::Posts);
    site.changed(&changes);
    site.changed(&changes);
    assert_eq!(
        (
            site.generation(posts),
            site.generation(options),
            site.generation(both)
        ),
        (2, 0, 2)
    );
    site.changed(&Changes::everything());
    assert_eq!(site.generation(both), 4);
    assert_eq!(
        *heard.lock().unwrap(),
        [changes.clone(), changes, Changes::everything()]
    );
    assert!(format!("{site:?}").starts_with("Site { generations: ["));
}

#[test]
fn each_site_has_its_own_state() {
    let config = fixture_config();
    assert!(Arc::ptr_eq(
        &Site::of(&config),
        &Site::of(&fixture_config())
    ));
    let mut other = fixture_config();
    other.prefix = hyscribe_config::Prefix::new("other_").unwrap();
    assert!(!Arc::ptr_eq(&Site::of(&config), &Site::of(&other)));
    let mut other = fixture_config();
    other.name = "wordpress_saves".into();
    assert!(!Arc::ptr_eq(&Site::of(&config), &Site::of(&other)));
}
