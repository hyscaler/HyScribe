// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the preview tells its frame of the widgets and menus, and how it
//! refreshes them by themselves, held to what PHP answers:
//! `reference/customize-preview/panels-golden.sh`.

use super::refresh::form;
use super::*;

async fn panels_world(note: &str, extra: &str) -> World {
    let widgets = include_str!("../../../../../../../reference/customize-preview/widgets.sql");
    let menus = include_str!("../../../../../../../reference/writes/customize-menus.sql");
    // The oracle's: a term's two IDs are the same.
    let menus = menus
        .replace("(811, 80", "(801, 80")
        .replace("(812, 80", "(802, 80")
        .replace(", 811, 0)", ", 801, 0)")
        .replace(", 812, 0)", ", 802, 0)");
    let note = format!(
        "INSERT INTO wp_options (option_name, option_value, autoload) \
         VALUES ('ext_note', '{note}', 'on');"
    );
    world_over(&format!("{widgets}{menus}{note}{extra}"), false).await
}

/// The text of `page` between `start` and the next `end`, `-` for none.
fn between<'a>(page: &'a str, start: &str, end: &str) -> &'a str {
    let found = page.split_once(start);
    let found = found.and_then(|(_, rest)| rest.split_once(end));
    found.map_or("-", |(found, _)| found)
}

fn read(json: &str) -> Value {
    hyscribe_phpser::json_decode(json.as_bytes()).unwrap()
}

/// The entries of an object, sorted, without the test theme's own.
fn entries(value: &Value) -> Vec<(String, Value)> {
    let entries = value.as_array().unwrap_or_default().iter();
    let entries = entries.map(|(key, value)| {
        let key = String::from_utf8(key.to_php_string()).unwrap();
        (key, value.clone())
    });
    let own = |id: &String| id.starts_with("hyscribe_") || id == "ext_note";
    let mut entries: Vec<_> = entries.filter(|(id, _)| !own(id)).collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

/// Whether a line of the settings' values is the Menus or Widgets panel's.
fn of_panels(line: &str) -> bool {
    let ids = ["nav_menu", "widget_", "sidebars_widgets"];
    ids.iter().any(|id| line.starts_with(&format!("v[\"{id}")))
}

/// What the golden keeps of a page, one part a line. Core's own sections and
/// controls are named here whether the theme supports them or not, and are
/// left out where `php` lacks them.
fn parts(page: &str, php: &str) -> Vec<String> {
    let body = match page.contains(">front") {
        true => between(page, ">front", "</body>"),
        false => "",
    };
    let body = body.split("<script").next().unwrap_or_default();
    let settings = read(between(page, "var _wpCustomizeSettings = ", ";\n"));
    let active = ["activePanels", "activeSections", "activeControls"];
    let active = active.map(|name| {
        let mut ours = entries(settings.get_str(name).unwrap());
        let panels = ["nav_menu", "widget", "sidebar", "add_menu", "menu_loc"];
        ours.retain(|(id, _)| {
            let panels = panels.iter().any(|start| id.starts_with(start));
            panels || php.contains(&format!("\"{id}\""))
        });
        ours
    });
    let nonces = settings.get_str("nonce").unwrap().as_array().unwrap();
    let nonces = nonces
        .iter()
        .map(|(name, _)| String::from_utf8(name.to_php_string()).unwrap());
    let mut values: Vec<&str> = page
        .lines()
        .map(str::trim_start)
        .filter(|line| line.starts_with("v["))
        .filter(|line| of_panels(line))
        .map(|line| line.trim_end_matches(';'))
        .collect();
    values.sort_unstable();
    let ids = page.split("<script").skip(1).filter_map(|tag| {
        let (_, rest) = tag.split('>').next()?.split_once("id=\"")?;
        rest.split('"')
            .next()
            .filter(|id| id.starts_with("customize-"))
    });
    vec![
        body.trim_end().replace('\n', "~").replace('\t', " "),
        format!("{active:?}"),
        nonces.collect::<Vec<_>>().join(" "),
        values.join("\n"),
        between(page, "var _wpWidgetCustomizerPreviewSettings = ", ";\n").to_string(),
        between(page, "var _wpCustomizePreviewNavMenusExports = ", ";\n").to_string(),
        ids.collect::<Vec<_>>().join(" "),
    ]
}

/// PHP's parts of a page as [`parts`] gives ours: the panels, sections and
/// controls and the settings sorted.
fn php_parts(seen: &[&str]) -> Vec<String> {
    let mut parts: Vec<String> = seen.iter().map(|part| (*part).to_string()).collect();
    let active = read(seen[1]);
    let active: Vec<_> = active
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, list)| entries(list))
        .collect();
    parts[1] = format!("{active:?}");
    let values = seen[3].trim_start_matches("v[").split("~v[");
    let values = values.map(|value| format!("v[{value}"));
    let mut values: Vec<String> = values.filter(|line| of_panels(line)).collect();
    values.sort_unstable();
    parts[3] = values.join("\n");
    parts
}

