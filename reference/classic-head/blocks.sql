-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/classic-head/blocks-golden.sh adds to the default install
-- and deletes after: a post of blocks whose core styles WordPress inlines
-- when a classic theme's content enqueues them (paragraph and quote).
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (972, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '<!-- wp:paragraph {"dropCap":true} -->\n<p class="has-drop-cap">Drop cap text.</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:paragraph {"fontSize":"small"} -->\n<p class="has-small-font-size">Small text.</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:quote -->\n<blockquote class="wp-block-quote"><!-- wp:paragraph -->\n<p>Quoted.</p>\n<!-- /wp:paragraph --><cite>Someone</cite></blockquote>\n<!-- /wp:quote -->\n\n<!-- wp:heading -->\n<h2 class="wp-block-heading">A heading</h2>\n<!-- /wp:heading -->\n\n<!-- wp:list -->\n<ul class="wp-block-list"><!-- wp:list-item -->\n<li>One</li>\n<!-- /wp:list-item --></ul>\n<!-- /wp:list -->', 'Blocks', '', 'publish',
    'closed', 'closed', '', 'blocks', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=972', 0, 'post', '', 0);
