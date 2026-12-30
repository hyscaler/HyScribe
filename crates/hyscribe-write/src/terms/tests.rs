// SPDX-License-Identifier: AGPL-3.0-or-later

//! The term functions against the write oracle's goldens
//! (`reference/writes/actions-terms.php`).

use hyscribe_db::{Meta, PostFields, Write};

use super::*;
use crate::tests::{MISSING, check, fails_at_each_step, nothing, rolled_back};

async fn tag(write: &mut Write<'_>, name: &[u8]) -> TermIds {
    let args = TermArgs::default();
    wp_insert_term(write, Taxonomy::PostTag, name, &args)
        .await
        .unwrap()
}

async fn category(write: &mut Write<'_>, name: &[u8], parent: u64) -> TermIds {
    let args = TermArgs {
        parent: Some(parent as i64),
        ..TermArgs::default()
    };
    wp_insert_term(write, Taxonomy::Category, name, &args)
        .await
        .unwrap()
}

async fn insert(
    write: &mut Write<'_>,
    taxonomy: Taxonomy,
    name: &[u8],
    args: TermArgs<'_>,
) -> Result<TermIds, TermError> {
    wp_insert_term(write, taxonomy, name, &args).await
}

async fn update(
    write: &mut Write<'_>,
    taxonomy: Taxonomy,
    id: u64,
    args: TermArgs<'_>,
) -> Result<TermIds, TermError> {
    wp_update_term(write, taxonomy, id, &args).await
}

fn slug(slug: &[u8]) -> TermArgs<'_> {
    TermArgs {
        slug: Some(slug),
        ..TermArgs::default()
    }
}

fn parent(parent: u64) -> TermArgs<'static> {
    TermArgs {
        parent: Some(parent as i64),
        ..TermArgs::default()
    }
}

fn alias(alias_of: &[u8]) -> TermArgs<'_> {
    TermArgs {
        alias_of: Some(alias_of),
        ..TermArgs::default()
    }
}

#[tokio::test]
async fn inserts_a_category() {
    let action = async |write: &mut Write<'_>, ()| {
        let args = TermArgs {
            description: Some(b"What is new."),
            ..TermArgs::default()
        };
        insert(write, Taxonomy::Category, b"News", args)
            .await
            .unwrap();
    };
    check("insert-category", nothing, action).await;
}

#[tokio::test]
async fn inserts_a_tag_on_a_post() {
    let action = async |write: &mut Write<'_>, ()| {
        let term = tag(write, b"Oracle").await;
        let terms = [TermRef::Id(term.term_id)];
        let set = wp_set_post_terms(write, 1, TermList::List(&terms), Taxonomy::PostTag, false);
        assert_eq!(set.await.unwrap(), Some(vec![term.term_taxonomy_id]));
    };
    check("insert-tag-on-post", nothing, action).await;
}

#[tokio::test]
async fn sanitizes_names_and_descriptions() {
    let action = async |write: &mut Write<'_>, ()| {
        let args = TermArgs {
            description: Some(br"<p>Para</p><script>x()</script> O\'Brien"),
            ..TermArgs::default()
        };
        let name = br"A <b>bold</b> & O\'Brien\\s  tag";
        insert(write, Taxonomy::PostTag, name, args).await.unwrap();
        tag(write, b"!!!").await;
    };
    check("insert-term-markup", nothing, action).await;
}

#[tokio::test]
async fn inserts_child_categories() {
    let setup = async |write: &mut Write<'_>| category(write, b"Parent", 0).await.term_id;
    let action = async |write: &mut Write<'_>, parent| {
        category(write, b"Child", parent).await;
        category(write, b"Second child", parent).await;
    };
    check("insert-child-category", setup, action).await;
}

#[tokio::test]
async fn refuses_duplicate_tags() {
    let setup = async |write: &mut Write<'_>| {
        let oracle = tag(write, b"Oracle").await.term_id;
        let tags = Taxonomy::PostTag;
        let thing = insert(write, tags, b"Thing", slug(b"custom")).await;
        let kid = insert(write, tags, b"Kid", parent(1)).await;
        (oracle, thing.unwrap().term_id, kid.unwrap())
    };
    let action = async |write: &mut Write<'_>, (oracle, thing, kid): (u64, u64, TermIds)| {
        let tags = Taxonomy::PostTag;
        let no_args = TermArgs::default;
        let exists = insert(write, tags, b"ORACLE", no_args()).await;
        assert!(matches!(exists, Err(TermError::Exists(id)) if id == oracle));
        let other_slug = insert(write, tags, b"thing", no_args()).await;
        assert!(matches!(other_slug, Err(TermError::Exists(id)) if id == thing));
        let kid_2 = insert(write, tags, b"Kid", parent(1)).await.unwrap();
        assert_ne!(kid_2, kid);
        let empty = insert(write, tags, b" \t ", no_args()).await;
        assert!(matches!(empty, Err(TermError::EmptyName)));
        let invalid = insert(write, tags, b"<b></b>", no_args()).await;
        assert!(matches!(invalid, Err(TermError::InvalidName)));
        let orphan = insert(write, tags, b"Missing parent", parent(MISSING)).await;
        assert!(matches!(orphan, Err(TermError::MissingParent)));
        let other = slug(b"oracle-other");
        insert(write, tags, b"Oracle", other).await.unwrap();
        insert(write, tags, b"Another", slug(b"oracle"))
            .await
            .unwrap();
        insert(write, tags, b"Yet another", slug(b"oracle"))
            .await
            .unwrap();
    };
    check("insert-duplicate-tag", setup, action).await;
}

