-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/package-themes/golden.sh front adds to the default install
-- and deletes after: a post with the patterns, the template parts and the
-- block styles of reference/package-themes/registering/hs-parts.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (972, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '<!-- wp:pattern {"slug":"hs-parts/hero"} /-->\n\n<!-- wp:pattern {"slug":"hs-parts/none"} /-->\n\n<!-- wp:template-part {"slug":"note"} /-->\n\n<!-- wp:template-part {"slug":"header","theme":"hs-parts","tagName":"header"} /-->\n\n<!-- wp:quote {"className":"is-style-handled"} -->\n<blockquote class="wp-block-quote is-style-handled"><!-- wp:paragraph {"className":"is-style-lead"} -->\n<p class="is-style-lead">Quoted.</p>\n<!-- /wp:paragraph --></blockquote>\n<!-- /wp:quote -->\n\n<!-- wp:html {"className":"is-style-raw"} -->\n<b>Raw</b>\n<!-- /wp:html -->', 'Blocks', '', 'publish',
    'closed', 'closed', '', 'blocks', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=972', 0, 'post', '', 0);
