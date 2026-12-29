// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic editor, `edit-form-advanced.php`, of the posts the block
//! editor does not open for.

pub mod ajax;
mod boxes;
mod fields;
mod help;
mod rich;
mod submit;

use hyscribe_kses::{esc_attr, esc_html, esc_textarea, esc_url};
use hyscribe_model::hooks;
use hyscribe_model::{OrderBy, Post, PostQuery, StatusFilter};
use hyscribe_phpser::{Key, Value, is_empty_string, urldecode};
use hyscribe_render::date::{self, Zone, stored_unix};
use hyscribe_render::formatting::{html_entity_decode, normalize_whitespace};

pub use fields::meta_row;

use crate::admin_bar::{About, BarSite, BarView, Browser};
use crate::comments::comment_reply;
use crate::dashboard::postbox_labels;
use crate::editor::form::rich_editing;
use crate::list_table::{fill, wp_referer_field};
use crate::media::attachment::{
    AttachmentSite, LOCAL_STORAGE, editable_permalink, list_args, locked_notice, original_referer,
    plain_permalink, screen_options, thumbnail_id,
};
use crate::media::{MEDIA_SCRIPTS, MEDIA_STYLES, enqueue_media, labelled, with_frame_upload};
use crate::menu::Screen;
use crate::own_types::Labels;
use crate::page::{Page, Request, admin_page, meta_box_reordering, wp_admin_notice};
use crate::posts::{PostType, hook_post, lock_holder, preview_link, printed, shown};
use crate::profile::wp_get_referer;
use crate::revisions::is_autosave;
use crate::terms::TermsSite;
use crate::text;

const FORM: &str = include_str!("classic/form.html");
const CONNECTION_LOST: &str = "<span class=\"spinner\"></span> <strong>Connection lost.</strong> Saving has been disabled until you are reconnected. <span class=\"hide-if-no-sessionstorage\">This post is being backed up in your browser, just in case.</span>";

/// What the classic editor asks of the site beyond the attachment's screen.
pub trait ClassicSite: AttachmentSite + TermsSite {
    /// `has_meta( $id )`: each entry's ID, key and value.
    fn meta_entries(&self, id: u64) -> Vec<(u64, Vec<u8>, Vec<u8>)>;
    /// The keys the Custom Fields form offers.
    fn meta_keys(&self) -> Vec<Vec<u8>>;
    /// `current_user_can( $cap, $id, $key )` of a post's meta.
    fn can_meta(&self, cap: &str, id: u64, key: &[u8]) -> bool;
    /// `to_ping` and `pinged` of the post `id`.
    fn pings(&self, id: u64) -> (Vec<u8>, Vec<u8>);
    /// `get_sample_permalink( $post )`: the link with the name's tag, and
    /// the name.
    fn sample(&self, post: &Post) -> (String, Vec<u8>);
    /// `current_theme_supports( 'post-thumbnails', $post_type )`.
    fn featured_images(&self, post_type: &str) -> bool;
}

/// What `post.php` was opened with.
#[derive(Clone, Copy, Default)]
pub struct Opened<'a> {
    /// `post-new.php`, not `post.php`.
    pub new: bool,
    /// `$_GET['message']`, if given.
    pub message: Option<&'a str>,
    /// `$_GET['revision']`, if given.
    pub revision: Option<&'a str>,
    /// The `Referer` header, if sent.
    pub referer: Option<&'a str>,
}

/// The post a page is of, and what its parts read of it more than once.
struct Editor<'a> {
    site: &'a dyn ClassicSite,
    request: &'a Request<'a>,
    post: &'a Post,
    kind: PostType,
    labels: Labels,
    /// Whether it is an auto-draft.
    new: bool,
    /// Whether `post-new.php` just made it.
    made: bool,
    /// Whether the user may publish posts of the type.
    publishes: bool,
    permalink: String,
    /// Where the Preview button leads.
    preview: String,
    /// The post as hooks get it.
    hook_post: Value,
    /// Whether it is the page the site shows its posts on.
    posts_page: bool,
    /// Whether it has the editor, which that page loses with its content.
    writes: bool,
    /// Whether the editor may take the window's height, asked for before that.
    tall: bool,
    /// Whether the post keeps revisions.
    history: bool,
    /// Its revisions, autosaves too, the newest first.
    revisions: Vec<Post>,
}