#[tokio::test]
async fn refuses_duplicate_categories_and_suffixes_slugs() {
    let setup = async |write: &mut Write<'_>| {
        let parent = category(write, b"Parent", 0).await.term_id;
        let child = category(write, b"Child", parent).await.term_id;
        let other = category(write, b"Other", 0).await.term_id;
        let stray = tag(write, b"Stray").await.term_id;
        (parent, child, other, stray)
    };
    let action = async |write: &mut Write<'_>, (parent, child, other, stray)| {
        let cats = Taxonomy::Category;
        let under = |slug: &'static [u8], parent: u64| TermArgs {
            slug: Some(slug),
            parent: Some(parent as i64),
            ..TermArgs::default()
        };
        let by_slug = insert(write, cats, b"child", self::parent(parent)).await;
        assert!(matches!(by_slug, Err(TermError::Exists(id)) if id == child));
        let by_name = insert(write, cats, b"Child", self::parent(parent)).await;
        assert!(matches!(by_name, Err(TermError::Exists(id)) if id == child));
        let given = insert(write, cats, b"Child", under(b"child", parent)).await;
        assert!(matches!(given, Err(TermError::Exists(id)) if id == child));
        let kid = insert(write, cats, b"Kid", under(b"kid", parent)).await;
        kid.unwrap();
        let other_slug = insert(write, cats, b"Child", under(b"other", parent)).await;
        other_slug.unwrap();
        category(write, b"Child", 0).await;
        category(write, b"Child", other).await;
        let young = insert(write, cats, b"Young", under(b"child", other)).await;
        young.unwrap();
        let tot = insert(write, cats, b"Tot", slug(b"kid-child")).await;
        tot.unwrap();
        let grandchild = insert(write, cats, b"Grandchild", under(b"kid", child)).await;
        grandchild.unwrap();
        let stray = insert(write, cats, b"Stray", under(b"kid", stray)).await;
        stray.unwrap();
        let baby = insert(write, cats, b"Baby", under(b"child", child)).await;
        baby.unwrap();
        let tyke = insert(write, cats, b"Tyke", under(b"small", parent)).await;
        tyke.unwrap();
        category(write, b"tyke", parent).await;
    };
    check("insert-duplicate-category", setup, action).await;
}

#[tokio::test]
async fn groups_aliases() {
    let setup = async |write: &mut Write<'_>| {
        tag(write, b"Oracle").await;
    };
    let action = async |write: &mut Write<'_>, ()| {
        let tags = Taxonomy::PostTag;
        insert(write, tags, b"Synonym", alias(b"oracle"))
            .await
            .unwrap();
        insert(write, tags, b"Third", alias(b"oracle"))
            .await
            .unwrap();
        insert(write, tags, b"Lonely", alias(b"missing"))
            .await
            .unwrap();
    };
    check("insert-alias-tag", setup, action).await;
}

#[tokio::test]
async fn returns_an_older_term_with_the_slug() {
    let setup = async |write: &mut Write<'_>| tag(write, b"0").await;
    let action = async |write: &mut Write<'_>, zero| {
        let term = tag(write, b"0!").await;
        assert_eq!(term, zero);
        let terms = [TermRef::Id(term.term_id)];
        let list = TermList::List(&terms);
        wp_set_post_terms(write, 1, list, Taxonomy::PostTag, false)
            .await
            .unwrap();
    };
    check("insert-zero-slug-tag", setup, action).await;
}

#[tokio::test]
async fn updates_a_term() {
    let setup = async |write: &mut Write<'_>| category(write, b"News", 0).await.term_id;
    let action = async |write: &mut Write<'_>, id| {
        let cats = Taxonomy::Category;
        let name = |name: &'static [u8]| TermArgs {
            name: Some(name),
            ..TermArgs::default()
        };
        let missing = update(write, cats, MISSING, name(b"Nothing")).await;
        assert!(matches!(missing, Err(TermError::InvalidTerm)));
        let blank = update(write, cats, id, name(b" ")).await;
        assert!(matches!(blank, Err(TermError::EmptyName)));
        let orphan = update(write, cats, id, parent(MISSING)).await;
        assert!(matches!(orphan, Err(TermError::MissingParent)));
        let args = TermArgs {
            name: Some(b"Renamed & <i>new</i>"),
            description: Some(b"<em>What</em> is new."),
            ..TermArgs::default()
        };
        let ids = update(write, cats, id, args).await.unwrap();
        assert_eq!(ids.term_id, id);
    };
    check("update-term", setup, action).await;
}

#[tokio::test]
async fn updates_slugs() {
    let setup = async |write: &mut Write<'_>| {
        tag(write, b"One").await;
        let two = tag(write, b"Two").await.term_id;
        (two, tag(write, b"Three").await.term_id)
    };
    let action = async |write: &mut Write<'_>, (two, three)| {
        let tags = Taxonomy::PostTag;
        let taken = update(write, tags, two, slug(b"one")).await;
        assert!(matches!(taken, Err(TermError::DuplicateSlug(s)) if s == b"one"));
        let renamed = |name: &'static [u8]| TermArgs {
            name: Some(name),
            slug: Some(b""),
            ..TermArgs::default()
        };
        update(write, tags, two, renamed(b"One")).await.unwrap();
        update(write, tags, three, renamed(b"!!!")).await.unwrap();
    };
    check("update-term-slug", setup, action).await;
}

