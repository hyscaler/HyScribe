// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags over arguments the pages of `reference/theme-tags` do not give,
//! against PHP's answers in `tests/golden/tag-arguments.tsv`
//! (`reference/theme-tags/arguments-golden.php`).

use hyscribe_model::{DateCount, Period, TermQuery};
use hyscribe_phpser::json_decode;

use super::*;

/// The golden's lines of `kind`: the input and PHP's answer.
fn golden(kind: &str) -> Vec<(Value, Value)> {
    let lines = include_str!("../../../tests/golden/tag-arguments.tsv").lines();
    let decoded = |json: &str| json_decode(json.as_bytes()).unwrap();
    lines
        .filter_map(|line| {
            let mut fields = line.split('\t');
            (fields.next() == Some(kind)).then(|| {
                (
                    decoded(fields.next().unwrap()),
                    decoded(fields.next().unwrap()),
                )
            })
        })
        .collect()
}

/// A site with options, three categories, of which one is empty, the
/// posts 1 (in two of them) and 2 (in one), and an image.
#[derive(Default)]
struct Few {
    structure: Vec<u8>,
    types: Vec<crate::types::PostType>,
    counts: Vec<DateCount>,
    below: Option<Term>,
}

impl Site for Few {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "permalink_structure" => Some(self.structure.clone()),
            "default_comments_page" => Some(b"newest".to_vec()),
            _ => None,
        }
    }

    fn home_url(&self) -> Vec<u8> {
        b"http://example.test".to_vec()
    }

    fn post_types(&self) -> &[crate::types::PostType] {
        &self.types
    }

    fn date_counts(&self, _: &str, _: Period) -> Vec<DateCount> {
        self.counts.clone()
    }

    fn post(&self, id: u64) -> Option<Post> {
        let (kind, status) = match id {
            1 | 2 => ("post", "publish"),
            5 => ("attachment", "inherit"),
            _ => return None,
        };
        Some(Post {
            status: status.into(),
            mime_type: "image/jpeg".into(),
            ..post(id, kind)
        })
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, post: u64, key: &str) -> Option<Vec<u8>> {
        match (post, key) {
            (1, "_thumbnail_id") => Some(b"5".to_vec()),
            (5, "_wp_attached_file") => Some(b"i.jpg".to_vec()),
            (5, "_wp_attachment_metadata") => Some(b"a:4:{s:5:\"width\";i:1500;s:6:\"height\";i:1000;s:4:\"file\";s:5:\"i.jpg\";s:5:\"sizes\";a:1:{s:9:\"thumbnail\";a:4:{s:4:\"file\";s:13:\"i-150x150.jpg\";s:5:\"width\";i:150;s:6:\"height\";i:150;s:9:\"mime-type\";s:10:\"image/jpeg\";}}}".to_vec()),
            _ => None,
        }
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }

    fn taxonomy_terms(&self, taxonomy: &str) -> Vec<Term> {
        let named = [(2, "Aaa empty", 0), (1, "Uncategorized", 1), (3, "Zed", 1)];
        let terms = named.map(|(id, name, count)| Term {
            count,
            ..term(id, name)
        });
        terms
            .into_iter()
            .chain(self.below.clone())
            .filter(|_| taxonomy == "category")
            .collect()
    }

    fn object_terms(&self, query: &TermQuery) -> Vec<TermOfObject> {
        let objects: std::collections::BTreeSet<u64> = query.objects.iter().copied().collect();
        let mut rows = Vec::new();
        for object in objects {
            let one = TermQuery {
                objects: vec![object],
                ..query.clone()
            };
            rows.extend(self.term_query(&one).into_iter().map(|term| TermOfObject {
                taxonomy: query.taxonomy.clone(),
                taxonomy_id: term.id,
                object,
                term,
            }));
        }
        rows
    }

    fn term_query(&self, query: &TermQuery) -> Vec<Term> {
        let mut terms = self.taxonomy_terms(&query.taxonomy);
        terms.retain(|term| {
            let of = |object: &u64| term.id == 1 || (term.id == 3 && *object == 1);
            (query.include.is_empty() || query.include.contains(&term.id))
                && !query.exclude.contains(&term.id)
                && query.parent.is_none_or(|parent| term.parent == parent)
                && (query.objects.is_empty() || query.objects.iter().any(of))
        });
        terms
    }
}

