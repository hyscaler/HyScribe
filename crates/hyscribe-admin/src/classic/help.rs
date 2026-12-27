// SPDX-License-Identifier: AGPL-3.0-or-later

//! The help tabs and sidebars `edit-form-advanced.php` gives core's posts
//! and pages.

use super::Editor;
use crate::page::HelpTab;

/// Customizing This Display.
const CUSTOMIZE: &str = r#"<p>The title field and the big Post Editing Area are fixed in place, but you can reposition all the other boxes using drag and drop. You can also minimize or expand them by clicking the title bar of each box. Use the Screen Options tab to unhide more boxes (Excerpt, Send Trackbacks, Custom Fields, Discussion, Slug, Author) or to choose a 1- or 2-column layout for this screen.</p>"#;
/// Title and Post Editor.
const TITLE: &str = r#"<p><strong>Title</strong> &mdash; Enter a title for your post. After you enter a title, you&#8217;ll see the permalink below, which you can edit.</p><p><strong>Post editor</strong> &mdash; Enter the text for your post. There are two modes of editing: Visual and Code. Choose the mode by clicking on the appropriate tab.</p><p>Visual mode gives you an editor that is similar to a word processor. Click the Extended Toolbar button to get a second row of controls.</p><p>The Code mode allows you to enter HTML along with your post text. Note that &lt;p&gt; and &lt;br&gt; tags are converted to line breaks when switching to the Code editor to make it less cluttered. When you type, a single line break can be used instead of typing &lt;br&gt;, and two line breaks instead of paragraph tags. The line breaks are converted back to tags automatically.</p><p>You can insert media files by clicking the button above the post editor and following the directions. You can align or edit images using the inline formatting toolbar available in Visual mode.</p><p>You can enable distraction-free writing mode using the icon to the right. This feature is not available for old browsers or devices with small screens, and requires that the full-height editor be enabled in Screen Options.</p><p>Keyboard users: When you are working in the visual editor, you can use <kbd>Alt + F10</kbd> to access the toolbar.</p>"#;
/// About Pages.
const ABOUT_PAGES: &str = r#"<p>Pages are similar to posts in that they have a title, body text, and associated metadata, but they are different in that they are not part of the chronological blog stream, kind of like permanent posts. Pages are not categorized or tagged, but can have a hierarchy. You can nest pages under other pages by making one the &#8220;Parent&#8221; of the other, creating a group of pages.</p><p>Creating a Page is very similar to creating a Post, and the screens can be customized in the same way using drag and drop, the Screen Options tab, and expanding/collapsing boxes as you choose. This screen also has the distraction-free writing space, available in both the Visual and Code modes via the Fullscreen buttons. The Page editor mostly works the same as the Post editor, but there are some Page-specific features in the Page Attributes box.</p>"#;
/// Inserting Media.
const MEDIA: &str = r#"<p>You can upload and insert media (images, audio, documents, etc.) by clicking the Add Media button. You can select from the images and files already uploaded to the Media Library, or upload new media to add to your page or post. To create an image gallery, select the images to add and click the &#8220;Create a new gallery&#8221; button.</p><p>You can also embed media from many popular websites including Twitter, YouTube, Flickr and others by pasting the media URL on its own line into the content of your post/page. <a href="https://wordpress.org/documentation/article/embeds/">Learn more about embeds</a>.</p>"#;
/// Publish Settings, its list left open.
const PUBLISH: &str = r#"<p>Several boxes on this screen contain settings for how your content will be published, including:</p><ul><li><strong>Publish</strong> &mdash; You can set the terms of publishing your post in the Publish box. For Status, Visibility, and Publish (immediately), click on the Edit link to reveal more options. Visibility includes options for password-protecting a post or making it stay at the top of your blog indefinitely (sticky). The Password protected option allows you to set an arbitrary password for each post. The Private option hides the post from everyone except editors and administrators. Publish (immediately) allows you to set a future or past date and time, so you can schedule a post to be published in the future or backdate a post.</li>"#;
/// The Format box in that list, for a theme with post formats.
const FORMAT: &str = r#"<li><strong>Format</strong> &mdash; Post Formats designate how your theme will display a specific post. For example, you could have a <em>standard</em> blog post with a title and paragraphs, or a short <em>aside</em> that omits the title and contains a short text blurb. Your theme could enable all or some of 10 possible formats. <a href="https://developer.wordpress.org/advanced-administration/wordpress/post-formats/#supported-formats">Learn more about each post format</a>.</li>"#;
/// The Featured image box in that list, for a theme with featured images.
const FEATURED: &str = r#"<li><strong>Featured image</strong> &mdash; This allows you to associate an image with your post without inserting it. This is usually useful only if your theme makes use of the image as a post thumbnail on the home page, a custom header, etc.</li>"#;
/// Discussion Settings.
const DISCUSSION: &str = r#"<p><strong>Send Trackbacks</strong> &mdash; Trackbacks are a way to notify legacy blog systems that you&#8217;ve linked to them. Enter the URL(s) you want to send trackbacks. If you link to other HyScribe sites they&#8217;ll be notified automatically using pingbacks, and this field is unnecessary.</p><p><strong>Discussion</strong> &mdash; You can turn comments and pings on or off, and if there are comments on the post, you can see them here and moderate them.</p>"#;
/// Page Attributes.
const ATTRIBUTES: &str = r#"<p><strong>Parent</strong> &mdash; You can arrange your pages in hierarchies. For example, you could have an &#8220;About&#8221; page that has &#8220;Life Story&#8221; and &#8220;My Dog&#8221; pages under it. There are no limits to how many levels you can nest pages.</p><p><strong>Template</strong> &mdash; Some themes have custom templates you can use for certain pages that might have additional features or custom layouts. If so, you&#8217;ll see them in this dropdown menu.</p><p><strong>Order</strong> &mdash; Pages are usually ordered alphabetically, but you can choose your own order by entering a number (1 for first, etc.) in this field.</p>"#;
/// The sidebar of a post's help.
const POST_SIDEBAR: &str = r#"<p>You can also create posts with the <a href="tools.php">Press This bookmarklet</a>.</p><p><strong>For more information:</strong></p><p><a href="https://wordpress.org/documentation/article/write-posts-classic-editor/">Documentation on Writing and Editing Posts</a></p><p><a href="https://wordpress.org/support/forums/">Support forums</a></p>"#;
/// The sidebar of a page's help.
const PAGE_SIDEBAR: &str = r#"<p><strong>For more information:</strong></p><p><a href="https://wordpress.org/documentation/article/pages-add-new-screen/">Documentation on Adding New Pages</a></p><p><a href="https://wordpress.org/documentation/article/pages-screen/">Documentation on Editing Pages</a></p><p><a href="https://wordpress.org/support/forums/">Support forums</a></p>"#;

