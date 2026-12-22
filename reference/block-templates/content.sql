-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Pages for reference/block-templates/golden.sh, over the shop of
-- reference/catalog/content.sql: a cart page, whose slug the test plugin's
-- `page-ext-cart` template names, and a landing page that picks its custom
-- template `ext-landing`.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (981, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '<!-- wp:paragraph -->\n<p>The cart page.</p>\n<!-- /wp:paragraph -->', 'Cart', '', 'publish', 'closed', 'closed', '', 'ext-cart', '', '',
   '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=981', 0, 'page', '', 0),
  (982, 1, '2026-11-05 11:00:00', '2026-11-05 11:00:00', '<!-- wp:paragraph -->\n<p>Welcome.</p>\n<!-- /wp:paragraph -->', 'Landing', '', 'publish', 'closed', 'closed', '', 'landing', '', '',
   '2026-11-05 11:00:00', '2026-11-05 11:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=982', 0, 'page', '', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES (981, 982, '_wp_page_template', 'ext-landing');