/// `tag` on `site`'s page of `request`, the first post set up.
fn on_few<R>(
    site: &dyn Site,
    request: &Request,
    tag: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site,
        request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: true,
        global: None,
        has_template: &|_| false,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
        default_headers: &[],
    };
    let mut page = classic();
    page.the_post();
    tag(&mut page, &scope)
}

fn single() -> Request {
    Request {
        uri: b"/?p=1".to_vec(),
        posts: Few::default().post(1).into_iter().collect(),
        singular: true,
        ..Request::default()
    }
}

/// An image size given as a width and a height picks the stored image for
/// them, as `get_the_post_thumbnail( 1, array( 100, 100 ) )` does.
#[test]
fn a_thumbnail_takes_a_width_and_a_height() {
    let request = single();
    let sides = |sides: &[Value]| array_of(sides.to_vec());
    let hundred = sides(&[Value::Int(100), text("100")]);
    let image = |name: &str, args: &[Value]| {
        on_few(&Few::default(), &request, |page, scope| {
            page.get(scope, name, args)
        })
        .map(|image| String::from_utf8(image.to_php_string()).unwrap())
    };
    let shown = image("get_the_post_thumbnail", &[Value::Int(1), hundred.clone()]).unwrap();
    let start = "<img width=\"100\" height=\"100\" src=\"";
    assert!(shown.starts_with(start), "{shown}");
    assert!(
        shown.contains("/i-150x150.jpg\" class=\"attachment-100x100 size-100x100 wp-post-image\""),
        "{shown}"
    );
    let printed = on_few(&Few::default(), &request, |page, scope| {
        page.print(
            scope,
            ("the_post_thumbnail", std::slice::from_ref(&hundred)),
        )
    });
    assert_eq!(String::from_utf8(printed.unwrap()).unwrap(), shown);
    let url = image("get_the_post_thumbnail_url", &[Value::Int(1), hundred]).unwrap();
    assert!(url.ends_with("/i-150x150.jpg"), "{url}");
    let object = Value::Object {
        class: b"stdClass".to_vec(),
        properties: Vec::new(),
    };
    for refused in [sides(&[]), sides(&[Value::Int(1)]), object] {
        for name in ["get_the_post_thumbnail", "get_the_post_thumbnail_url"] {
            let answer = image(name, &[Value::Int(1), refused.clone()]);
            assert_eq!(answer, Err(Unserved), "{name} {refused:?}");
        }
    }
}

/// `get_categories()` lists every category for an empty `include`, reads its
/// lists of IDs as `wp_parse_id_list()` does and keeps the keys PHP keeps.
#[test]
fn categories_are_listed_as_php_reads_the_arguments() {
    let request = single();
    let cases = golden("categories");
    assert_eq!(cases.len(), 16);
    for (args, php) in cases {
        let found = on_few(&Few::default(), &request, |page, scope| {
            page.get(scope, "get_categories", std::slice::from_ref(&args))
        });
        let Ok(Value::Array(found)) = found else {
            panic!("{args:?}: {found:?}")
        };
        let named = found.into_iter().map(|(key, term)| match term {
            Value::Object { properties, .. } => (
                key,
                hyscribe_phpser::lookup(&properties, "name")
                    .unwrap()
                    .clone(),
            ),
            other => (key, other),
        });
        assert_eq!(Value::Array(named.collect()), php, "{args:?}");
    }
    let object = Value::Object {
        class: b"stdClass".to_vec(),
        properties: Vec::new(),
    };
    for refused in [
        ("include", object),
        ("taxonomy", array_of(vec![text("category"), text("genre")])),
        ("type", text("link")),
        ("fields", text("count")),
        ("walker", text("Walker_X")),
    ] {
        let found = on_few(&Few::default(), &request, |page, scope| {
            page.get(scope, "get_categories", &[map_of(&[refused])])
        });
        assert_eq!(found, Err(Unserved));
    }
    let under = |parent: Value| {
        on_few(&Few::default(), &request, |page, scope| {
            page.get(scope, "get_categories", &[map_of(&[("parent", parent)])])
        })
    };
    let fields = |fields: &str| {
        on_few(&Few::default(), &request, |page, scope| {
            let args = map_of(&[("fields", text(fields))]);
            page.get(scope, "get_categories", &[args])
        })
    };
    let each = |list: Result<Value, Unserved>, read: &dyn Fn(&Value) -> Option<Value>| {
        let list = list.unwrap();
        let list = list.as_array().unwrap().iter();
        list.map(|(_, term)| read(term)).collect::<Vec<_>>()
    };
    let whole = each(fields("all"), &|term| property(term, "name").cloned());
    assert!(!whole.is_empty() && !whole.contains(&None));
    assert_eq!(each(fields("names"), &|name| Some(name.clone())), whole);
    // A parent no category has, and an empty one, which asks for none.
    assert_eq!(under(Value::Int(-1)), Ok(Value::Array(Vec::new())));
    assert_ne!(under(text("")), Ok(Value::Array(Vec::new())));
}

