// SPDX-License-Identifier: AGPL-3.0-or-later

//! The boxes a menu's items are added from: a post type's or a taxonomy's
//! lists, and the custom link's fields (`wp_nav_menu_item_*_meta_box()`,
//! `Walker_Nav_Menu_Checklist`), and what a search in them answers.

use super::*;

const POST_TYPE: &str = include_str!("post-type.html");
const TAXONOMY: &str = include_str!("taxonomy.html");
const LINK: &str = include_str!("custom-link.html");
const NO_ITEMS: &str = "<p>No items.</p>";
const PER_PAGE: u32 = 50;
/// The arguments the tabs' links drop.
const REMOVED: [&[u8]; 6] = [
    b"action",
    b"customlink-tab",
    b"edit-menu-item",
    b"menu-item",
    b"page-tab",
    b"_wpnonce",
];

/// What the boxes read of the request.
pub(super) struct Boxes<'a> {
    pub(super) asked: &'a Asked<'a>,
    /// `$_SERVER['REQUEST_URI']`.
    pub(super) uri: &'a str,
    /// The menu edited, which an Ajax request has none of.
    pub(super) selected: Option<i64>,
    /// `wp_nav_menu_disabled_check()`.
    pub(super) off: &'static str,
}

/// The kinds of box that list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    PostType,
    Taxonomy,
}

/// Each box's ID and content, in the order shown, the lists' placeholders
/// counted down through them all.
pub(super) fn boxes(site: &dyn MenusSite, shown: &Boxes) -> Vec<(&'static str, String)> {
    let mut placeholder = 0;
    let ids = super::box_ids(site).into_iter();
    ids.map(|(id, _)| {
        let inside = match id {
            "add-post-type-page" => shown.post_type(site, "page", &mut placeholder),
            "add-post-type-post" => shown.post_type(site, "post", &mut placeholder),
            "add-custom-links" => {
                placeholder -= 1;
                let values = [
                    ("placeholder", placeholder.to_string()),
                    ("off", shown.off.into()),
                ];
                fill(LINK, &values)
            }
            taxonomy => {
                let name = taxonomy.trim_start_matches("add-");
                shown.taxonomy(site, name, &mut placeholder)
            }
        };
        (id, inside)
    })
    .collect()
}

/// The lists and links of a box, filled into its template.
struct Lists {
    recent: String,
    all: String,
    results: Option<String>,
    links: String,
    search_items: Vec<u8>,
    all_items: Vec<u8>,
}