/// `<date> at <time>` of the Publish box and its notice.
fn at(date: &dyn Fn(&str) -> String) -> String {
    format!("{} at {}", date("M j, Y"), date("H:i"))
}

/// `wp_get_post_revisions( $id )`, the newest first.
fn revisions(site: &dyn ClassicSite, id: u64) -> Vec<Post> {
    let query = PostQuery {
        post_types: vec!["revision".into()],
        statuses: vec![StatusFilter {
            status: "inherit".into(),
            author: None,
            post_type: None,
        }],
        parents: vec![id],
        order: vec![(OrderBy::Date, false), (OrderBy::Id, false)],
        limit: u32::MAX,
        ..PostQuery::default()
    };
    site.list_posts(&query).0
}

/// The latest autosave of `post`, where it was saved after the post, and
/// whether it says something else.
fn newer_autosave(post: &Post, revisions: &[Post], rich: bool) -> Option<(u64, bool)> {
    if post.status == "auto-draft" {
        return None;
    }
    let name = format!("{}-autosave-v1", post.id);
    let autosave = revisions.iter().find(|r| r.name == name.as_bytes())?;
    let modified = |post: &Post| stored_unix(&post.modified_gmt, Zone::Utc);
    if modified(autosave) <= modified(post) {
        return None;
    }
    // The post is read for the form, whose title and excerpt are escaped, and
    // the content too without the visual editor.
    let escaped = |field: &[u8]| esc_textarea(field);
    let content = match rich {
        true => post.content.clone(),
        false => escaped(&post.content),
    };
    let differs = |a: &[u8], b: &[u8]| normalize_whitespace(a) != normalize_whitespace(b);
    let other = differs(&autosave.title, &escaped(&post.title))
        || differs(&autosave.content, &content)
        || differs(&autosave.excerpt, &escaped(&post.excerpt));
    Some((autosave.id, other))
}

/// The autosave a view of `post` deletes: newer than the post and the same.
pub fn spent_autosave(site: &dyn ClassicSite, post: &Post, browser: &Browser) -> Option<u64> {
    let rich = rich_editing(site, browser);
    let newer = newer_autosave(post, &revisions(site, post.id), rich);
    newer.filter(|(_, other)| !other).map(|(id, _)| id)
}

/// The classic editor's page of `post`; `None` for a user the menu turns
/// away. A view with no one else's lock takes it and deletes
/// [`spent_autosave`], which the caller writes.
pub fn classic_editor(
    site: &dyn ClassicSite,
    post: &Post,
    opened: &Opened,
    request: &Request,
) -> Option<String> {
    let kind = PostType::named(post.post_type.as_bytes(), site.own_types())?;
    let mut post = post.clone();
    // An auto-draft opened again: a new one's title is not the stored one.
    if post.status == "auto-draft" && !opened.new {
        post.title.clear();
    }
    let post = &post;
    let mut revisions = revisions(site, post.id);
    let mut autosave = None;
    if let Some((id, other)) = newer_autosave(post, &revisions, rich_editing(site, request.browser))
    {
        if other {
            autosave = Some(id);
        } else {
            revisions.retain(|revision| revision.id != id);
        }
    }
    let permalink = site.permalink(post);
    let preview = text(&preview_link(site, post, &permalink, &[]));
    let posts_page = option_id(site, "page_for_posts") == post.id;
    let editor = Editor {
        writes: kind.supports("editor") && !(posts_page && is_empty_string(&post.content)),
        tall: kind.supports("editor")
            && !request.browser.is_mobile()
            && hooks::apply_filters_truthy(
                "wp_editor_expand",
                true,
                &[&crate::page::text(&kind.name)],
            ),
        labels: kind.labels(),
        new: post.status == "auto-draft",
        made: opened.new,
        publishes: site.can(&kind.cap("publish_posts")),
        hook_post: hook_post(post),
        posts_page,
        site,
        request,
        post,
        history: hooks::revisions_enabled(&kind.name, kind.supports("revisions"), || {
            hook_post(post)
        }),
        kind,
        permalink,
        preview,
        revisions,
    };
    editor.page(opened, autosave)
}

/// `(int) get_option( $name )` as a post's ID.
fn option_id(site: &dyn ClassicSite, name: &str) -> u64 {
    let id = Value::String(site.option(name).unwrap_or_default()).to_int();
    u64::try_from(id).unwrap_or_default()
}