/// `paginate_links()` starts from the address without a trailing slash where
/// the permalinks end in none, and goes through `index.php` where they do.
#[test]
fn page_links_follow_the_permalinks() {
    let cases = golden("pages");
    assert_eq!(cases.len(), 35);
    for (input, php) in cases {
        let given = |at: usize| input.as_array().unwrap()[at].1.to_php_string();
        let uri = given(1);
        let request = Request {
            paged: if uri.contains(&b'2') { 2 } else { 0 },
            max_pages: 3,
            uri,
            ..Request::default()
        };
        let site = Few {
            structure: given(0),
            ..Few::default()
        };
        let args = map_of(&[("type", text("array"))]);
        let links = on_few(&site, &request, |page, scope| {
            page.get(scope, "paginate_links", &[args])
        });
        assert_eq!(links, Ok(php), "{input:?}");
    }
}

/// `wp_list_comments()` reads a query string of arguments, as older themes
/// give it; an argument it does not port, and a page of its own with no
/// comments set up, are refused, not dropped.
#[test]
fn listed_comments_take_a_query_string() {
    let list = |args: Value| {
        on_few(&Few::default(), &single(), |page, scope| {
            page.print(scope, ("wp_list_comments", &[args]))
        })
    };
    assert_eq!(list(text("style=ol&avatar_size=48")), Ok(Vec::new()));
    assert_eq!(
        list(text("type=comment&callback=own_comment")),
        Err(Unserved)
    );
    assert_eq!(list(text("reverse_top_level=1&type=pings")), Ok(Vec::new()));
    for args in [
        "per_page=2",
        "page=2",
        "walker=x",
        "cpage=2",
        "reply_text=Answer",
        "style[]=ol",
        "type[]=pings",
    ] {
        assert_eq!(list(text(args)), Err(Unserved), "{args}");
    }
    assert_eq!(list(text("own=x&walker=")), Ok(Vec::new()));
    let numbered = Value::Array(vec![(Key::Int(0), text("x"))]);
    assert_eq!(list(numbered), Err(Unserved));
    // The number of a callback that is none.
    for name in ["callback", "end-callback"] {
        assert_eq!(list(map_of(&[(name, Value::Int(-1))])), Err(Unserved));
    }
    assert_eq!(list(Value::Null), Ok(Vec::new()));
}

/// The comments pagination is a list where its `type` asks for one, and an
/// array is taken as plain.
#[test]
fn a_comments_pagination_takes_its_type() {
    let cases = golden("comments pagination");
    assert_eq!(cases.len(), 4);
    for (kind, php) in cases {
        let args = map_of(&[
            ("type", kind.clone()),
            ("total", Value::Int(3)),
            ("current", Value::Int(1)),
        ]);
        let shown = on_few(&Few::default(), &single(), |page, scope| {
            page.get(scope, "get_the_comments_pagination", &[args])
        });
        assert_eq!(shown, Ok(php), "{kind:?}");
    }
    let one = map_of(&[("total", Value::Int(1))]);
    let shown = on_few(&Few::default(), &single(), |page, scope| {
        page.get(scope, "get_the_comments_pagination", &[one])
    });
    assert_eq!(shown, Ok(text("")));
}

