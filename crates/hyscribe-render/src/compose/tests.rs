// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::{Arc, Mutex};

use hyscribe_model::hooks::{BlockAssets, BlockPiece, Dispatch, ExtBlock, scoped};
use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Key, Value, json_decode};

use super::{Composing, MAX_BLOCKS, MAX_BYTES, MAX_NESTED};
use crate::site::{Request, Site};
use crate::supports::rendering_wrapper_attributes;
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// Posts 1 and 11 are published, 2 is a draft, 3 published of a type with
/// no pages, 4 and 5 of a public type, 5 a draft; the visitor may read the post `reads`.
struct Posts {
    reads: u64,
    /// The request's time has run out once the block renders.
    late: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Site for Posts {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        b"http://example.test".to_vec()
    }

    fn post(&self, id: u64) -> Option<Post> {
        let (post_type, status) = match id {
            1 | 11 => ("post", "publish"),
            2 => ("post", "draft"),
            3 => ("ext_note", "publish"),
            4 => ("ext_book", "publish"),
            5 => ("ext_book", "draft"),
            _ => return None,
        };
        Some(Post {
            id,
            post_type: post_type.into(),
            status: status.into(),
            title: format!("Title {id}").into_bytes(),
            ..Post::default()
        })
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        self.post(11).into_iter().collect()
    }

