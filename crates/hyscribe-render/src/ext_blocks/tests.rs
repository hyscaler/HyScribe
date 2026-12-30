// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::hooks::{BlockAssets, Dispatch, ExtBlock, scoped};
use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Key, Value, json_decode};

use crate::blocks::Block;
use crate::site::{Request, Site};

use super::{MAX_BLOCK_ARG, crossing, filtered_metadata, heavy, weight};
use crate::template::{Renderer, render_content};
use crate::theme::twentytwentyfive;

/// A site with two posts, and the second of them in every query.
struct Posts;

impl Site for Posts {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        b"http://example.test".to_vec()
    }

    fn post(&self, id: u64) -> Option<Post> {
        // Post 404 is gone by the time its item renders.
        if id == 404 {
            return None;
        }
        // Posts from 100 on are synced patterns of a paragraph.
        let pattern = id >= 100;
        Some(Post {
            id,
            post_type: if pattern { "wp_block" } else { "post" }.into(),
            status: "publish".into(),
            content: if pattern {
                b"<!-- wp:paragraph --><p>pat</p><!-- /wp:paragraph -->".to_vec()
            } else {
                Vec::new()
            },
            ..Post::default()
        })
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        // The pattern 101 had the card ignored.
        (id == 101 && key == "_wp_ignored_hooked_blocks").then(|| br#"["ext\/card"]"#.to_vec())
    }

    fn extension_interactivity(&self) -> crate::site::Interactivity {
        let label = Value::Array(vec![(Key::String(b"label".to_vec()), text("Seeded"))]);
        crate::site::Interactivity {
            state: vec![(Key::String(b"ext/live".to_vec()), label)].into(),
            config: std::sync::Arc::default(),
        }
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        vec![
            self.post(11).unwrap_or_default(),
            Post {
                id: 404,
                ..Post::default()
            },
        ]
    }
}

/// An extension with a card block, a static one, and filters of the
/// context, which its blocks' labels say what to do in.
#[derive(Default)]
struct Ext {
    filters_context: bool,
    /// 0 leaves the metadata, 1 changes it, 2 answers what is no settings.
    settings: u8,
    /// A card is hooked last in a synced pattern.
    hooks: bool,
    /// `pre_render_block` answers for a card labelled `pre`, and `enqueue`
    /// has the cards enqueue assets.
    pre: bool,
    enqueue: bool,
}

