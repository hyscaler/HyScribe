// SPDX-License-Identifier: AGPL-3.0-or-later

//! `export_wp()`'s `Export` of this page: the posts PHP's SELECT answers,
//! its terms in its own order and its authors in first-occurrence order,
//! read on a blocking thread the way the admin's other screens read.

use hyscribe_render::export::{self, Export};
use tokio::runtime::Handle;

use crate::Site;
use crate::reads::Reads;

/// What to export, the fields of `export_wp()`'s arguments that matter
/// without a plugin registered: which content, and the filters.
#[derive(Debug)]
pub(crate) struct Args<'a> {
    /// `content`: `all`, `post`, `page` or a post type of its own.
    pub content: &'a str,
    /// `status`, a post's status; taken off for other content than the
    /// posts' and pages', as PHP does.
    pub status: Option<&'a str>,
    /// `author`, a user id.
    pub author: Option<u64>,
    /// `category`, a category's slug; only posts are filtered by it.
    pub category: Option<&'a str>,
    /// `start_date`: posts dated from that day on.
    pub start_date: Option<&'a str>,
    /// `end_date`: posts dated before the day after the month it names.
    pub end_date: Option<&'a str>,
}

/// The post types registered with `can_export`, which is all of core's
/// own but revisions, templates and global styles.
const EXPORTABLE: &[&str] = &["post", "page", "attachment", "nav_menu_item", "wp_block"];

/// The posts' terms' taxonomies, `get_object_taxonomies()`'s list.
const POST_TAXONOMIES: &[&str] = &["category", "post_tag", "post_format"];

/// A menu item's terms' taxonomy, the same function's list for that type.
const MENU_TAXONOMIES: &[&str] = &["nav_menu"];

