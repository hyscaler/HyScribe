// SPDX-License-Identifier: AGPL-3.0-or-later

//! The screens WordPress 7.2 builds with its boot package: the Font Library
//! (`font-library.php`) and Connectors (`options-connectors.php`). Each
//! prints a mount point and a script that starts `@wordpress/boot` over the
//! routes of its page; the data of those routes, from the build's route
//! registry and asset files, is exported by `reference/wordpress/export.sh`.

use std::sync::OnceLock;

use hyscribe_phpser::{Key, Value, json_decode, json_encode};
use hyscribe_render::head::{PageModule, json_hex_tag};

use crate::assets::{Assets, locale_data_call};
use crate::look;
use crate::menu::Screen;
use crate::page::{Extras, Page, Request, admin_page_with, object, text as page_text};
use crate::plugins::active_plugins;
use crate::posts::PostsSite;
use crate::text;

/// The boot module and the routes of the built screens.
const BUILD: &[u8] = include_bytes!("../../../wordpress/wp-includes/build-pages.json");

/// `wp-includes/build/`, below the site's address.
const BUILD_URL: &str = "/wp-includes/build/";

/// The critical styles each screen prints before its mount point.
const CRITICAL: &str = include_str!("boot/critical.html");

/// The paths a boot screen preloads, as `wp_*_preload_data()` lists them.
const PRELOADS: [(&str, &str); 2] = [
    (
        "GET",
        "/?_fields=description,generate_animated_image_subsizes,gmt_offset,home,image_max_bit_depth,image_sizes,image_size_threshold,image_strip_meta,name,site_icon,site_icon_url,site_logo,timezone_string,url,page_for_posts,page_on_front,show_on_front",
    ),
    ("OPTIONS", "/wp/v2/settings"),
];

/// The preloads of `screen`, in the form the REST answers take: the paths
/// `wp_*_preload_data()` lists, and the Connectors' own, which
/// `_wp_connectors_preload_paths()` appends. `plugins` leaves out those of
/// the plugins route, which a site with no plugins REST endpoint cannot
/// answer.
pub fn preload_paths(screen: Boot, plugins: bool) -> Vec<(&'static str, String)> {
    let mut paths: Vec<(&'static str, String)> = PRELOADS
        .iter()
        .map(|(method, path)| (*method, (*path).to_string()))
        .collect();
    if screen == Boot::Connectors {
        paths.push(("GET", "/wp/v2/settings".into()));
    }
    if screen == Boot::Connectors && plugins {
        paths.push(("OPTIONS", "/wp/v2/plugins".into()));
        paths.push(("GET", "/wp/v2/plugins/ai/ai?context=edit".into()));
        for connector in CONNECTORS {
            let file = connector.plugin;
            let basename = file.strip_suffix(".php").unwrap_or(file);
            paths.push(("GET", format!("/wp/v2/plugins/{basename}?context=edit")));
        }
    }
    paths
}

/// A screen of the boot package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Boot {
    /// `font-library.php`.
    FontLibrary,
    /// `options-connectors.php`.
    Connectors,
}

impl Boot {
    /// The page's slug in the build, which names its handles.
    fn slug(self) -> &'static str {
        match self {
            Boot::FontLibrary => "font-library",
            Boot::Connectors => "options-connectors",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Boot::FontLibrary => "Fonts",
            Boot::Connectors => "Connectors",
        }
    }

    fn parent_file(self) -> &'static str {
        match self {
            Boot::FontLibrary => "themes.php",
            Boot::Connectors => "options-general.php",
        }
    }
}

/// The build data, parsed once.
fn build() -> &'static Value {
    static BUILD_DATA: OnceLock<Value> = OnceLock::new();
    BUILD_DATA.get_or_init(|| json_decode(BUILD).unwrap_or_default())
}

/// A module's dependencies as the build lists them: ID and import type.
fn dependencies(entry: Option<&Value>) -> Vec<(String, String)> {
    entry
        .and_then(|entry| entry.get_str("module_dependencies"))
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .map(|(_, module)| {
            let field = |name: &str| {
                text(
                    &module
                        .get_str(name)
                        .map(Value::to_php_string)
                        .unwrap_or_default(),
                )
            };
            (field("id"), field("import"))
        })
        .collect()
}

