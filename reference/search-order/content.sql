-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Posts reference/search-order/golden.sh adds and deletes after: the words
-- searched for stand in the title of the older and the text of the newer, so
-- a search by relevance and one by date list them otherwise.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (911, 1, '2026-01-01 10:00:00', '2026-01-01 10:00:00', '<!-- wp:paragraph -->\n<p>A light</p>\n<!-- /wp:paragraph -->', 'Lantern 10', '', 'publish', 'closed', 'closed', '', 'lantern', '', '', '2026-01-01 10:00:00', '2026-01-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=911', 0, 'post', '', 0),
  (912, 1, '2026-12-01 10:00:00', '2026-12-01 10:00:00', '<!-- wp:paragraph -->\n<p>The lantern oil it burns in 10 nights</p>\n<!-- /wp:paragraph -->', 'A lamp', '', 'publish', 'closed', 'closed', '', 'a-lamp', '', '', '2026-12-01 10:00:00', '2026-12-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=912', 0, 'post', '', 0),
  (913, 1, '2026-02-01 10:00:00', '2026-02-01 10:00:00', '<!-- wp:paragraph -->\n<p>Fuel</p>\n<!-- /wp:paragraph -->', 'Oil for a lantern', '', 'publish', 'closed', 'closed', '', 'oil-for-a-lantern', '', '', '2026-02-01 10:00:00', '2026-02-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=913', 0, 'post', '', 0),
  (914, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '<!-- wp:paragraph -->\n<p>Cotton</p>\n<!-- /wp:paragraph -->', 'Wicks', 'Cut for lantern oil', 'publish', 'closed', 'closed', '', 'wicks', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=914', 0, 'post', '', 0),
  (915, 1, '2026-03-01 10:00:00', '2026-03-01 10:00:00', '<!-- wp:paragraph -->\n<p>A tin</p>\n<!-- /wp:paragraph -->', 'Lantern oil', '', 'publish', 'closed', 'closed', '', 'lantern-oil', '', '', '2026-03-01 10:00:00', '2026-03-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=915', 0, 'post', '', 0),
  (916, 1, '2026-10-01 10:00:00', '2026-10-01 10:00:00', '<!-- wp:paragraph -->\n<p>Beside a lantern</p>\n<!-- /wp:paragraph -->', 'Oil', '', 'publish', 'closed', 'closed', '', 'oil', '', '', '2026-10-01 10:00:00', '2026-10-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=916', 0, 'post', '', 0);