impl Boxes<'_> {
    /// `$_REQUEST[ $name ]`.
    fn request(&self, name: &str) -> Option<&Value> {
        self.asked.request(name)
    }

    /// The page of the box's View All list.
    fn page(&self, name: &str) -> u32 {
        let tab = self.request(&format!("{name}-tab"));
        let page = self.request("paged").filter(|_| tab.is_some());
        page.map_or(1, |page| u32::try_from(absint(page)).unwrap_or(u32::MAX))
    }

    /// `esc_attr( $_REQUEST['quick-search-{$of}-{$name}'] )`, slashed.
    fn searched(&self, of: &str, name: &str) -> Option<Vec<u8>> {
        let searched = self.request(&format!("quick-search-{of}-{name}"))?;
        Some(esc_attr(&addslashes(&searched.to_php_string())).into_bytes())
    }

    /// `paginate_links()` of the box's View All list.
    fn page_links(&self, (of, name): (&str, &str), pages: u64, current: u32) -> String {
        let tab = format!("{name}-tab");
        let link = |page: u64| {
            let page = page.to_string();
            let args = [
                (tab.as_bytes(), Some(&b"all"[..])),
                (b"paged", Some(page.as_bytes())),
                (b"item-type", Some(of.as_bytes())),
                (b"item-object", Some(name.as_bytes())),
            ];
            html(esc_url(&add_query_arg(&args, self.uri.as_bytes())))
        };
        if pages < 2 {
            return String::new();
        }
        let current = u64::from(current);
        let label = "<span class=\"screen-reader-text\">Page</span> ";
        let mut links = Vec::new();
        if current > 1 {
            links.push(format!("<a class=\"prev page-numbers\" href=\"{}\"><span aria-label=\"Previous page\">&laquo;</span></a>", link(current - 1)));
        }
        let mut dots = false;
        for page in 1..=pages {
            let shown = hyscribe_render::number_format(page.cast_signed());
            let near = current != 0 && page.abs_diff(current) <= 2;
            if page == current {
                links.push(format!("<span aria-current=\"page\" class=\"page-numbers current\">{label}{shown}</span>"));
                dots = true;
            } else if page == 1 || near || page == pages {
                links.push(format!(
                    "<a class=\"page-numbers\" href=\"{}\">{label}{shown}</a>",
                    link(page)
                ));
                dots = true;
            } else if std::mem::take(&mut dots) {
                links.push("<span class=\"page-numbers dots\">&hellip;</span>".into());
            }
        }
        if current != 0 && current < pages {
            links.push(format!("<a class=\"next page-numbers\" href=\"{}\"><span aria-label=\"Next page\">&raquo;</span></a>", link(current + 1)));
        }
        links.join("\n")
    }

    /// The box of the lists `lists` of `name`, with the tab the request asks for.
    fn filled(&self, of: Of, name: &str, lists: Lists) -> String {
        let (template, kind, first) = match of {
            Of::PostType => (POST_TYPE, "posttype", "most-recent"),
            Of::Taxonomy => (TAXONOMY, "taxonomy", "most-used"),
        };
        let tab = format!("{name}-tab");
        let asked = self.request(&tab).and_then(Value::as_bytes);
        let search = self.request(&format!("quick-search-{kind}-{name}"));
        let current = match asked {
            _ if search.is_some_and(|search| !search.is_empty()) => "search",
            Some(b"all") => "all",
            Some(b"search") => "search",
            _ => first,
        };
        let class = |tab: &str| {
            if tab == current {
                " class=\"tabs\""
            } else {
                ""
            }
            .to_string()
        };
        let panel = |tab: &str| {
            let active = if tab == current { "active" } else { "inactive" };
            format!("tabs-panel-{active}")
        };
        let url = |to: &str| match self.selected {
            None | Some(0) => String::new(),
            Some(_) => {
                let url = remove_query_arg(&REMOVED, self.uri.as_bytes());
                let args = [(tab.as_bytes(), Some(to.as_bytes()))];
                html(esc_url(&add_query_arg(&args, &url)))
            }
        };
        let searched = self.searched(kind, name).unwrap_or_default();
        let found = lists
            .results
            .as_ref()
            .is_some_and(|results| !results.is_empty());
        let parts = [
            ("found", found),
            ("none", !found && !is_empty_string(&searched)),
            ("links", !lists.links.is_empty()),
        ];
        fill(
            &sections(template, &parts),
            &[
                ("name", name.into()),
                ("recent_tab", class(first)),
                ("all_tab", class("all")),
                ("search_tab", class("search")),
                ("recent_url", url(first)),
                ("all_url", url("all")),
                ("search_url", url("search")),
                ("recent_panel", panel(first)),
                ("all_panel", panel("all")),
                ("search_panel", panel("search")),
                ("recent", lists.recent),
                ("all", lists.all),
                ("results", lists.results.unwrap_or_default()),
                ("search_items", esc_attr(&lists.search_items)),
                ("all_items", esc_attr(&lists.all_items)),
                ("searched", html(searched)),
                ("off", self.off.into()),
                ("page_links", lists.links),
            ],
        )
    }

    /// `wp_nav_menu_item_post_type_meta_box()` of `page` or `post`.
    fn post_type(&self, site: &dyn MenusSite, name: &str, placeholder: &mut i64) -> String {
        let nested = name == "page";
        let page = self.page(name);
        let important = match nested {
            true => important_pages(site, placeholder),
            false => Vec::new(),
        };
        let kept: Vec<u64> = important
            .iter()
            .map(|item| item.id)
            .filter(|&id| id != 0)
            .collect();
        let order = match nested {
            true => vec![(OrderBy::MenuOrder, true), (OrderBy::Title, true)],
            false => vec![(OrderBy::Title, true)],
        };
        let mut query = PostQuery {
            post_types: vec![name.into()],
            exclude: kept,
            order,
            limit: PER_PAGE,
            offset: PER_PAGE.saturating_mul(page.saturating_sub(1)),
            ..PostQuery::default()
        };
        let (mut posts, mut count) = site.list_posts(&query);
        let mut listed = important;
        if posts.is_empty() {
            if query.exclude.is_empty() {
                return NO_ITEMS.into();
            }
            query.exclude.clear();
            listed.clear();
            (posts, count) = site.list_posts(&query);
        }
        let item = |post: &Post| post_item(site, post, nested);
        listed.extend(posts.iter().map(item));
        let recent = PostQuery {
            order: vec![(OrderBy::Date, false)],
            limit: 15,
            ..query
        };
        let recent: Vec<Item> = site.list_posts(&recent).0.iter().map(item).collect();
        let recent = self.checklist(&recent, placeholder);
        let results = self.searched("posttype", name).map(|searched| {
            let query = PostQuery {
                post_types: vec![name.into()],
                limit: 5,
                order: vec![(OrderBy::Date, false)],
                ..search(&stripslashes(&searched))
            };
            let found: Vec<Item> = site.list_posts(&query).0.iter().map(item).collect();
            self.checklist(&found, placeholder)
        });
        let label = |label| post_type_label(name, label).flatten().unwrap_or_default();
        let lists = Lists {
            recent,
            results,
            all: self.checklist(&listed, placeholder),
            links: self.page_links(("post_type", name), count.div_ceil(PER_PAGE.into()), page),
            search_items: label("search_items"),
            all_items: label("all_items"),
        };
        self.filled(Of::PostType, name, lists)
    }

    /// `wp_nav_menu_item_taxonomy_meta_box()`.
    fn taxonomy(&self, site: &dyn MenusSite, name: &str, placeholder: &mut i64) -> String {
        let page = self.page(name);
        let list = |query: TermQuery| -> Vec<Item> {
            let query = TermQuery {
                taxonomy: name.into(),
                ..query
            };
            let terms = terms(site, &query);
            terms
                .iter()
                .map(|term| term_item(site, term, name))
                .collect()
        };
        let all = list(TermQuery {
            order: Some((TermOrder::Name, false)),
            limit: Some(PER_PAGE.into()),
            offset: u64::from(PER_PAGE) * u64::from(page.saturating_sub(1)),
            ..TermQuery::default()
        });
        if all.is_empty() {
            return NO_ITEMS.into();
        }
        let recent = list(TermQuery {
            order: Some((TermOrder::Count, true)),
            nonempty: true,
            limit: Some(10),
            ..TermQuery::default()
        });
        let recent = self.checklist(&recent, placeholder);
        let count = site.count_terms(name, None).div_ceil(PER_PAGE.into());
        let all = self.checklist(&all, placeholder);
        let results = self.searched("taxonomy", name).map(|searched| {
            let found = list(TermQuery {
                order: Some((TermOrder::Count, true)),
                name_like: Some(text(&stripslashes(&searched))),
                nonempty: true,
                ..TermQuery::default()
            });
            self.checklist(&found, placeholder)
        });
        let label = |label| taxonomy_label(name, label).flatten();
        let lists = Lists {
            recent,
            results,
            all,
            links: self.page_links(("taxonomy", name), count, page),
            search_items: label("search_items").unwrap_or_else(|| b"Search Tags".to_vec()),
            all_items: label("all_items").unwrap_or_else(|| b"Formats".to_vec()),
        };
        self.filled(Of::Taxonomy, name, lists)
    }

    /// `Walker_Nav_Menu_Checklist`'s walk of `items`.
    fn checklist(&self, items: &[Item], placeholder: &mut i64) -> String {
        let mut out = String::new();
        for step in walk(items) {
            match step {
                Step::Start(item, depth) => {
                    *placeholder -= 1;
                    out.push_str(&"\t".repeat(depth));
                    out.push_str(&self.check(item, *placeholder));
                }
                Step::Open(depth) => {
                    out.push_str(&format!("\n{}<ul class='children'>\n", "\t".repeat(depth)));
                }
                Step::Close(depth) => out.push_str(&format!("\n{}</ul>", "\t".repeat(depth))),
                Step::End => out.push_str("</li>\n"),
            }
        }
        out
    }

    /// `Walker_Nav_Menu_Checklist::start_el()`.
    fn check(&self, item: &Item, placeholder: i64) -> String {
        let at = match item.own {
            true => Value::String(item.object_id.clone()).to_int(),
            false => placeholder,
        };
        let id = if at > 0 { item.id } else { 0 };
        let top = if item.front { " add-to-top" } else { "" };
        let mut out = format!(
            "<li><label class=\"menu-item-title\"><input type=\"checkbox\"{} class=\"menu-item-checkbox{top}\" name=\"menu-item[{at}][menu-item-object-id]\" value=\"{}\" /> {}{}</label>",
            self.off,
            esc_attr(&item.object_id),
            esc_html(&item.listed),
            item.states
        );
        for (name, value) in [
            ("db-id", id.to_string()),
            ("object", esc_attr(&item.object)),
            ("parent-id", esc_attr(&item.parent)),
            ("type", esc_attr(&item.kind)),
            ("title", html(esc_textarea(&item.title))),
            ("url", html(esc_url(&item.url))),
            ("target", esc_attr(&item.target)),
            ("attr-title", html(esc_textarea(&item.attr_title))),
            ("classes", html(esc_textarea(&item.classes.join(&b' ')))),
            ("xfn", html(esc_textarea(&item.xfn))),
        ] {
            out.push_str(&format!("<input type=\"hidden\" class=\"menu-item-{name}\" name=\"menu-item[{at}][menu-item-{name}]\" value=\"{value}\" />"));
        }
        out
    }
}

