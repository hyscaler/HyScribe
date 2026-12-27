// SPDX-License-Identifier: AGPL-3.0-or-later

//! A custom header's tags in the states `theme-tags-twentytwentyone.tsv`
//! records PHP's answers for: no support, the theme's defaults, the header
//! removed, an image of the customizer, a scheme-relative one, a bad one and
//! the video states.

use hyscribe_phpser::encode;

use super::*;

type State = (&'static str, Vec<(char, &'static str, &'static str)>);

/// The answers of each state: the tag as printed (`P`), as a boolean (`B`)
/// or as a serialized value (`S`), and PHP's answer.
fn recorded() -> Vec<State> {
    vec![
        (
            "none",
            vec![
                ('S', "get_header_image", "b:0;"),
                ('B', "has_header_image", "false"),
                ('S', "get_header_textcolor", "b:0;"),
                ('B', "display_header_text", "false"),
                ('P', "header_image", ""),
                ('P', "header_textcolor", ""),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":5:{s:3:\"url\";s:0:\"\";s:13:\"thumbnail_url\";s:0:\"\";s:5:\"width\";i:0;s:6:\"height\";i:0;s:5:\"video\";b:0;}",
                ),
                ('P', "the_header_image_tag", ""),
                ('B', "has_custom_header", "false"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "false"),
                ('S', "get_header_video_url", "b:0;"),
                ('P', "the_header_video_url", ""),
                ('P', "the_custom_header_markup", ""),
            ],
        ),
        (
            "default",
            vec![
                (
                    'S',
                    "get_header_image",
                    "s:24:\"http://example.org/h.jpg\";",
                ),
                ('B', "has_header_image", "true"),
                ('S', "get_header_textcolor", "s:6:\"336699\";"),
                ('B', "display_header_text", "true"),
                ('P', "header_image", "http://example.org/h.jpg"),
                ('P', "header_textcolor", "336699"),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":5:{s:3:\"url\";s:24:\"http://example.org/h.jpg\";s:13:\"thumbnail_url\";s:24:\"http://example.org/h.jpg\";s:5:\"width\";i:1000;s:6:\"height\";i:250;s:5:\"video\";b:1;}",
                ),
                (
                    'P',
                    "the_header_image_tag",
                    "<img src=\"http://example.org/h.jpg\" width=\"1000\" height=\"250\" alt=\"\" decoding=\"async\" />",
                ),
                ('B', "has_custom_header", "true"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "false"),
                ('S', "get_header_video_url", "b:0;"),
                ('P', "the_header_video_url", ""),
                (
                    'P',
                    "the_custom_header_markup",
                    "<div id=\"wp-custom-header\" class=\"wp-custom-header\"><img src=\"http://example.org/h.jpg\" width=\"1000\" height=\"250\" alt=\"\" decoding=\"async\" /></div>",
                ),
            ],
        ),
        (
            "removed",
            vec![
                ('S', "get_header_image", "b:0;"),
                ('B', "has_header_image", "false"),
                ('S', "get_header_textcolor", "s:5:\"blank\";"),
                ('B', "display_header_text", "false"),
                ('P', "header_image", ""),
                ('P', "header_textcolor", "blank"),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":5:{s:3:\"url\";s:24:\"http://example.org/h.jpg\";s:13:\"thumbnail_url\";s:24:\"http://example.org/h.jpg\";s:5:\"width\";i:1000;s:6:\"height\";i:250;s:5:\"video\";b:1;}",
                ),
                ('P', "the_header_image_tag", ""),
                ('B', "has_custom_header", "false"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "false"),
                ('S', "get_header_video_url", "b:0;"),
                ('P', "the_header_video_url", ""),
                ('P', "the_custom_header_markup", ""),
            ],
        ),
        (
            "custom",
            vec![
                (
                    'S',
                    "get_header_image",
                    "s:40:\"http://cdn.example.org/a%20b.jpg?x=1&y=2\";",
                ),
                ('B', "has_header_image", "true"),
                ('S', "get_header_textcolor", "s:6:\"ff0000\";"),
                ('B', "display_header_text", "true"),
                (
                    'P',
                    "header_image",
                    "http://cdn.example.org/a%20b.jpg?x=1&#038;y=2",
                ),
                ('P', "header_textcolor", "ff0000"),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":6:{s:3:\"url\";s:1:\"x\";s:13:\"thumbnail_url\";s:0:\"\";s:5:\"width\";i:500;s:6:\"height\";i:100;s:5:\"video\";b:1;s:11:\"description\";s:1:\"d\";}",
                ),
                (
                    'P',
                    "the_header_image_tag",
                    "<img src=\"http://cdn.example.org/a%20b.jpg?x=1&amp;y=2\" width=\"500\" height=\"100\" alt=\"\" decoding=\"async\" />",
                ),
                ('B', "has_custom_header", "true"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "false"),
                ('S', "get_header_video_url", "b:0;"),
                ('P', "the_header_video_url", ""),
                (
                    'P',
                    "the_custom_header_markup",
                    "<div id=\"wp-custom-header\" class=\"wp-custom-header\"><img src=\"http://cdn.example.org/a%20b.jpg?x=1&amp;y=2\" width=\"500\" height=\"100\" alt=\"\" decoding=\"async\" /></div>",
                ),
            ],
        ),
        (
            "scheme",
            vec![
                (
                    'S',
                    "get_header_image",
                    "s:28:\"http://cdn.example.org/b.png\";",
                ),
                ('B', "has_header_image", "true"),
                ('S', "get_header_textcolor", "s:6:\"336699\";"),
                ('B', "display_header_text", "true"),
                ('P', "header_image", "http://cdn.example.org/b.png"),
                ('P', "header_textcolor", "336699"),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":5:{s:3:\"url\";s:24:\"http://example.org/h.jpg\";s:13:\"thumbnail_url\";s:24:\"http://example.org/h.jpg\";s:5:\"width\";i:1000;s:6:\"height\";i:250;s:5:\"video\";b:1;}",
                ),
                (
                    'P',
                    "the_header_image_tag",
                    "<img src=\"http://cdn.example.org/b.png\" width=\"1000\" height=\"250\" alt=\"\" decoding=\"async\" />",
                ),
                ('B', "has_custom_header", "true"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "false"),
                ('S', "get_header_video_url", "b:0;"),
                ('P', "the_header_video_url", ""),
                (
                    'P',
                    "the_custom_header_markup",
                    "<div id=\"wp-custom-header\" class=\"wp-custom-header\"><img src=\"http://cdn.example.org/b.png\" width=\"1000\" height=\"250\" alt=\"\" decoding=\"async\" /></div>",
                ),
            ],
        ),
        (
            "bad",
            vec![
                ('S', "get_header_image", "b:0;"),
                ('B', "has_header_image", "false"),
                ('S', "get_header_textcolor", "s:6:\"336699\";"),
                ('B', "display_header_text", "true"),
                ('P', "header_image", ""),
                ('P', "header_textcolor", "336699"),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":5:{s:3:\"url\";s:24:\"http://example.org/h.jpg\";s:13:\"thumbnail_url\";s:24:\"http://example.org/h.jpg\";s:5:\"width\";i:1000;s:6:\"height\";i:250;s:5:\"video\";b:1;}",
                ),
                ('P', "the_header_image_tag", ""),
                ('B', "has_custom_header", "false"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "false"),
                ('S', "get_header_video_url", "b:0;"),
                ('P', "the_header_video_url", ""),
                ('P', "the_custom_header_markup", ""),
            ],
        ),
        (
            "empty",
            vec![
                ('S', "get_header_image", "s:0:\"\";"),
                ('B', "has_header_image", "false"),
                ('S', "get_header_textcolor", "s:6:\"336699\";"),
                ('B', "display_header_text", "true"),
                ('P', "header_image", ""),
                ('P', "header_textcolor", "336699"),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":5:{s:3:\"url\";s:24:\"http://example.org/h.jpg\";s:13:\"thumbnail_url\";s:24:\"http://example.org/h.jpg\";s:5:\"width\";i:1000;s:6:\"height\";i:250;s:5:\"video\";b:1;}",
                ),
                ('P', "the_header_image_tag", ""),
                ('B', "has_custom_header", "false"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "false"),
                ('S', "get_header_video_url", "b:0;"),
                ('P', "the_header_video_url", ""),
                ('P', "the_custom_header_markup", ""),
            ],
        ),
        (
            "video",
            vec![
                ('S', "get_header_image", "s:0:\"\";"),
                ('B', "has_header_image", "false"),
                ('S', "get_header_textcolor", "s:6:\"336699\";"),
                ('B', "display_header_text", "true"),
                ('P', "header_image", ""),
                ('P', "header_textcolor", "336699"),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":5:{s:3:\"url\";s:24:\"http://example.org/h.jpg\";s:13:\"thumbnail_url\";s:24:\"http://example.org/h.jpg\";s:5:\"width\";i:1000;s:6:\"height\";i:250;s:5:\"video\";b:1;}",
                ),
                ('P', "the_header_image_tag", ""),
                ('B', "has_custom_header", "false"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "true"),
                (
                    'S',
                    "get_header_video_url",
                    "s:24:\"http://example.org/v.mp4\";",
                ),
                ('P', "the_header_video_url", "http://example.org/v.mp4"),
                ('P', "the_custom_header_markup", ""),
            ],
        ),
        (
            "videos",
            vec![
                (
                    'S',
                    "get_header_image",
                    "s:24:\"http://example.org/h.jpg\";",
                ),
                ('B', "has_header_image", "true"),
                ('S', "get_header_textcolor", "s:6:\"336699\";"),
                ('B', "display_header_text", "true"),
                ('P', "header_image", "http://example.org/h.jpg"),
                ('P', "header_textcolor", "336699"),
                (
                    'S',
                    "get_custom_header",
                    "O:8:\"stdClass\":5:{s:3:\"url\";s:24:\"http://example.org/h.jpg\";s:13:\"thumbnail_url\";s:24:\"http://example.org/h.jpg\";s:5:\"width\";i:1000;s:6:\"height\";i:250;s:5:\"video\";b:1;}",
                ),
                (
                    'P',
                    "the_header_image_tag",
                    "<img src=\"http://example.org/h.jpg\" width=\"1000\" height=\"250\" alt=\"\" decoding=\"async\" />",
                ),
                ('B', "has_custom_header", "true"),
                ('B', "is_header_video_active", "false"),
                ('B', "has_header_video", "true"),
                (
                    'S',
                    "get_header_video_url",
                    "s:25:\"http://example.org/v.webm\";",
                ),
                ('P', "the_header_video_url", "http://example.org/v.webm"),
                (
                    'P',
                    "the_custom_header_markup",
                    "<div id=\"wp-custom-header\" class=\"wp-custom-header\"><img src=\"http://example.org/h.jpg\" width=\"1000\" height=\"250\" alt=\"\" decoding=\"async\" /></div>",
                ),
            ],
        ),
    ]
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// What the theme's `add_theme_support( 'custom-header' )` and the theme mods
/// of each state are.
type Support = Option<Vec<(Key, Value)>>;

