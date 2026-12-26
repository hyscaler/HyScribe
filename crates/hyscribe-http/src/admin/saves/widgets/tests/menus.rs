// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's Menus panel over the menus of
//! `reference/writes/customize-menus.sql` and `reference/customize/menus.sql`,
//! as `reference/customize/menus-golden.sh` recorded PHP's.

use super::*;

const CHANGESET: &str = "?changeset_uuid=c0ffee00-0000-4000-8000-000000000402";

/// The site of the recordings, with the theme's two locations.
async fn menus_site(stage: &Stage, dir: &std::path::Path) -> (Arc<crate::Site>, String) {
    stage.set("-").await;
    let menus = include_str!("../../../../../../../reference/writes/customize-menus.sql");
    let menus = menus.replace("811", "801").replace("812", "802");
    let lists = include_str!("../../../../../../../reference/customize/menus.sql");
    let note = "REPLACE INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', 'menus', 'auto');";
    changed(stage, &format!("{menus}\n{lists}\n{note}")).await;
    themed(stage, dir).await
}

async fn changed(stage: &Stage, sql: &str) {
    run_sql(&stage.db, sql.into()).await.unwrap();
    hyscribe_db::cache::flush(&stage.db);
}

/// `json` with its `instanceNumber` less `own`.
fn renumbered(json: &str, own: usize) -> String {
    let (before, rest) = json.split_once("\"instanceNumber\":").unwrap_or((json, ""));
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (number, after) = rest.split_at(digits);
    match number.parse::<usize>() {
        Ok(number) => format!("{before}\"instanceNumber\":{}{after}", number - own),
        Err(_) => json.into(),
    }
}

/// The lines of `reference/customize/menus.php` for `page`.
///
/// The test theme's own panel, sections and control, which PHP's run had not,
/// are left out, and what comes after them numbered as without them.
fn lines(page: &str) -> Vec<String> {
    let mut seen = Vec::new();
    let own = page.matches("c[\"hyscribe_").count();
    for (mark, kind) in [("s[\"", "setting"), ("c[\"", "control")] {
        seen.extend(page.lines().filter_map(|line| {
            let (id, json) = line.trim_start().strip_prefix(mark)?.split_once("\"] = ")?;
            let json = json.strip_suffix(';')?;
            id.starts_with("nav_menu").then(|| {
                let own = if kind == "control" { own } else { 0 };
                format!("{kind}\t{id}\t{}", renumbered(json, own))
            })
        }));
    }
    let var = |name: &str| {
        let (_, rest) = page.split_once(&format!("var {name} = ")).unwrap();
        rest.split(";\n").next().unwrap().to_string()
    };
    let encoded = |value: &Value| text(&json_encode(value).unwrap()).replace("\\/", "/");
    let pane = json_decode(var("_wpCustomizeSettings").as_bytes()).unwrap();
    let part = |name: &str| pane.get_str(name).unwrap().as_array().unwrap().to_vec();
    let is_own = |key: &Key| key.to_php_string().starts_with(b"hyscribe_");
    let own = |name: &str| part(name).iter().filter(|(key, _)| is_own(key)).count();
    let keys = |name: &str| {
        let keys = part(name).into_iter().filter(|(key, _)| !is_own(key));
        let keys = keys.map(|(key, _)| key.to_php_string());
        let keys = (0..).map(Key::Int).zip(keys.map(Value::String));
        encoded(&Value::Array(keys.collect()))
    };
    let at = |path: &[&str]| encoded(pane.get_path(path).unwrap());
    seen.push(format!(
        "panel\tnav_menus\t{}",
        renumbered(&at(&["panels", "nav_menus"]), own("panels"))
    ));
    for (id, section) in part("sections") {
        if section.get_str("panel").and_then(Value::as_bytes) == Some(b"nav_menus") {
            let id = text(&id.to_php_string());
            let section = renumbered(&encoded(&section), own("sections"));
            seen.push(format!("section\t{id}\t{section}"));
        }
    }
    let blogname = page.lines().find_map(|line| {
        let json = line.trim_start().strip_prefix("c[\"blogname\"] = ")?;
        json_decode(json.strip_suffix(';')?.as_bytes())
    });
    let number = "instanceNumber";
    let control = encoded(blogname.unwrap().get_str(number).unwrap());
    let widgets = at(&["panels", "widgets", number]);
    let title = at(&["sections", "title_tagline", number]);
    let id = "tmpl-customize-control-nav_menu_locations-content";
    let (_, template) = page.split_once(&format!("id=\"{id}\">\n")).unwrap();
    let template = template.split("</script>").next().unwrap();
    seen.extend([
        format!("order\tpanels\t{}", keys("panels")),
        format!("order\tsections\t{}", keys("sections")),
        format!("order\tnonces\t{}", keys("nonce")),
        format!("instance\tpanel widgets\t{widgets}"),
        format!("instance\tsection title_tagline\t{title}"),
        format!("instance\tcontrol blogname\t{control}"),
        format!("data\t-\t{}", var("_wpCustomizeNavMenusSettings")),
        format!(
            "template\tlocations\t{}",
            encoded(&Value::String(template.into()))
        ),
    ]);
    seen
}

