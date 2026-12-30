// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Menus screen's writes against the write oracle's
//! `reference/writes/actions-menus.php`.

use hyscribe_db::{Connection, Write, Writer};
use hyscribe_phpser::{unserialize, wp_expand_nav_menu_post_data};
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;
use hyscribe_write::menus::{
    MenuItem, delete_orphaned_menu_items, wp_save_nav_menu_items, wp_update_nav_menu_item,
    wp_update_nav_menu_object,
};
use hyscribe_write::options::{Meta, update_metadata, update_option};
use hyscribe_write::posts::{PostArgs, wp_delete_post, wp_insert_post, wp_publish_post};
use hyscribe_write::terms::{Taxonomy, TermArgs, wp_delete_term, wp_insert_term, wp_update_term};

use super::super::Ajax;
use super::super::tests::unread::Unread;
use super::super::tests::{acted, asked, fields, settled, turn, writer};
use super::*;
use crate::admin::saves::dashboard::context;

/// The IDs of the menus and items every case starts from.
#[derive(Clone, Debug, Default)]
struct State {
    main: u64,
    side: u64,
    page: u64,
    child: u64,
    deep: u64,
    term: u64,
    last: u64,
    more: Vec<u64>,
}

fn ctx() -> Context {
    context(
        1,
        "http://127.0.0.1:8081",
        "http://127.0.0.1:8081",
        Default::default(),
    )
}

fn serialized(text: &str) -> Value {
    unserialize(text.as_bytes()).unwrap()
}

/// `$menus_site` of the oracle: the menus Main, at `primary`, and Side.
async fn site(write: &mut Write<'_>) -> State {
    let mods = serialized("a:1:{s:18:\"custom_css_post_id\";i:-1;}");
    let option = "theme_mods_twentytwentyfive";
    update_option(write, option, &mods, None).await.unwrap();
    let main = wp_update_nav_menu_object(write, 0, b"Main").await.unwrap();
    let side = wp_update_nav_menu_object(write, 0, b"Side").await.unwrap();
    let item = |title: &str, name: &str, under: u64| MenuItem {
        kind: b"custom".to_vec(),
        title: title.as_bytes().to_vec(),
        url: format!("http://example.test/{name}").into_bytes(),
        parent_id: Value::Int(under.cast_signed()),
        publish: true,
        ..MenuItem::default()
    };
    let ctx = ctx();
    let menu = (main.cast_signed(), 0);
    let mut add = async |item: MenuItem| {
        let added = wp_update_nav_menu_item(write, &ctx, menu, &item).await;
        added.unwrap()
    };
    let page = add(MenuItem {
        kind: b"post_type".to_vec(),
        object: b"page".to_vec(),
        object_id: Value::Int(2),
        classes: b"one two".to_vec(),
        xfn: b"friend met".to_vec(),
        ..item("", "page", 0)
    })
    .await;
    let child = add(item("It's a \"child\" \\ here", "child", page)).await;
    let deep = add(item("deep", "deep", child)).await;
    let term = add(MenuItem {
        kind: b"taxonomy".to_vec(),
        object: b"category".to_vec(),
        object_id: Value::Int(1),
        ..item("News", "term", 0)
    })
    .await;
    let last = add(item("last", "last", 0)).await;
    let mods = format!(
        "a:2:{{s:18:\"custom_css_post_id\";i:-1;s:18:\"nav_menu_locations\";a:1:{{s:7:\"primary\";i:{main};}}}}"
    );
    update_option(write, option, &serialized(&mods), None)
        .await
        .unwrap();
    State {
        main,
        side,
        page,
        child,
        deep,
        term,
        last,
        more: Vec::new(),
    }
}

/// `$menus_boxes` of the oracle, as a query: what the boxes post.
const BOXES: [&str; 5] = [
    "[menu-item-type]=custom&%[menu-item-url]=+https://example.test/?a=1%26b=2+&%[menu-item-title]=A <b>link</b> %26 \"more\"",
    "[menu-item-type]=custom&%[menu-item-url]=https://&%[menu-item-title]=No URL",
    "[menu-item-object-id]=2&%[menu-item-db-id]=0&%[menu-item-object]=page&%[menu-item-parent-id]=0&%[menu-item-type]=post_type&%[menu-item-title]=Sample Page&%[menu-item-url]=http://example.test/x&%[menu-item-target]=&%[menu-item-classes]=&%[menu-item-xfn]=",
    "[menu-item-db-id]=0&%[menu-item-object]=post&%[menu-item-type]=post_type&%[menu-item-title]=Not checked&%[menu-item-url]=http://example.test/y",
    "[menu-item-object-id]=1&%[menu-item-db-id]=0&%[menu-item-object]=category&%[menu-item-type]=taxonomy&%[menu-item-title]=Uncategorized&%[menu-item-url]=",
];