fn version(entry: Option<&Value>) -> Option<String> {
    entry
        .and_then(|entry| entry.get_str("version"))
        .filter(|version| !matches!(version, Value::Bool(false)))
        .map(|version| text(&version.to_php_string()))
}

/// The routes of `screen` in registration order.
fn routes(screen: Boot) -> Vec<&'static Value> {
    build()
        .get_str("routes")
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .map(|(_, route)| route)
        .filter(|route| {
            route.get_str("page").map(Value::to_php_string) == Some(screen.slug().into())
        })
        .collect()
}

/// A route's module IDs, `wp/routes/<name>/route` and `.../content`.
fn route_module(route: &Value, kind: &str) -> String {
    let name = route
        .get_str("name")
        .map(Value::to_php_string)
        .unwrap_or_default();
    format!("wp/routes/{}/{kind}", text(&name))
}

/// The modules the build registers for `screen`: each route's and its
/// content's, and the page's own, which depends on them.
fn modules(screen: Boot, data: Option<Value>) -> Vec<PageModule> {
    let mut own = Vec::new();
    let mut needs = vec![("@wordpress/boot".to_string(), "static".to_string())];
    for route in routes(screen) {
        for (kind, import) in [("route", "static"), ("content", "dynamic")] {
            let Some(entry) = route.get_str(kind) else {
                continue;
            };
            let id = route_module(route, kind);
            needs.push((id.clone(), import.to_string()));
            own.push(PageModule {
                src: format!(
                    "{BUILD_URL}routes/{}/{kind}.min.js",
                    text(
                        &route
                            .get_str("name")
                            .map(Value::to_php_string)
                            .unwrap_or_default()
                    )
                ),
                version: version(Some(entry)),
                dependencies: dependencies(Some(entry)),
                data: None,
                fetchpriority: "auto".into(),
                id,
            });
        }
    }
    own.push(PageModule {
        id: format!("{}-wp-admin", screen.slug()),
        src: format!("{BUILD_URL}pages/{}/loader.js", screen.slug()),
        version: None,
        dependencies: needs,
        data,
        fetchpriority: "auto".into(),
    });
    own
}

/// The routes as the page's start script gets them.
fn routes_json(screen: Boot) -> Value {
    let list = routes(screen)
        .into_iter()
        .zip(0..)
        .map(|(route, at)| {
            let mut entry = vec![(
                Key::String(b"path".to_vec()),
                route.get_str("path").cloned().unwrap_or_default(),
            )];
            for (kind, key) in [("content", "content_module"), ("route", "route_module")] {
                if route.get_str(kind).is_some() {
                    entry.push((
                        Key::String(key.into()),
                        page_text(&route_module(route, kind)),
                    ));
                }
            }
            (Key::Int(at), Value::Array(entry))
        })
        .collect();
    Value::Array(list)
}

/// The classic scripts the boot module needs, and its version.
fn boot_scripts() -> (Vec<String>, String) {
    let boot = build().get_str("boot");
    let deps = boot
        .and_then(|boot| boot.get_str("dependencies"))
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .map(|(_, handle)| text(&handle.to_php_string()))
        .collect();
    (deps, version(boot).unwrap_or_default())
}

/// The style `wp_*_wp_admin_enqueue_scripts()` registers and enqueues: the
/// group of the registered styles that have the boot module's scripts' names.
fn prerequisite_styles(screen: Boot, assets: &mut Assets) {
    let (deps, ver) = boot_scripts();
    let handle = format!("{}-wp-admin-prerequisites", screen.slug());
    let styles: Vec<String> = deps
        .into_iter()
        .filter(|dep| assets.is(false, dep, "registered") == Some(true))
        .collect();
    assets.register_style_group(&handle, &styles, &ver);
    assets.enqueue_style(&handle);
}