#[tokio::test]
async fn updates_an_alias() {
    let setup = async |write: &mut Write<'_>| {
        tag(write, b"Oracle").await;
        tag(write, b"Other").await.term_id
    };
    let action = async |write: &mut Write<'_>, other| {
        update(write, Taxonomy::PostTag, other, alias(b"oracle"))
            .await
            .unwrap();
    };
    check("update-term-alias", setup, action).await;
}

#[tokio::test]
async fn moves_categories_without_loops() {
    let setup = async |write: &mut Write<'_>| {
        let alpha = category(write, b"Alpha", 0).await.term_id;
        let beta = category(write, b"Beta", alpha).await.term_id;
        (alpha, beta, category(write, b"Gamma", 0).await.term_id)
    };
    let action = async |write: &mut Write<'_>, (alpha, beta, gamma)| {
        let cats = Taxonomy::Category;
        update(write, cats, alpha, parent(beta)).await.unwrap();
        update(write, cats, gamma, parent(gamma)).await.unwrap();
        update(write, cats, gamma, parent(beta)).await.unwrap();
        let taken = update(write, cats, beta, slug(b"gamma")).await;
        assert!(matches!(taken, Err(TermError::DuplicateSlug(_))));
    };
    check("update-category-parent", setup, action).await;
}

#[tokio::test]
async fn breaks_a_loop_above_the_new_parent() {
    let setup = async |write: &mut Write<'_>| {
        let c = category(write, b"Loop C", 0).await;
        let d = category(write, b"Loop D", c.term_id).await;
        let row = (c.term_id, "category");
        let looped = write.update_term_taxonomy(c.term_taxonomy_id, row, b"", d.term_id);
        looped.await.unwrap();
        (c.term_id, category(write, b"Loop E", 0).await.term_id)
    };
    let action = async |write: &mut Write<'_>, (c, e)| {
        update(write, Taxonomy::Category, e, parent(c))
            .await
            .unwrap();
    };
    check("break-category-loop", setup, action).await;
}

#[tokio::test]
async fn deletes_a_tag() {
    let setup = async |write: &mut Write<'_>| {
        let id = tag(write, b"Oracle").await.term_id;
        let terms = [TermRef::Id(id)];
        let list = TermList::List(&terms);
        wp_set_post_terms(write, 1, list, Taxonomy::PostTag, false)
            .await
            .unwrap();
        wp_set_object_terms(write, 2, &terms, Taxonomy::PostTag, false)
            .await
            .unwrap();
        write
            .add_meta(Meta::Term, id, "color", Some(b"red"))
            .await
            .unwrap();
        id
    };
    let action = async |write: &mut Write<'_>, id| {
        let tags = Taxonomy::PostTag;
        let missing = wp_delete_term(write, tags, MISSING).await.unwrap();
        assert_eq!(missing, Deletion::Missing);
        let deleted = wp_delete_term(write, tags, id).await.unwrap();
        assert_eq!(deleted, Deletion::Deleted);
    };
    check("delete-tag", setup, action).await;
}

#[tokio::test]
async fn deletes_a_shared_term_from_one_taxonomy() {
    let setup = async |write: &mut Write<'_>| {
        let id = tag(write, b"Shared").await.term_id;
        let shared = write.insert_term_taxonomy((id, "category"), b"", 0);
        shared.await.unwrap();
        id
    };
    let action = async |write: &mut Write<'_>, id| {
        let deleted = wp_delete_term(write, Taxonomy::PostTag, id).await;
        assert_eq!(deleted.unwrap(), Deletion::Deleted);
    };
    check("delete-shared-term", setup, action).await;
}

#[tokio::test]
async fn deletes_a_category_for_the_default() {
    let setup = async |write: &mut Write<'_>| {
        let news = category(write, b"News", 0).await.term_id;
        category(write, b"Local", news).await;
        let other = category(write, b"Other", 0).await.term_id;
        wp_set_post_categories(write, 1, &[TermRef::Id(news)], false)
            .await
            .unwrap();
        let terms = [TermRef::Id(news), TermRef::Id(other)];
        wp_set_object_terms(write, 2, &terms, Taxonomy::Category, false)
            .await
            .unwrap();
        news
    };
    let action = async |write: &mut Write<'_>, news| {
        let cats = Taxonomy::Category;
        let default = wp_delete_term(write, cats, 1).await.unwrap();
        assert_eq!(default, Deletion::Default);
        let deleted = wp_delete_term(write, cats, news).await.unwrap();
        assert_eq!(deleted, Deletion::Deleted);
    };
    check("delete-category", setup, action).await;
}

#[tokio::test]
async fn deletes_a_category_without_a_default() {
    let setup = async |write: &mut Write<'_>| {
        let news = category(write, b"News", 0).await.term_id;
        wp_set_post_categories(write, 1, &[TermRef::Id(news)], false)
            .await
            .unwrap();
        let missing = MISSING.to_string();
        let option = write.update_option("default_category", missing.as_bytes());
        option.await.unwrap();
        news
    };
    let action = async |write: &mut Write<'_>, news| {
        let deleted = wp_delete_term(write, Taxonomy::Category, news).await;
        assert_eq!(deleted.unwrap(), Deletion::Deleted);
    };
    check("delete-category-no-default", setup, action).await;
}

