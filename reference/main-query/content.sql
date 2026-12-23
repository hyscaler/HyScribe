-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Content reference/main-query/golden.sh adds and deletes after: eight
-- published posts in Uncategorized with their own dates and menu orders
-- (block content, as the editor saves it),
-- two of them under the tag `hidden`, whose term_taxonomy_id is not its
-- term_id, and the test extension's lookup table as WooCommerce's product
-- meta lookup keeps prices, sales and ratings, a row for each post with
-- ties in price and rating, and a note in the meta of five of them.
DROP TABLE IF EXISTS wp_ext_lookup;
CREATE TABLE wp_ext_lookup (
  product_id bigint(20) NOT NULL,
  min_price decimal(19,4) NULL DEFAULT NULL,
  max_price decimal(19,4) NULL DEFAULT NULL,
  total_sales bigint(20) NULL DEFAULT 0,
  average_rating decimal(3,2) NULL DEFAULT 0.00,
  rating_count bigint(20) NULL DEFAULT 0,
  PRIMARY KEY (product_id)
) DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_520_ci;
INSERT INTO wp_ext_lookup (product_id, min_price, max_price, total_sales, average_rating, rating_count) VALUES
  (1, 30, 30, 5, 4.00, 2),
  (851, 5, 8, 100, 3.50, 4),
  (852, 12, 15, 40, 5.00, 1),
  (853, 12, 25, 40, 4.50, 10),
  (854, 25, 30, 7, 2.00, 3),
  (855, 9, 9, 0, 0.00, 0),
  (856, 18, 18, 250, 4.50, 10),
  (857, 40, 55, 12, 3.00, 1),
  (858, 15, 22, 60, 4.00, 2);
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (860, 'hidden', 'hidden', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (861, 860, 'post_tag', '', 0, 2);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (851, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '<!-- wp:paragraph -->\n<p>Item A words</p>\n<!-- /wp:paragraph -->', 'Item A', '', 'publish', 'closed', 'closed', '', 'item-a', '', '',
   '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=851', 3, 'post', '', 0),
  (852, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '<!-- wp:paragraph -->\n<p>Item B words</p>\n<!-- /wp:paragraph -->', 'Item B', '', 'publish', 'closed', 'closed', '', 'item-b', '', '',
   '2026-11-06 10:00:00', '2026-11-06 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=852', 1, 'post', '', 0),
  (853, 1, '2026-11-07 10:00:00', '2026-11-07 10:00:00', '<!-- wp:paragraph -->\n<p>Item C words</p>\n<!-- /wp:paragraph -->', 'Item C', '', 'publish', 'closed', 'closed', '', 'item-c', '', '',
   '2026-11-07 10:00:00', '2026-11-07 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=853', 2, 'post', '', 0),
  (854, 1, '2026-11-08 10:00:00', '2026-11-08 10:00:00', '<!-- wp:paragraph -->\n<p>Item D words</p>\n<!-- /wp:paragraph -->', 'Item D', '', 'publish', 'closed', 'closed', '', 'item-d', '', '',
   '2026-11-08 10:00:00', '2026-11-08 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=854', 1, 'post', '', 0),
  (855, 1, '2026-11-09 10:00:00', '2026-11-09 10:00:00', '<!-- wp:paragraph -->\n<p>Item E words</p>\n<!-- /wp:paragraph -->', 'Item E', '', 'publish', 'closed', 'closed', '', 'item-e', '', '',
   '2026-11-09 10:00:00', '2026-11-09 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=855', 0, 'post', '', 0),
  (856, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '<!-- wp:paragraph -->\n<p>Item F words</p>\n<!-- /wp:paragraph -->', 'Item F', '', 'publish', 'closed', 'closed', '', 'item-f', '', '',
   '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=856', 2, 'post', '', 0),
  (857, 1, '2026-11-11 10:00:00', '2026-11-11 10:00:00', '<!-- wp:paragraph -->\n<p>Item G words</p>\n<!-- /wp:paragraph -->', 'Item G', '', 'publish', 'closed', 'closed', '', 'item-g', '', '',
   '2026-11-11 10:00:00', '2026-11-11 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=857', 0, 'post', '', 0),
  (858, 1, '2026-11-12 10:00:00', '2026-11-12 10:00:00', '<!-- wp:paragraph -->\n<p>Item H words</p>\n<!-- /wp:paragraph -->', 'Item H', '', 'publish', 'closed', 'closed', '', 'item-h', '', '',
   '2026-11-12 10:00:00', '2026-11-12 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=858', 5, 'post', '', 0);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES
  (851, 1, 0), (852, 1, 0), (853, 1, 0), (854, 1, 0), (855, 1, 0), (856, 1, 0), (857, 1, 0), (858, 1, 0),
  (852, 861, 0), (855, 861, 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (851, 851, '_ext', 'x'), (852, 853, '_ext', 'x'), (853, 852, '_ext', 'x'),
  (854, 858, '_ext', 'y'), (855, 854, '_ext', 'x');
UPDATE wp_term_taxonomy SET count = 9 WHERE term_taxonomy_id = 1;