/// The script `wp_*_wp_admin_enqueue_scripts()` registers and enqueues: the
/// boot module's classic dependencies, and the code that starts the app on
/// them once the page has loaded.
fn prerequisite_script(screen: Boot, assets: &mut Assets) {
    let (deps, ver) = boot_scripts();
    let handle = format!("{}-wp-admin-prerequisites", screen.slug());
    assets.register_footer_script(&handle, &deps, &ver);
    // The module sets the page's title in the browser, ending it in
    // WordPress: its wording comes before it starts, as a script's
    // translations do (ADR 0008).
    let json = look::script_translations(look::BOOT).unwrap_or_default();
    assets.add_inline_script(&handle, "before", &locale_data_call(&json));
    let start = format!(
        "( ( mountId, routes, initModules ) => {{\n\tconst run = async () => {{\n\t\tconst mod = await import( \"@wordpress/boot\" );\n\t\tmod.initSinglePage( {{ mountId, routes, initModules }} );\n\t}};\n\tif ( document.readyState === \"loading\" ) {{\n\t\tdocument.addEventListener( \"DOMContentLoaded\", run );\n\t}} else {{\n\t\trun();\n\t}}\n}} )( \"{}-wp-admin-app\", {}, [] );",
        screen.slug(),
        text(&json_hex_tag(&routes_json(screen)))
    );
    assets.add_inline_script(&handle, "after", &start);
    assets.enqueue_script(&handle);
}

/// A connector `wp_get_connectors()` lists.
struct Connector {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    kind: &'static str,
    /// The option that holds its API key.
    setting: &'static str,
    credentials: &'static str,
    /// The plugin file that provides it.
    plugin: &'static str,
}

const CONNECTORS: [Connector; 4] = [
    Connector {
        id: "akismet",
        name: "Akismet Anti-spam",
        description: "Protect your site from spam.",
        kind: "spam_filtering",
        setting: "wordpress_api_key",
        credentials: "https://akismet.com/get/",
        plugin: "akismet/akismet.php",
    },
    Connector {
        id: "anthropic",
        name: "Anthropic",
        description: "Text generation with Claude.",
        kind: "ai_provider",
        setting: "connectors_ai_anthropic_api_key",
        credentials: "https://platform.claude.com/settings/keys",
        plugin: "ai-provider-for-anthropic/plugin.php",
    },
    Connector {
        id: "google",
        name: "Google",
        description: "Text and image generation with Gemini and Imagen.",
        kind: "ai_provider",
        setting: "connectors_ai_google_api_key",
        credentials: "https://aistudio.google.com/api-keys",
        plugin: "ai-provider-for-google/plugin.php",
    },
    Connector {
        id: "openai",
        name: "OpenAI",
        description: "Text and image generation with GPT and Dall-E.",
        kind: "ai_provider",
        setting: "connectors_ai_openai_api_key",
        credentials: "https://platform.openai.com/api-keys",
        plugin: "ai-provider-for-openai/plugin.php",
    },
];

/// A connector as the Connectors screen's module is given it: the stored
/// key's presence and the extension standing in for its plugin.
fn connector(site: &dyn PostsSite, connector: &Connector) -> Value {
    let installed = site
        .plugin_files()
        .iter()
        .any(|file| file == connector.plugin);
    let active = installed
        && active_plugins(site.option("active_plugins"))
            .is_some_and(|files| files.iter().any(|file| file == connector.plugin));
    let stored = site
        .option(connector.setting)
        .is_some_and(|key| !key.is_empty());
    let authentication = object(vec![
        ("method", page_text("api_key")),
        ("settingName", page_text(connector.setting)),
        ("credentialsUrl", page_text(connector.credentials)),
        (
            "keySource",
            page_text(if stored { "database" } else { "none" }),
        ),
        ("isConnected", Value::Bool(stored)),
    ]);
    object(vec![
        ("name", page_text(connector.name)),
        ("description", page_text(connector.description)),
        ("logoUrl", Value::Null),
        ("type", page_text(connector.kind)),
        ("authentication", authentication),
        (
            "plugin",
            object(vec![
                ("file", page_text(connector.plugin)),
                ("isInstalled", Value::Bool(installed)),
                ("isActivated", Value::Bool(active)),
            ]),
        ),
    ])
}

/// What the Connectors screen's module gets with `wp_script_module_data()`.
fn connectors_data(site: &dyn PostsSite) -> Value {
    let connectors = CONNECTORS
        .iter()
        .map(|each| (each.id, connector(site, each)))
        .collect();
    object(vec![
        ("connectors", object(connectors)),
        ("isFileModDisabled", Value::Bool(true)),
    ])
}