/// The whole file's bytes as `export_wp()` would echo them, with the
/// site's name, description, language and charset, its clock as the
/// export's moment.
pub(crate) fn export(site: &Site, handle: &Handle, args: &Args) -> Vec<u8> {
    let reads = Reads::new(site, handle.clone());
    let option = |name: &str| {
        String::from_utf8_lossy(&reads.wait(site.db.option(name)).unwrap_or_default()).into_owned()
    };
    let locale = option("language");
    let mut site_out = export::Site {
        name: option("blogname").into_bytes(),
        description: option("blogdescription").into_bytes(),
        url: site.home.as_bytes().to_vec(),
        language: locale.replace('_', "-").into_bytes(),
        charset: option("blog_charset").into_bytes(),
        now: utc_now(),
    };
    if site_out.language.is_empty() {
        site_out.language = b"en-US".to_vec();
    }
    let status = match args.content {
        "post" | "page" => args.status,
        _ => None,
    };
    let category = match args.content {
        "post" => args.category,
        _ => None,
    };
    let dates = match args.content {
        "post" | "page" | "attachment" => (args.start_date, args.end_date),
        _ => (None, None),
    };
    let category_id = category.and_then(|name| {
        reads
            .wait(site.db.export_terms(&["category"]))
            .into_iter()
            .find(|(_, term)| term.slug == name.as_bytes() || term.id.to_string() == name)
            .map(|(_, term)| term.id)
    });
    let one = [args.content];
    let ids = reads.wait(site.db.export_ids(
        if args.content == "all" { EXPORTABLE } else { &one },
        status,
        args.author,
        dates.0,
        dates.1,
        category_id,
    ));
    let ids = if matches!(args.content, "post" | "page") {
        let mut extra = Vec::new();
        for batch in ids.chunks(20) {
            extra.extend(reads.wait(site.db.export_attachment_ids(batch)));
            extra.extend(reads.wait(site.db.export_thumbnail_ids(batch)));
        }
        let mut seen: Vec<u64> = ids.clone();
        seen.extend(extra);
        let mut kept = Vec::new();
        for id in seen {
            if !kept.contains(&id) {
                kept.push(id);
            }
        }
        kept
    } else {
        ids
    };
    let mut authors: Vec<export::Author> = Vec::new();
    let mut seen_authors: Vec<u64> = Vec::new();
    for batch in ids.chunks(20) {
        for author in reads.wait(site.db.export_authors(batch)) {
            if seen_authors.contains(&author) {
                continue;
            }
            seen_authors.push(author);
            if let Some(user) = reads.wait(site.db.user(author)) {
                authors.push(export::Author {
                    id: user.id,
                    login: user.login,
                    email: user.email,
                    display_name: user.display_name,
                    first_name: user.first_name,
                    last_name: user.last_name,
                });
            }
        }
    }
    let mut terms_out = Vec::new();
    let mut categories = Vec::new();
    let mut tags = Vec::new();
    let mut menus = Vec::new();
    if args.content == "all" {
        for (taxonomy, term) in reads.wait(site.db.export_terms(&[])) {
            terms_out.push(term_block(&reads, &site.db, taxonomy, term));
        }
        for (taxonomy, term) in reads.wait(site.db.export_terms(&["category"])) {
            categories.push(term_block(&reads, &site.db, taxonomy, term));
        }
        for (taxonomy, term) in reads.wait(site.db.export_terms(&["post_tag"])) {
            tags.push(term_block(&reads, &site.db, taxonomy, term));
        }
        for (taxonomy, term) in reads.wait(site.db.export_terms(&["nav_menu"])) {
            menus.push(term_block(&reads, &site.db, taxonomy, term));
        }
        rotate(&mut categories);
        rotate(&mut tags);
        rotate(&mut terms_out);
        rotate(&mut menus);
    } else if let Some(id) = category_id {
        if let Some((taxonomy, term)) = reads
            .wait(site.db.export_terms(&["category"]))
            .into_iter()
            .find(|(_, term)| term.id == id)
        {
            categories.push(term_block(&reads, &site.db, taxonomy, term));
        }
    }
    let sticky = reads
        .wait(site.db.option("sticky_posts"))
        .and_then(|stored| hyscribe_phpser::unserialize(&stored))
        .map_or_else(Vec::new, |value| {
            value
                .as_array()
                .unwrap_or_default()
                .iter()
                .map(|(_, id)| id.to_int().unsigned_abs())
                .collect()
        });
    let mut posts = Vec::new();
    for batch in ids.chunks(20) {
        for post in reads.wait(site.db.export_posts(batch)) {
            posts.push(post_item(&reads, site, post, &sticky));
        }
    }
    let export = Export {
        site: site_out,
        authors,
        categories,
        tags,
        terms: terms_out,
        nav_menus: menus,
        posts,
    };
    export::wxr(&export)
}

/// A term's block with its meta.
fn term_block(
    reads: &Reads<'_>,
    db: &hyscribe_db::Db,
    taxonomy: String,
    term: hyscribe_model::Term,
) -> export::Term {
    export::Term {
        id: term.id,
        taxonomy: taxonomy.into_bytes(),
        slug: term.slug,
        name: term.name,
        description: term.description,
        parent: term.parent,
        meta: reads
            .wait(db.term_meta(term.id))
            .into_iter()
            .map(|(key, value)| export::Meta { key, value })
            .collect(),
    }
}

/// PHP's rotation: no term before its parent, the rest in the order
/// first given.
fn rotate(terms: &mut Vec<export::Term>) {
    let mut queue: std::collections::VecDeque<export::Term> =
        std::mem::take(terms).into_iter().collect();
    let mut kept = Vec::new();
    let mut waiting = 0;
    while let Some(term) = queue.pop_front() {
        if term.parent == 0 || kept.iter().any(|kept: &export::Term| kept.id == term.parent) {
            kept.push(term);
            waiting = 0;
        } else {
            waiting += 1;
            if waiting == queue.len() + 1 {
                kept.extend(queue.drain(..));
                kept.push(term);
                break;
            }
            queue.push_back(term);
        }
    }
    *terms = kept;
}