/// Where two lines part, and what each holds there.
fn apart(ours: &str, php: &str) -> String {
    let same = ours.bytes().zip(php.bytes()).take_while(|(a, b)| a == b);
    let from = same.count().saturating_sub(80);
    let near = |line: &str| {
        let line = &line.as_bytes()[from.min(line.len())..];
        String::from_utf8_lossy(&line[..line.len().min(400)]).into_owned()
    };
    format!("  ours: {}\n  php:  {}", near(ours), near(php))
}

/// What the page holds of the menus, as stored and with a changeset of them.
#[tokio::test(flavor = "multi_thread")]
async fn the_menus_panel_is_php_s() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = menus_site(&stage, dir.path()).await;
    let golden = include_str!("../../../../../tests/golden/customize-menus.tsv");
    let status = |status: &str| {
        format!(
            "UPDATE wp_posts SET post_status = '{status}' WHERE post_type = 'customize_changeset'"
        )
    };
    let mut failures = Vec::new();
    for (case, query, state) in [("stored", "", "trash"), ("changeset", CHANGESET, "draft")] {
        changed(&stage, &status(state)).await;
        let uri = format!("/hs-admin/customize{query}");
        let answer = live(&site, &uri, &cookies, None).await;
        assert_eq!(answer.status(), 200, "{case}");
        let seen = lines(&page_of(answer).await);
        let php = golden
            .lines()
            .filter_map(|line| line.strip_prefix(case)?.strip_prefix('\t'));
        let php: Vec<&str> = php.collect();
        for (ours, php) in seen.iter().zip(&php) {
            if ours != php {
                failures.push(format!("{case}\n{}", apart(ours, php)));
            }
        }
        assert_eq!(seen.len(), php.len(), "{case}\n{}", failures.join("\n"));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// `name=value&...` with its values encoded, a `&amp;` part of its value.
fn form(body: &str) -> String {
    let body = body.replace("&amp;", "%amp%");
    let pairs = body.split('&').map(|pair| {
        let (name, value) = pair.split_once('=').unwrap();
        let value = value.replace("%amp%", "&amp;");
        let value = text(&hyscribe_phpser::urlencode(value.as_bytes()));
        format!("{name}={value}")
    });
    pairs.collect::<Vec<_>>().join("&")
}

/// The ID of the post an answer says it made as `%id%`, in its address too.
fn without_ids(body: &str) -> String {
    let made = body.split_once("\"post_id\":");
    let id = made.and_then(|(_, rest)| rest.split(',').next());
    id.map_or(body.into(), |id| body.replace(id, "%id%"))
}

/// The panel's three Ajax actions, for each case of
/// `reference/customize/menus-ajax.list`.
#[tokio::test(flavor = "multi_thread")]
async fn the_menus_panel_s_requests_are_php_s() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = menus_site(&stage, dir.path()).await;
    let cases = include_str!("../../../../../../../reference/customize/menus-ajax.list");
    let golden = include_str!("../../../../../tests/golden/customize-menus-ajax.tsv");
    let mut golden = golden.lines();
    let mut failures = Vec::new();
    for case in cases.lines().filter(|line| !line.starts_with('#')) {
        let case: Vec<&str> = case.split('\t').collect();
        let [name, role, state, nonce, action, body] = case[..] else {
            panic!("{case:?}");
        };
        let php: Vec<&str> = golden.next().unwrap().splitn(3, '\t').collect();
        assert_eq!(php[0], name);
        let front = |on: [&str; 3]| {
            let names = ["show_on_front", "page_on_front", "page_for_posts"];
            let set = names.iter().zip(on).map(|(name, value)| {
                format!(
                    "UPDATE wp_options SET option_value = '{value}' WHERE option_name = '{name}';"
                )
            });
            set.collect::<String>()
        };
        let on = match state {
            "front" => ["page", "2", "9301"],
            _ => ["posts", "0", "0"],
        };
        let caps = format!(
            "UPDATE wp_usermeta SET meta_value = 'a:1:{{s:{}:\"{role}\";b:1;}}' \
            WHERE user_id = 1 AND meta_key = 'wp_capabilities';",
            role.len()
        );
        changed(&stage, &(front(on) + &caps)).await;
        let signed = match nonce {
            "valid" => {
                let nonce = session_nonce(&site, &cookies, "customize-menus").await;
                format!("&customize-menus-nonce={nonce}")
            }
            "wrong" => "&customize-menus-nonce=0000000000".into(),
            _ => String::new(),
        };
        let preview = "preview-customize_hyscribe-theme";
        let preview = session_nonce(&site, &cookies, preview).await;
        let body = form(&body.replace("%preview%", &preview));
        let body = format!("action={action}&wp_customize=on{signed}&{body}");
        let answer = live(&site, "/hs-admin/admin-ajax", &cookies, Some(body)).await;
        let status = answer.status().as_u16().to_string();
        let ours = without_ids(&page_of(answer).await);
        if (status.as_str(), ours.as_str()) != (php[1], php[2]) {
            let apart = apart(&ours, php[2]);
            failures.push(format!("{name} {status} {}\n{apart}", php[1]));
        }
    }
    assert_eq!(golden.next(), None);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The posts made for a changeset's menus are listed while it is open: from
/// the changeset named, and not once it is published.
#[tokio::test(flavor = "multi_thread")]
async fn a_published_changeset_adds_nothing_to_the_lists() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = menus_site(&stage, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, "customize-menus").await;
    for (status, listed) in [("draft", true), ("publish", false), ("trash", false)] {
        let sql = format!("UPDATE wp_posts SET post_status = '{status}' WHERE ID = 9411;");
        changed(&stage, &sql).await;
        let body = format!(
            "action=load-available-menu-items-customizer&wp_customize=on\
            &customize-menus-nonce={nonce}&type=post_type&object=page\
            &customize_changeset_uuid=c0ffee00-0000-4000-8000-000000000401"
        );
        let answer = live(&site, "/hs-admin/admin-ajax", &cookies, Some(body)).await;
        let page = page_of(answer).await;
        assert!(page.contains("\"success\":true"), "{page}");
        assert_eq!(
            page.contains("Created listed page"),
            listed,
            "{status}: {page}"
        );
    }
}

/// The themes' panel and section are numbered after the Widgets panel and its
/// sidebars, which PHP makes first where the theme has them.
#[tokio::test(flavor = "multi_thread")]
async fn the_themes_panel_follows_the_widgets_one() {
    let _saves = SAVES.lock().await;
    let stage = Stage::new().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = menus_site(&stage, dir.path()).await;
    let page = page_of(live(&site, "/hs-admin/customize", &cookies, None).await).await;
    let sidebars = page.matches(":{\"id\":\"sidebar-widgets-").count();
    assert!(sidebars > 0);
    for (panel, number) in [
        ("widgets", 1),
        ("themes", 2),
        ("installed_themes", sidebars + 1),
    ] {
        let (_, json) = page
            .split_once(&format!("\"{panel}\":{{\"id\":\"{panel}\""))
            .unwrap();
        let (_, json) = json.split_once("\"instanceNumber\":").unwrap();
        assert!(
            json.starts_with(&format!("{number},")),
            "{panel}: {json:.40}"
        );
    }
}