/// The front page or a Home link, the posts page and the privacy policy,
/// which lead the list of pages.
fn important_pages(site: &dyn MenusSite, placeholder: &mut i64) -> Vec<Item> {
    let option = |name: &str| PostsSite::option(site, name).unwrap_or_default();
    let page = |name: &str| {
        let id = Value::String(option(name)).to_int();
        u64::try_from(id).ok().and_then(|id| site.post(id))
    };
    let fixed = option("show_on_front") == b"page";
    let front = page("page_on_front").filter(|_| fixed);
    let mut pages = Vec::new();
    match front {
        Some(front) => pages.push(Item {
            front: true,
            ..post_item(site, &front, true)
        }),
        None => {
            *placeholder -= 1;
            pages.push(Item {
                own: true,
                front: true,
                object_id: placeholder.to_string().into_bytes(),
                kind: b"custom".to_vec(),
                title: b"Home".to_vec(),
                listed: b"Home".to_vec(),
                url: format!("{}/", BarSite::home_url(site).trim_end_matches('/')).into_bytes(),
                ..Item::default()
            });
        }
    }
    let posts = page("page_for_posts").filter(|_| fixed);
    let privacy = page("wp_page_for_privacy_policy").filter(|page| page.status == "publish");
    let more = posts.into_iter().chain(privacy);
    pages.extend(more.map(|page| post_item(site, &page, true)));
    pages
}

