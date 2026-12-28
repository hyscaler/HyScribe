// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::Term;
use hyscribe_model::block_templates::{RegisteredPart, RegisteredTemplate};
use hyscribe_testkit::unhex;

use super::*;
use crate::fixture::DefaultInstall;
use crate::post::body_class;
use crate::theme::twentytwentyfive;

/// The default install with post 1's and page 2's `_wp_page_template` as
/// given, `None` for none, and the privacy policy page option as given.
struct Templated {
    base: DefaultInstall,
    template: Option<Vec<u8>>,
    policy: Option<Vec<u8>>,
}

impl Site for Templated {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "wp_page_for_privacy_policy" => self.policy.clone(),
            _ => self.base.option(name),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.base.post(id)
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.base.post_terms(post_id, taxonomy)
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        match key {
            "_wp_page_template" => self.template.clone(),
            _ => self.base.post_meta(post_id, key),
        }
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.base.query(query)
    }
}

/// Every line of `reference/site-edits/page-templates.php`: the template
/// `_wp_page_template` puts first in a post's and a page's hierarchy, and
/// their body classes.
#[test]
fn page_templates_match_php() {
    let golden = include_str!("../../tests/golden/page-templates.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let site = Templated {
            base: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            template: (fields[0] != "-").then(|| unhex(fields[0])),
            policy: None,
        };
        let request = site.base.request(match fields[1] {
            "1" => "p=1",
            _ => "page_id=2",
        });
        // PHP's hierarchy by priority, a repeated slug where it is last.
        let php: Vec<String> = fields[2]
            .split(',')
            .map(|slug| {
                slug.trim_end_matches(".php")
                    .trim_end_matches(".html")
                    .into()
            })
            .collect();
        let php: Vec<String> = (0..php.len())
            .filter(|at| !php[at + 1..].contains(&php[*at]))
            .map(|at| php[at].clone())
            .collect();
        // The type's own three, then `singular` and `index`.
        let own: Vec<String> = php[php.len() - 3..]
            .iter()
            .cloned()
            .chain(["singular".into(), "index".into()])
            .collect();
        let ours = with_page_template(&site, &request, &own);
        assert_eq!(ours[..ours.len() - 2], php[..], "{line}");
        let classes = body_class(&site, &request, ("twentytwentyfive", "twentytwentyfive"));
        assert_eq!(String::from_utf8_lossy(&classes), fields[3], "{line}");
    }
    assert_eq!(golden.lines().count(), 36);
}

/// An attachment's page template is not tried.
#[test]
fn attachments_have_no_page_template() {
    let site = Templated {
        base: DefaultInstall { home: Vec::new() },
        template: Some(b"wp-custom-template-landing".to_vec()),
        policy: None,
    };
    let mut request = site.base.request("p=1");
    request.posts[0].post_type = "attachment".into();
    let candidates = vec!["single".to_string()];
    assert_eq!(with_page_template(&site, &request, &candidates), candidates);
    request.posts[0].post_type = "post".into();
    request.singular = false;
    assert_eq!(with_page_template(&site, &request, &candidates), candidates);
}

/// Templates and parts saved for themes, newest first, the theme's own
/// with an area term or none.
struct Saved(Vec<(Post, &'static str, Option<&'static str>)>);

fn saved(id: u64, post_type: &str, name: &str, content: &str) -> Post {
    Post {
        id,
        post_type: post_type.into(),
        name: name.into(),
        content: content.into(),
        status: "publish".into(),
        ..Post::default()
    }
}

impl Site for Saved {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }
    fn post(&self, _: u64) -> Option<Post> {
        None
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        let (_, theme, area) = self.0.iter().find(|(post, ..)| post.id == post_id).unwrap();
        let name = match taxonomy {
            "wp_theme" => Some(*theme),
            _ => *area,
        };
        let term = |name: &str| Term {
            name: name.into(),
            ..Term::default()
        };
        name.map(term).into_iter().collect()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        assert_eq!(query.limit, u32::MAX);
        let posts = self.0.iter().map(|(post, ..)| post.clone());
        posts
            .filter(|post| query.post_types == [post.post_type.clone()])
            .filter(|post| query.names.iter().any(|name| name.as_bytes() == post.name))
            .collect()
    }
}