/// Where `ours` and `php` part, with what is around it.
fn differing(ours: &str, php: &str) -> String {
    let same = ours
        .bytes()
        .zip(php.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    let from = same.saturating_sub(80);
    let cut = |text: &str| {
        let bytes = text.as_bytes();
        let end = bytes.len().min(same + 200);
        String::from_utf8_lossy(bytes.get(from..end).unwrap_or_default()).into_owned()
    };
    format!("  ours ...{}\n  php  ...{}\n", cut(ours), cut(php))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_panels_are_told_and_refreshed_as_php_does() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let cases = include_str!("../../../../../../../reference/customize-preview/panels.list");
    let golden = include_str!("../../../../../tests/golden/customize-preview-panels.tsv");
    let cases: Vec<Vec<&str>> = cases
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(cases.len() + 2, golden.lines().count());
    let mut wrong = Vec::new();
    for (note, refresh) in [("menus", "no"), ("panels", "yes")] {
        let world = panels_world(note, "").await;
        let admin = world.login("admin").await;
        let nonce = world.nonce(&admin, 1).await;
        for (case, seen) in cases.iter().zip(golden.lines()) {
            let seen: Vec<&str> = seen.split('\t').collect();
            assert_eq!(case[0], seen[0]);
            if case[1] != refresh {
                continue;
            }
            let page = seen[1] == "page";
            let response = match page {
                true => world.preview_at(case[2], &admin, case[3], &nonce).await,
                false => {
                    let uri = format!("/?{}&customize_changeset_uuid={UUID}", case[2]);
                    let body = form(case[3], Some(seen[1]), &nonce);
                    world.ask(Method::POST, &uri, &admin, body).await
                }
            };
            assert_eq!(response.status().as_u16().to_string(), seen[2]);
            let body = page_of(response).await;
            let (ours, php) = match page {
                true => (parts(&body, seen[4]), php_parts(&seen[3..])),
                false => {
                    let ours = body.replace(",\"hyscribe\":0", "");
                    (vec![ours], vec![seen[3].to_string()])
                }
            };
            for (at, (ours, php)) in ours.iter().zip(&php).enumerate() {
                if ours != php {
                    wrong.push(format!("{} part {at}\n{}", case[0], differing(ours, php)));
                }
            }
        }
        // The controls frame sends what is refreshed by itself.
        let name = if refresh == "yes" {
            "pane-refresh\t"
        } else {
            "pane\t"
        };
        let seen = golden.lines().find_map(|line| line.strip_prefix(name));
        let seen = read(seen.unwrap().rsplit('\t').next().unwrap());
        let page = page_of(world.get("/hs-admin/customize", &admin).await).await;
        let told = read(between(&page, "var _wpCustomizeWidgetsSettings = ", ";\n"));
        let told = told.get_str("selectiveRefreshableWidgets").unwrap();
        assert_eq!(Some(told), seen.get(&Key::Int(1)), "{note}");
        let settings = page.lines().filter_map(|line| {
            let (id, json) = line
                .trim_start()
                .strip_prefix("s[\"")?
                .split_once("\"] = ")?;
            let ours = id.starts_with("widget_") || id.starts_with("sidebars_widgets");
            let transport = read(json.strip_suffix(';')?).get_str("transport").cloned();
            ours.then(|| (Key::String(id.into()), transport.unwrap()))
        });
        let settings = Value::Array(settings.collect());
        assert_eq!(
            entries(&settings),
            entries(seen.get(&Key::Int(0)).unwrap()),
            "{note}"
        );
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A menu whose signature is no text renders nothing, where PHP ends the
/// request with a fatal error.
#[tokio::test(flavor = "multi_thread")]
async fn a_menu_signed_by_a_number_renders_nothing() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = panels_world("menus", "").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let id = format!("nav_menu_instance[{}]", "0f".repeat(16));
    let body = form(
        "{}",
        Some(&format!(r#"{{"{id}":[{{"args_hmac":5}}]}}"#)),
        &nonce,
    );
    let uri = format!("/?x=1&customize_changeset_uuid={UUID}");
    let response = world.ask(Method::POST, &uri, &admin, body).await;
    assert_eq!(response.status(), 200);
    let answer = page_of(response).await;
    let contents = format!(r#"{{"success":true,"data":{{"contents":{{"{id}":[false]}}"#);
    assert!(answer.starts_with(&contents), "{answer}");
}

/// The scripts of `reference/customize/hooks.php` a theme enqueues on the
/// preview's hook, in the lines of `reference/customize/hooks-golden.sh`.
#[tokio::test(flavor = "multi_thread")]
async fn the_preview_fires_its_hook() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let world = panels_world("customizer", "").await;
    let admin = world.login("admin").await;
    let nonce = world.nonce(&admin, 1).await;
    let page = page_of(world.preview_at("page_id=2", &admin, "{}", &nonce).await).await;
    assert!(page.contains("<!--previewed-->"), "{page}");
    assert_eq!(
        page.matches("id=\"hyscribe-preview-js\"").count(),
        1,
        "{page}"
    );
    let at = |id: &str| page.find(&format!("id=\"{id}-js\"")).unwrap();
    assert!(at("customize-preview") < at("hyscribe-preview"));
    let page = page_of(world.get("/?page_id=2", &admin).await).await;
    assert!(!page.contains("previewed-->") && !page.contains("hyscribe-preview"));
}