/// `wp_setup_nav_menu_item()` of a post to add, `nested` under its parent
/// in a list of a hierarchical type.
fn post_item(site: &dyn MenusSite, post: &Post, nested: bool) -> Item {
    let mut post = post.clone();
    if post.title.is_empty() {
        post.title = untitled(post.id.cast_signed());
    }
    let id = post.id.to_string().into_bytes();
    let node = match nested {
        true => (id.clone(), post.parent.to_string().into_bytes()),
        false => (b"0".to_vec(), Vec::new()),
    };
    Item {
        id: post.id,
        node,
        parent: b"0".to_vec(),
        object_id: id,
        object: post.post_type.clone().into_bytes(),
        kind: b"post_type".to_vec(),
        listed: admin_title(&post),
        states: match post.post_type.as_str() {
            "page" => post_states_html(site, &post, ""),
            _ => String::new(),
        },
        url: site.permalink(&post).into_bytes(),
        title: post.title,
        ..Item::default()
    }
}

/// `wp_setup_nav_menu_item()` of a term to add.
fn term_item(site: &dyn MenusSite, term: &Term, taxonomy: &str) -> Item {
    let id = term.id.to_string().into_bytes();
    let node = match taxonomy {
        "category" => (id.clone(), term.parent.to_string().into_bytes()),
        _ => (b"0".to_vec(), Vec::new()),
    };
    Item {
        node,
        parent: b"0".to_vec(),
        object_id: id,
        object: taxonomy.as_bytes().to_vec(),
        kind: b"taxonomy".to_vec(),
        title: term.name.clone(),
        listed: term.name.clone(),
        url: site.term_link(term, taxonomy).into_bytes(),
        ..Item::default()
    }
}

/// `WP_Query`'s `s` of published posts, as a logged in user searches.
pub(super) fn search(searched: &[u8]) -> PostQuery {
    let searched = text(searched);
    PostQuery {
        search: search_terms(&searched),
        search_count: search_count(&searched),
        sentence: searched,
        logged_in: true,
        ..PostQuery::default()
    }
}

/// The boxes of an Ajax request, which knows no menu being edited.
fn ajax<'a>(asked: &'a Asked<'a>, uri: &'a str) -> Boxes<'a> {
    Boxes {
        asked,
        uri,
        selected: None,
        off: "",
    }
}