#[tokio::test]
async fn sets_post_categories() {
    let setup = async |write: &mut Write<'_>| {
        let news = category(write, b"News", 0).await.term_id;
        wp_set_post_categories(write, 1, &[TermRef::Id(news)], false)
            .await
            .unwrap();
        let date = "2026-01-01 00:00:00".to_string();
        let draft = PostFields {
            author: 1,
            date: date.clone(),
            date_gmt: date.clone(),
            content: Vec::new(),
            content_filtered: Vec::new(),
            title: b"Auto Draft".to_vec(),
            excerpt: Vec::new(),
            status: "auto-draft".into(),
            post_type: "post".into(),
            comment_status: "open".into(),
            ping_status: "open".into(),
            password: Vec::new(),
            name: Vec::new(),
            to_ping: Vec::new(),
            pinged: Vec::new(),
            modified: date.clone(),
            modified_gmt: date,
            parent: 0,
            menu_order: 0,
            mime_type: String::new(),
            guid: Vec::new(),
        };
        (news.to_string(), write.insert_post(&draft).await.unwrap())
    };
    let action = async |write: &mut Write<'_>, (news, draft): (String, u64)| {
        let none = wp_set_post_categories(write, draft, &[], false).await;
        assert_eq!(none.unwrap(), Some(Vec::new()));
        let page = wp_set_post_categories(write, 2, &[], false).await;
        assert_eq!(page.unwrap(), Some(Vec::new()));
        let default = wp_set_post_categories(write, 1, &[], true).await;
        assert_eq!(default.unwrap(), Some(vec![1]));
        let news_id = TermRef::Id(news.parse().unwrap());
        let terms = [
            TermRef::Text(news.as_bytes()),
            TermRef::Text(b"Missing"),
            news_id,
        ];
        wp_set_post_categories(write, 1, &terms, true)
            .await
            .unwrap();
        let nothing = wp_set_post_categories(write, 1, &[TermRef::Text(b"")], false);
        assert_eq!(nothing.await.unwrap(), Some(Vec::new()));
    };
    check("set-post-categories", setup, action).await;
}

#[tokio::test]
async fn sets_post_tags() {
    let action = async |write: &mut Write<'_>, ()| {
        let tags = Taxonomy::PostTag;
        let text = |text: &'static [u8]| TermList::Text(text);
        let zero = wp_set_post_terms(write, 0, text(b"zero"), tags, false).await;
        assert_eq!(zero.unwrap(), None);
        wp_set_post_terms(write, 1, text(b" alpha, Beta,,"), tags, false)
            .await
            .unwrap();
        let replace = [b"alpha" as &[u8], b"gamma", b"beta "].map(TermRef::Text);
        wp_set_post_terms(write, 1, TermList::List(&replace), tags, false)
            .await
            .unwrap();
        let more = [
            TermRef::Text(b"delta"),
            TermRef::Id(MISSING),
            TermRef::Text(b""),
        ];
        wp_set_post_terms(write, 1, TermList::List(&more), tags, true)
            .await
            .unwrap();
        let empty = wp_set_post_terms(write, 2, text(b"0"), tags, false).await;
        assert_eq!(empty.unwrap(), Some(Vec::new()));
        // No slug: `term_exists()` takes the taxonomy's first term.
        let first = [TermRef::Text(b"???")];
        wp_set_post_terms(write, 2, TermList::List(&first), tags, false)
            .await
            .unwrap();
        wp_set_post_terms(write, 2, text(b"delta,gamma"), tags, true)
            .await
            .unwrap();
    };
    check("set-post-tags", nothing, action).await;
}

#[tokio::test]
async fn removes_post_tags() {
    let setup = async |write: &mut Write<'_>| {
        let list = TermList::Text(b"alpha, beta, gamma");
        wp_set_post_terms(write, 1, list, Taxonomy::PostTag, false)
            .await
            .unwrap();
    };
    let action = async |write: &mut Write<'_>, ()| {
        let tags = Taxonomy::PostTag;
        let none = [b"missing" as &[u8], b"", br"\ "].map(TermRef::Text);
        assert!(!wp_remove_object_terms(write, 1, &none, tags).await.unwrap());
        assert!(!wp_remove_object_terms(write, 1, &[], tags).await.unwrap());
        let unrelated = [TermRef::Text(b"alpha")];
        assert!(
            !wp_remove_object_terms(write, 2, &unrelated, tags)
                .await
                .unwrap()
        );
        let some = [b"alpha" as &[u8], b"Beta", b"missing"].map(TermRef::Text);
        assert!(wp_remove_object_terms(write, 1, &some, tags).await.unwrap());
    };
    check("remove-post-tags", setup, action).await;
}