fn candidates(slugs: &[&str]) -> Vec<String> {
    slugs.iter().map(ToString::to_string).collect()
}

/// `resolve_block_template()`: the theme's posts by the candidates'
/// priority over its files, as many as there are slugs, a slug not asked
/// for first; an emptied template shows its file, if there is one.
#[test]
fn saved_templates_take_the_place_of_files() {
    let theme = twentytwentyfive();
    let file = |slug: &str| theme.template(&[slug.into()]).unwrap().1.to_vec();
    let template = |site: &Saved, slugs: &[&str]| block_template(&theme, site, &candidates(slugs));
    let found = |site: &Saved, slugs: &[&str]| template(site, slugs).map(|(_, content)| content);
    let slug = |site: &Saved, slugs: &[&str]| template(site, slugs).map(|(slug, _)| slug);
    let site = Saved(vec![
        (
            saved(5, "wp_template", "archive", ""),
            "twentytwentyfive",
            None,
        ),
        (
            saved(6, "wp_template", "blank", "0"),
            "twentytwentyfive",
            None,
        ),
        (
            saved(1, "wp_template", "index", "new index"),
            "twentytwentyfive",
            None,
        ),
        (
            saved(2, "wp_template", "index", "old index"),
            "TwentyTwentyFive",
            None,
        ),
        (
            saved(3, "wp_template", "single", "single"),
            "twentytwentyfive",
            None,
        ),
        (
            saved(4, "wp_template", "home", "other"),
            "twentytwentyfour",
            None,
        ),
    ]);
    assert_eq!(found(&site, &["index"]), Some(b"new index".to_vec()));
    // Two slugs find the two newest posts, both index templates, which
    // leave the single template to its file.
    let file_single = Some(file("single"));
    assert_eq!(found(&site, &["single", "index", "index"]), file_single);
    // Another theme's template is not this one's.
    assert_eq!(found(&site, &["home", "index"]), Some(file("home")));
    // The slug asked for as `Single` finds `single`, which takes priority.
    assert_eq!(found(&site, &["Single", "home"]), Some(b"single".to_vec()));
    // Its slug is the post's, and a file's its own.
    assert_eq!(slug(&site, &["Single", "home"]), Some(b"single".to_vec()));
    assert_eq!(slug(&site, &["page", "home"]), Some(b"page".to_vec()));
    assert_eq!(found(&site, &["archive", "index"]), Some(file("archive")));
    assert_eq!(found(&site, &["blank", "index"]), Some(b"0".to_vec()));
    assert_eq!(found(&site, &["page", "home"]), Some(file("page")));
    assert_eq!(found(&site, &["nothing"]), None);
}

/// [`Saved`] with the block templates extensions registered.
struct Registered(Saved, Vec<RegisteredTemplate>);

impl Site for Registered {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.0.post(id)
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.0.post_terms(post_id, taxonomy)
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(post_id, key)
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.0.query(query)
    }
    fn registered_templates(&self) -> Arc<Vec<RegisteredTemplate>> {
        Arc::new(self.1.clone())
    }
}

/// [`Saved`] with the template parts extensions registered.
struct Parts(Saved, Vec<RegisteredPart>);

impl Site for Parts {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.0.post(id)
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.0.post_terms(post_id, taxonomy)
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(post_id, key)
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.0.query(query)
    }
    fn registered_parts(&self) -> Vec<RegisteredPart> {
        self.1.clone()
    }
}