/// `wp_ajax_menu_get_metabox()`: the box of `item-object` in JSON, or
/// nothing for one it does not give.
pub fn metabox(site: &dyn MenusSite, asked: &Asked) -> Vec<u8> {
    let post = |name: &str| {
        asked
            .post(name)
            .and_then(Value::as_bytes)
            .unwrap_or_default()
    };
    let object = text(post("item-object"));
    let uri = text(asked.uri);
    let boxes = ajax(asked, &uri);
    let mut placeholder = 0;
    let (kind, markup) = match (post("item-type"), object.as_str()) {
        (b"post_type", "page" | "post") => {
            ("posttype", boxes.post_type(site, &object, &mut placeholder))
        }
        (b"taxonomy", "category" | "post_tag" | "wp_pattern_category") => {
            ("taxonomy", boxes.taxonomy(site, &object, &mut placeholder))
        }
        _ => return Vec::new(),
    };
    let markup = crate::menu::clean_links(&markup);
    let answer = crate::page::object(vec![
        ("replace-id", value(&format!("{kind}-{object}"))),
        ("markup", value(&markup)),
    ]);
    json_encode(&answer).unwrap_or_default()
}

/// `quick-search-{$of}-{$name}` in the search's `type`.
fn searched_type(kind: &str) -> Option<(Of, &str)> {
    let (_, rest) = kind.split_once("quick-search-")?;
    let (of, name) = match rest.split_once('-')? {
        ("posttype", name) => (Of::PostType, name),
        ("taxonomy", name) => (Of::Taxonomy, name),
        _ => return None,
    };
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    let end = name.find(|c| !word(c)).unwrap_or(name.len());
    let (name, _) = name.split_at(end);
    Some((of, name.trim_end_matches('-')))
}