/// What the Publish Settings tab says of the boxes the page has.
pub(super) fn publish_settings(editor: &Editor) -> String {
    let site = editor.site;
    let format = if site.post_formats().is_empty() {
        ""
    } else {
        FORMAT
    };
    let featured = if editor.featured() { FEATURED } else { "" };
    format!("{PUBLISH}{format}{featured}</ul>")
}

/// The screen's help tabs, `publish` its Publish Settings, and its sidebar:
/// none of a type an extension registers.
pub(super) fn help<'a>(kind: &str, publish: &'a str) -> (Vec<HelpTab<'a>>, &'static str) {
    let tab = |(id, title, content)| HelpTab { id, title, content };
    let media = ("inserting-media", "Inserting Media", MEDIA);
    match kind {
        "post" => (
            [
                ("customize-display", "Customizing This Display", CUSTOMIZE),
                ("title-post-editor", "Title and Post Editor", TITLE),
                media,
                ("publish-box", "Publish Settings", publish),
                ("discussion-settings", "Discussion Settings", DISCUSSION),
            ]
            .map(tab)
            .into(),
            POST_SIDEBAR,
        ),
        "page" => (
            [
                ("about-pages", "About Pages", ABOUT_PAGES),
                media,
                ("page-attributes", "Page Attributes", ATTRIBUTES),
            ]
            .map(tab)
            .into(),
            PAGE_SIDEBAR,
        ),
        _ => (Vec::new(), ""),
    }
}