fn boxes(which: &[usize]) -> String {
    let boxes = which.iter().map(|&at| {
        let name = format!("menu-item[-{}]", at + 1);
        format!("{name}{}", BOXES[at].replace("&%", &format!("&{name}")))
    });
    boxes.collect::<Vec<_>>().join("&")
}

/// The orphaned drafts `boxes` are saved as.
async fn orphans(write: &mut Write<'_>, which: &[usize]) -> Vec<u64> {
    let form = fields(&boxes(which));
    let items = hyscribe_phpser::lookup(&form, "menu-item").unwrap();
    let items = items.as_array().unwrap();
    let saved = wp_save_nav_menu_items(write, &ctx(), 0, items).await;
    saved.unwrap()
}

/// What a case does to the site before the action.
type Prepare = for<'a, 'w> fn(
    &'a mut Write<'w>,
    &'a mut State,
) -> std::pin::Pin<Box<dyn Future<Output = ()> + 'a>>;

fn as_is<'a>(
    _: &'a mut Write<'_>,
    _: &'a mut State,
) -> std::pin::Pin<Box<dyn Future<Output = ()> + 'a>> {
    Box::pin(async {})
}

/// The writes of `action` over `$menus_site` and `prepare` are PHP's.
async fn checked(
    golden: &str,
    prepare: Prepare,
    action: impl AsyncFnOnce(&Writer, &mut Connection, State),
) {
    let _turn = turn().await;
    let writer = writer().await;
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let mut state = site(&mut write).await;
        prepare(&mut write, &mut state).await;
        write.commit().await.unwrap();
        Ok(state)
    };
    let action = async |conn: &mut Connection, state: State| {
        action(&writer, conn, state).await;
        Ok(())
    };
    let golden = format!("admin-menus-{golden}");
    let report = check_writes(&fixture_database(), &golden, setup, action).await;
    report.unwrap_or_else(|err| panic!("{err}"));
}

/// The outcome of the screen's action `name` for `get` and `post`, once
/// every budget of statements short of it has failed.
async fn screen_action(
    writer: &Writer,
    conn: &mut Connection,
    (name, get, post): (&str, &str, &str),
) -> Outcome {
    let (get, post) = (fields(get), fields(post));
    let form = wp_expand_nav_menu_post_data(&post);
    let asked = Asked {
        form: Some(&form),
        ..asked("/hs-admin/nav-menus", &get, &post)
    };
    let handler = handler(name.as_bytes(), &asked).unwrap();
    let site = Unread::default();
    acted(writer, conn, (handler, &site), &asked).await.unwrap()
}

/// A form's fields of the items `items`: ID, then their own fields.
fn posted(items: &[(u64, &str)]) -> String {
    let items = items.iter().map(|(id, more)| {
        let mut out = String::new();
        let given = fields(more);
        for (field, value) in [
            ("db-id", id.to_string()),
            ("object-id", id.to_string()),
            ("object", "custom".into()),
            ("parent-id", "0".into()),
            ("position", "1".into()),
            ("type", "custom".into()),
            ("title", String::new()),
            ("url", String::new()),
            ("description", String::new()),
            ("attr-title", String::new()),
            ("target", String::new()),
            ("classes", String::new()),
            ("xfn", String::new()),
        ] {
            let given = hyscribe_phpser::lookup(&given, field).map(Value::to_php_string);
            let value = given.unwrap_or(value.into_bytes());
            let value = text(&hyscribe_phpser::urlencode(&value));
            out.push_str(&format!("&menu-item-{field}[{id}]={value}"));
        }
        out
    });
    items.collect()
}

fn redirect_to_menu(outcome: &Outcome) -> bool {
    let Outcome::Redirect(to) = outcome else {
        return false;
    };
    to.starts_with("http://127.0.0.1:8081/hs-admin/nav-menus?menu=")
}