fn part(plugin: &str, slug: &str, content: &str) -> RegisteredPart {
    RegisteredPart {
        plugin: plugin.into(),
        slug: slug.into(),
        content: content.into(),
        area: "header".into(),
        ..RegisteredPart::default()
    }
}

/// A plugin's part is found by its theme, `namespace/namespace`, and slug,
/// after the site's saved part of that theme and slug, which an emptied
/// one keeps; a theme's own saved part of the slug is not the plugin's.
#[test]
fn registered_parts_come_after_the_saved_part_of_their_theme() {
    let theme = twentytwentyfive();
    let site = Parts(
        Saved(vec![
            (
                saved(1, "wp_template_part", "mini-cart", "site's"),
                "shop/shop",
                Some("footer"),
            ),
            (
                saved(2, "wp_template_part", "header", "theme's"),
                "twentytwentyfive",
                None,
            ),
            (
                saved(3, "wp_template_part", "emptied", ""),
                "shop/shop",
                None,
            ),
        ]),
        vec![
            part("shop", "mini-cart", "shop's cart"),
            part("shop", "header", "shop's header"),
            part("shop", "emptied", "shop's emptied"),
            part("other", "other-part", "other's"),
        ],
    );
    let found = |theme_name: &[u8], slug: &[u8]| plugin_part(&theme, &site, theme_name, slug);
    assert_eq!(found(b"shop/shop", b"mini-cart"), Some(b"site's".to_vec()));
    assert_eq!(
        found(b"shop/shop", b"header"),
        Some(b"shop's header".to_vec())
    );
    assert_eq!(found(b"shop/shop", b"emptied"), Some(Vec::new()));
    assert_eq!(
        found(b"other/other", b"other-part"),
        Some(b"other's".to_vec())
    );
    // Neither the bare namespace nor another plugin's theme finds it.
    assert_eq!(found(b"shop", b"header"), None);
    assert_eq!(found(b"other/other", b"header"), None);
    assert_eq!(found(b"shop/shop", b"nothing"), None);
    // The theme's own part of the slug is the theme's.
    assert_eq!(
        template_part(&theme, &site, b"header"),
        Some((b"theme's".to_vec(), b"uncategorized".to_vec()))
    );
    // A site without extensions has none.
    assert!(site.0.registered_parts().is_empty());
}

fn registered(plugin: &str, slug: &str, content: &str) -> RegisteredTemplate {
    RegisteredTemplate {
        plugin: plugin.into(),
        slug: slug.into(),
        content: content.into(),
        ..RegisteredTemplate::default()
    }
}

/// `resolve_block_template()` with the registry: the site's saved
/// template, then the theme's file, then the first registered of a slug,
/// by the candidates' priority.
#[test]
fn registered_templates_come_after_saved_ones_and_files() {
    let theme = twentytwentyfive();
    let file = |slug: &str| theme.template(&[slug.into()]).unwrap().1.to_vec();
    let site_posts = Saved(vec![
        (
            saved(7, "wp_template", "archive-product", "saved archive"),
            "twentytwentyfive",
            None,
        ),
        (
            saved(8, "wp_template", "page-cart", ""),
            "twentytwentyfive",
            None,
        ),
    ]);
    let site = Registered(
        site_posts,
        vec![
            registered("shop", "single-product", "shop single"),
            registered("other", "single-product", "other single"),
            registered("shop", "404", "shop 404"),
            registered("shop", "archive-product", "shop archive"),
            registered("shop", "page-cart", "shop cart"),
            registered("shop", "taxonomy-product_cat", "shop category"),
        ],
    );
    let template = |slugs: &[&str]| block_template(&theme, &site, &candidates(slugs));
    let found = |slugs: &[&str]| template(slugs).map(|(_, content)| content);
    let single = [
        "single-product-shirt",
        "single-product",
        "single",
        "singular",
        "index",
    ];
    assert_eq!(found(&single), Some(b"shop single".to_vec()));
    assert_eq!(template(&single).unwrap().0, b"single-product".to_vec());
    assert_eq!(
        found(&["single-post", "single", "index"]),
        Some(file("single"))
    );
    assert_eq!(found(&["404", "index"]), Some(file("404")));
    let archive = ["archive-product", "archive", "index"];
    assert_eq!(found(&archive), Some(b"saved archive".to_vec()));
    // A saved template emptied shows nothing: the extension's is no file.
    assert_eq!(found(&["page-cart", "page", "index"]), Some(Vec::new()));
    let category = [
        "taxonomy-product_cat-shirts",
        "taxonomy-product_cat",
        "taxonomy",
        "archive",
    ];
    assert_eq!(found(&category), Some(b"shop category".to_vec()));
    assert_eq!(found(&["taxonomy", "archive"]), Some(file("archive")));
    // A saved template of another slug leaves the registered one first.
    let other = Registered(
        Saved(vec![(
            saved(9, "wp_template", "single", "saved single"),
            "twentytwentyfive",
            None,
        )]),
        vec![registered("shop", "single-product", "shop single")],
    );
    let found = block_template(&theme, &other, &candidates(&single));
    assert_eq!(found.unwrap().1, b"shop single".to_vec());
    // A site registers none of its own.
    assert!(other.0.registered_templates().is_empty());
}