#[tokio::test]
async fn refuses_what_is_not_ported() {
    rolled_back(async |write| {
        // A term shared by two taxonomies, from before WordPress 4.2.
        let shared = tag(write, b"Shared").await.term_id;
        write
            .insert_term_taxonomy((shared, "category"), b"", 0)
            .await
            .unwrap();
        let args = TermArgs::default();
        let split = wp_update_term(write, Taxonomy::PostTag, shared, &args).await;
        assert!(matches!(split, Err(TermError::Unported(_))));

        // A term in a classic menu.
        let id = tag(write, b"Linked").await.term_id;
        let item = PostFields {
            author: 1,
            date: "2026-01-01 00:00:00".into(),
            date_gmt: "2026-01-01 00:00:00".into(),
            content: Vec::new(),
            content_filtered: Vec::new(),
            title: Vec::new(),
            excerpt: Vec::new(),
            status: "publish".into(),
            post_type: "nav_menu_item".into(),
            comment_status: "closed".into(),
            ping_status: "closed".into(),
            password: Vec::new(),
            name: b"linked".to_vec(),
            to_ping: Vec::new(),
            pinged: Vec::new(),
            modified: "2026-01-01 00:00:00".into(),
            modified_gmt: "2026-01-01 00:00:00".into(),
            parent: 0,
            menu_order: 1,
            mime_type: String::new(),
            guid: Vec::new(),
        };
        let item = write.insert_post(&item).await.unwrap();
        let id_text = id.to_string();
        for (key, value) in [
            ("_menu_item_object_id", id_text.as_bytes()),
            ("_menu_item_type", b"taxonomy"),
            ("_menu_item_object", b"post_tag"),
        ] {
            write
                .add_meta(Meta::Post, item, key, Some(value))
                .await
                .unwrap();
        }
        // An item of the same ID in another taxonomy stays.
        let other = wp_delete_term(write, Taxonomy::Category, id).await;
        assert_eq!(other.unwrap(), Deletion::Missing);
        assert!(write.post(item).await.unwrap().is_some());
        let deleted = wp_delete_term(write, Taxonomy::PostTag, id).await;
        assert_eq!(deleted.unwrap(), Deletion::Deleted);
        assert!(write.post(item).await.unwrap().is_none());
    })
    .await;
}

/// What stops the deletion of a term's menu items stops the term's.
#[test]
fn a_menu_item_s_error_is_the_term_s() {
    let unported = |err: crate::Error| matches!(TermError::from(err), TermError::Unported(_));
    assert!(unported(crate::Error::Unported("x")));
    assert!(unported(crate::Error::Refused("x")));
    assert!(unported(crate::Error::InvalidText("x".into())));
    let io = || std::io::Error::other("x");
    assert!(unported(crate::Error::Random(io())));
    assert!(unported(crate::Error::Sessions(io())));
}

#[tokio::test]
async fn a_new_term_that_fails_fails_the_assignment() {
    rolled_back(async |write| {
        // No tag yet, so no first tag stands in for a text without a slug.
        let terms = [TermRef::Text(b"<b></b>")];
        let set = wp_set_object_terms(write, 1, &terms, Taxonomy::PostTag, false).await;
        assert!(matches!(set, Err(TermError::InvalidName)));
    })
    .await;
}

#[tokio::test]
async fn every_failed_statement_fails_the_action() {
    fails_at_each_step(nothing, async |write, ()| {
        let args = TermArgs::default();
        let news = wp_insert_term(write, Taxonomy::Category, b"News", &args).await?;
        let child = insert(write, Taxonomy::Category, b"Child", parent(news.term_id)).await?;
        update(
            write,
            Taxonomy::Category,
            news.term_id,
            parent(child.term_id),
        )
        .await?;
        let tags = TermList::Text(b"alpha, beta");
        wp_set_post_terms(write, 1, tags, Taxonomy::PostTag, false).await?;
        wp_set_post_categories(write, 1, &[], false).await?;
        let media = Registered {
            name: "ext_fail_media".into(),
            hierarchical: false,
            object_types: vec!["attachment".into()],
            default_term: false,
            counter: None,
        };
        let generic = Registered {
            name: "ext_fail_user".into(),
            hierarchical: false,
            object_types: vec!["user".into()],
            default_term: false,
            counter: None,
        };
        let one = [TermRef::Text(b"One")];
        wp_set_object_terms(write, 1, &one, &media, false).await?;
        wp_set_object_terms(write, 1, &one, &generic, false).await?;
        wp_delete_term(write, Taxonomy::Category, news.term_id).await?;
        Ok(())
    })
    .await;
}

/// Records the `deleted_option` actions, with the option's name.
#[derive(Default)]
struct Deletions(std::sync::Mutex<Vec<String>>);

impl hyscribe_model::hooks::Dispatch for Deletions {
    fn attached(&self, hook: &str) -> bool {
        hook == "deleted_option"
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        value
    }

    fn action(&self, hook: &str, args: &[hyscribe_phpser::Value]) {
        let name = args.first().map(|name| name.to_php_string());
        let name = String::from_utf8_lossy(&name.unwrap_or_default()).into_owned();
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        seen.push(format!("{hook} {name}"));
    }
}

/// A hierarchical taxonomy's `_children` option, deleted when it was there,
/// is told to the callbacks on `deleted_option`.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_children_option_is_told() {
    let seen = std::sync::Arc::new(Deletions::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    rolled_back(async |write| {
        hyscribe_model::hooks::within(Some(dispatch), async {
            let parent = category(write, b"A parent", 0).await.term_id;
            let told = |seen: &Deletions| seen.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
            category(write, b"A child", parent).await;
            category(write, b"Another child", parent).await;
            let told = told(&seen);
            assert!(
                told.contains(&"deleted_option category_children".to_string()),
                "{told:?}"
            );
        })
        .await;
    })
    .await;
}