fn done(outcome: Outcome) -> Done {
    match outcome {
        Outcome::Screen(done) => done,
        Outcome::Redirect(to) => panic!("{to}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn new_menus_are_written_as_php() {
    checked("create", as_is, async |writer, conn, _| {
        let post = "menu=0&menu-name=+It's <b>new</b> %26 \"co\"+&menu-locations[footer]=0&auto-add-pages=1";
        let outcome = screen_action(writer, conn, ("update", "", post)).await;
        assert!(redirect_to_menu(&outcome), "{outcome:?}");
    })
    .await;
    let prepare: Prepare =
        |write, state| Box::pin(async move { state.more = orphans(write, &[0, 1, 2, 3, 4]).await });
    checked("create-first", prepare, async |writer, conn, state| {
        assert_eq!(state.more.len(), 3);
        let page = format!(
            "title=Sample Page&type=post_type&object=page&object-id=2&parent-id={}&position=2",
            state.more[0]
        );
        let items = posted(&[
            (
                state.more[0],
                "title=A link&url=https://example.test/?a=1%26b=2",
            ),
            (state.more[1], &page),
        ]);
        let post = format!("menu=0&menu-name=Menu 1&zero-menu-state=true{items}");
        let outcome = screen_action(writer, conn, ("update", "", &post)).await;
        assert!(redirect_to_menu(&outcome), "{outcome:?}");
    })
    .await;
    // The nested menu-item is cast to an integer, and the editor fields
    // are read only for the first menu or when auto-add is checked.
    checked("create-use-location", as_is, async |writer, conn, _| {
        let fields = posted(&[(0, "title=Extra&url=https://example.test/")]);
        let boxes = boxes(&[0]);
        let post = format!("menu=0&menu-name=Foot&use-location=footer&{boxes}{fields}");
        let outcome = screen_action(writer, conn, ("update", "", &post)).await;
        assert!(redirect_to_menu(&outcome), "{outcome:?}");
    })
    .await;
    checked("create-use-location", as_is, async |writer, conn, _| {
        let post = "menu=0&menu-name=Foot&use-location=footer";
        let outcome = screen_action(writer, conn, ("update", "", post)).await;
        assert!(redirect_to_menu(&outcome), "{outcome:?}");
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_menu_s_save_is_written_as_php() {
    let prepare: Prepare =
        |write, state| Box::pin(async move { state.more = orphans(write, &[4]).await });
    checked("update", prepare, async |writer, conn, state| {
        let main = state.main;
        let page = format!("type=post_type&object=page&object-id=2&title=Sample Page&parent-id={}&position=2&classes=one two&xfn=friend met", state.last);
        let term = format!("type=taxonomy&object=category&object-id=1&title=Uncategorized&parent-id={}&position=3", state.term);
        let items = posted(&[
            (state.last, "title=It's \"last\" \\ first&url=+javascript:alert(1)&description=Two <em>lines</em>%0Aof <script>x</script> text&attr-title=A \"tip\"&target=_blank&classes=a b! c&xfn=me <x>"),
            (state.page, &page),
            (state.term, &term),
            (state.more[0], "type=taxonomy&object=category&object-id=1&title=Again&position=4"),
            (state.deep, ""),
        ]);
        let post = format!("menu={main}&menu-name=Main menu&menu-locations[footer]={main}&auto-add-pages=1{items}");
        let done = done(screen_action(writer, conn, ("update", "", &post)).await);
        assert_eq!(done.selected, main.cast_signed());
        assert_eq!(done.title, b"Main menu");
        let said = "<strong>Main menu</strong> has been updated.";
        assert_eq!(done.messages, [Message::Updated(said.into())]);
    })
    .await;
    let prepare: Prepare = |write, state| {
        Box::pin(async move {
            let (side, main) = (state.side, state.main);
            let menus =
                format!("a:1:{{s:8:\"auto_add\";a:3:{{i:0;i:{side};i:1;i:{main};i:2;i:999;}}}}");
            let menus = serialized(&menus);
            update_option(write, "nav_menu_options", &menus, None)
                .await
                .unwrap();
        })
    };
    checked("update-emptied", prepare, async |writer, conn, state| {
        let main = state.main;
        let post = format!("menu={main}&menu-name=+&menu-locations[primary]={main}");
        let done = done(screen_action(writer, conn, ("update", "", &post)).await);
        assert_eq!(done.title, b"Main");
        assert_eq!(done.messages[0], Message::Error(NO_NAME.into()));
        assert_eq!(done.messages.len(), 2);
    })
    .await;
    checked("update-json", as_is, async |writer, conn, state| {
        let (main, page) = (state.main, state.page);
        let field = |name: &str, value: &str| {
            Value::Array(vec![
                (Key::String(b"name".to_vec()), Value::String(name.into())),
                (Key::String(b"value".to_vec()), Value::String(value.into())),
            ])
        };
        let item = |name: &str, value: &str| field(&format!("menu-item-{name}[{page}]"), value);
        let main_id = main.to_string();
        let data = [
            field("action", "update"),
            field("menu", &main_id),
            field("menu-name", "Main's \"own\""),
            item("db-id", &page.to_string()),
            item("title", "Home \\ \"page\""),
            item("type", "post_type"),
            item("object", "page"),
            item("object-id", "2"),
            item("parent-id", "0"),
            item("position", "1"),
            field("menu-locations[primary]", &main_id),
            field("auto-add-pages", "1"),
            Value::Null,
        ];
        let data = Value::Array((0..).map(Key::Int).zip(data).collect());
        let data = hyscribe_phpser::json_encode(&data).unwrap();
        let data = text(&hyscribe_phpser::urlencode(&data));
        let post = format!("nav-menu-data={data}&action=update&menu={main}");
        let done = done(screen_action(writer, conn, ("update", "", &post)).await);
        assert_eq!(done.title, b"Main&#039;s &quot;own&quot;");
    })
    .await;
    checked("rename-taken", as_is, async |writer, conn, state| {
        let post = format!("menu={}&menu-name=side", state.main);
        let done = done(screen_action(writer, conn, ("update", "", &post)).await);
        let said = "The menu name <strong>side</strong> conflicts with another menu name. Please try another.";
        assert_eq!(done.messages, [Message::Error(said.into())]);
        assert!(done.title.is_empty());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deletions_and_locations_are_written_as_php() {
    checked("delete", as_is, async |writer, conn, state| {
        let get = format!("menu={}", state.main);
        let done = done(screen_action(writer, conn, ("delete", &get, "")).await);
        assert_eq!(done.messages.len(), 1);
    })
    .await;
    checked("delete-bulk", as_is, async |writer, conn, state| {
        let (side, main) = (state.side, state.main);
        let get = format!("delete_menus[]={side}&delete_menus[]=999&delete_menus[]={main}");
        let done = done(screen_action(writer, conn, ("delete_menus", &get, "")).await);
        let success = "Selected menus have been successfully deleted.";
        assert_eq!(done.messages, [Message::Updated(success.into())]);
    })
    .await;
    checked("delete-bulk", as_is, async |writer, conn, _| {
        let get = "delete_menus[]=side&delete_menus[]=0&delete_menus[]=missing&delete_menus[]=Main&delete_menus[]=side";
        let done = done(screen_action(writer, conn, ("delete_menus", get, "")).await);
        let success = "Selected menus have been successfully deleted.";
        assert_eq!(done.messages, [Message::Updated(success.into())]);
    })
    .await;
    checked("locations", as_is, async |writer, conn, state| {
        let post = format!(
            "menu-locations[primary]=0&menu-locations[footer]={}",
            state.side
        );
        let done = done(screen_action(writer, conn, ("locations", "", &post)).await);
        let said = Message::Updated("Menu locations updated.".into());
        assert_eq!(done.messages, [said]);
    })
    .await;
    checked("add-items", as_is, async |writer, conn, state| {
        let post = format!("menu={}&{}", state.main, boxes(&[0, 1, 2, 3, 4]));
        let done = done(screen_action(writer, conn, ("add-menu-item", "", &post)).await);
        assert_eq!(done.selected, state.main.cast_signed());
    })
    .await;
    checked("add-archive", as_is, async |writer, conn, state| {
        let archive = "[menu-item-object-id]=-9&%[menu-item-db-id]=0&%[menu-item-object]=post&%[menu-item-type]=post_type_archive&%[menu-item-title]=Post Archives&%[menu-item-url]=http://example.test/";
        let other = "[menu-item-object-id]=99999&%[menu-item-object]=thing&%[menu-item-type]=other&%[menu-item-title]=Other&%[menu-item-url]=http://example.test/";
        let items = [archive, other].into_iter().zip(1..).map(|(fields, at)| {
            let name = format!("menu-item[-{at}]");
            format!("&{name}{}", fields.replace("&%", &format!("&{name}")))
        });
        let post = format!("menu={}{}", state.side, items.collect::<String>());
        done(screen_action(writer, conn, ("add-menu-item", "", &post)).await);
    })
    .await;
    checked("update-copied", as_is, async |writer, conn, state| {
        let copy = format!("db-id={}&title=Copy&url=/copy", state.last);
        let items = posted(&[(77, &copy)]);
        let post = format!("menu={}&menu-name=Side{items}", state.side);
        done(screen_action(writer, conn, ("update", "", &post)).await);
    })
    .await;
    checked("add-locations", as_is, async |writer, conn, state| {
        let side = state.side;
        let post = format!("nav-menu-locations=Save&menu-locations[footer]=-{side}");
        done(screen_action(writer, conn, ("add-menu-item", "", &post)).await);
    })
    .await;
    checked("delete-item", as_is, async |writer, conn, state| {
        let get = format!("menu-item={}", state.child);
        let done = done(screen_action(writer, conn, ("delete-menu-item", &get, "")).await);
        let said = "The menu item has been successfully deleted.";
        assert_eq!(done.messages, [Message::Updated(said.into())]);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn items_move_as_php_moves_them() {
    let without_the_last: Prepare = |write, state| {
        Box::pin(async move {
            for id in [state.term, state.last] {
                wp_delete_post(write, &ctx(), id, true).await.unwrap();
            }
        })
    };
    /// The items of `under` put under another, by ID.
    async fn put(write: &mut Write<'_>, under: &[(u64, u64)]) {
        for (item, parent) in under {
            let parent = Value::String(parent.to_string().into_bytes());
            let key = "_menu_item_menu_item_parent";
            update_metadata(write, Meta::Post, *item, key, &parent, &Value::Null)
                .await
                .unwrap();
        }
    }
    let under_the_term: Prepare =
        |write, state| Box::pin(async move { put(write, &[(state.last, state.term)]).await });
    let under_none: Prepare =
        |write, state| Box::pin(async move { put(write, &[(state.child, 99999)]).await });
    let in_a_loop: Prepare =
        |write, state| Box::pin(async move { put(write, &[(state.page, state.child)]).await });
    let beside_none: Prepare = |write, state| {
        let under = [(state.last, state.term), (state.deep, 99999)];
        Box::pin(async move { put(write, &under).await })
    };
    type Moved = (&'static str, Prepare, &'static str, fn(&State) -> u64, bool);
    let cases: [Moved; 10] = [
        ("move-down-first", as_is, "down", |state| state.page, false),
        ("move-down-out", as_is, "down", |state| state.deep, true),
        (
            "move-down-last",
            without_the_last,
            "down",
            |state| state.deep,
            false,
        ),
        ("move-up-to-top", as_is, "up", |state| state.child, false),
        ("move-up-to-parent", as_is, "up", |state| state.deep, true),
        ("move-up-under", as_is, "up", |state| state.term, false),
        (
            "move-up-beside",
            under_the_term,
            "up",
            |state| state.last,
            false,
        ),
        (
            "move-down-orphan",
            under_none,
            "down",
            |state| state.child,
            false,
        ),
        (
            "move-down-loop",
            in_a_loop,
            "down",
            |state| state.child,
            false,
        ),
        (
            "move-up-orphan",
            beside_none,
            "up",
            |state| state.last,
            false,
        ),
    ];
    for (golden, prepare, way, item, named) in cases {
        checked(golden, prepare, async |writer, conn, state| {
            let mut get = format!("menu-item={}", item(&state));
            if named {
                get.push_str(&format!("&menu={}", state.main));
            }
            let action = format!("move-{way}-menu-item");
            let done = done(screen_action(writer, conn, (&action, &get, "")).await);
            assert_eq!(done.selected != 0, named);
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ajax_actions_are_written_as_php() {
    let described: Prepare = |write, _| {
        Box::pin(async move {
            let args = TermArgs {
                description: Some(b"It's \"news\""),
                ..TermArgs::default()
            };
            let saved = wp_update_term(write, Taxonomy::Category, 1, &args).await;
            saved.unwrap();
        })
    };
    checked("ajax-add", described, async |writer, conn, state| {
        let post = fields(&format!("menu={}&{}", state.main, boxes(&[0, 1, 2, 3, 4])));
        let asked = asked("/hs-admin/admin-ajax", &[], &post);
        let site = Unread::default();
        let answer = acted(writer, conn, (ajax_add, &site), &asked).await;
        assert!(matches!(answer, Ok(Ajax::MenuItems(ids)) if ids.len() == 3));
    })
    .await;
    checked("ajax-locations", as_is, async |writer, conn, state| {
        let post = fields(&format!("menu-locations[footer]={}", state.side));
        let asked = asked("/hs-admin/admin-ajax", &[], &post);
        let site = Unread::default();
        let answer = acted(writer, conn, (ajax_locations, &site), &asked).await;
        assert_eq!(answer.unwrap(), Ajax::Text("1".into()));
    })
    .await;
}

/// A term's description goes to the item of a box for that term, and a
/// negative ID, which is no term's, gets none.
#[tokio::test(flavor = "multi_thread")]
async fn a_negative_id_copies_no_term_s_description() {
    let _turn = turn().await;
    let _alone = hyscribe_testkit::writes::turn().await;
    let writer = writer().await;
    let write = &mut writer.begin().await.unwrap();
    let state = site(write).await;
    let args = TermArgs {
        description: Some(b"News"),
        ..TermArgs::default()
    };
    wp_update_term(write, Taxonomy::Category, 1, &args)
        .await
        .unwrap();
    let mut described = Vec::new();
    for id in ["1", "-1"] {
        let box_ = BOXES[4].replace(
            "[menu-item-object-id]=1",
            &format!("[menu-item-object-id]={id}"),
        );
        let name = "menu-item[-5]";
        let post = fields(&format!(
            "menu={}&{name}{}",
            state.main,
            box_.replace("&%", &format!("&{name}"))
        ));
        let asked = asked("/hs-admin/admin-ajax", &[], &post);
        let site = Unread::default();
        let Ok(Ajax::MenuItems(ids)) = ajax_add(write, &asked, &site).await else {
            panic!("the box was not saved");
        };
        let item = write.post(ids[0]).await.unwrap().unwrap();
        described.push(item.content);
    }
    assert_eq!(described, [b"<p>News</p>\n".to_vec(), Vec::new()]);
}

/// `run` in one write on `conn`, committed once every budget of statements
/// short of it has failed.
async fn written(
    writer: &Writer,
    conn: &mut Connection,
    run: impl AsyncFn(&mut Write<'_>) -> Result<(), Error>,
) {
    let ran = settled(async |budget| {
        let mut write = writer.begin_on(conn).await?;
        write.fail_after(budget);
        run(&mut write).await?;
        write.commit().await.map_err(Error::from)
    });
    ran.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_come_and_go_in_menus_as_php() {
    let prepare: Prepare = |write, state| {
        Box::pin(async move {
            let args = PostArgs {
                post_type: "page".into(),
                title: b"A new page".to_vec(),
                status: "draft".into(),
                ..PostArgs::default()
            };
            let ctx = ctx();
            let page = wp_insert_post(write, &ctx, args).await.unwrap();
            let third = wp_update_nav_menu_object(write, 0, b"Third").await.unwrap();
            let item = MenuItem {
                kind: b"post_type".to_vec(),
                object: b"page".to_vec(),
                object_id: Value::Int(page.cast_signed()),
                ..MenuItem::default()
            };
            let menu = (third.cast_signed(), 0);
            wp_update_nav_menu_item(write, &ctx, menu, &item)
                .await
                .unwrap();
            let (main, side) = (state.main, state.side);
            let menus = format!(
                "a:1:{{s:8:\"auto_add\";a:4:{{i:0;i:{main};i:1;i:999;i:2;i:{third};i:3;i:{side};}}}}"
            );
            let menus = serialized(&menus);
            update_option(write, "nav_menu_options", &menus, None)
                .await
                .unwrap();
            state.more = vec![page];
        })
    };
    checked("page-added", prepare, async |writer, conn, state| {
        let page = state.more[0];
        written(writer, conn, async |write| {
            wp_publish_post(write, &ctx(), page, None).await
        })
        .await;
    })
    .await;
    checked("page-deleted", as_is, async |writer, conn, _| {
        written(writer, conn, async |write| {
            wp_delete_post(write, &ctx(), 2, true).await.map(drop)
        })
        .await;
    })
    .await;
    let another_default: Prepare = |write, state| {
        Box::pin(async move {
            let args = TermArgs::default();
            let other = wp_insert_term(write, Taxonomy::Category, b"Other", &args).await;
            let other = Value::Int(other.unwrap().term_id.cast_signed());
            let set = update_option(write, "default_category", &other, None).await;
            set.unwrap();
            let item = MenuItem {
                kind: b"taxonomy".to_vec(),
                object: b"post_tag".to_vec(),
                object_id: Value::Int(1),
                publish: true,
                ..MenuItem::default()
            };
            let menu = (state.side.cast_signed(), 0);
            let added = wp_update_nav_menu_item(write, &ctx(), menu, &item).await;
            added.unwrap();
        })
    };
    checked("term-deleted", another_default, async |writer, conn, _| {
        written(writer, conn, async |write| {
            let deleted = wp_delete_term(write, Taxonomy::Category, 1).await;
            deleted.map(drop).map_err(Error::from)
        })
        .await;
    })
    .await;
    let old: Prepare = |write, state| {
        Box::pin(async move {
            state.more = orphans(write, &[2, 4]).await;
            let old = Value::String(b"1000000000".to_vec());
            let key = "_menu_item_orphaned";
            let set = update_metadata(write, Meta::Post, state.more[0], key, &old, &Value::Null);
            set.await.unwrap();
        })
    };
    checked("orphans", old, async |writer, conn, _| {
        written(writer, conn, async |write| {
            delete_orphaned_menu_items(write, &ctx()).await
        })
        .await;
    })
    .await;
}

/// What the screen's fields and menus gone by say, and what writes nothing.
#[tokio::test(flavor = "multi_thread")]
async fn what_an_action_refuses() {
    let _turn = turn().await;
    let _alone = hyscribe_testkit::writes::turn().await;
    let writer = writer().await;
    let write = &mut writer.begin().await.unwrap();
    let state = site(write).await;
    let ctx = ctx();
    let item = MenuItem::default();
    let main = state.main.cast_signed();
    let refused = wp_update_nav_menu_item(write, &ctx, (main, 2), &item).await;
    assert!(matches!(refused, Err(MenuError::NotAnItem)));
    let refused = wp_update_nav_menu_item(write, &ctx, (999, 0), &item).await;
    let said = message(refused.unwrap_err()).unwrap();
    assert_eq!(said, "Invalid menu ID.");
    // An item posted under an ID of its own that is no item's says so.
    let post = fields("menu-item-db-id[2]=2&menu-item-title[2]=Page");
    let errors = menus::update_menu_items(write, &ctx, main, &post)
        .await
        .unwrap();
    let said: Vec<String> = errors
        .into_iter()
        .map(|err| message(err).unwrap())
        .collect();
    assert_eq!(said, ["The given object ID is not that of a menu item."]);
    let empty = wp_update_nav_menu_object(write, 0, b"").await.unwrap_err();
    assert_eq!(message(empty).unwrap(), "A name is required for this term.");
    let errors = menus::update_menu_items(write, &ctx, 999, &post)
        .await
        .unwrap();
    assert!(matches!(errors[..], [MenuError::NotAnItem]));
    // New pages go to the menu after the ones kept under other keys.
    let kept = format!(
        "a:1:{{s:8:\"auto_add\";a:2:{{s:1:\"x\";i:{};i:4;i:999;}}}}",
        state.side
    );
    let kept = serialized(&kept);
    update_option(write, "nav_menu_options", &kept, None)
        .await
        .unwrap();
    let post = fields("auto-add-pages=1");
    menus::update_menu_items(write, &ctx, main, &post)
        .await
        .unwrap();
    let kept = hyscribe_write::options::get_option(write, "nav_menu_options")
        .await
        .unwrap();
    let side = state.side.cast_signed();
    let menus_kept = vec![
        (Key::String(b"x".to_vec()), Value::Int(side)),
        (Key::Int(5), Value::Int(main)),
    ];
    assert_eq!(kept.get_str("auto_add"), Some(&Value::Array(menus_kept)));
    // An item moved in a menu that is gone has no place there.
    let orphan = orphans(write, &[2]).await[0].cast_signed();
    for way in [Move::Up, Move::Down] {
        menus::move_menu_item(write, &ctx, (orphan, Some(999)), way)
            .await
            .unwrap();
        menus::move_menu_item(write, &ctx, (orphan, None), way)
            .await
            .unwrap();
    }
    // A menu is found by the ID, else by the slug, else by the name it is.
    let numbered = wp_update_nav_menu_object(write, 0, b"4321").await.unwrap();
    wp_update_term(
        write,
        Taxonomy::NavMenu,
        numbered,
        &TermArgs {
            name: Some(b"8765"),
            ..TermArgs::default()
        },
    )
    .await
    .unwrap();
    for (id, found) in [
        (4321, true),
        (8765, true),
        (0, false),
        (-main, false),
        (77, false),
    ] {
        let menu = menu_object(write, id).await.unwrap();
        assert_eq!(
            menu.map(|menu| menu.term_id),
            found.then_some(numbered),
            "{id}"
        );
    }
    // Items of a menu that is not there are not saved, and a post that is
    // no item neither moves nor goes.
    let form = fields(&boxes(&[2]));
    let items = hyscribe_phpser::lookup(&form, "menu-item").unwrap();
    let items = items.as_array().unwrap();
    assert!(
        wp_save_nav_menu_items(write, &ctx, 999, items)
            .await
            .unwrap()
            .is_empty()
    );
    let page = [(
        Key::Int(2),
        fields("menu-item-db-id=2&menu-item-object-id=2&menu-item-type=post_type"),
    )];
    let page = page.map(|(at, fields)| (at, Value::Array(fields)));
    let saved = wp_save_nav_menu_items(write, &ctx, 0, &page).await;
    assert!(saved.unwrap().is_empty());
    assert!(!menus::delete_menu_item(write, &ctx, 2).await.unwrap());
    assert!(!menus::delete_menu_item(write, &ctx, -1).await.unwrap());
    for item in [2, 0] {
        menus::move_menu_item(write, &ctx, (item, None), Move::Up)
            .await
            .unwrap();
    }
    // Creating a menu for a location the theme did not register leaves the
    // locations as they were.
    let post = fields("menu=0&menu-name=Placed&use-location=nope");
    let asked = asked("/hs-admin/nav-menus", &[], &post);
    let unread = Unread::default();
    let outcome = update(write, &asked, &unread).await.ok().unwrap();
    assert!(redirect_to_menu(&outcome), "{outcome:?}");
    let theme = ("twentytwentyfive", "Twenty Twenty-Five");
    let locations = nav_menu_locations(write, theme).await.unwrap();
    let expected = [(Key::String(b"primary".to_vec()), Value::Int(main))];
    assert_eq!(locations, expected);
}

/// `$_REQUEST` is what was sent: a `menu` that `nav-menu-data` holds does
/// not take the place of the one the nonce of the request was made for.
#[tokio::test(flavor = "multi_thread")]
async fn the_request_is_not_the_expanded_form() {
    let _turn = turn().await;
    let _alone = hyscribe_testkit::writes::turn().await;
    let writer = writer().await;
    let write = &mut writer.begin().await.unwrap();
    let state = site(write).await;
    let get = fields(&format!("menu={}", state.main));
    let data = format!(
        "[{{\"name\":\"menu\",\"value\":\"{}\"}},{{\"name\":\"menu-item\",\"value\":\"{}\"}}]",
        state.side, state.child
    );
    let post = vec![(
        Key::String(b"nav-menu-data".to_vec()),
        Value::String(data.into_bytes()),
    )];
    let form = wp_expand_nav_menu_post_data(&post);
    let asked = Asked {
        form: Some(&form),
        ..asked("/hs-admin/nav-menus", &get, &post)
    };
    assert_eq!(
        asked.request("menu").map(Value::to_int),
        Some(state.main.cast_signed())
    );
    assert_eq!(int(&asked, "menu-item"), 0);
    assert_eq!(
        asked.post("menu").map(Value::to_int),
        Some(state.side.cast_signed())
    );
    let unread = Unread::default();
    delete(write, &asked, &unread).await.ok().unwrap();
    assert!(
        write
            .term_in("nav_menu", state.main)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        write
            .term_in("nav_menu", state.side)
            .await
            .unwrap()
            .is_some()
    );
}