/// `render_block_core_template_part()`: the theme's newest published part,
/// its area `uncategorized` without a term, else the theme's file.
#[test]
fn saved_parts_take_the_place_of_files() {
    let theme = twentytwentyfive();
    let site = Saved(vec![
        (
            saved(1, "wp_template_part", "header", "new"),
            "twentytwentyfive",
            None,
        ),
        (
            saved(2, "wp_template_part", "header", "old"),
            "twentytwentyfive",
            Some("header"),
        ),
        (
            saved(3, "wp_template_part", "footer", "other"),
            "twentytwentyfour",
            Some("footer"),
        ),
        (
            saved(4, "wp_template_part", "mine", "mine"),
            "twentytwentyfive",
            Some("footer"),
        ),
    ]);
    let part = |slug: &[u8]| template_part(&theme, &site, slug);
    assert_eq!(
        part(b"header"),
        Some((b"new".to_vec(), b"uncategorized".to_vec()))
    );
    assert_eq!(part(b"mine"), Some((b"mine".to_vec(), b"footer".to_vec())));
    let (file, area) = theme.part(b"footer").unwrap();
    assert_eq!(part(b"footer"), Some((file.to_vec(), area.to_vec())));
    assert_eq!(part(b"nothing"), None);
}

/// The privacy policy page's body class, the option naming page 2 by ID,
/// name or title, as `reference/pages/golden.sh site-edits` recorded it;
/// none where it names another page.
#[test]
fn privacy_policy_pages_match_php() {
    let golden = include_str!("../../../hyscribe-http/tests/golden/pages-site-edits.tsv");
    let class = |policy: &[u8]| {
        let site = Templated {
            base: DefaultInstall { home: Vec::new() },
            template: Some(b"default".to_vec()),
            policy: Some(policy.to_vec()),
        };
        let request = site.base.request("page_id=2");
        String::from_utf8(body_class(
            &site,
            &request,
            ("twentytwentyfive", "twentytwentyfive"),
        ))
        .unwrap()
    };
    let mut count = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let Some(policy) = fields[0].strip_prefix("wp_page_for_privacy_policy=") else {
            continue;
        };
        if policy.contains('&') {
            continue;
        }
        let page = String::from_utf8(unhex(fields[4])).unwrap();
        let php = page.split("<body class=\"").nth(1).unwrap();
        let php = php.split('"').next().unwrap();
        assert_eq!(
            class(&hyscribe_phpser::urldecode(policy.as_bytes())),
            php,
            "{policy}"
        );
        count += 1;
    }
    assert_eq!(count, 3);
    assert!(!class(b"3").contains("privacy-policy"));
}