impl Editor<'_> {
    /// A field of the post for its input: `post.php` reads the post as
    /// `sanitize_post( $post, 'edit' )` escapes it, `post-new.php` as it is,
    /// the escaped text of its address. A tag in that stays escaped here, as
    /// the visual editor shows it: PHP's browser makes it markup again, which
    /// the next save or autosave of who may post any HTML keeps.
    fn field(&self, value: &[u8]) -> Vec<u8> {
        match self.made && !html_entity_decode(value).contains(&b'<') {
            true => value.to_vec(),
            false => esc_textarea(value),
        }
    }

    /// What the extensions print on `do_action( $hook, $post )`.
    fn printed(&self, hook: &str) -> String {
        printed(hook, std::slice::from_ref(&self.hook_post))
    }

    /// Whether the theme and the type have featured images.
    fn featured(&self) -> bool {
        self.kind.supports("thumbnail") && self.site.featured_images(&self.kind.name)
    }

    /// A pending post's slug is not shown to a user who may not publish it.
    fn slug_shown(&self) -> bool {
        self.post.status != "pending" || self.publishes
    }

    /// The Get Shortlink button, for a link the `pre_get_shortlink` or
    /// `get_shortlink` filters leave that is not the post's own.
    fn shortlink(&self) -> String {
        if !hooks::has_filter("pre_get_shortlink") && !hooks::has_filter("get_shortlink") {
            return String::new();
        }
        let id = self.post.id;
        let args = || {
            let context = Value::String(b"post".to_vec());
            vec![Value::Int(id.cast_signed()), context, Value::Bool(true)]
        };
        let mut link =
            hooks::apply_filters_taking_any("pre_get_shortlink", Value::Bool(false), args);
        let home = BarSite::home_url(self.site);
        if link == Value::Bool(false) {
            let own = Value::String(format!("{home}?p={id}").into_bytes());
            link = hooks::apply_filters_taking_any("get_shortlink", own, args);
        }
        let text = link.to_php_string();
        if link.is_empty() || text == self.permalink.as_bytes() {
            return String::new();
        }
        format!(
            "<input id=\"shortlink\" type=\"hidden\" value=\"{}\" /><button type=\"button\" class=\"button button-small\" onclick=\"prompt(&#39;URL:&#39;, jQuery('#shortlink').val());\">Get Shortlink</button>",
            esc_attr(&text)
        )
    }

    /// `$messages[ $post_type ][ $message ]`, as `post_updated_messages`
    /// leaves it.
    fn message(&self, opened: &Opened) -> (u64, String) {
        let Some(asked) = opened.message else {
            return (0, String::new());
        };
        let asked = Value::String(asked.as_bytes().to_vec()).to_int();
        let of = |post_type: &str| {
            let of_type = self.messages(post_type, opened.revision);
            let of_type = of_type.into_iter().zip(0..);
            Value::Array(of_type.map(|(text, at)| (Key::Int(at), text)).collect())
        };
        let media = (1..=10).map(|at| (Key::Int(at), crate::page::text("Media file updated.")));
        let messages = crate::page::object(vec![
            ("post", of("post")),
            ("page", of("page")),
            ("attachment", Value::Array(media.collect())),
        ]);
        let messages = hooks::apply_filters_taking_any("post_updated_messages", messages, Vec::new);
        let of_type = messages.get_str(&self.kind.name);
        let of_type = of_type.or_else(|| messages.get_str("post"));
        let said = of_type.and_then(Value::as_array).and_then(|messages| {
            let key = Key::Int(asked.saturating_abs());
            messages.iter().find(|(k, _)| *k == key)
        });
        let said = said.map(|(_, said)| text(&said.to_php_string()));
        (asked.unsigned_abs(), said.unwrap_or_default())
    }

    /// The eleven notices of a save, for a `post` or a `page`.
    fn messages(&self, post_type: &str, revision: Option<&str>) -> [Value; 11] {
        let (site, post) = (self.site, self.post);
        let noun = if post_type == "page" { "Page" } else { "Post" };
        let link = |href: &str, target: &str, label: &str| {
            if !self.kind.viewable() {
                return String::new();
            }
            let label = format!("{label} {post_type}");
            format!(
                " <a{target} href=\"{}\">{label}</a>",
                text(&esc_url(href.as_bytes()))
            )
        };
        let blank = " target=\"_blank\"";
        let view = link(&self.permalink, "", "View");
        let preview = link(
            &text(&preview_link(site, post, &self.permalink, &[])),
            blank,
            "Preview",
        );
        let scheduled = link(&self.permalink, blank, "Preview");
        let date = at(&|format| date::format(format, &post.date, Zone::Utc));
        let restored = revision.map_or(Value::Bool(false), |revision| {
            let id = Value::String(revision.as_bytes().to_vec()).to_int();
            let revision = u64::try_from(id).ok().and_then(|id| site.post(id));
            // PHP dates any post here, of whoever.
            let revision = revision.filter(|r| r.post_type == "revision" && r.parent == post.id);
            let title = revision.map(|r| revision_title(&r)).unwrap_or_default();
            crate::page::text(&format!("{noun} restored to revision from {title}."))
        });
        let said = |message: String| crate::page::text(&message);
        [
            said(String::new()),
            said(format!("{noun} updated.{view}")),
            said("Custom field updated.".into()),
            said("Custom field deleted.".into()),
            said(format!("{noun} updated.")),
            restored,
            said(format!("{noun} published.{view}")),
            said(format!("{noun} saved.")),
            said(format!("{noun} submitted.{preview}")),
            said(format!(
                "{noun} scheduled for: <strong>{date}</strong>.{scheduled}"
            )),
            said(format!("{noun} draft updated.{preview}")),
        ]
    }

    /// The notices over the form: an `autosave` to look at, what a save
    /// did and the one a lost connection shows.
    fn notices(&self, autosave: Option<u64>, message: &str) -> String {
        let site = self.site;
        let autosave = autosave.map_or(String::new(), |id| {
            let link = BarSite::admin_url(site, &format!("revision.php?revision={id}"));
            let notice = format!(
                "<p id=\"has-newer-autosave\">There is an autosave of this post that is more recent than the version below. <a href=\"{link}\">View the autosave</a></p>"
            );
            wp_admin_notice(&notice, "notice", "notice-warning", false, "")
        });
        let message = if is_empty_string(message.as_bytes()) {
            String::new()
        } else {
            wp_admin_notice(
                message,
                "message",
                "notice-success is-dismissible updated",
                true,
                "",
            )
        };
        let lost = wp_admin_notice(
            CONNECTION_LOST,
            "lost-connection-notice",
            "error hidden",
            true,
            "",
        );
        format!("{autosave}{message}{lost}")
    }

    /// `WP_Privacy_Policy_Content::notice()`, over the screen of the privacy
    /// policy page.
    fn privacy_notice(&self) -> String {
        let site = self.site;
        if !site.can("manage_privacy_options")
            || option_id(site, "wp_page_for_privacy_policy") != self.post.id
        {
            return String::new();
        }
        let guide = BarSite::admin_url(site, "options-privacy.php?tab=policyguide");
        let message = format!(
            "Need help putting together your new Privacy Policy page? Check out the guide for recommendations on what content to include, along with policies suggested by your plugins and theme. <a href=\"{}\" target=\"_blank\">View Privacy Policy Guide. <span class=\"screen-reader-text\">(opens in a new tab)</span></a>",
            text(&esc_url(guide.as_bytes()))
        );
        wp_admin_notice(&message, "", "notice-warning inline wp-pp-notice", true, "")
    }

    /// `_wp_posts_page_notice()`, for the page of posts without content.
    fn posts_page_notice(&self) -> String {
        if !self.posts_page || !is_empty_string(&self.post.content) {
            return String::new();
        }
        let message = "You are currently editing the page that shows your latest posts.";
        wp_admin_notice(message, "", "notice-warning inline", true, "")
    }

    /// `Last edited ...`, none of an auto-draft.
    fn last_edit(&self) -> String {
        let (site, post) = (self.site, self.post);
        if self.new {
            return String::new();
        }
        let last = site.meta(post, "_edit_last").map(Value::String);
        let last = last.and_then(|id| u64::try_from(id.to_int()).ok());
        let by = last
            .and_then(|id| site.userdata(id))
            .map(|user| format!(" by {}", esc_html(&user.display_name)));
        let date = |format| date::format(format, &post.modified, Zone::Utc);
        format!(
            "<span id=\"last-edit\">Last edited{} on {} at {}</span>",
            by.unwrap_or_default(),
            date("F j, Y"),
            date("g:i a")
        )
    }

    /// The page, with the notice of `autosave` when one is newer.
    fn page(&self, opened: &Opened, autosave: Option<u64>) -> Option<String> {
        let (site, post, request) = (self.site, self.post, self.request);
        let kind = &self.kind;
        let id = post.id;
        let mobile = request.browser.is_mobile();
        let holder = if opened.new {
            None
        } else {
            lock_holder(site, post)
        };
        let content = rich::Content::of(self);
        let (asked, message) = self.message(opened);
        let referer = wp_get_referer(site, opened.referer, request.uri);
        let referer_url = referer.as_deref().unwrap_or_default();
        let comments = kind.supports("comments");
        let media = content.as_ref().is_some_and(rich::Content::media);
        let first = (content.is_none(), media);
        let reply = comment_reply(site, Some(2), (false, "single"), 1, first);
        let (reply, trash_notice) = reply.split_once("\t</form>\n\t").unwrap_or_default();
        let columns = site.user_option(&format!("screen_layout_{}", kind.name));
        let one = columns.is_some_and(|c| Value::String(c).to_int() == 1);
        let columns = if one { 1 } else { 2 };
        let boxes = boxes::boxes(self, trash_notice);
        let after_normal = boxes::after_normal(self, asked);
        let slug_box = kind.viewable() && kind.public() && self.slug_shown();
        let kept = |name: &str| match name {
            "locked" => !opened.new && holder.is_none(),
            "title" => kind.supports("title"),
            "skip" | "editor" => content.is_some(),
            "slug_box" => slug_box,
            _ => !mobile && kind.supports("title") && is_empty_string(&post.title),
        };
        let heading = if opened.new {
            &self.labels.add_new_item
        } else {
            &self.labels.edit_item
        };
        let new = kind.file("post-new.php");
        let add_new = if !opened.new && site.can(&kind.cap("create_posts")) {
            format!(
                " <a href=\"{}\" class=\"page-title-action\">{}</a>",
                text(&esc_url(BarSite::admin_url(site, &new).as_bytes())),
                esc_html(self.labels.add_new_item.as_bytes())
            )
        } else {
            String::new()
        };
        let placeholder = hooks::apply_filters_taking_any(
            "enter_title_here",
            crate::page::text("Add title"),
            || vec![self.hook_post.clone()],
        );
        let auto_draft = if self.new {
            "<input type='hidden' id='auto_draft' name='auto_draft' value='1' />"
        } else {
            ""
        };
        let (now, user) = (site.clock().1, site.user_id());
        let form = fill(
            &shown(FORM, &kept),
            &[
                ("heading", esc_html(heading.as_bytes())),
                ("new", add_new),
                ("notices", self.notices(autosave, &message)),
                ("form_tag", self.printed("post_edit_form_tag")),
                ("nonce", site.nonce(&format!("update-post_{id}"))),
                ("referer", wp_referer_field(request.uri)),
                ("user", user.to_string()),
                ("author", post.author.to_string()),
                ("type", esc_attr(post.post_type.as_bytes())),
                ("status", esc_attr(post.status.as_bytes())),
                ("referredby", text(&esc_url(referer_url.as_bytes()))),
                ("lock", format!("{now}:{user}")),
                (
                    "original",
                    format!(
                        "{}{auto_draft}<input type='hidden' id='post_ID' name='post_ID' value='{id}' />",
                        original_referer(&post.status, referer_url)
                    ),
                ),
                ("order_nonce", site.nonce("meta-box-order")),
                ("closed_nonce", site.nonce("closedpostboxes")),
                ("form_top", self.printed("edit_form_top")),
                ("columns", columns.to_string()),
                ("placeholder", text(&placeholder.to_php_string())),
                ("title", esc_attr(&self.field(&post.title))),
                (
                    "before_permalink",
                    self.printed("edit_form_before_permalink"),
                ),
                (
                    "permalink",
                    if slug_box && !self.new {
                        sample_permalink(site, post, None) + &self.shortlink()
                    } else {
                        String::new()
                    },
                ),
                ("permalink_nonce", site.nonce("samplepermalink")),
                (
                    "after_title",
                    self.posts_page_notice() + &self.printed("edit_form_after_title"),
                ),
                (
                    "expand",
                    if content.as_ref().is_some_and(|content| content.expands) {
                        " wp-editor-expand".into()
                    } else {
                        String::new()
                    },
                ),
                (
                    "editor",
                    content.as_ref().map_or(String::new(), |c| c.markup(self)),
                ),
                ("last_edit", self.last_edit()),
                ("after_editor", self.printed("edit_form_after_editor")),
                (
                    "side",
                    self.printed("submitpost_box") + &boxes.container(self, "side"),
                ),
                (
                    "normal",
                    [
                        boxes.container(self, "normal"),
                        after_normal,
                        boxes.container(self, "advanced"),
                    ]
                    .concat(),
                ),
                ("sidebar", self.printed("dbx_post_sidebar")),
                (
                    "reply",
                    if comments {
                        format!("{reply}\t</form>\n\t")
                    } else {
                        String::new()
                    },
                ),
            ],
        );
        let labels = postbox_labels(boxes.labelled(), &boxes.hidden);
        let expanded =
            crate::page::user_setting(site, site.settings_cookie().as_deref(), "editor_expand");
        let screen_options = screen_options(
            &labels,
            columns,
            &site.nonce("screen-options-nonce"),
            (
                meta_box_reordering(site),
                expanded.is_none_or(|expanded| expanded == "on"),
            ),
        );
        let editors = rich::footer(self, content.as_ref());
        let shown = (content.as_ref(), editors.tags, editors.links);
        let assets = self.assets(shown, opened.new, holder.is_none());
        let mut footer = if opened.new {
            String::new()
        } else {
            let label = (post, self.labels.all_items.as_str());
            locked_notice(
                site,
                label,
                holder.as_ref(),
                &self.permalink,
                referer.as_deref(),
            )
        };
        // The media library loads with the page for a featured image, else with
        // the editor's Add Media button.
        footer.push_str(&if self.featured() {
            assets.templates.clone() + LOCAL_STORAGE
        } else {
            LOCAL_STORAGE.to_string() + &assets.templates
        });
        let tables = usize::from(comments) + usize::from(boxes.listed("commentsdiv"));
        footer.push_str(&list_args(&kind.name, tables));
        self.printed_page(
            &(self.privacy_notice() + &form),
            (heading, opened.new),
            (&screen_options, &footer),
            (&assets, editors.html),
        )
    }

    /// The scripts, styles and script data the screen enqueues, `edits`
    /// when no one else holds the post and `links` when an editor adds links,
    /// `tags` when one has Quicktags.
    fn assets(
        &self,
        (content, tags, links): (Option<&rich::Content>, bool, bool),
        new: bool,
        edits: bool,
    ) -> Assets {
        let (site, browser) = (self.site, self.request.browser);
        let comments = self.kind.supports("comments");
        let featured = self.featured();
        let buttons = content.is_some_and(rich::Content::media);
        let mut scripts = Vec::new();
        if edits {
            scripts.push("autosave");
        }
        if comments && !new {
            scripts.push("admin-comments");
            // `enqueue_comment_hotkeys_js()`
            if site.user_option("comment_shortcuts").as_deref() == Some(b"true") {
                scripts.push("jquery-table-hotkeys");
            }
        }
        scripts.push("post");
        if self.tall {
            scripts.push("editor-expand");
        }
        if browser.is_mobile() {
            scripts.push("jquery-touch-punch");
        }
        let mut styles = Vec::new();
        let mut late_scripts = Vec::new();
        let mut late_styles = Vec::new();
        if featured {
            scripts.push("thickbox");
            scripts.extend(with_frame_upload(browser, &MEDIA_SCRIPTS));
            styles.push("thickbox");
            styles.extend(MEDIA_STYLES);
        } else if buttons {
            late_scripts.extend(with_frame_upload(browser, &MEDIA_SCRIPTS));
            late_styles.extend(MEDIA_STYLES);
        }
        if content.is_some_and(rich::Content::rich) {
            late_scripts.push("editor");
        }
        if tags {
            late_scripts.push("quicktags");
        }
        if links {
            late_scripts.extend(["wplink", "jquery-ui-autocomplete"]);
        }
        if buttons {
            if !featured {
                late_scripts.push("thickbox");
                late_styles.push("thickbox");
            }
            late_scripts.extend(["media-upload", "wp-embed"]);
        }
        let mut script_data = vec![("word-count", crate::media::word_count_data())];
        let mut templates = String::new();
        if featured || buttons {
            let image = featured
                .then(|| thumbnail_id(site, self.post).map_or(Value::Int(-1), Value::String));
            let (printed, data) = enqueue_media(site, browser, Some((self.post.id, image)));
            templates = printed;
            script_data.extend(labelled(data, &self.labels));
        }
        // `wp_heartbeat_set_suspension()`: the editors keep the heartbeat.
        let heartbeat = format!(
            "var heartbeatSettings = {{\"nonce\":\"{}\",\"suspension\":\"disable\"}};",
            site.nonce("heartbeat-nonce")
        );
        script_data.push(("heartbeat", heartbeat));
        let autosave = "var autosaveL10n = {\"autosaveInterval\":\"60\",\"blog_id\":\"1\"};";
        script_data.push(("autosave", autosave.into()));
        Assets {
            scripts,
            styles,
            script_data,
            late_scripts,
            late_styles,
            templates,
        }
    }

    /// The admin page around the form, titled `heading`.
    fn printed_page(
        &self,
        content: &str,
        (heading, new): (&str, bool),
        (screen_options, footer): (&str, &str),
        (assets, footer_scripts): (&Assets, String),
    ) -> Option<String> {
        let (site, post, request, kind) = (self.site, self.post, self.request, &self.kind);
        let named = hyscribe_render::post::admin_title(post);
        let title = if new || is_empty_string(&named) {
            heading.to_string()
        } else {
            let named = hyscribe_kses::strip_tags(&named);
            format!("{heading} &#8220;{}&#8221;", text(&named))
        };
        // `wp_admin_bar_edit_menu()`: a draft's preview, else the post.
        let about = if post.status == "draft" {
            About::Preview(post.id)
        } else {
            About::View
        };
        let href = if post.status == "draft" {
            &self.preview
        } else {
            &self.permalink
        };
        let label = esc_html(self.labels.view_item.as_bytes());
        let viewed = !self.new && kind.in_admin_bar() && site.can_post("read_post", post);
        let (parent, add) = (kind.file("edit.php"), kind.file("post-new.php"));
        let publish = help::publish_settings(self);
        let (help, sidebar) = help::help(&kind.name, &publish);
        let page = Page {
            screen: Screen {
                pagenow: if new { "post-new.php" } else { "post.php" },
                typenow: &kind.name,
                taxonomy: "",
                parent_file: Some(&parent),
                submenu_file: Some(if new { &add } else { &parent }),
                plugin_page: None,
            },
            id: &kind.name,
            title: &title,
            help: &help,
            sidebar,
            screen_options,
            styles: &assets.styles,
            scripts: &assets.scripts,
            late_scripts: &assets.late_scripts,
            script_data: &assets.script_data,
            script_after: &[],
            late_styles: &assets.late_styles,
            admin_head: "",
            admin_footer: footer,
            footer_scripts: &footer_scripts,
            content,
            canonical: request.canonical,
            origin: request.origin,
            view: viewed.then_some(BarView {
                title: &label,
                href,
                about,
            }),
        };
        admin_page(site, &page, request.browser)
    }
}