    fn post_types(&self) -> &[crate::types::PostType] {
        static TYPES: std::sync::OnceLock<Vec<crate::types::PostType>> = std::sync::OnceLock::new();
        TYPES.get_or_init(|| {
            let kind = |name, args: &[u8]| {
                crate::types::PostType::registered(name, &json_decode(args).unwrap())
            };
            vec![
                kind("ext_note", br#"{"public":false}"#),
                kind("ext_book", br#"{"public":true}"#),
            ]
        })
    }

    fn out_of_time(&self) -> bool {
        self.late.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn can_read_post(&self, id: u64) -> bool {
        id == self.reads
    }
}

/// `ext/each` asks for the pieces its `do` names; `ext/show` prints its
/// context.
#[derive(Default)]
struct Ext {
    pieces: Mutex<Vec<BlockPiece>>,
    /// The hooks it filters.
    hooks: Vec<&'static str>,
    late: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn item(id: i64) -> BlockPiece {
    BlockPiece::Inner(vec![
        (key("postType"), text("post")),
        (key("postId"), Value::Int(id)),
    ])
}

fn html(markup: &str) -> BlockPiece {
    BlockPiece::Html(markup.into())
}

const AGAIN: &str = r#"<!-- wp:ext/each {"do":"again"} /-->"#;

fn pieces(asked: &str) -> Vec<BlockPiece> {
    match asked {
        "items" => vec![html("<ul>"), item(11), item(1), html("</ul>")],
        "guarded" => vec![item(2), html("|"), item(3), html("|"), item(404)],
        "again" => vec![html("("), BlockPiece::Blocks(AGAIN.into()), html(")")],
        "alone" => vec![BlockPiece::Inner(vec![
            (Key::Int(7), text("n")),
            (key("ext/k"), text("given")),
        ])],
        "late" => vec![html("late")],
        "text" => vec![BlockPiece::Blocks(
            b"<!-- wp:ext/show /--><!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->".to_vec(),
        )],
        _ => Vec::new(),
    }
}

impl Dispatch for Ext {
    fn attached(&self, hook: &str) -> bool {
        self.hooks.contains(&hook)
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let name = |block: Option<&Value>, field: &str| {
            let name = block.and_then(|block| block.get_str(field));
            let name = name.map(Value::to_php_string).unwrap_or_default();
            String::from_utf8_lossy(&name).into_owned()
        };
        match hook {
            "render_block" => {
                let html = String::from_utf8_lossy(&value.to_php_string()).into_owned();
                text(&format!("{html}[{}]", name(args.first(), "blockName")))
            }
            "render_block_context" => {
                let mut context = value.as_array().unwrap_or_default().to_vec();
                context.retain(|(name, _)| *name != key("postId"));
                let label = args.first().and_then(|s| s.get_path(&["attrs", "do"]));
                let id = if label.is_some() { 11 } else { 2 };
                context.push((key("postId"), Value::Int(id)));
                Value::Array(context)
            }
            "render_block_data" => {
                let label = args.first().and_then(|s| s.get_path(&["attrs", "do"]));
                let label = label.map(Value::to_php_string).unwrap_or_default();
                match label.as_slice() {
                    b"junk" => Value::Int(1),
                    b"swap" => json_decode(
                        br#"{"blockName":"ext/show","attrs":{"do":"swapped"},"innerBlocks":[],"innerHTML":"","innerContent":[]}"#,
                    )
                    .unwrap_or(Value::Null),
                    b"parent" => {
                        let parent = name(args.get(1), "name");
                        let attrs = vec![(key("do"), text(&format!("in {parent}")))];
                        let mut fields = value.as_array().unwrap_or_default().to_vec();
                        fields.push((key("attrs"), Value::Array(attrs.clone())));
                        fields.retain(|(name, value)| {
                            *name != key("attrs") || *value == Value::Array(attrs.clone())
                        });
                        Value::Array(fields)
                    }
                    _ => value,
                }
            }
            _ => value,
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn block_type(&self, name: &str) -> Option<ExtBlock> {
        let metadata = r#"{"attributes":{"do":{"type":"string","default":"x"}},"usesContext":["postId","postType","ext/k","query"],"providesContext":{"ext/k":"do"},"supports":{"color":true}}"#;
        let known = ["ext/each", "ext/show", "ext/skip"].contains(&name);
        known.then(|| ExtBlock {
            name: name.into(),
            metadata: json_decode(metadata.as_bytes()).unwrap_or(Value::Null),
            dynamic: true,
            skips_inner: name == "ext/skip",
        })
    }

    fn block_assets(&self, name: &str) -> Option<BlockAssets> {
        (name == "ext/show").then(|| BlockAssets {
            styles: vec!["show-style".into()],
            ..BlockAssets::default()
        })
    }

    fn render_block(&self, name: &str, args: [Value; 3]) -> Option<Value> {
        let asked = args[0].get_str("do")?.to_php_string();
        let asked = String::from_utf8_lossy(&asked).into_owned();
        let content = String::from_utf8_lossy(&args[1].to_php_string()).into_owned();
        if name == "ext/each" {
            *self.pieces.lock().unwrap() = pieces(&asked);
            if asked == "late" {
                self.late.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            // One that answers nothing still has its pieces printed.
            return (asked != "alone").then(|| text("."));
        }
        if name == "ext/skip" {
            let extra = [("class", text("own"))];
            let wrapper = rendering_wrapper_attributes(&extra);
            return Some(text(&format!("<p {wrapper}>{content}</p>")));
        }
        if asked == "quiet" {
            return Some(text(""));
        }
        let context = args[2].get_str("context")?.as_array()?;
        let context: Vec<String> = context
            .iter()
            .map(|(name, value)| {
                let all = [name.to_php_string(), value.to_php_string()].join(&b'=');
                String::from_utf8_lossy(&all).into_owned()
            })
            .collect();
        Some(text(&format!(
            "<i>{asked}:{}</i>{content}",
            context.join(";")
        )))
    }

    fn block_pieces(&self) -> Vec<BlockPiece> {
        std::mem::take(&mut self.pieces.lock().unwrap())
    }
}

/// `markup` rendered on the page of post 1 with the bounds `composing`, and
/// the stylesheets it enqueued.
fn bounded(hooks: &[&'static str], composing: Composing, markup: &str) -> (String, Vec<String>) {
    let theme = twentytwentyfive();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let late: Arc<std::sync::atomic::AtomicBool> = Arc::default();
    let dispatch: Arc<dyn Dispatch> = Arc::new(Ext {
        hooks: hooks.to_vec(),
        late: late.clone(),
        ..Ext::default()
    });
    scoped(&dispatch, || {
        let site = Posts { reads: 0, late };
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.composing = composing;
        let html = String::from_utf8(renderer.render(markup.as_bytes())).unwrap();
        assert_eq!(renderer.composing.nested, 0);
        assert!(renderer.provided.is_empty() && renderer.hidden.is_empty());
        assert_eq!(renderer.context.post_id, Some(1));
        (html, renderer.assets.styles.clone())
    })
}

fn render(hooks: &[&'static str], markup: &str) -> String {
    bounded(hooks, Composing::default(), markup).0
}

fn each(asked: &str, inner: &str) -> String {
    format!(r#"<!-- wp:ext/each {{"do":"{asked}"}} -->{inner}<!-- /wp:ext/each -->"#)
}

const SHOW: &str = "<!-- wp:ext/show /-->";

/// The inner blocks render for each item with its context alone, and the
/// answer of the callback follows; the block's own content came first.
#[test]
fn inner_blocks_render_for_each_item() {
    let inner = format!("{SHOW}<!-- wp:post-title /-->");
    let title = |id: u32| format!(r#"<h2 class="wp-block-post-title">Title {id}</h2>"#);
    let expected = format!(
        "<ul><i>x:postId=11;postType=post</i>{}<i>x:postId=1;postType=post</i>{}</ul>.",
        title(11),
        title(1)
    );
    assert_eq!(render(&[], &each("items", &inner)), expected);
}

/// A context without a post hides the page's from the extension's blocks,
/// and a numeric key names nothing.
#[test]
fn an_item_has_the_context_it_is_given() {
    let html = render(&[], &each("alone", SHOW));
    assert_eq!(html, "<i>x:ext/k=given</i>");
    let after = render(&[], &format!("{}{SHOW}", each("alone", SHOW)));
    assert_eq!(after, format!("{html}<i>x:postId=1;postType=post</i>"));
}

/// A draft, a post of a type with no pages and one that does not exist
/// print nothing for a visitor who may not read them.
#[test]
fn a_post_the_visitor_may_not_read_prints_nothing() {
    assert_eq!(render(&[], &each("guarded", SHOW)), "||.");
    let theme = twentytwentyfive();
    let request = Request::default();
    for (reads, id, shown) in [
        (0, 1, true),
        (0, 2, false),
        (2, 2, true),
        (0, 3, false),
        (3, 3, true),
        (0, 4, true),
        (0, 5, false),
        (9, 9, false),
    ] {
        let late = Arc::default();
        let site = Posts { reads, late };
        let renderer = Renderer::new(&theme, &site, &request);
        assert_eq!(renderer.may_show(id), shown, "{id} for {reads}");
    }
}

/// `render_block_context` moves a block to another post only when the
/// visitor may read it: here a draft, so the page's post stays.
#[test]
fn a_filtered_context_shows_no_draft() {
    let html = render(&["render_block_context"], "<!-- wp:post-title /-->");
    assert_eq!(html, r#"<h2 class="wp-block-post-title">Title 1</h2>"#);
    let other = r#"<!-- wp:post-title {"do":"other"} /-->"#;
    let html = render(&["render_block_context"], other);
    assert_eq!(html, r#"<h2 class="wp-block-post-title">Title 11</h2>"#);
}

/// Inside a query loop the items have none of the query's context, which
/// the blocks after them still have.
#[test]
fn an_item_has_no_query() {
    let query = format!(
        r#"<!-- wp:query {{"queryId":3,"query":{{"perPage":2}}}} -->{}{SHOW}<!-- /wp:query -->"#,
        each("items", SHOW)
    );
    let html = render(&[], &query);
    let items = "<i>x:postId=11;postType=post</i><i>x:postId=1;postType=post</i></ul>.";
    assert!(html.contains(items), "{html}");
    assert!(
        html.contains("</ul>.<i>x:postId=1;postType=post;query=Array</i>"),
        "{html}"
    );
}

/// `do_blocks()` of a text has the page's post and no context of the block.
#[test]
fn a_text_s_blocks_are_root_blocks() {
    let html = render(&[], &each("text", ""));
    let expected = r#"<i>x:postId=1;postType=post</i><p class="wp-block-paragraph">x</p>."#;
    assert_eq!(html, expected);
}

/// The item is a `core/null` block to `render_block`, as in PHP.
#[test]
fn an_item_s_output_is_filtered() {
    let html = render(&["render_block"], &each("items", ""));
    assert_eq!(html, "<ul>[core/null][core/null]</ul>.[ext/each]");
}

/// A block that composes itself stops at the nesting bound.
#[test]
fn compositions_nest_so_deep() {
    let html = render(&[], AGAIN);
    let (open, close) = ("(".repeat(MAX_NESTED), ".)".repeat(MAX_NESTED));
    assert_eq!(html, format!("{open}{close}."));
}

/// The blocks compositions render are counted, those outside are not.
#[test]
fn compositions_render_so_many_blocks() {
    let composing = |blocks| Composing {
        blocks,
        ..Composing::default()
    };
    let markup = format!("{SHOW}{}{SHOW}", each("items", SHOW));
    let page = "<i>x:postId=1;postType=post</i>";
    let (html, _) = bounded(&[], composing(2), &markup);
    let first = "<ul><i>x:postId=11;postType=post</i>.";
    assert_eq!(html, format!("{page}{first}{page}"));
    let (html, _) = bounded(&[], composing(0), &markup);
    assert_eq!(html, format!("{page}<ul>.{page}"));
    assert_eq!((MAX_BLOCKS, MAX_BYTES), (10_000, 8_388_608));
}

/// The piece that passes the bytes left prints nothing, nor what follows.
#[test]
fn compositions_print_so_many_bytes() {
    let composing = |bytes| Composing {
        bytes,
        ..Composing::default()
    };
    let markup = each("items", "") + &each("items", "");
    let (html, _) = bounded(&[], composing(9), &markup);
    assert_eq!(html, "<ul></ul>..");
    let (html, _) = bounded(&[], composing(8), &markup);
    assert_eq!(html, "<ul>..");
}

/// Nothing is composed once the page's time has run out.
#[test]
fn nothing_is_composed_out_of_time() {
    assert_eq!(render(&[], &each("late", "")), ".");
}

/// Items that print nothing dequeue what their blocks enqueued.
#[test]
fn an_empty_item_enqueues_nothing() {
    let quiet = r#"<!-- wp:ext/show {"do":"quiet"} /-->"#;
    let (_, styles) = bounded(&[], Composing::default(), &each("items", quiet));
    assert!(!styles.contains(&"show-style".to_string()));
    let (_, styles) = bounded(&[], Composing::default(), &each("items", SHOW));
    assert!(styles.contains(&"show-style".to_string()));
}

/// `skip_inner_blocks` leaves the callback's content empty, and the wrapper
/// is the block's while its callback runs, the extra attributes elsewhere.
#[test]
fn a_block_skips_its_inner_blocks_and_has_its_wrapper() {
    let markup =
        format!(r#"<!-- wp:ext/skip {{"backgroundColor":"base"}} -->{SHOW}<!-- /wp:ext/skip -->"#);
    let expected =
        r#"<p class="own wp-block-ext-skip has-background has-base-background-color"></p>"#;
    assert_eq!(render(&[], &markup), expected);
    let extra = [("class", text("own"))];
    assert_eq!(rendering_wrapper_attributes(&extra), r#"class="own""#);
}

/// `render_block_data` changes a root block's type and an inner block's
/// attributes alone, is told the parent, and an answer that is no array is
/// not taken.
#[test]
fn render_block_data_changes_a_block() {
    let on = &["render_block_data"];
    let page = "postId=1;postType=post";
    let swap = r#"<!-- wp:paragraph {"do":"swap"} --><p>x</p><!-- /wp:paragraph -->"#;
    assert_eq!(render(on, swap), format!("<i>swapped:{page}</i>"));
    let nested = format!("<!-- wp:ext/show -->{swap}<!-- /wp:ext/show -->");
    assert_eq!(render(on, &nested), format!("<i>x:{page}</i>"));
    let parent = r#"<!-- wp:ext/show {"do":"parent"} /-->"#;
    assert_eq!(render(on, parent), format!("<i>in :{page}</i>"));
    let nested = format!("<!-- wp:ext/show -->{parent}<!-- /wp:ext/show -->");
    let inner = format!("<i>in ext/show:{page};ext/k=x</i>");
    assert_eq!(render(on, &nested), format!("<i>x:{page}</i>{inner}"));
    let junk = r#"<!-- wp:ext/show {"do":"junk"} /-->"#;
    assert_eq!(render(on, junk), format!("<i>junk:{page}</i>"));
    let items = render(on, &each("items", parent));
    assert!(items.contains("<i>in core/null:postId=11;"), "{items}");
}

/// Core's own steps run with the filter attached as without it, and a block
/// too heavy to cross keeps its inner blocks when it is changed.
#[test]
fn core_s_data_filters_keep_their_place() {
    let link = r##"<!-- wp:paragraph {"style":{"elements":{"link":{"color":{"text":"#ff0000"}}}}} --><p>x</p><!-- /wp:paragraph -->"##;
    let html = render(&["render_block_data"], link);
    assert_eq!(html, render(&[], link));
    assert!(html.contains("wp-elements-1"), "{html}");
    let big = "a".repeat(300_000);
    let heavy = format!(
        r##"<!-- wp:ext/show {{"do":"parent","style":{{"elements":{{"link":{{"color":{{"text":"#ff0000"}}}}}}}}}} -->{big}{SHOW}<!-- /wp:ext/show -->"##
    );
    let html = render(&["render_block_data"], &heavy);
    assert!(html.starts_with("<i>in :"), "{}", html.get(..40).unwrap());
    assert!(html.ends_with("<i>x:postId=1;postType=post;ext/k=in </i>"));
    let styled =
        r##"<!-- wp:group {"style":{"elements":{"link":{"color":{"text":"#ff0000"}}}}} --><div>"##;
    let styled = format!("{styled}{big}{SHOW}</div><!-- /wp:group -->");
    let html = render(&["render_block_data"], &styled);
    assert_eq!(html, render(&[], &styled));
    assert!(html.contains("postId=1"));
}

/// `do_blocks()` for a call: within its bytes, its time and the blocks of a
/// composition, and as a composition nests, else it answers nothing.
#[test]
fn blocks_are_rendered_for_a_call_within_its_bounds() {
    use std::time::{Duration, Instant};
    let run = |markup: &str, room: usize, ms: u64, composing: Composing| {
        let (theme, request) = (twentytwentyfive(), Request::default());
        let dispatch: Arc<dyn Dispatch> = Arc::new(Ext::default());
        scoped(&dispatch, || {
            let late = Arc::default();
            let site = Posts { reads: 0, late };
            let mut renderer = Renderer::new(&theme, &site, &request);
            renderer.composing = composing;
            let until = Instant::now() + Duration::from_millis(ms);
            let bounds = crate::shortcodes::ShortcodeBounds { room, until };
            let made = renderer.do_blocks_within(markup.as_bytes(), bounds);
            assert_eq!(renderer.composing.nested, 0);
            assert!(renderer.shortcode_bounds.is_none());
            made.map(|html| String::from_utf8(html).unwrap())
        })
    };
    let of = |blocks| Composing {
        blocks,
        ..Composing::default()
    };
    let two = format!("{SHOW} and {SHOW}");
    let html = "<i>x:</i> and <i>x:</i>".to_string();
    let much = Err("the blocks made too much");
    assert_eq!(run(&two, html.len(), 60_000, of(4)), Ok(html.clone()));
    assert_eq!(run(&two, html.len() - 1, 60_000, of(4)), much);
    assert_eq!(run(&two, html.len(), 60_000, of(3)), much);
    let late = Err("the blocks ran past the call's time");
    assert_eq!(run(&two, html.len(), 0, of(4)), late);
}