/// One post's `<item>`, with its meta, terms and comments.
fn post_item(
    reads: &Reads<'_>,
    site: &Site,
    post: hyscribe_model::Post,
    sticky: &[u64],
) -> export::Post {
    let is_attachment = post.post_type == "attachment";
    let author = reads
        .wait(site.db.user(post.author))
        .map_or_else(Vec::new, |user| user.login);
    let taxonomies: &[&str] = match post.post_type.as_str() {
        "post" => POST_TAXONOMIES,
        "nav_menu_item" => MENU_TAXONOMIES,
        _ => &[],
    };
    let terms = if taxonomies.is_empty() {
        Vec::new()
    } else {
        reads
            .wait(site.db.objects_terms(&[post.id]))
            .into_iter()
            .filter(|(_, taxonomy, _)| taxonomies.contains(&taxonomy.as_str()))
            .map(|(_, taxonomy, term)| (taxonomy.into_bytes(), term.id, term.slug, term.name))
            .collect::<Vec<_>>()
    };
    // A name two terms of a post share, whatever their case and whether
    // in the same taxonomy or not, comes out with the later term of the
    // taxonomy whose name is last first, as far as PHP's own unstable
    // sort of its query's ties is predictable. Terms of unlike names
    // keep the order the query gave them.
    let terms: Vec<(Vec<u8>, u64, Vec<u8>, Vec<u8>)> = terms
        .chunk_by(|a, b| a.3.eq_ignore_ascii_case(&b.3))
        .map(|run| {
            let mut run = run.to_vec();
            run.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
            run
        })
        .flatten()
        .collect();
    let terms = terms
        .into_iter()
        .map(|(taxonomy, _, slug, name)| export::PostTerm {
            taxonomy,
            slug,
            name,
        })
        .collect();
    let comments = reads
        .wait(site.db.export_comments(post.id))
        .into_iter()
        .map(|(comment, approved)| {
            let meta = reads
                .wait(site.db.export_comment_meta(comment.id))
                .into_iter()
                .map(|(key, value)| export::Meta { key, value })
                .collect();
            export::Comment {
                id: comment.id,
                author: comment.author,
                author_email: comment.author_email,
                author_url: comment.author_url,
                author_ip: comment.author_ip,
                date: comment.date.into_bytes(),
                date_gmt: comment.date_gmt.into_bytes(),
                content: comment.content,
                approved,
                comment_type: comment.comment_type,
                parent: comment.parent,
                user_id: comment.user_id,
                meta,
            }
        })
        .collect();
    let link = hyscribe_render::permalinks::permalink(reads, &post);
    let attachment_url = if is_attachment {
        hyscribe_render::attachment::attachment_url(reads, post.id).unwrap_or_default()
    } else {
        Vec::new()
    };
    export::Post {
        id: post.id,
        parent: post.parent,
        menu_order: u64::try_from(post.menu_order).unwrap_or_default(),
        title: post.title,
        content: post.content,
        excerpt: post.excerpt,
        date: post.date.clone(),
        date_gmt: post.date_gmt,
        modified: post.modified.into_bytes(),
        modified_gmt: post.modified_gmt.into_bytes(),
        comment_status: post.comment_status.into_bytes(),
        ping_status: post.ping_status.into_bytes(),
        name: post.name,
        status: post.status.into_bytes(),
        post_type: post.post_type.into_bytes(),
        password: post.password,
        link,
        guid: post.guid,
        author_login: author,
        sticky: sticky.contains(&post.id),
        attachment_url,
        terms,
        meta: reads
            .wait(site.db.posts_meta(&[post.id]))
            .into_iter()
            .map(|(_, key, value)| export::Meta { key, value })
            .collect(),
        comments,
    }
}

/// `current_time( 'mysql', true )`: the clock's `Y-m-d H:i:s` in UTC,
/// the moment PHP stamps the export with.
fn utc_now() -> String {
    hyscribe_render::date::format_unix(
        "Y-m-d H:i:s",
        crate::now(),
        hyscribe_render::date::Zone::Utc,
    )
}