/// A registered taxonomy's configured default term is kept, and the objects
/// left without a term get it, as `wp_delete_term()` does for categories.
#[tokio::test]
async fn deletes_a_registered_terms_for_its_default_term() {
    rolled_back(async |write| {
        for (configured, name) in [(true, "ext_brand"), (false, "ext_plain")] {
            let own = Registered {
                name: name.into(),
                hierarchical: false,
                object_types: vec!["post".into()],
                default_term: configured,
                counter: None,
            };
            let args = TermArgs::default();
            let acme = wp_insert_term(write, &own, b"Acme", &args).await.unwrap();
            let other = wp_insert_term(write, &own, b"Other", &args).await.unwrap();
            let key = format!("default_term_{name}");
            let value = Value::Int(acme.term_id.cast_signed());
            let saved = crate::options::update_option(write, &key, &value, None);
            saved.await.unwrap();
            let only = [TermRef::Id(other.term_id)];
            wp_set_object_terms(write, 1, &only, &own, false)
                .await
                .unwrap();
            let both = [TermRef::Id(acme.term_id), TermRef::Id(other.term_id)];
            wp_set_object_terms(write, 2, &both, &own, false)
                .await
                .unwrap();
            let kept = wp_delete_term(write, &own, acme.term_id).await.unwrap();
            let kept_term = write.term_in(name, acme.term_id).await.unwrap();
            if configured {
                assert_eq!(kept, Deletion::Default);
                assert!(kept_term.is_some());
            } else {
                assert_eq!(kept, Deletion::Deleted);
                assert!(kept_term.is_none());
                continue;
            }
            let deleted = wp_delete_term(write, &own, other.term_id).await.unwrap();
            assert_eq!(deleted, Deletion::Deleted);
            for object in [1, 2] {
                let terms = write.object_terms(object, name).await.unwrap();
                let ids: Vec<u64> = terms.iter().map(|(id, _)| *id).collect();
                assert_eq!(ids, vec![acme.term_id], "object {object}");
            }
        }
    })
    .await;
}

/// Records the count callbacks it is asked to run.
#[derive(Default)]
struct Counts(std::sync::Mutex<Vec<String>>);

impl hyscribe_model::hooks::Dispatch for Counts {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        value
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}

    fn term_count(&self, taxonomy: &str, callback: &str, tt_ids: &[u64]) -> bool {
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        seen.push(format!("{taxonomy} {callback} {}", tt_ids.len()));
        callback != "ext_faults"
    }
}