fn card(name: &str, extra: &str) -> Option<ExtBlock> {
    // `ext/lone` provides an attribute it does not have.
    let provided = if name == "ext/lone" {
        "missing"
    } else {
        "label"
    };
    let metadata = format!(
        r#"{{"name":"{name}","attributes":{{"label":{{"type":"string","default":"x"}}}},"usesContext":["postId","ext/k","ext/extra","ext/gone","queryId","query","displayLayout"{extra}],"providesContext":{{"ext/k":"{provided}"}}}}"#
    );
    Some(ExtBlock {
        name: name.into(),
        metadata: json_decode(metadata.as_bytes())?,
        dynamic: name != "ext/plain",
        skips_inner: name == "ext/skips",
    })
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

impl Dispatch for Ext {
    fn attached(&self, hook: &str) -> bool {
        match hook {
            "render_block_context" => self.filters_context,
            "pre_render_block" => self.pre,
            "block_type_metadata" | "block_type_metadata_settings" => self.settings > 0,
            _ => false,
        }
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        match hook {
            "block_type_metadata" => {
                let mut fields = value.as_array().unwrap_or_default().to_vec();
                fields.push((Key::String(b"title".to_vec()), text("Filtered")));
                Value::Array(fields)
            }
            "block_type_metadata_settings" if self.settings == 2 => Value::Null,
            "block_type_metadata_settings" => {
                let mut settings = value.as_array().unwrap_or_default().to_vec();
                let label = r#"{"label":{"type":"string","default":"settings"}}"#;
                for (name, setting) in &mut settings {
                    if *name == Key::String(b"attributes".to_vec()) {
                        *setting = json_decode(label.as_bytes()).unwrap_or(Value::Null);
                    }
                    if *name == Key::String(b"block_hooks".to_vec()) {
                        let seen = json_decode(
                            br#"{"a/one":"first_child","a/two":"last_child","a/three":"after"}"#,
                        );
                        assert_eq!(Some(&*setting), seen.as_ref());
                        let added =
                            br#"{"b/one":"last_child","b/two":"first_child","b/three":"before"}"#;
                        *setting = json_decode(added).unwrap_or(Value::Null);
                    }
                }
                Value::Array(settings)
            }
            "render_block_context" => self.context(value, args),
            "pre_render_block" => self.pre_render(value, args),
            _ => value,
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn block_type(&self, name: &str) -> Option<ExtBlock> {
        match name {
            "ext/card" | "ext/plain" | "ext/lone" | "core/code" | "core/extra" => card(name, ""),
            "ext/live" | "ext/dead" => {
                let supports = if name == "ext/live" { "true" } else { "false" };
                let metadata =
                    format!(r#"{{"name":"{name}","supports":{{"interactivity":{supports}}}}}"#);
                Some(ExtBlock {
                    name: name.into(),
                    metadata: json_decode(metadata.as_bytes())?,
                    dynamic: true,
                    skips_inner: false,
                })
            }
            _ => None,
        }
    }

    fn block_assets(&self, name: &str) -> Option<BlockAssets> {
        let list = |items: &[&str]| items.iter().map(ToString::to_string).collect();
        (self.enqueue && matches!(name, "ext/card" | "ext/plain")).then(|| BlockAssets {
            styles: list(&["card-style"]),
            view_styles: list(&["card-view-style"]),
            view_scripts: list(&["card-script"]),
            modules: list(&["card-module"]),
            ..BlockAssets::default()
        })
    }

    fn block_hooks(&self) -> Vec<(String, String, String)> {
        let hooked = ("core/block", "last_child", "ext/card");
        let hooks = [hooked].map(|(a, p, h)| (a.to_string(), p.to_string(), h.to_string()));
        if self.hooks {
            hooks.to_vec()
        } else {
            Vec::new()
        }
    }

    fn render_block(&self, name: &str, args: [Value; 3]) -> Option<Value> {
        if name.starts_with("ext/live") || name == "ext/dead" {
            let html = r#"<p data-wp-interactive="ext/live" data-wp-text="state.label">x</p>"#;
            return Some(text(html));
        }
        let block = &args[2];
        let context = block.get_str("context")?.as_array()?;
        let context: Vec<String> = context
            .iter()
            .map(|(name, value)| {
                let value = String::from_utf8_lossy(&value.to_php_string()).into_owned();
                format!("{}={value}", String::from_utf8_lossy(&name.to_php_string()))
            })
            .collect();
        let inner = block
            .get_path(&["parsed_block", "innerBlocks"])?
            .as_array()?
            .len();
        let label =
            String::from_utf8_lossy(&args[0].get_str("label")?.to_php_string()).into_owned();
        let content = String::from_utf8_lossy(&args[1].to_php_string()).into_owned();
        let html = format!(
            "<i>{}</i><b>{inner}</b><u>{label}</u>{content}",
            context.join(";")
        );
        Some(text(&html))
    }
}

impl Ext {
    /// `pre_render_block`: a card labelled `pre` is answered with its
    /// parent's name, the others are left to render.
    fn pre_render(&self, value: Value, args: &[Value]) -> Value {
        let label = args[0].get_path(&["attrs", "label"]);
        if label.map(Value::to_php_string).as_deref() != Some(b"pre") {
            return value;
        }
        let parent = args[1].get_str("name").map(Value::to_php_string);
        let parent =
            String::from_utf8_lossy(&parent.unwrap_or_else(|| b"none".to_vec())).into_owned();
        text(&format!("<i>pre {parent}</i>"))
    }

    /// What a card's label has the `render_block_context` filter do.
    fn context(&self, value: Value, args: &[Value]) -> Value {
        let parsed = args.first();
        let label = parsed.and_then(|block| block.get_path(&["attrs", "label"]));
        let label = label.map(|label| label.to_php_string()).unwrap_or_default();
        let mut context = value.as_array().unwrap_or_default().to_vec();
        let named = |name: &str| Key::String(name.as_bytes().to_vec());
        match label.as_slice() {
            b"add" => {
                for key in ["ext/extra", "ext/undeclared"] {
                    context.retain(|(name, _)| *name != named(key));
                    context.push((named(key), text("added")));
                }
            }
            b"drop" => {
                context.retain(|(name, _)| ![named("ext/k"), named("postId")].contains(name))
            }
            b"change" => match context
                .iter_mut()
                .find(|(name, _)| *name == named("postType"))
            {
                Some((_, old)) => *old = text("changed"),
                None => context.push((named("postType"), text("changed"))),
            },
            b"junk" => return Value::Null,
            b"intkey" => context.push((Key::Int(7), text("n"))),
            // The parent's name and attributes are handed over too.
            b"kid" => {
                let parent = args.get(1).and_then(|parent| {
                    let name = parent.get_str("name")?.to_php_string();
                    let label = parent.get_path(&["attributes", "label"])?.to_php_string();
                    Some([name, b"+".to_vec(), label].concat())
                });
                if let Some(parent) = parent {
                    context.push((named("ext/parent"), Value::String(parent)));
                }
            }
            _ => {}
        }
        Value::Array(context)
    }
}

fn render(dispatch: Ext, markup: &str) -> String {
    let theme = twentytwentyfive();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let dispatch: Arc<dyn Dispatch> = Arc::new(dispatch);
    let html = scoped(&dispatch, || {
        render_content(&theme, &Posts, &request, markup.as_bytes())
    });
    String::from_utf8(html).unwrap_or_default()
}

fn filtered() -> Ext {
    Ext {
        filters_context: true,
        ..Ext::default()
    }
}

const NESTED: &str =
    r#"<!-- wp:ext/card {"label":"A"} --><!-- wp:ext/card {"label":"B"} /--><!-- /wp:ext/card -->"#;

/// A block is handed the keys it uses of what its ancestors provide.
#[test]
fn a_block_gets_the_context_it_uses() {
    let html = render(Ext::default(), NESTED);
    assert!(html.contains("<i>postId=1</i><b>1</b><u>A</u>"), "{html}");
    assert!(
        html.contains("<i>postId=1;ext/k=A</i><b>0</b><u>B</u>"),
        "{html}"
    );
}

/// A block type the host does not know renders as it is, and a static one
/// of an extension keeps its markup.
#[test]
fn a_static_block_keeps_its_markup() {
    let html = render(
        Ext::default(),
        "<!-- wp:ext/plain --><p>kept</p><!-- /wp:ext/plain -->",
    );
    assert_eq!(html, "<p>kept</p>");
    let other = render(
        Ext::default(),
        "<!-- wp:ext/other --><p>kept</p><!-- /wp:ext/other -->",
    );
    assert_eq!(other, "<p>kept</p>");
}

/// A root block's filter is handed the post, and its answer is the context
/// of the block as far as the block uses it.
#[test]
fn a_root_block_keeps_the_keys_it_uses() {
    let html = render(
        filtered(),
        r#"<!-- wp:ext/card {"label":"add"} --><!-- wp:ext/card {"label":"add"} /--><!-- /wp:ext/card -->"#,
    );
    assert!(html.contains("<i>postId=1;ext/extra=added</i>"), "{html}");
    // An inner block's answer stays whole, a key it does not use too.
    assert!(
        html.contains("<i>postId=1;ext/k=add;ext/extra=added;ext/undeclared=added</i>"),
        "{html}"
    );
}

/// What a filter takes out of a root block's context is not below it; out
/// of an inner block's, it comes back from what its ancestors provide.
#[test]
fn a_removed_key_comes_back_below_a_root_only_for_what_it_provides() {
    let html = render(
        filtered(),
        r#"<!-- wp:ext/card {"label":"drop"} --><!-- wp:ext/card {"label":"drop"} /--><!-- /wp:ext/card -->"#,
    );
    assert!(html.contains("<i></i><b>1</b><u>drop</u>"), "{html}");
    assert!(
        html.contains("<i>ext/k=drop</i><b>0</b><u>drop</u>"),
        "{html}"
    );
}

#[test]
fn a_changed_key_goes_to_the_blocks_below() {
    let html = render(
        filtered(),
        r#"<!-- wp:ext/card {"label":"top"} --><!-- wp:ext/card {"label":"change"} /--><!-- /wp:ext/card -->"#,
    );
    assert!(
        html.contains("<i>postId=1;ext/k=top;postType=changed</i><b>0</b><u>change</u>"),
        "{html}"
    );
}

/// An answer that is no array leaves the context.
#[test]
fn an_answer_that_is_no_array_is_not_taken() {
    let html = render(filtered(), r#"<!-- wp:ext/card {"label":"junk"} /-->"#);
    assert!(html.contains("<i>postId=1</i>"), "{html}");
}

const LOOP: &str = r#"<!-- wp:query {"queryId":3,"query":{"perPage":2},"displayLayout":{"type":"flex","columns":2}} --><div class="wp-block-query"><!-- wp:ext/card {"label":"in"} /--><!-- wp:post-template --><!-- wp:ext/card {"label":"item"} --><!-- wp:ext/card {"label":"deep"} /--><!-- /wp:ext/card --><!-- /wp:post-template --></div><!-- /wp:query -->"#;

/// The query a query block provides goes to the blocks in it; each item of
/// its post template has the post's type and ID and nothing else of it.
#[test]
fn a_post_template_item_has_the_post_alone() {
    for dispatch in [Ext::default(), filtered()] {
        let html = render(dispatch, LOOP);
        assert!(
            html.contains(
                "<i>postId=1;queryId=3;query=Array;displayLayout=Array</i><b>0</b><u>in</u>"
            ),
            "{html}"
        );
        assert!(
            html.contains("<i>postId=11;postType=post</i><b>1</b><u>item</u>"),
            "{html}"
        );
        // A post gone by the time its item renders has an ID and no type.
        assert!(
            html.contains("<i>postId=404</i><b>1</b><u>item</u>"),
            "{html}"
        );
        assert!(
            html.contains("<i>postId=11;ext/k=item;postType=post</i><b>0</b><u>deep</u>"),
            "{html}"
        );
    }
}

/// A block of an extension that weighs too much crosses without its inner
/// blocks.
#[test]
fn a_heavy_block_crosses_without_its_inner_blocks() {
    let big = "a".repeat(300_000);
    let markup = format!(
        r#"<!-- wp:ext/card {{"label":"heavy"}} -->{big}<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph --><!-- /wp:ext/card -->"#
    );
    let html = render(filtered(), &markup);
    assert!(html.contains("<b>0</b><u>heavy</u>"), "{html}");
    assert!(
        html.contains("<p class=\"wp-block-paragraph\">x</p>"),
        "{html}"
    );
}

/// `block_type_metadata` and `block_type_metadata_settings` change the type
/// as it registers; what is no settings leaves it.
#[test]
fn the_metadata_filters_change_the_type() {
    let markup = r#"<!-- wp:ext/card /-->"#;
    assert!(render(Ext::default(), markup).contains("<u>x</u>"));
    let changed = Ext {
        settings: 1,
        ..Ext::default()
    };
    assert!(render(changed, markup).contains("<u>settings</u>"));
    let junk = Ext {
        settings: 2,
        ..Ext::default()
    };
    assert!(render(junk, markup).contains("<u>x</u>"));
}

/// `block_type_metadata_settings` is handed the positions of `blockHooks` as
/// they register, and the ones it answers register.
#[test]
fn the_settings_filter_reads_and_changes_the_hooked_positions() {
    let metadata = br#"{"name":"ext/hooked","blockHooks":{"a/one":"firstChild","a/two":"lastChild","a/three":"after","ext/hooked":"after","a/bad":"first_child"}}"#;
    let dispatch: Arc<dyn Dispatch> = Arc::new(Ext {
        settings: 1,
        ..Ext::default()
    });
    let filtered = scoped(&dispatch, || {
        filtered_metadata(json_decode(metadata).unwrap())
    });
    let positions = hyscribe_model::hooks::hook_positions("ext/hooked", &filtered);
    assert_eq!(
        positions.collect::<Vec<_>>(),
        [
            ("b/one", "last_child"),
            ("b/two", "first_child"),
            ("b/three", "before"),
        ]
    );
}

/// A synced pattern is hooked as its post's content is, with what its meta
/// says was ignored left out.
#[test]
fn a_synced_pattern_has_blocks_hooked() {
    let hooked = || Ext {
        hooks: true,
        ..Ext::default()
    };
    let html = render(hooked(), r#"<!-- wp:block {"ref":100} /-->"#);
    assert!(html.contains("pat</p><i>"), "{html}");
    let ignored = render(hooked(), r#"<!-- wp:block {"ref":101} /-->"#);
    assert!(!ignored.contains("<i>"), "{ignored}");
    let none = render(Ext::default(), r#"<!-- wp:block {"ref":100} /-->"#);
    assert!(!none.contains("<i>"), "{none}");
}

#[test]
fn a_filter_is_handed_the_parent_block() {
    let html = render(
        filtered(),
        r#"<!-- wp:ext/card {"label":"mum"} --><!-- wp:ext/card {"label":"kid"} /--><!-- /wp:ext/card -->"#,
    );
    assert!(html.contains("ext/parent=ext/card+mum"), "{html}");
}

fn block_of(html: usize, chunks: usize, inner: Vec<Block>) -> Block {
    Block {
        inner_html: vec![b'a'; html],
        inner_content: vec![None; chunks],
        inner_blocks: inner,
        ..Block::default()
    }
}

/// A block weighs its HTML, eight for each chunk and 64, and what is in it.
#[test]
fn a_block_weighs_its_html_chunks_and_inner_blocks() {
    let child = block_of(10, 1, Vec::new());
    assert_eq!(weight(&child), 10 + 8 + 64);
    let parent = block_of(3, 2, vec![child.clone(), child]);
    assert_eq!(weight(&parent), 3 + 16 + 64 + 2 * (10 + 8 + 64));
}

/// The inner blocks cross while the block weighs the limit, not past it.
#[test]
fn inner_blocks_cross_up_to_the_limit() {
    let child = block_of(0, 0, Vec::new());
    let at = block_of(MAX_BLOCK_ARG - 64 - weight(&child), 0, vec![child.clone()]);
    assert_eq!(weight(&at), MAX_BLOCK_ARG);
    assert_eq!(crossing(&at).inner_blocks.len(), 1);
    let over = block_of(at.inner_html.len() + 1, 0, vec![child]);
    assert_eq!(weight(&over), MAX_BLOCK_ARG + 1);
    assert!(crossing(&over).inner_blocks.is_empty());
}

#[test]
fn a_block_is_heavy_past_the_limit_only() {
    let child = block_of(0, 0, Vec::new());
    let at = block_of(MAX_BLOCK_ARG - 64 - weight(&child), 0, vec![child.clone()]);
    assert!(!heavy(&at));
    assert!(heavy(&block_of(at.inner_html.len() + 1, 0, vec![child])));
}

/// An extension's type named in core's namespace does not take a core block.
#[test]
fn a_core_block_is_never_an_extension_s() {
    let markup = "<!-- wp:code --><pre>mine</pre><!-- /wp:code -->";
    let html = render(Ext::default(), markup);
    assert!(html.contains("mine"), "{html}");
    assert!(!html.contains("<u>"), "{html}");
}

/// A query without a layout provides none.
#[test]
fn a_query_without_a_layout_provides_none() {
    let markup = r#"<!-- wp:query {"queryId":3,"query":{"perPage":2}} --><div class="wp-block-query"><!-- wp:ext/card {"label":"in"} /--></div><!-- /wp:query -->"#;
    let html = render(Ext::default(), markup);
    assert!(
        html.contains("<i>postId=1;queryId=3;query=Array</i>"),
        "{html}"
    );
}

/// A key of the answer that is no name is not handed below.
#[test]
fn an_answer_key_that_is_no_name_is_not_provided() {
    let markup = r#"<!-- wp:ext/card {"label":"intkey"} --><!-- wp:ext/card {"label":"B"} /--><!-- /wp:ext/card -->"#;
    let html = render(filtered(), markup);
    assert!(html.contains("<i>postId=1;ext/k=intkey</i>"), "{html}");
    assert!(!html.contains("7=n"), "{html}");
}

/// A block providing an attribute it has not provides nothing.
#[test]
fn a_provided_attribute_the_block_lacks_is_not_provided() {
    let markup = r#"<!-- wp:ext/lone --><!-- wp:ext/card {"label":"B"} /--><!-- /wp:ext/lone -->"#;
    let html = render(Ext::default(), markup);
    assert!(html.contains("<i>postId=1</i><b>0</b><u>B</u>"), "{html}");
}

/// A block of an extension that supports the Interactivity API has its
/// directives processed against the state extensions seeded; one that does
/// not keeps its markup, and a block of core's keeps its own rules.
#[test]
fn an_interactive_block_s_directives_read_the_seeded_state() {
    let live = render(Ext::default(), "<!-- wp:ext/live /-->");
    assert!(
        live.contains(r#"data-wp-text="state.label">Seeded</p>"#),
        "{live}"
    );
    let dead = render(Ext::default(), "<!-- wp:ext/dead /-->");
    assert!(
        dead.contains(r#"data-wp-text="state.label">x</p>"#),
        "{dead}"
    );
    let unknown = render(Ext::default(), "<!-- wp:ext/none /-->");
    assert!(!unknown.contains("Seeded"), "{unknown}");
}

/// The assets of `markup` rendered with `dispatch`: styles, the extension's
/// scripts and modules.
fn enqueued(dispatch: Ext, markup: &str) -> (String, [Vec<String>; 3]) {
    let theme = twentytwentyfive();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let dispatch: Arc<dyn Dispatch> = Arc::new(dispatch);
    scoped(&dispatch, || {
        let mut renderer = Renderer::new(&theme, &Posts, &request);
        let html = String::from_utf8(renderer.render(markup.as_bytes())).unwrap_or_default();
        let assets = &renderer.assets;
        let ours = |list: &[String]| list.to_vec();
        (
            html,
            [
                ours(&assets.styles),
                ours(&assets.ext_scripts),
                ours(&assets.modules),
            ],
        )
    })
}

const BLOCK_ASSETS: Ext = Ext {
    filters_context: false,
    settings: 0,
    hooks: false,
    pre: false,
    enqueue: true,
};

/// A block type's styles, scripts and modules are enqueued where a block of
/// it renders, and not where there is none.
#[test]
fn a_block_enqueues_its_assets_where_it_renders() {
    let (html, [styles, scripts, modules]) = enqueued(BLOCK_ASSETS, NESTED);
    assert!(html.contains("<u>A</u>"), "{html}");
    assert_eq!(styles, ["card-style", "card-view-style"]);
    assert_eq!(scripts, ["card-script"]);
    assert_eq!(modules, ["card-module"]);
    let none =
        r#"<!-- wp:core/paragraph --><p>x</p><!-- /wp:core/paragraph --><!-- wp:ext/live /-->"#;
    let (_, [styles, scripts, modules]) = enqueued(BLOCK_ASSETS, none);
    assert!(!styles.iter().any(|handle| handle.starts_with("card-")));
    assert!(scripts.is_empty() && modules.is_empty());
    let (_, [styles, ..]) = enqueued(Ext::default(), NESTED);
    assert!(!styles.iter().any(|handle| handle.starts_with("card-")));
}

/// A block that prints nothing takes back what it enqueued, the extension's
/// scripts included.
#[test]
fn a_block_that_renders_nothing_enqueues_nothing() {
    let (html, [styles, scripts, modules]) = enqueued(BLOCK_ASSETS, "<!-- wp:ext/plain /-->");
    assert!(html.is_empty(), "{html}");
    assert!(styles.is_empty() && scripts.is_empty() && modules.is_empty());
}

/// `pre_render_block` answers for a block, its inner blocks and its assets,
/// and is told the parent.
#[test]
fn pre_render_block_stands_in_for_a_block() {
    let on = Ext {
        pre: true,
        enqueue: true,
        ..Ext::default()
    };
    let markup = r#"<!-- wp:ext/card {"label":"pre"} --><!-- wp:ext/card {"label":"B"} /--><!-- /wp:ext/card -->"#;
    let (html, [styles, ..]) = enqueued(on, markup);
    assert_eq!(html, "<i>pre none</i>");
    assert!(styles.is_empty());
    let nested = r#"<!-- wp:ext/card {"label":"A"} --><!-- wp:ext/card {"label":"pre"} /--><!-- /wp:ext/card -->"#;
    let on = Ext {
        pre: true,
        ..Ext::default()
    };
    let html = render(on, nested);
    assert!(html.contains("<i>pre ext/card</i>"), "{html}");
    assert!(html.contains("<u>A</u>"), "{html}");
    let off = render(Ext::default(), nested);
    assert!(!off.contains("pre ext/card"), "{off}");
}

#[test]
fn the_registered_type_decides_who_renders_a_name() {
    let html = render(
        Ext::default(),
        "<!-- wp:extra /--><!-- wp:code --><pre>saved</pre><!-- /wp:code -->",
    );
    assert_eq!(html.matches("<u>x</u>").count(), 1, "{html}");
    assert!(html.contains("saved"), "{html}");
}