fn state(name: &str) -> (Support, Vec<(&'static str, Value)>) {
    let support = vec![
        (key("default-image"), text("http://example.org/h.jpg")),
        (key("width"), Value::Int(1000)),
        (key("height"), Value::Int(250)),
        (key("default-text-color"), text("336699")),
        (key("header-text"), Value::Bool(true)),
        (key("video"), Value::Bool(true)),
        (key("video-active-callback"), text("is_front_page")),
    ];
    let data = Value::Array(vec![
        (key("url"), text("x")),
        (key("width"), text("500")),
        (key("height"), text("100.5")),
        (key("description"), text("d")),
    ]);
    let mods = match name {
        "none" => return (None, Vec::new()),
        "default" => vec![],
        "removed" => vec![
            ("header_image", text("remove-header")),
            ("header_textcolor", text("blank")),
        ],
        "custom" => vec![
            (
                "header_image",
                text("https://cdn.example.org/a b.jpg?x=1&y=2"),
            ),
            ("header_textcolor", text("ff0000")),
            ("header_image_data", data),
        ],
        "scheme" => vec![("header_image", text("//cdn.example.org/b.png"))],
        "bad" => vec![("header_image", Value::Int(7))],
        "empty" => vec![("header_image", text(""))],
        "video" => vec![
            ("external_header_video", text("https://example.org/v.mp4")),
            ("header_image", text("")),
        ],
        _ => vec![
            ("external_header_video", text("http://example.org/v.webm")),
            ("header_video", Value::Int(0)),
        ],
    };
    (Some(support), mods)
}

#[test]
fn the_header_tags_answer_as_php_does_in_each_state() {
    let site = Fixture {
        options: HashMap::from([("siteurl", &b"http://127.0.0.1:8081"[..])]),
        ..Fixture::default()
    };
    let request = Request::default();
    let theme = crate::theme::load("twentytwentyfive", None);
    // The page's one high priority image went to an earlier one in PHP's.
    let mut page = classic();
    for (name, tags) in recorded() {
        let (support, mods) = state(name);
        let header = move || support.clone();
        let read = |name: &str, default: Value| {
            Ok(mods
                .iter()
                .find(|(own, _)| *own == name)
                .map_or(default, |(_, value)| value.clone()))
        };
        let scope = Scope {
            theme: &theme,
            site: &site,
            request: &request,
            supports: &|_| false,
            menus: &[],
            sidebars: &[],
            theme_json: false,
            global: None,
            has_template: &|_| true,
            custom_background: &|| Ok(false),
            header: &header,
            mods: &read,
            default_headers: &[],
        };
        if name == "default" {
            page.print(&scope, ("the_header_image_tag", &[])).unwrap();
        }
        for (kind, tag, shown) in tags {
            let answer = match kind {
                'P' => page.print(&scope, (tag, &[])),
                'B' => page.get(&scope, tag, &[]).map(|value| match value {
                    Value::Bool(true) => b"true".to_vec(),
                    Value::Bool(false) => b"false".to_vec(),
                    other => format!("{other:?}").into_bytes(),
                }),
                _ => page.get(&scope, tag, &[]).map(|value| encode(&value)),
            };
            let answer = String::from_utf8(answer.unwrap()).unwrap();
            assert_eq!(answer, shown, "{name} {tag}");
            if tag == "the_header_image_tag" {
                let got = page.get(&scope, "get_header_image_tag", &[]);
                assert_eq!(got.unwrap().to_php_string(), shown.as_bytes(), "{name}");
            }
        }
    }
}

/// The header handed to the image tag's filter carries the image shown as its
/// URL, as `get_header_image_tag()` sets it.
#[test]
fn the_image_tag_filter_gets_the_header_with_the_image_shown() {
    let site = Fixture::default();
    let request = Request::default();
    let theme = crate::theme::load("twentytwentyfive", None);
    let (support, mods) = state("custom");
    let header = move || support.clone();
    let read = |name: &str, default: Value| {
        Ok(mods
            .iter()
            .find(|(own, _)| *own == name)
            .map_or(default, |(_, value)| value.clone()))
    };
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: false,
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &header,
        mods: &read,
        default_headers: &[],
    };
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
        classic().get(&scope, "get_header_image_tag", &[])
    });
    let own: Vec<_> = fired
        .iter()
        .filter(|call| call.0 == "get_header_image_tag_attributes")
        .collect();
    assert_eq!(own.len(), 1);
    // The object's properties, as `{:?}` shows them: the URL is the image
    // shown, and the thumbnail is left as it was.
    let shown = format!("{:?}", own[0].2);
    let pair = |name: &str, value: &str| format!("({:?}, {:?})", text(name), text(value));
    let image = "http://cdn.example.org/a%20b.jpg?x=1&y=2";
    assert!(shown.contains(&pair("url", image)), "{shown}");
    assert!(shown.contains(&pair("thumbnail_url", "")), "{shown}");
}