/// A count callback that does not run to its end fails the assignment, so
/// its relationship is not committed with a stale count.
#[tokio::test(flavor = "multi_thread")]
async fn a_count_callback_that_faults_fails_the_write() {
    let seen = std::sync::Arc::new(Counts::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen;
    rolled_back(async |write| {
        hyscribe_model::hooks::within(Some(dispatch), async {
            let faulty = Registered {
                name: "ext_kind".into(),
                hierarchical: false,
                object_types: vec!["post".into()],
                counter: Some("ext_faults".into()),
                default_term: false,
            };
            let red = [TermRef::Text(b"Red")];
            let set = wp_set_object_terms(write, 1, &red, &faulty, false).await;
            assert!(matches!(set, Err(TermError::Unported(_))), "{set:?}");
        })
        .await;
    })
    .await;
}

/// A taxonomy with a count callback of its own has it run in place of core's
/// count, over the terms set and removed; one without keeps core's, and
/// `wp_update_post_term_count()` counts the posts as core's does.
#[tokio::test(flavor = "multi_thread")]
async fn a_taxonomy_s_own_count_callback_runs_in_place_of_core_s() {
    let seen = std::sync::Arc::new(Counts::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    rolled_back(async |write| {
        hyscribe_model::hooks::within(Some(dispatch), async {
            let kind = |counter: Option<&str>| Registered {
                name: "ext_kind".into(),
                hierarchical: false,
                object_types: vec!["post".into()],
                counter: counter.map(Into::into),
                default_term: false,
            };
            let told = |seen: &Counts| seen.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let red = [TermRef::Text(b"Red")];
            let counted = kind(Some("ext_count"));
            let ids = wp_set_object_terms(write, 1, &red, &counted, false)
                .await
                .unwrap();
            assert_eq!(told(&seen), ["ext_kind ext_count 1"]);
            // The terms taken off again are counted too.
            wp_set_object_terms(write, 1, &[], &counted, false)
                .await
                .unwrap();
            assert_eq!(
                told(&seen),
                ["ext_kind ext_count 1", "ext_kind ext_count 1"]
            );
            // Core's count of a taxonomy with no callback runs no callback.
            let plain = kind(None);
            wp_set_object_terms(write, 1, &red, &plain, false)
                .await
                .unwrap();
            assert_eq!(told(&seen).len(), 2);
            let again = wp_set_object_terms(write, 1, &red, &plain, false)
                .await
                .unwrap();
            assert_eq!(again, ids);
            write.set_term_count(ids[0], 9).await.unwrap();
            wp_update_post_term_count(write, &plain, &ids)
                .await
                .unwrap();
            let posts = write.term_post_count(ids[0], &["publish"], &["post"]);
            assert_eq!(posts.await.unwrap(), 1);
            let stored = write
                .term_by_name("ext_kind", "Red")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(stored.count, 1);
        })
        .await;
    })
    .await;
}

/// Classic menus count published `nav_menu_item` posts.
#[test]
fn nav_menu_counts_menu_items() {
    assert_eq!(Taxonomy::counted("nav_menu"), ["nav_menu_item"]);
}

/// The taxonomies of core that are neither the categories nor the tags are
/// told with what their counts are of.
#[test]
fn core_s_other_taxonomies_are_told() {
    let links = Registered::core("link_category").unwrap();
    assert_eq!(links.name, "link_category");
    assert_eq!(links.object_types, ["link"]);
    assert_eq!(
        (links.hierarchical, links.default_term, links.counter),
        (false, false, None)
    );
    let formats = Registered::core("post_format").unwrap();
    assert_eq!(formats.object_types, ["post"]);
    for other in ["category", "post_tag", "ext_topic"] {
        assert_eq!(Registered::core(other), None, "{other}");
    }
}

/// A `sanitize_title` filter's term slug is stored when it fits the
/// 200-character UTF-8 column, and refused before writing otherwise on both
/// insert and update (including the fallback slug update).
#[tokio::test(flavor = "multi_thread")]
async fn a_filtered_term_slug_is_checked_before_storing() {
    use std::sync::{Arc, Mutex};

    struct Slugs(Mutex<std::collections::VecDeque<Vec<u8>>>);
    impl hyscribe_model::hooks::Dispatch for Slugs {
        fn attached(&self, hook: &str) -> bool {
            hook == "sanitize_title"
        }

        fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
            let named =
                matches!(args.first(), Some(Value::String(raw)) if raw.starts_with(b"Trigger"));
            let matches = named || value == Value::String(Vec::new());
            if matches && let Some(slug) = self.0.lock().unwrap().pop_front() {
                return Value::String(slug);
            }
            value
        }

        fn filtering(
            &self,
            hook: &str,
            value: Value,
            args: &[Value],
            core: &mut dyn FnMut(Option<i32>, Value) -> Value,
        ) -> Value {
            let value = core(Some(10), value);
            let value = self.filter(hook, value, args);
            core(None, value)
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let with = |answers: Vec<Vec<u8>>| -> Arc<dyn hyscribe_model::hooks::Dispatch> {
        Arc::new(Slugs(Mutex::new(answers.into())))
    };
    rolled_back(async |write| {
        let max = vec![b't'; 200];
        let ok = hyscribe_model::hooks::within(
            Some(with(vec![max.clone()])),
            insert(write, Taxonomy::PostTag, b"Trigger", TermArgs::default()),
        )
        .await
        .unwrap();
        let stored = write
            .term_in("post_tag", ok.term_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.slug, max);
        let bad = [
            (b"Trigger a".as_slice(), vec![vec![b't'; 201]]),
            (b"Trigger b", vec![b"bad\xffslug".to_vec()]),
            (b"Trigger c", vec![Vec::new(), vec![b't'; 201]]),
        ];
        for (name, bad) in bad {
            let err = hyscribe_model::hooks::within(
                Some(with(bad)),
                insert(write, Taxonomy::PostTag, name, TermArgs::default()),
            )
            .await;
            assert!(matches!(err, Err(TermError::Unported(_))), "{err:?}");
        }
        let base = tag(write, b"Base").await;
        let over_update = hyscribe_model::hooks::within(
            Some(with(vec![vec![b'u'; 201]])),
            update(
                write,
                Taxonomy::PostTag,
                base.term_id,
                TermArgs {
                    name: Some(b"Trigger d"),
                    slug: Some(b""),
                    ..TermArgs::default()
                },
            ),
        )
        .await;
        assert!(matches!(over_update, Err(TermError::Unported(_))));
        let fallback_update = hyscribe_model::hooks::within(
            Some(with(vec![Vec::new(), Vec::new(), vec![b'u'; 201]])),
            update(
                write,
                Taxonomy::PostTag,
                base.term_id,
                TermArgs {
                    name: Some(b"Trigger e"),
                    slug: Some(b""),
                    ..TermArgs::default()
                },
            ),
        )
        .await;
        assert!(matches!(fallback_update, Err(TermError::Unported(_))));
    })
    .await;
}

/// Registers an extension post type so `wp_update_term_count_now()` counts
/// its terms as post terms rather than generic objects.
struct OwnTypes;

impl hyscribe_model::hooks::Dispatch for OwnTypes {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        value
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}

    fn post_types(&self) -> Vec<(String, hyscribe_phpser::Value)> {
        vec![("ext_item".into(), hyscribe_phpser::Value::Array(Vec::new()))]
    }
}

/// A media taxonomy counts attachments of published parents (and attachments
/// directly published), leaving out those of draft parents or without a
/// parent, and sums with any non-attachment post types on the same taxonomy.
#[tokio::test]
async fn attachment_taxonomies_count_by_parent_status() {
    rolled_back(async |write| {
        let hello = write.post(1).await.unwrap().unwrap();
        let draft = write
            .insert_post(&PostFields {
                status: "draft".into(),
                ..hello.clone()
            })
            .await
            .unwrap();
        let attachment = |status: &str, parent: u64| PostFields {
            post_type: "attachment".into(),
            status: status.into(),
            parent,
            ..hello.clone()
        };
        let of_published = write.insert_post(&attachment("inherit", 1)).await.unwrap();
        let of_draft = write
            .insert_post(&attachment("inherit", draft))
            .await
            .unwrap();
        let orphan = write.insert_post(&attachment("inherit", 0)).await.unwrap();
        let direct = write.insert_post(&attachment("publish", 0)).await.unwrap();
        let media = Registered {
            name: "ext_media".into(),
            hierarchical: false,
            object_types: vec!["attachment:image".into(), "attachment".into()],
            default_term: false,
            counter: None,
        };
        let photo = [TermRef::Text(b"Photo")];
        let count_of = async |write: &mut Write<'_>, tax: &str| {
            write
                .term_by_name(tax, "Photo")
                .await
                .unwrap()
                .unwrap()
                .count
        };
        wp_set_object_terms(write, of_published, &photo, &media, false)
            .await
            .unwrap();
        assert_eq!(count_of(write, "ext_media").await, 1);
        wp_set_object_terms(write, of_draft, &photo, &media, false)
            .await
            .unwrap();
        assert_eq!(count_of(write, "ext_media").await, 1);
        wp_set_object_terms(write, orphan, &photo, &media, false)
            .await
            .unwrap();
        assert_eq!(count_of(write, "ext_media").await, 1);
        wp_set_object_terms(write, direct, &photo, &media, false)
            .await
            .unwrap();
        assert_eq!(count_of(write, "ext_media").await, 2);

        // Mixed attachment and post types sum both, ignoring unknown types.
        let mixed = Registered {
            name: "ext_mixed".into(),
            hierarchical: false,
            object_types: vec![
                "attachment:image/jpeg".into(),
                "post".into(),
                "post".into(),
                "ext_missing".into(),
            ],
            default_term: false,
            counter: None,
        };
        let unknown = write
            .insert_post(&PostFields {
                post_type: "ext_missing".into(),
                status: "publish".into(),
                ..hello
            })
            .await
            .unwrap();
        let tt = wp_set_object_terms(write, of_published, &photo, &mixed, false)
            .await
            .unwrap();
        wp_set_object_terms(write, 1, &photo, &mixed, false)
            .await
            .unwrap();
        wp_set_object_terms(write, draft, &photo, &mixed, false)
            .await
            .unwrap();
        wp_set_object_terms(write, unknown, &photo, &mixed, false)
            .await
            .unwrap();
        // `wp_update_term_count_now` chose generic for `ext_missing` (4 objects).
        assert_eq!(count_of(write, "ext_mixed").await, 4);
        // `_update_post_term_count` directly sums attachment (1) + published post (1).
        wp_update_post_term_count(write, &mixed, &tt).await.unwrap();
        assert_eq!(count_of(write, "ext_mixed").await, 2);
    })
    .await;
}

/// `wp_update_term_count_now()` uses `_update_generic_term_count()` unless
/// every object type is a registered post type (stripping `attachment:` only).
#[tokio::test(flavor = "multi_thread")]
async fn generic_count_runs_when_an_object_type_is_no_post_type() {
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(OwnTypes);
    rolled_back(async |write| {
        let hello = write.post(1).await.unwrap().unwrap();
        let draft = write
            .insert_post(&PostFields {
                status: "draft".into(),
                ..hello.clone()
            })
            .await
            .unwrap();
        let ext_pub = write
            .insert_post(&PostFields {
                post_type: "ext_item".into(),
                status: "publish".into(),
                ..hello.clone()
            })
            .await
            .unwrap();
        let ext_draft = write
            .insert_post(&PostFields {
                post_type: "ext_item".into(),
                status: "draft".into(),
                ..hello
            })
            .await
            .unwrap();
        let term = [TermRef::Text(b"One")];
        let count_of = async |write: &mut Write<'_>, tax: &str| {
            write.term_by_name(tax, "One").await.unwrap().unwrap().count
        };
        // Non-post object type (`user`) and non-attachment colon suffix use generic count.
        for (name, types) in [
            ("ext_user_tax", vec!["user".into()]),
            ("ext_post_sub", vec!["post:extra".into()]),
        ] {
            let tax = Registered {
                name: name.into(),
                hierarchical: false,
                object_types: types,
                default_term: false,
                counter: None,
            };
            wp_set_object_terms(write, draft, &term, &tax, false)
                .await
                .unwrap();
            assert_eq!(count_of(write, name).await, 1, "{name}");
        }
        // Empty object types count as post terms (0, not generic).
        let empty = Registered {
            name: "ext_empty_tax".into(),
            hierarchical: false,
            object_types: Vec::new(),
            default_term: false,
            counter: None,
        };
        wp_set_object_terms(write, draft, &term, &empty, false)
            .await
            .unwrap();
        assert_eq!(count_of(write, "ext_empty_tax").await, 0);

        // A post type registered by an extension uses post count, not generic.
        let own = Registered {
            name: "ext_own_tax".into(),
            hierarchical: false,
            object_types: vec!["ext_item".into()],
            default_term: false,
            counter: None,
        };
        hyscribe_model::hooks::within(Some(dispatch), async {
            wp_set_object_terms(write, ext_pub, &term, &own, false)
                .await
                .unwrap();
            wp_set_object_terms(write, ext_draft, &term, &own, false)
                .await
                .unwrap();
            assert_eq!(count_of(write, "ext_own_tax").await, 1);
        })
        .await;
    })
    .await;
}