/// `value` with the product's name in its strings: the look's gettext filter
/// (ADR 0008) names HyScribe in the descriptions an `OPTIONS` answer carries.
fn branded(value: &Value) -> Value {
    match value {
        Value::String(bytes) => {
            // `preg_replace( '/WordPress(?!\.org)/', 'HyScribe', $text )`.
            let text = String::from_utf8_lossy(bytes);
            let mut out = String::new();
            let mut rest = text.as_ref();
            while let Some((before, after)) = rest.split_once("WordPress") {
                out.push_str(before);
                out.push_str(if after.starts_with(".org") {
                    "WordPress"
                } else {
                    "HyScribe"
                });
                rest = after;
            }
            out.push_str(rest);
            Value::String(out.into_bytes())
        }
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), branded(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `preloads` as the admin prints them: the `OPTIONS` answers branded.
fn preloaded(preloads: &Value) -> Value {
    let Some(entries) = preloads.as_array() else {
        return preloads.clone();
    };
    Value::Array(
        entries
            .iter()
            .map(|(key, value)| match key {
                Key::String(name) if name == b"OPTIONS" => (key.clone(), branded(value)),
                _ => (key.clone(), value.clone()),
            })
            .collect(),
    )
}

/// The screen's page with `preloads`, the memo `preloaded()` gives; `None`
/// for a user the menu turns away.
pub fn boot_page(
    site: &dyn PostsSite,
    screen: Boot,
    preloads: &Value,
    request: &Request,
) -> Option<String> {
    let slug = screen.slug();
    let data = (screen == Boot::Connectors).then(|| connectors_data(site));
    let own = modules(screen, data);
    let queue = [format!("{slug}-wp-admin")];
    let styles = |assets: &mut Assets| prerequisite_styles(screen, assets);
    let more = |assets: &mut Assets| {
        let preload = format!(
            "wp.apiFetch.use( wp.apiFetch.createPreloadingMiddleware( {} ) );",
            text(&json_encode(&preloaded(preloads)).unwrap_or_default())
        );
        assets.add_inline_script("wp-api-fetch", "after", &preload);
        prerequisite_script(screen, assets);
    };
    let extras = Extras {
        body_class: "",
        block_editor: false,
        modules: &queue,
        own_modules: &own,
        enqueued: Some(&styles),
        assets: Some(&more),
        footer: None,
        late: None,
        callback: None,
        grid: false,
    };
    let mount = format!(
        "\t<div class=\"wrap hide-if-js\">\n\t\t<h1 class=\"wp-heading-inline\">{}</h1>\n\t\t<div class=\"notice notice-error\"><p>This screen requires JavaScript. Enable JavaScript in your browser settings and reload the page.</p></div>\t</div>\n\t\t<div id=\"{slug}-wp-admin-app\" class=\"boot-layout-container\"></div>\n\t",
        screen.title()
    );
    let mut content = CRITICAL.replace("%app%", &format!("{slug}-wp-admin-app")) + &mount;
    if screen == Boot::Connectors {
        content += crate::tools::NOTICES;
    }
    let updates = crate::appearance::updates_settings(site, None);
    let script_data = [("updates", updates)];
    let page = Page {
        screen: Screen {
            pagenow: if screen == Boot::FontLibrary {
                "font-library.php"
            } else {
                "options-connectors.php"
            },
            typenow: "",
            taxonomy: "",
            parent_file: Some(screen.parent_file()),
            submenu_file: None,
            plugin_page: None,
        },
        id: slug,
        title: screen.title(),
        help: &[],
        sidebar: "",
        screen_options: "",
        styles: &[],
        scripts: if screen == Boot::Connectors {
            &["updates"]
        } else {
            &[]
        },
        late_scripts: &[],
        script_data: if screen == Boot::Connectors {
            &script_data
        } else {
            &[]
        },
        script_after: &[],
        late_styles: &[],
        admin_head: if screen == Boot::Connectors {
            look::CONNECTORS_STYLE
        } else {
            ""
        },
        admin_footer: "",
        footer_scripts: "",
        content: &content,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    admin_page_with(site, &page, request.browser, &extras)
}

#[cfg(test)]
mod tests;