/// `_wp_ajax_menu_quick_search()`: the posts or terms found, or the one
/// asked for, as the lists show them or one JSON object a line.
pub fn quick_search(site: &dyn MenusSite, asked: &Asked) -> String {
    let post = |name: &str| {
        asked
            .post(name)
            .and_then(Value::as_bytes)
            .unwrap_or_default()
    };
    let markup = post("response-format") == b"markup";
    let uri = text(asked.uri);
    let boxes = ajax(asked, &uri);
    let mut placeholder = 0;
    let mut found = String::new();
    let mut answer = |item: Option<&Item>, id: Value, title: Value, kind: Value| {
        // Each is walked alone, so none is under another.
        let line = match (markup, item) {
            (true, Some(item)) => {
                placeholder -= 1;
                boxes.check(item, placeholder) + "</li>"
            }
            (true, None) => return,
            (false, _) => {
                let found = [("ID", id), ("post_title", title), ("post_type", kind)];
                let found = json_encode(&crate::page::object(found.to_vec()));
                text(&found.unwrap_or_default())
            }
        };
        found.push_str(&line);
        found.push('\n');
    };
    let id_value = |id: u64| Value::Int(id.cast_signed());
    let kind = text(post("type"));
    if kind == "get-post-item" {
        let object = text(post("object_type"));
        let Some(id) = asked.post("ID").map(Value::to_int) else {
            return found;
        };
        let wanted = u64::try_from(id).unwrap_or_default();
        if post_type_label(&object, "name").is_some() {
            let post = site.post(wanted);
            let item = post.as_ref().map(|post| match post.post_type.as_str() {
                "nav_menu_item" => menu_item(site, post),
                _ => post_item(site, post, false),
            });
            let title = post.as_ref().map(admin_title).unwrap_or_default();
            let kind = post.map_or(Value::Bool(false), |post| value(&post.post_type));
            answer(item.as_ref(), Value::Int(id), Value::String(title), kind);
        } else if taxonomy_label(&object, "name").is_some() {
            let term = term(site, wanted, &object);
            let item = term.as_ref().map(|term| term_item(site, term, &object));
            let title = term.map_or(Value::Null, |term| Value::String(term.name));
            answer(item.as_ref(), Value::Int(id), title, value(&object));
        }
        return found;
    }
    match searched_type(&kind) {
        Some((Of::PostType, name)) if post_type_label(name, "name").is_some() => {
            let searched = search(post("q"));
            let order = match name {
                "page" => vec![(OrderBy::MenuOrder, false), (OrderBy::Title, false)],
                _ if searched.search.is_empty() => vec![(OrderBy::Date, false)],
                _ => vec![(OrderBy::Relevance, false), (OrderBy::Date, false)],
            };
            let query = PostQuery {
                post_types: vec![name.into()],
                search_columns: vec!["post_title".into()],
                order,
                limit: 10,
                ..searched
            };
            for post in site.list_posts(&query).0 {
                let title = Value::String(admin_title(&post));
                let item = post_item(site, &post, false);
                answer(Some(&item), id_value(post.id), title, value(name));
            }
        }
        Some((Of::Taxonomy, name)) if taxonomy_label(name, "name").is_some() => {
            let query = TermQuery {
                taxonomy: name.into(),
                order: Some((TermOrder::Name, false)),
                name_like: Some(text(post("q"))),
                limit: Some(10),
                ..TermQuery::default()
            };
            for term in terms(site, &query) {
                let title = Value::String(term.name.clone());
                let item = term_item(site, &term, name);
                answer(Some(&item), id_value(term.id), title, value(name));
            }
        }
        _ => {}
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes<'a>(asked: &'a Asked<'a>) -> Boxes<'a> {
        Boxes {
            asked,
            uri: "/hs-admin/nav-menus?menu=1",
            selected: Some(1),
            off: "",
        }
    }

    fn asked() -> Asked<'static> {
        Asked {
            get: &[],
            post: &[],
            referer: None,
            uri: b"/hs-admin/nav-menus",
            home: "http://127.0.0.1:8081",
            user: 1,
            now: 0,
            ip: b"",
            agent: b"",
            form: None,
        }
    }

    /// `paginate_links()`: nothing below two pages, the current page a span,
    /// the first, last and the two either side of it links, a gap one
    /// ellipsis, and the neighbouring pages' arrows.
    #[test]
    fn pages_are_linked_as_php_links_them() {
        let asked = asked();
        let boxes = boxes(&asked);
        let links = |pages, current| boxes.page_links(("taxonomy", "post_tag"), pages, current);
        assert_eq!(links(0, 1), "");
        assert_eq!(links(1, 1), "");
        let marks = |pages, current| -> Vec<String> {
            let html = links(pages, current);
            let html = html.replace("<span class=\"screen-reader-text\">Page</span> ", "");
            let mut marks = Vec::new();
            for part in html.split('\n') {
                let text = part.rsplit_once("</").map_or(part, |(text, _)| text);
                let text = text.rsplit('>').next().unwrap_or_default();
                let kind = if part.contains("current") {
                    format!("[{text}]")
                } else if part.contains("dots") {
                    "...".into()
                } else if part.contains("prev") {
                    "<".into()
                } else if part.contains("next") {
                    ">".into()
                } else {
                    text.into()
                };
                marks.push(kind);
            }
            marks
        };
        assert_eq!(marks(2, 1), ["[1]", "2", ">"]);
        assert_eq!(marks(2, 2), ["<", "1", "[2]"]);
        assert_eq!(marks(7, 1), ["[1]", "2", "3", "...", "7", ">"]);
        assert_eq!(marks(7, 4), ["<", "1", "2", "3", "[4]", "5", "6", "7", ">"]);
        assert_eq!(
            marks(9, 5),
            ["<", "1", "...", "3", "4", "[5]", "6", "7", "...", "9", ">"]
        );
        assert_eq!(marks(3, 0), ["1", "...", "3"]);
    }

    /// An item of a menu is its own, saved when its object is, and what is
    /// listed to add is never saved: its ID is 0, as is that of an object 0.
    #[test]
    fn an_item_is_saved_only_with_an_object() {
        let asked = asked();
        let boxes = boxes(&asked);
        let db_id = |item: &Item, placeholder| {
            let html = boxes.check(item, placeholder);
            let from = html.find("menu-item-db-id\" name=\"").unwrap();
            let value = html.get(from..).unwrap().split("value=\"").nth(1).unwrap();
            value.split('"').next().unwrap().to_string()
        };
        let item = |object: &[u8]| Item {
            id: 5,
            own: true,
            object_id: object.to_vec(),
            ..Item::default()
        };
        assert_eq!(db_id(&item(b"3"), -1), "5");
        assert_eq!(db_id(&item(b"0"), -1), "0");
        assert_eq!(db_id(&item(b"-9"), -1), "0");
        let listed = Item {
            id: 5,
            ..Item::default()
        };
        assert_eq!(db_id(&listed, -1), "0");
    }
}