/// Run a tag with the theme's header support, mods and registered defaults.
fn with_header<R>(
    support: Support,
    mods: impl Fn(&str, Value) -> Result<Value, Unserved>,
    default_headers: &[(Key, Value)],
    run: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    let site = Fixture::default();
    let request = Request::default();
    let theme = crate::theme::load("twentytwentyfive", None);
    let header = move || support.clone();
    let scope = Scope {
        theme: &theme,
        site: &site,
        request: &request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: false,
        global: None,
        has_template: &|_| true,
        custom_background: &|| Ok(false),
        header: &header,
        mods: &mods,
        default_headers,
    };
    run(&mut classic(), &scope)
}

/// Header data accepts an object and ignores a scalar, as PHP's object and
/// array casts do.
#[test]
fn custom_header_data_can_be_an_object_or_a_scalar() {
    let (support, _) = state("default");
    let object = Value::Object {
        class: b"stdClass".to_vec(),
        properties: vec![(key("description"), text("from object"))],
    };
    let answer = with_header(
        support.clone(),
        move |name, default| {
            Ok(if name == "header_image_data" {
                object.clone()
            } else {
                default
            })
        },
        &[],
        |page, scope| page.get(scope, "get_custom_header", &[]),
    );
    let Ok(Value::Object { properties, .. }) = answer else {
        panic!("the custom header is an object")
    };
    assert_eq!(
        lookup(&properties, "description"),
        Some(&text("from object"))
    );

    let answer = with_header(
        support,
        |name, default| {
            Ok(if name == "header_image_data" {
                Value::Int(7)
            } else {
                default
            })
        },
        &[],
        |page, scope| page.get(scope, "get_custom_header", &[]),
    );
    let Ok(Value::Object { properties, .. }) = answer else {
        panic!("the custom header is an object")
    };
    assert_eq!(lookup(&properties, "url"), Some(&text("")));
}