/// What the screen enqueues, and the media library's templates.
struct Assets {
    scripts: Vec<&'static str>,
    styles: Vec<&'static str>,
    script_data: Vec<(&'static str, String)>,
    late_scripts: Vec<&'static str>,
    late_styles: Vec<&'static str>,
    templates: String,
}

/// `get_sample_permalink_html()` of `post`, `name` in place of its own.
fn sample_permalink(site: &dyn ClassicSite, post: &Post, name: Option<Vec<u8>>) -> String {
    let (sample, name) = match name {
        Some(name) => site.sample(&Post {
            name,
            ..post.clone()
        }),
        None => site.sample(post),
    };
    let mut target = String::new();
    let view = site.can_post("read_post", post).then(|| {
        if post.status == "draft" || is_empty_string(&post.name) {
            target = format!(" target='wp-preview-{}'", post.id);
            text(&preview_link(site, post, &site.permalink(post), &[]))
        } else if post.status == "publish" {
            site.permalink(post)
        } else {
            let name = text(&post.name);
            sample
                .replace("%pagename%", &name)
                .replace("%postname%", &name)
        }
    });
    if !sample.contains("%pagename%") && !sample.contains("%postname%") {
        return plain_permalink(site, post.id, view.as_deref(), &target, &sample);
    }
    let name = text(&urldecode(&name));
    editable_permalink(&view.unwrap_or_default(), &target, &sample, &name)
}

/// `wp_post_revision_title()` of `revision`, without its link.
fn revision_title(revision: &Post) -> String {
    let date = date::format("F j, Y @ H:i:s", &revision.modified, Zone::Utc);
    let kind = if is_autosave(revision) {
        " [Autosave]"
    } else {
        ""
    };
    date + kind
}

#[cfg(test)]
mod tests;
