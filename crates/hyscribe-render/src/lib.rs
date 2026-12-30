// SPDX-License-Identifier: AGPL-3.0-or-later

//! WordPress content rendering: the block parser, block themes,
//! templates and the dynamic core blocks.

mod accordion;
mod archives;
pub mod attachment;
pub mod autop;
mod background;
pub mod balance;
mod bindings;
pub mod block_hooks;
pub mod blocks;
mod categories;
pub mod classic;
pub mod clickable;
mod comment_pages;
mod comments;
mod compose;
mod content;
pub mod content_tags;
mod core_blocks;
pub use core_blocks::{
    admin_comment_text, avatar_url, comment_author_of, comment_author_url, comment_avatar,
    comment_avatar_url, default_avatar, forced_avatar_url, front_comment_text, nobody_avatar_url,
    number_format, tag_buttons, user_avatar, user_avatar_url, user_name,
};
pub mod date;
mod dimensions;
mod discussion;
pub use discussion::{Closing, Discussed, comments_number};
pub mod duotone;
mod elements;
mod embed;
mod ext_blocks;
pub use embed::embeds_own_site;
pub use interactivity::{Derived, closure, merge_store};
mod excerpt;
pub use excerpt::{the_excerpt, wp_trim_words};
pub use navigation::{
    Classic, Fallback, NavMenu, NavMenuArgs, Printed, hash_nav_menu_args, nav_menu_item_fields,
    navigation_fallback, post_type_label, privacy_policy_url, taxonomy_label, wp_nav_menu,
};
pub mod custom_css;
pub mod export;
pub mod feed;
mod figure;
mod file_block;
#[cfg(test)]
#[path = "tests/fixture.rs"]
mod fixture;
mod fluid_font;
pub mod formatting;
mod gallery;
pub mod global;
pub mod head;
mod interactivity;
pub mod kses;
mod latest_posts;
mod layout;
mod lightbox;
pub mod link;
mod media;
mod media_text;
mod navigation;
pub mod outbound;
mod pages;
pub mod permalinks;
mod playlist;
mod position;
pub mod post;
mod query_loop;
mod query_pagination;
mod query_vars;
#[cfg(test)]
#[path = "tests/recorder.rs"]
mod recorder;
pub mod registry;
pub mod rest;
pub mod rewrite_rules;
mod rss;
mod search;
pub mod shortcode;
mod shortcodes;
pub mod site;
pub mod site_templates;
pub mod sitemap;
mod social_link;
mod states;
pub mod style;
pub mod supports;
mod tabs;
pub mod template;
pub mod template_types;
pub mod term_template;
pub mod text_diff;
pub mod theme;
mod title;
pub mod types;
mod variations;
mod visibility;
mod widgets;
pub mod xml;

pub use categories::{Walk, walk};
pub use pages::dropdown_pages;
pub use query_loop::{order_by, order_by_named, search_count, search_terms, sticky_posts};
pub use rss::feed_link;
pub use widgets::{
    IMAGE_SIZES, RegisteredWidget, core_widgets, media_schema, registered_widgets, widget_settings,
};