/// A failed mod read or an unsupported video-active callback is refused by
/// every header tag that depends on it.
#[test]
fn header_tags_propagate_mod_and_callback_errors() {
    let (support, _) = state("default");
    let failed = |_: &str, _: Value| Err(Unserved);
    for tag in [
        "get_header_image",
        "get_custom_header",
        "get_header_image_tag",
        "get_header_video_url",
        "get_header_video_settings",
        "has_custom_header",
    ] {
        let answer = with_header(support.clone(), failed, &[], |page, scope| {
            page.get(scope, tag, &[])
        });
        assert_eq!(answer, Err(Unserved), "{tag}");
    }
    for tag in ["the_header_image_tag", "the_custom_header_markup"] {
        let answer = with_header(support.clone(), failed, &[], |page, scope| {
            page.print(scope, (tag, &[]))
        });
        assert_eq!(answer, Err(Unserved), "{tag}");
    }

    for tag in ["get_header_image", "get_custom_header"] {
        let random = std::cell::Cell::new(0);
        let answer = with_header(
            support.clone(),
            |name, _| {
                if name == "header_image" && random.replace(random.get() + 1) == 1 {
                    Err(Unserved)
                } else {
                    Ok(text("random-default-image"))
                }
            },
            &[],
            |page, scope| page.get(scope, tag, &[]),
        );
        assert_eq!(answer, Err(Unserved), "{tag}");
    }

    let answer = with_header(
        support.clone(),
        |name, default| {
            if name == "header_image_data" {
                Err(Unserved)
            } else {
                Ok(default)
            }
        },
        &[],
        |page, scope| page.get(scope, "get_custom_header", &[]),
    );
    assert_eq!(answer, Err(Unserved));
    let second = std::cell::Cell::new(0);
    let answer = with_header(
        support.clone(),
        |name, default| {
            if name == "header_image" && second.replace(second.get() + 1) == 1 {
                Err(Unserved)
            } else {
                Ok(default)
            }
        },
        &[],
        |page, scope| page.get(scope, "get_header_image_tag", &[]),
    );
    assert_eq!(answer, Err(Unserved));

    let answer = with_header(
        support.clone(),
        |name, default| {
            if name == "external_header_video" {
                Err(Unserved)
            } else {
                Ok(default)
            }
        },
        &[],
        |page, scope| page.get(scope, "get_header_video_url", &[]),
    );
    assert_eq!(answer, Err(Unserved));
    let answer = with_header(
        support.clone(),
        |name, default| {
            if name == "header_video" {
                Err(Unserved)
            } else {
                Ok(default)
            }
        },
        &[],
        |page, scope| page.get(scope, "get_header_video_settings", &[]),
    );
    assert_eq!(answer, Err(Unserved));
    let second = std::cell::Cell::new(0);
    let answer = with_header(
        support.clone(),
        |name, default| {
            if name == "header_image" && second.replace(second.get() + 1) == 1 {
                Err(Unserved)
            } else {
                Ok(default)
            }
        },
        &[],
        |page, scope| page.get(scope, "get_header_video_settings", &[]),
    );
    assert_eq!(answer, Err(Unserved));

    let answer = with_header(
        support.clone(),
        |name, default| {
            if name == "header_image_data" {
                Err(Unserved)
            } else {
                Ok(default)
            }
        },
        &[],
        |page, scope| page.print(scope, ("the_custom_header_markup", &[])),
    );
    assert_eq!(answer, Err(Unserved));
    let mut active = support.clone().unwrap_or_default();
    crate::shortcodes::set_att(&mut active, "video", text("1"));
    crate::shortcodes::set_att(&mut active, "video-active-callback", text(""));
    let videos = std::cell::Cell::new(0);
    let answer = with_header(
        Some(active.clone()),
        |name, default| {
            if name == "external_header_video" && videos.replace(videos.get() + 1) == 1 {
                Err(Unserved)
            } else if name == "external_header_video" {
                Ok(text("https://example.org/video.mp4"))
            } else {
                Ok(default)
            }
        },
        &[],
        |page, scope| page.print(scope, ("the_custom_header_markup", &[])),
    );
    assert_eq!(answer, Err(Unserved));

    let mut inactive = active;
    crate::shortcodes::set_att(&mut inactive, "video-active-callback", text("is_none"));
    let answer = with_header(
        Some(inactive.clone()),
        |name, default| {
            if name == "header_image" {
                Ok(text(""))
            } else if name == "external_header_video" {
                Ok(text("https://example.org/video.mp4"))
            } else {
                Ok(default)
            }
        },
        &[],
        |page, scope| page.get(scope, "has_custom_header", &[]),
    );
    assert_eq!(answer, Err(Unserved));
    let answer = with_header(
        Some(inactive.clone()),
        |name, default| match name {
            "external_header_video" => Ok(text("https://example.org/video.mp4")),
            _ => Ok(default),
        },
        &[],
        |page, scope| page.print(scope, ("the_custom_header_markup", &[])),
    );
    assert_eq!(answer, Err(Unserved));
    // Without a video, the image's mod is read.
    let answer = with_header(
        support.clone(),
        |name, default| match name {
            "header_image" => Err(Unserved),
            _ => Ok(default),
        },
        &[],
        |page, scope| page.print(scope, ("the_custom_header_markup", &[])),
    );
    assert_eq!(answer, Err(Unserved));
    // With no image the markup asks for the video, and whether it is shown.
    for (callback, video) in [("", None), ("is_none", Some(text("https://a.test/v")))] {
        let mut support = inactive.clone();
        crate::shortcodes::set_att(&mut support, "video-active-callback", text(callback));
        let answer = with_header(
            Some(support),
            |name, default| match name {
                "header_image" => Ok(text("")),
                "external_header_video" => video.clone().ok_or(Unserved),
                _ => Ok(default),
            },
            &[],
            |page, scope| page.print(scope, ("the_custom_header_markup", &[])),
        );
        assert_eq!(answer, Err(Unserved), "{callback}");
    }
    // With one, the video is asked for once the page may show it.
    let mut shown = inactive.clone();
    crate::shortcodes::set_att(&mut shown, "video-active-callback", text(""));
    let answer = with_header(
        Some(shown),
        |name, default| match name {
            "header_video" => Err(Unserved),
            _ => Ok(default),
        },
        &[],
        |page, scope| page.print(scope, ("the_custom_header_markup", &[])),
    );
    assert_eq!(answer, Err(Unserved));
    // With no image, `has_custom_header()` asks for the video's.
    let answer = with_header(
        support.clone(),
        |name, default| match name {
            "header_image" => Ok(text("")),
            "header_video" => Err(Unserved),
            _ => Ok(default),
        },
        &[],
        |page, scope| page.get(scope, "has_custom_header", &[]),
    );
    assert_eq!(answer, Err(Unserved));
    let answer = with_header(
        Some(inactive),
        |_, default| Ok(default),
        &[],
        |page, scope| page.get(scope, "is_header_video_active", &[]),
    );
    assert_eq!(answer, Err(Unserved));
}

/// A malformed registered default header is refused while its URLs are made.
#[test]
fn a_malformed_registered_default_header_is_refused() {
    let (support, _) = state("default");
    let registered = Value::Array(vec![(key("url"), text("%q"))]);
    let headers = vec![(key("bad"), registered)];
    let answer = with_header(
        support,
        |_, default| Ok(default),
        &headers,
        |page, scope| page.get(scope, "get_custom_header", &[]),
    );
    assert_eq!(answer, Err(Unserved));
}