/// Records the template each `hooked_block_types` call is handed.
struct Spy(std::sync::Mutex<Vec<Value>>);

impl hyscribe_model::hooks::Dispatch for Spy {
    fn attached(&self, hook: &str) -> bool {
        hook == "hooked_block_types"
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        if let Some(context) = args.get(2) {
            self.0.lock().unwrap().push(context.clone());
        }
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// A hook is handed the `WP_Block_Template` of a template as PHP builds it:
/// a saved one with its post's title, excerpt and status, a file with the
/// title and description of its default type, a part with its area.
#[test]
fn hooks_are_handed_the_whole_template() {
    use hyscribe_model::hooks::{Dispatch, scoped};
    let theme = twentytwentyfive();
    let mut post = saved(1, "wp_template", "index", "<!-- wp:post-title /-->");
    post.title = b"Mine".to_vec();
    post.excerpt = b"About mine".to_vec();
    let mut part = saved(2, "wp_template_part", "mine", "<!-- wp:post-title /-->");
    part.title = b"Part".to_vec();
    let site = Saved(vec![
        (post, "twentytwentyfive", None),
        (part, "twentytwentyfive", Some("footer")),
    ]);
    let spy = std::sync::Arc::new(Spy(std::sync::Mutex::new(Vec::new())));
    let dispatch: std::sync::Arc<dyn Dispatch> = spy.clone();
    let text = |value: &str| Some(Value::String(value.as_bytes().to_vec()));
    let first = |spy: &Spy| spy.0.lock().unwrap().remove(0);
    scoped(&dispatch, || {
        block_template(&theme, &site, &candidates(&["index"]));
        let context = first(&spy);
        assert_eq!(context.get_str("title").cloned(), text("Mine"));
        assert_eq!(context.get_str("description").cloned(), text("About mine"));
        assert_eq!(context.get_str("status").cloned(), text("publish"));
        assert_eq!(context.get_str("source").cloned(), text("custom"));
        assert_eq!(
            context.get_str("content").cloned(),
            text("<!-- wp:post-title /-->")
        );
        spy.0.lock().unwrap().clear();
        block_template(&theme, &site, &candidates(&["404"]));
        let context = first(&spy);
        assert_eq!(context.get_str("title").cloned(), text("Page: 404"));
        assert_eq!(context.get_str("source").cloned(), text("theme"));
        assert_eq!(context.get_str("status").cloned(), text("publish"));
        spy.0.lock().unwrap().clear();
        block_template(&theme, &site, &candidates(&["page-no-title"]));
        let context = first(&spy);
        assert_eq!(context.get_str("title").cloned(), text("Page No Title"));
        spy.0.lock().unwrap().clear();
        template_part(&theme, &site, b"mine");
        let context = first(&spy);
        assert_eq!(context.get_str("title").cloned(), text("Part"));
        assert_eq!(context.get_str("area").cloned(), text("footer"));
        assert_eq!(context.get_str("type").cloned(), text("wp_template_part"));
        spy.0.lock().unwrap().clear();
        template_part(&theme, &site, b"header");
        let context = first(&spy);
        assert_eq!(context.get_str("title").cloned(), text("Header"));
        assert_eq!(context.get_str("source").cloned(), text("theme"));
        assert!(context.get_str("area").is_some());
    });
}

/// The saved templates (each with whether it is a suggestion) of
/// `wp_template` for Twenty Twenty-Five, and the extensions' templates.
struct Listed(Vec<(Post, bool)>, Vec<RegisteredTemplate>);

impl Site for Listed {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }
    fn post(&self, _: u64) -> Option<Post> {
        None
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        vec![Term {
            name: "twentytwentyfive".into(),
            ..Term::default()
        }]
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        let (_, suggestion) = self.0.iter().find(|(post, _)| post.id == post_id)?;
        (key == "is_wp_suggestion" && *suggestion).then(|| b"1".to_vec())
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        assert!(query.names.is_empty());
        let posts = self.0.iter().map(|(post, _)| post.clone());
        posts
            .filter(|post| query.post_types == [post.post_type.clone()])
            .collect()
    }
    fn registered_templates(&self) -> Arc<Vec<RegisteredTemplate>> {
        Arc::new(self.1.clone())
    }
}

fn titled(slug: &str, title: &str, post_types: &[&str]) -> RegisteredTemplate {
    RegisteredTemplate {
        plugin: "shop".into(),
        slug: slug.into(),
        title: title.into(),
        post_types: post_types.iter().map(ToString::to_string).collect(),
        ..RegisteredTemplate::default()
    }
}

fn pair(slug: &str, title: &str) -> (String, String) {
    (slug.into(), title.into())
}

/// `get_page_templates()` with the extensions' block templates: those that
/// name the post type and that neither a theme file nor a saved template
/// hides, then the saved custom templates of no theme file for every type
/// (a title of its own, else the registered one), by title.
#[test]
fn extension_templates_join_the_page_templates() {
    let theme = twentytwentyfive();
    let mut untitled = saved(3, "wp_template", "ext-untitled", "");
    untitled.title = b"ext-untitled".to_vec();
    let mut mine = saved(4, "wp_template", "ext-mine", "");
    mine.title = b"Mine".to_vec();
    let mut retitled = saved(10, "wp_template", "ext-retitled", "");
    retitled.title = b"Retitled".to_vec();
    let site = Listed(
        vec![
            (untitled, false),
            (mine, false),
            (retitled, false),
            // A suggestion, a default type and a theme file are not custom
            // templates of no file.
            (saved(5, "wp_template", "ext-suggested", ""), true),
            (saved(6, "wp_template", "404", ""), false),
            (saved(7, "wp_template", "single", ""), false),
            // Saved over a registered template of the slug, which it hides.
            (saved(8, "wp_template", "ext-over", ""), false),
            (saved(9, "wp_part", "ext-part", ""), false),
        ],
        vec![
            titled("ext-landing", "Landing", &["page"]),
            titled("ext-post-only", "Post only", &["post"]),
            titled("ext-untitled", "Untitled one", &["post"]),
            titled("single", "Hidden by the theme's file", &["page"]),
            titled("ext-over", "Hidden by the saved", &["page"]),
            // A saved template with a title of its own keeps it.
            titled("ext-retitled", "Registered title", &["page"]),
        ],
    );
    let listed = || vec![pair("page-no-title", "Page No Title")];
    let page = extension_page_templates(&theme, &site, listed(), "page");
    assert_eq!(
        page,
        [
            pair("ext-over", "Hidden by the saved"),
            pair("ext-landing", "Landing"),
            pair("ext-mine", "Mine"),
            pair("page-no-title", "Page No Title"),
            pair("ext-retitled", "Retitled"),
            pair("ext-untitled", "Untitled one"),
        ]
    );
    let post = extension_page_templates(&theme, &site, listed(), "post");
    assert_eq!(
        post,
        [
            pair("ext-over", "Hidden by the saved"),
            pair("ext-mine", "Mine"),
            pair("page-no-title", "Page No Title"),
            pair("ext-post-only", "Post only"),
            pair("ext-retitled", "Retitled"),
            pair("ext-untitled", "Untitled one"),
        ]
    );
    // A classic theme's are its own files' alone.
    let classic = crate::theme::packaged(crate::theme::Package {
        slug: "kite".into(),
        template: "kite".into(),
        style: String::new(),
        global: Arc::new(crate::theme::classic_global_styles(
            (None, None),
            None,
            &|_| Value::Bool(false),
        )),
        features: Vec::new(),
        formats: Vec::new(),
        templates: Vec::new(),
        variations: Box::new(Default::default),
        parts: Box::new(Default::default),
        registers: Default::default(),
    });
    let own = extension_page_templates(&classic, &site, listed(), "page");
    assert_eq!(own, listed());
    // A template listed already is retitled, not repeated.
    let listed = vec![pair("ext-mine", "Old")];
    let again = extension_page_templates(&theme, &site, listed, "attachment");
    assert_eq!(
        again,
        [
            pair("ext-over", "Hidden by the saved"),
            pair("ext-mine", "Mine"),
            pair("ext-retitled", "Retitled"),
            pair("ext-untitled", "Untitled one"),
        ]
    );
}

#[test]
fn saved_parts_need_the_active_theme_or_a_registered_plugin_theme() {
    let theme = twentytwentyfive();
    let saved = Saved(vec![
        (
            saved(1, "wp_template_part", "top", "inactive"),
            "old",
            Some("header"),
        ),
        (
            saved(2, "wp_template_part", "top", "plugin"),
            "shop/shop",
            Some("footer"),
        ),
        (
            saved(3, "wp_template_part", "top", "active"),
            "twentytwentyfive",
            Some("header"),
        ),
    ]);
    let render = |site: &dyn Site, name: &str| {
        let markup = format!(r#"<!-- wp:template-part {{"slug":"top","theme":"{name}"}} /-->"#);
        let html =
            crate::template::render_content(&theme, site, &Request::default(), markup.as_bytes());
        String::from_utf8(html).unwrap()
    };
    assert_eq!(render(&saved, "old"), "");
    assert_eq!(render(&saved, "shop/shop"), "");
    assert_eq!(
        render(&saved, "twentytwentyfive"),
        r#"<header class="wp-block-template-part">active</header>"#
    );
    let shop = Parts(saved, vec![part("shop", "top", "file")]);
    assert_eq!(render(&shop, "old"), "");
    assert_eq!(
        render(&shop, "shop/shop"),
        r#"<div class="wp-block-template-part">plugin</div>"#
    );
    // A template alone does not register the plugin's parts: PHP renders a
    // saved part of another theme only where the plugin's callback is set.
    let templates = Registered(shop.0, vec![registered("shop", "index", "file")]);
    assert_eq!(render(&templates, "shop/shop"), "");
    assert_eq!(render(&templates, "old"), "");
}

/// A site that answers who owns a theme is not asked for a copy of every part.
struct Owner(Saved, bool, std::cell::Cell<usize>);

impl Site for Owner {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.0.post(id)
    }
    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.0.post_terms(post_id, taxonomy)
    }
    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(post_id, key)
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.0.query(query)
    }
    fn registers_parts_of(&self, _theme: &[u8]) -> bool {
        self.1
    }
    fn registered_parts(&self) -> Vec<RegisteredPart> {
        self.2.set(self.2.get() + 1);
        vec![part("shop", "top", "file")]
    }
}