/// `post_type_supports()` of core's post types and of an extension's, whose
/// `supports` it reads.
#[test]
fn post_types_support_what_they_registered() {
    let supports = |site: &Few, kind: &Value, feature: &str| {
        on_few(site, &single(), |page, scope| {
            page.is(scope, "post_type_supports", &[kind.clone(), text(feature)])
        })
        .unwrap()
    };
    let every = [
        "title",
        "editor",
        "author",
        "thumbnail",
        "excerpt",
        "trackbacks",
        "custom-fields",
        "comments",
        "revisions",
        "post-formats",
        "page-attributes",
        "autosave",
        "slug",
        "nope",
    ];
    let cases = golden("supports");
    assert_eq!(cases.len(), 16);
    for (kind, features) in cases {
        let features = features.as_array().unwrap();
        let listed: Vec<Vec<u8>> = features.iter().map(|(_, f)| f.to_php_string()).collect();
        for feature in every {
            let has = listed.iter().any(|own| own == feature.as_bytes());
            assert_eq!(
                supports(&Few::default(), &kind, feature),
                has,
                "{kind:?} {feature}"
            );
        }
    }
    let registered = |given: &str| {
        let args = json_decode(given.as_bytes()).unwrap();
        let site = Few {
            types: vec![crate::types::PostType::registered("book", &args)],
            ..Few::default()
        };
        let has = every
            .into_iter()
            .filter(|f| supports(&site, &text("book"), f));
        has.collect::<Vec<_>>()
    };
    let default = ["title", "editor", "autosave"];
    assert_eq!(registered("{}"), default);
    assert_eq!(registered(r#"{"supports":[]}"#), default);
    assert_eq!(registered(r#"{"supports":false}"#), [""; 0]);
    assert_eq!(registered(r#"{"supports":"title"}"#), [""; 0]);
    assert_eq!(
        registered(r#"{"supports":["title","excerpt"]}"#),
        ["title", "excerpt"]
    );
    let noted = r#"{"supports":{"editor":{"notes":true},"0":"author"}}"#;
    assert_eq!(registered(noted), ["editor", "author", "autosave"]);
    let both = r#"{"supports":["autosave","editor"]}"#;
    assert_eq!(registered(both), ["editor", "autosave"]);
}

/// `get_the_category_list()` of an extension's post type reads "Uncategorized"
/// where the type has categories, and nothing where it has none.
#[test]
fn a_registered_type_lists_its_categories() {
    let listed = |args: &str| {
        let args = json_decode(args.as_bytes()).unwrap();
        let site = Few {
            types: vec![crate::types::PostType::registered("book", &args)],
            ..Few::default()
        };
        let request = Request {
            posts: vec![post(1, "book")],
            ..single()
        };
        on_few(&site, &request, |page, scope| {
            page.get(scope, "get_the_category_list", &[])
        })
    };
    let own = r#"{"taxonomies":["genre","category"]}"#;
    assert_eq!(listed(own), Ok(text("Uncategorized")));
    assert_eq!(listed(r#"{"taxonomies":["genre"]}"#), Ok(text("")));
    assert_eq!(listed("{}"), Ok(text("")));
}

/// A count of terms counts each post's own, as `COUNT(*)` over their
/// relationships does.
#[test]
fn a_count_of_terms_counts_them_for_each_post() {
    let cases = golden("term count");
    assert_eq!(cases.len(), 2);
    for (objects, php) in cases {
        let args = [
            objects.clone(),
            text("category"),
            map_of(&[("fields", text("count"))]),
        ];
        let count = on_few(&Few::default(), &single(), |page, scope| {
            page.get(scope, "wp_get_object_terms", &args)
        });
        assert_eq!(count, Ok(php), "{objects:?}");
    }
}

/// `the_archive_title()` and `the_archive_description()` print nothing, the
/// text around them neither, for an empty one, which `0` is too; a post type's
/// archive has the description it registered.
#[test]
fn an_empty_archive_heading_prints_nothing() {
    let author = |description: &str| {
        let user = hyscribe_model::User {
            description: description.as_bytes().to_vec(),
            ..hyscribe_model::User::default()
        };
        Archive::Author(1, Some(user))
    };
    let print = |archive: Archive, name: &str| {
        let request = Request {
            archive: Some(archive),
            ..Request::default()
        };
        let args = r#"{"description":"The \"shelf\"."}"#;
        let args = json_decode(args.as_bytes()).unwrap();
        let site = Few {
            types: vec![crate::types::PostType::registered("book", &args)],
            ..Few::default()
        };
        let printed = on_few(&site, &request, |page, scope| {
            page.reset_postdata(&request);
            // Its value is what is printed between.
            let got = page.get(scope, &name.replacen("the_", "get_the_", 1), &[]);
            let got = got.unwrap().to_php_string();
            let printed = page.print(scope, (name, &[text("<b>"), text("</b>")]));
            let printed = printed.unwrap();
            if !printed.is_empty() {
                assert_eq!(printed, [&b"<b>"[..], &got, b"</b>"].concat());
            }
            Ok::<_, Unserved>(printed)
        });
        String::from_utf8(printed.unwrap()).unwrap()
    };
    let described = |archive| print(archive, "the_archive_description");
    assert_eq!(described(author("0")), "");
    assert_eq!(described(author("")), "");
    assert_eq!(described(author("Hi")), "<b>Hi</b>");
    let kind = |name: &str| {
        let object = PostTypeObject {
            label: b"Books".to_vec(),
            has_archive: Vec::new(),
            hierarchical: false,
            public: true,
        };
        Archive::PostType(name.into(), object)
    };
    assert_eq!(
        described(kind("book")),
        "<b><p>The &#8220;shelf&#8221;.</p>\n</b>"
    );
    assert_eq!(described(kind("other")), "");
    let (printed, _) = filtered(vec![("get_the_archive_description", text("F"))], || {
        described(kind("other"))
    });
    assert_eq!(printed, "<b>F</b>");
    for (title, shown) in [("0", ""), ("", ""), ("T", "<b>T</b>")] {
        let (printed, _) = filtered(vec![("get_the_archive_title", text(title))], || {
            print(kind("book"), "the_archive_title")
        });
        assert_eq!(printed, shown);
    }
}

/// `number_format_i18n()` prints a number's own digits, past the ones that
/// tell it from the next, and reads a numeric string with spaces around.
#[test]
fn numbers_print_as_php_formats_them() {
    let cases = golden("number");
    assert_eq!(cases.len(), 30);
    for (args, php) in cases {
        let given: Vec<Value> = args
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, v)| v.clone())
            .collect();
        let shown = text_tag("number_format_i18n", &given);
        assert_eq!(shown, Some(Ok(php)), "{given:?}");
    }
}

/// `wp_get_archives()` prints each `format` it knows its own way and any
/// other, a different case too, as a plain link.
#[test]
fn archive_links_take_their_format() {
    let cases = golden("archives");
    assert_eq!(cases.len(), 6);
    for (input, php) in cases {
        let given = input.as_array().unwrap();
        let number = |at: usize| given[at].1.to_int().unsigned_abs();
        let site = Few {
            counts: vec![DateCount {
                year: number(0),
                month: number(1),
                day: 1,
                week: 1,
                posts: 1,
            }],
            ..Few::default()
        };
        let mut args = given[2].1.as_array().unwrap().to_vec();
        args.push((Key::String(b"echo".to_vec()), Value::Int(0)));
        let links = on_few(&site, &single(), |page, scope| {
            page.get(scope, "wp_get_archives", &[Value::Array(args)])
        });
        assert_eq!(links, Ok(php), "{input:?}");
    }
}

/// The conditional tags of menus, sidebars and the Customizer.
#[test]
fn menus_and_sidebars_are_told_as_php_tells_them() {
    let mut site = Fixture::default();
    let sidebars = br#"a:2:{s:9:"sidebar-1";a:1:{i:0;s:8:"search-2";}s:9:"sidebar-2";a:0:{}}"#;
    site.options.insert("sidebars_widgets", sidebars);
    let menu = Term {
        slug: b"header".to_vec(),
        ..term(9, "Header")
    };
    site.terms = vec![("nav_menu", menu)];
    let request = Request::default();
    let is = |name: &str, args: &[Value]| conditional(&site, &request, name, args);
    for (name, count) in [("is_nav_menu", 4), ("is_active_sidebar", 7)] {
        let cases = golden(name);
        assert_eq!(cases.len(), count);
        for (given, php) in cases {
            let told = is(name, std::slice::from_ref(&given)).map(Value::Bool);
            assert_eq!(told, Ok(php), "{name} {given:?}");
        }
        assert_eq!(is(name, &[]), Err(Unserved));
    }
    let (_, php) = golden("is_customize_preview").remove(0);
    assert_eq!(is("is_customize_preview", &[]).map(Value::Bool), Ok(php));
}

/// `the_custom_logo()` prints nothing without a logo, and
/// `wp_strip_all_tags()` what is left of its text.
#[test]
fn a_logo_and_a_stripped_text_are_printed() {
    let print = |name: &str, args: &[Value]| {
        on_few(&Few::default(), &single(), |page, scope| {
            page.print(scope, (name, args))
        })
        .map(Value::String)
    };
    let (_, php) = golden("the_custom_logo").remove(0);
    assert_eq!(print("the_custom_logo", &[]), Ok(php));
    let cases = golden("wp_strip_all_tags");
    assert_eq!(cases.len(), 5);
    for (given, php) in cases {
        let stripped = print("wp_strip_all_tags", std::slice::from_ref(&given));
        assert_eq!(stripped, Ok(php), "{given:?}");
    }
    assert_eq!(print("wp_strip_all_tags", &[]), Err(Unserved));
}

/// A post of a type an extension registered has its format as a class where
/// the type takes formats, whatever other types do.
#[test]
fn a_registered_type_s_posts_have_its_classes() {
    let types = [
        ("book", r#"["title","post-formats"]"#),
        ("film", r#"["title"]"#),
    ];
    let site = Few {
        types: types
            .map(|(name, supports)| {
                let args = format!(r#"{{"supports":{supports}}}"#);
                let args = json_decode(args.as_bytes()).unwrap();
                crate::types::PostType::registered(name, &args)
            })
            .to_vec(),
        ..Few::default()
    };
    let cases = golden("post class");
    assert_eq!(cases.len(), 2);
    for (input, php) in cases {
        let given = input.as_array().unwrap();
        let kind = String::from_utf8(given[1].1.to_php_string()).unwrap();
        let shown = Post {
            status: "publish".into(),
            ..post(given[0].1.to_int().unsigned_abs(), &kind)
        };
        let classes = crate::post::post_class(&site, Some(&Request::default()), "", &shown);
        let php: Vec<Vec<u8>> = php
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, class)| class.to_php_string())
            .collect();
        assert_eq!(classes, php.join(&b' '), "{kind}");
    }
}

/// `get_post_galleries()` hands a gallery without an ID the post's.
#[test]
fn a_gallery_is_handed_the_post_as_its_id() {
    let (_, php) = golden("gallery attributes").remove(0);
    let (_, seen) = filtered(vec![("post_gallery", text("G"))], || {
        on_posts(&[10], &|_| {}, |page, scope| {
            page.get(scope, "get_post_gallery", &[Value::Int(18)])
        })
    });
    let handed = seen
        .into_iter()
        .filter(|(hook, _)| hook == "post_gallery")
        .map(|(_, mut args)| args.remove(0));
    assert_eq!(array_of(handed.collect()), php);
}

/// `comments_popup_link()` in each state of the post: only one without
/// comments that takes neither comments nor pings is off.
#[test]
fn the_comment_link_follows_the_state_of_the_post() {
    let cases = golden("comments link");
    assert_eq!(cases.len(), 24);
    for (input, php) in cases {
        let given = |at: usize| input.as_array().unwrap()[at].1.clone();
        let status = |at: usize| String::from_utf8(given(at).to_php_string()).unwrap();
        let mut request = single();
        request.posts[0].comment_count = given(0).to_int();
        request.posts[0].comment_status = status(1);
        request.posts[0].ping_status = status(2);
        let args = [
            text("None"),
            text("One"),
            text("Many"),
            given(3),
            text("Off"),
        ];
        let link = on_few(&Few::default(), &request, |page, scope| {
            page.print(scope, ("comments_popup_link", &args))
        });
        assert_eq!(link.map(Value::String), Ok(php), "{input:?}");
    }
}

/// `get_previous_comments_link()` takes an empty label as none, and links
/// from a single post only.
#[test]
fn older_comments_are_linked_from_a_single_post() {
    let cases = golden("older comments");
    assert_eq!(cases.len(), 6);
    for (input, php) in cases {
        let given = |at: usize| input.as_array().unwrap()[at].1.clone();
        let vars = given(0).to_php_string();
        let singular = vars.starts_with(b"p=");
        let request = Request {
            uri: [b"/?", &vars[..]].concat(),
            post: Some(1),
            vars: hyscribe_phpser::parse_str(&vars),
            singular,
            archive: (!singular).then_some(Archive::Author(1, None)),
            ..single()
        };
        let link = on_few(&Few::default(), &request, |page, scope| {
            page.get(scope, "get_previous_comments_link", &[given(1)])
        });
        assert_eq!(link, Ok(php), "{input:?}");
    }
}

/// `paginate_comments_links()` links two pages and more.
#[test]
fn comment_pages_are_linked_from_two_on() {
    let cases = golden("comment pages");
    assert_eq!(cases.len(), 3);
    for (args, php) in cases {
        let links = on_few(&Few::default(), &single(), |page, scope| {
            page.get(
                scope,
                "paginate_comments_links",
                std::slice::from_ref(&args),
            )
        });
        assert_eq!(links, Ok(php), "{args:?}");
    }
    let (args, php) = golden("comment pages of an archive").remove(0);
    let archive = Request {
        singular: false,
        archive: Some(Archive::Author(1, None)),
        ..single()
    };
    let links = on_few(&Few::default(), &archive, |page, scope| {
        page.get(scope, "paginate_comments_links", &[args])
    });
    assert_eq!(links, Ok(php));
}

/// `paginate_links()` and `the_posts_pagination()` over their arguments:
/// the pages in the middle, the arguments added and the kind of list.
#[test]
fn page_links_follow_their_arguments() {
    for (kind, tag) in [
        ("page links", "paginate_links"),
        ("posts pagination", "the_posts_pagination"),
    ] {
        let cases = golden(kind);
        assert_eq!(cases.len(), 9);
        for (input, php) in cases {
            let given = input.as_array().unwrap();
            let request = Request {
                uri: b"/?a=1&b=2&paged=5".to_vec(),
                paged: 5,
                max_pages: given[0].1.to_int().unsigned_abs(),
                ..Request::default()
            };
            let links = on_few(&Few::default(), &request, |page, scope| {
                let args = std::slice::from_ref(&given[1].1);
                match tag {
                    "paginate_links" => page.get(scope, tag, args),
                    _ => page.print(scope, (tag, args)).map(Value::String),
                }
            });
            assert_eq!(links, Ok(php), "{tag} {input:?}");
        }
    }
}

/// `wp_get_archives()` lists up to its `limit`, all for an empty one.
#[test]
fn archives_stop_at_the_limit() {
    let cases = golden("archives up to");
    assert_eq!(cases.len(), 3);
    for (input, php) in cases {
        let given = input.as_array().unwrap();
        let number = |at: usize| given[at].1.to_int().unsigned_abs();
        let counts = [(number(0), number(1)), (2020, 2)].map(|(year, month)| DateCount {
            year,
            month,
            day: 1,
            week: 1,
            posts: 1,
        });
        let site = Few {
            counts: counts.to_vec(),
            ..Few::default()
        };
        let args = map_of(&[("limit", given[2].1.clone()), ("echo", Value::Int(0))]);
        let links = on_few(&site, &single(), |page, scope| {
            page.get(scope, "wp_get_archives", &[args])
        });
        assert_eq!(links, Ok(php), "{input:?}");
    }
}

/// An archive of another post type names it in its link, and a week that
/// follows itself is listed once.
#[test]
fn archives_of_another_type_name_it() {
    let count = |year| DateCount {
        year,
        month: 1,
        day: 5,
        week: 1,
        posts: 1,
    };
    let site = Few {
        counts: vec![count(2026), count(2025)],
        types: vec![crate::types::PostType::registered(
            "book",
            &map_of(&[("public", Value::Bool(true))]),
        )],
        ..Few::default()
    };
    let listed = |kind: &str| {
        let args = [
            ("type", text("weekly")),
            ("post_type", text(kind)),
            ("echo", Value::Int(0)),
        ];
        let args = map_of(&args);
        let list = on_few(&site, &single(), |page, scope| {
            page.get(scope, "wp_get_archives", &[args])
        });
        String::from_utf8(list.unwrap().to_php_string()).unwrap()
    };
    let (own, posts) = (listed("book"), listed("post"));
    assert_eq!(own.matches("<li>").count(), 1, "{own}");
    assert!(own.contains("w=1&#038;post_type=book"), "{own}");
    assert!(!posts.contains("post_type"), "{posts}");
}

/// `get_categories()` takes an empty string as no `parent`, and any other as
/// the ID of one.
#[test]
fn categories_are_listed_under_a_parent() {
    let site = Few {
        below: Some(Term {
            parent: 1,
            ..term(4, "Below")
        }),
        ..Few::default()
    };
    let cases = golden("categories under");
    assert_eq!(cases.len(), 6);
    for (args, php) in cases {
        let found = on_few(&site, &single(), |page, scope| {
            page.get(scope, "get_categories", std::slice::from_ref(&args))
        });
        let named = found.unwrap().as_array().unwrap().to_vec();
        let name = |term: Value| property(&term, "name").unwrap().clone();
        let names: Vec<Value> = named.into_iter().map(|(_, term)| name(term)).collect();
        // Categories of the site the recording does not have.
        let own = [text("Aaa empty"), text("Zed")];
        let names = names.into_iter().filter(|name| !own.contains(name));
        let mut names: Vec<Value> = names.collect();
        names.sort_by_key(Value::to_php_string);
        assert_eq!(array_of(names), php, "{args:?}");
    }
}

/// `get_header_image()` and `get_custom_header()` as the theme's support and
/// the site's choice say: a random one, the default one or its own.
#[test]
fn the_header_image_is_the_one_chosen() {
    let known = map_of(&[
        ("url", text("%s/a.jpg")),
        ("thumbnail_url", text("%s/a-t.jpg")),
    ]);
    let registered = map_of(&[("a", known)]);
    let theme = b"/wp-content/themes/";
    // The addresses of PHP's theme, as those of the test's.
    let as_ours = |php: &Value| {
        let shown = php.to_php_string();
        let file = shown.windows(theme.len()).any(|part| part == theme);
        let name = shown.rsplit(|&b| b == b'/').next().unwrap_or_default();
        let name = String::from_utf8_lossy(name);
        match file {
            true => text(&format!("http://s.test/wp-content/themes/parent/{name}")),
            false => php.clone(),
        }
    };
    let cases = golden("header");
    assert_eq!(cases.len(), 24);
    for (input, php) in cases {
        let given = input.as_array().unwrap();
        let property = |name: &'static str| (name, given[0].1.get_str(name).unwrap().clone());
        let names = ["random-default", "default-image", "width", "height"];
        let support = names.map(property);
        let mods = [("header_image", given[1].1.clone())];
        let (image, header) = with_headers(&[], (&support, &mods), &registered, |page, scope| {
            let mut get = |name| page.get(scope, name, &[]).unwrap();
            (get("get_header_image"), get("get_custom_header"))
        });
        let php = php.as_array().unwrap();
        assert_eq!(image, as_ours(&php[0].1), "{input:?}");
        let Value::Object { properties, .. } = header else {
            panic!("{header:?}")
        };
        let expected = php[1].1.as_array().unwrap().iter();
        let expected: Vec<_> = expected.map(|(k, v)| (k.clone(), as_ours(v))).collect();
        assert_eq!(properties, expected, "{input:?}");
    }
}

/// The navigation around the page links is labelled as its heading reads
/// where no label is given.
#[test]
fn a_pagination_is_labelled_as_its_heading() {
    let request = Request {
        uri: b"/?a=1&b=2&paged=5".to_vec(),
        paged: 5,
        max_pages: 2,
        ..Request::default()
    };
    let cases = golden("labelled pagination");
    assert_eq!(cases.len(), 5);
    for (args, php) in cases {
        let shown = on_few(&Few::default(), &request, |page, scope| {
            page.print(scope, ("the_posts_pagination", std::slice::from_ref(&args)))
        });
        assert_eq!(shown.map(Value::String), Ok(php), "{args:?}");
    }
}

/// `wp_trim_words()` takes no `$more` as its default and leaves an argument
/// past its own aside.
#[test]
fn trimmed_words_take_their_arguments() {
    let cases = golden("wp_trim_words");
    assert_eq!(cases.len(), 3);
    for (args, php) in cases {
        let given = args.as_array().unwrap().iter();
        let given: Vec<Value> = given.map(|(_, value)| value.clone()).collect();
        assert_eq!(text_tag("wp_trim_words", &given), Some(Ok(php)), "{args:?}");
    }
}

/// `get_categories()` answers strings for names, and an argument it does not
/// port is refused; so is a title asked for as a value that PHP would print.
#[test]
fn names_are_texts_and_what_is_not_ported_is_refused() {
    let get = |name: &str, args: &[Value]| {
        on_few(&Few::default(), &single(), |page, scope| {
            page.get(scope, name, args)
        })
    };
    let names = golden("categories").into_iter();
    let mut names = names.filter(|(args, _)| args.get_str("fields") == Some(&text("names")));
    let (args, php) = names.next().unwrap();
    assert_eq!(get("get_categories", &[args]), Ok(php));
    let unported = map_of(&[("slug", text("zed"))]);
    assert_eq!(get("get_categories", &[unported]), Err(Unserved));
    for name in ["single_post_title", "single_term_title"] {
        assert_eq!(get(name, &[text(""), Value::Bool(true)]), Err(Unserved));
        assert_eq!(get(name, &[text("")]), Err(Unserved));
    }
}