#[test]
fn a_theme_nobody_owns_copies_no_parts() {
    let theme = twentytwentyfive();
    let unowned = Owner(Saved(vec![]), false, std::cell::Cell::new(0));
    for _ in 0..3 {
        assert_eq!(plugin_part(&theme, &unowned, b"x/x", b"top"), None);
    }
    assert_eq!(unowned.2.get(), 0);
    let owned = Owner(Saved(vec![]), true, std::cell::Cell::new(0));
    assert!(plugin_part(&theme, &owned, b"shop/shop", b"top").is_some());
    assert_eq!(owned.2.get(), 1);
}

/// `get_block_templates`: answers what `answer` makes of what it is handed,
/// which it keeps.
type Answer = fn(Vec<Value>) -> Value;

struct Found(std::sync::Mutex<Vec<Value>>, Answer);

impl hyscribe_model::hooks::Dispatch for Found {
    fn attached(&self, hook: &str) -> bool {
        hook == FOUND
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        let mut handed = self.0.lock().unwrap();
        *handed = [std::slice::from_ref(&value), args].concat();
        let found = value.as_array().unwrap().iter();
        (self.1)(found.map(|(_, template)| template.clone()).collect())
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The page takes the first of the templates a plugin leaves, by the order of
/// the hierarchy; one emptied takes its file, and an answer that is no list
/// changes nothing.
#[test]
fn a_filter_chooses_among_the_templates_found() {
    use hyscribe_model::hooks::{Dispatch, scoped};
    let theme = twentytwentyfive();
    let own = saved(1, "wp_template", "page", "<!-- wp:post-title /-->");
    let site = Saved(vec![(own, "twentytwentyfive", None)]);
    let run = |answer: Answer| {
        let found = Arc::new(Found(std::sync::Mutex::new(Vec::new()), answer));
        let dispatch: Arc<dyn Dispatch> = found.clone();
        let slugs = candidates(&["page", "singular", "index"]);
        let made = scoped(&dispatch, || block_template(&theme, &site, &slugs));
        let made = made.map(|(slug, content)| (String::from_utf8(slug).unwrap(), content));
        let handed = found.0.lock().unwrap().clone();
        (made, handed)
    };
    let title = b"<!-- wp:post-title /-->".to_vec();
    let (made, handed) = run(list);
    assert_eq!(made, Some(("page".into(), title.clone())));
    let field = |n: i64, name: &str| {
        handed[0].as_array().unwrap()[n as usize]
            .1
            .get_str(name)
            .cloned()
    };
    let string = |text: &str| Some(Value::String(text.into()));
    assert_eq!(field(0, "slug"), string("page"));
    assert_eq!(field(0, "source"), string("custom"));
    assert_eq!(field(0, "has_theme_file"), Some(Value::Bool(true)));
    assert_eq!(field(1, "slug"), string("index"));
    let query = r#"{"slug__in":["page","singular","index"],"slug__not_in":["page"]}"#;
    let query = hyscribe_phpser::json_decode(query.as_bytes()).unwrap();
    assert_eq!(handed[1..], [query, Value::String(b"wp_template".to_vec())]);
    // An answer that is no list, and one that has nothing.
    assert_eq!(run(|_| Value::Bool(false)).0, Some(("page".into(), title)));
    assert_eq!(run(|_| list([])).0, None);
    let (left, _) = run(|found| list(found.into_iter().skip(1)));
    assert_eq!(left.unwrap().0, "index");
    let (added, _) = run(|found| {
        let own = br#"[{"slug":"","content":"none"},{"slug":"index","content":"last"},{"slug":"singular","content":"mine"}]"#;
        let own = hyscribe_phpser::json_decode(own).unwrap();
        let own = own.as_array().unwrap().iter().map(|(_, t)| t.clone());
        list(own.chain(found.into_iter().skip(1)))
    });
    assert_eq!(added, Some(("singular".into(), b"mine".to_vec())));
    let (emptied, _) =
        run(|_| list([hyscribe_phpser::json_decode(br#"{"slug":"page","content":""}"#).unwrap()]));
    let file = theme.template(&["page".to_string()]).unwrap().1.to_vec();
    assert_eq!(emptied, Some(("page".into(), file)));
    let (bare, _) =
        run(|_| list([hyscribe_phpser::json_decode(br#"{"slug":"singular"}"#).unwrap()]));
    assert_eq!(bare, Some(("singular".into(), Vec::new())));
}

/// No more of an answer is read than [`MOST_FOUND`].
#[test]
fn an_answer_of_templates_is_bounded() {
    use hyscribe_model::hooks::{Dispatch, scoped};
    let many: Answer = |found| list(vec![found[0].clone(); MOST_FOUND + 1]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Found(std::sync::Mutex::new(Vec::new()), many));
    let one = hyscribe_phpser::json_decode(br#"{"slug":"a"}"#).unwrap();
    let made = scoped(&dispatch, || {
        filter_found(vec![one], Vec::new(), None, "wp_template")
    });
    assert_eq!(made.len(), MOST_FOUND);
}
