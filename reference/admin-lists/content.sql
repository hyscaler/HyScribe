-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Content reference/admin-lists/golden.sh adds and deletes after, as
-- WordPress would store it: products of the shop the plugin the test
-- extension stands in for registers, one published with a code and a price
-- in a category and under a tag, one a draft with a price only, and two
-- coupons, one with a description, and a guide with a page under it.
-- delete: DELETE FROM wp_posts WHERE ID BETWEEN 970 AND 989;
-- delete: DELETE FROM wp_postmeta WHERE meta_id BETWEEN 970 AND 989;
-- delete: DELETE FROM wp_term_relationships WHERE object_id BETWEEN 970 AND 989;
-- delete: DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 970 AND 989;
-- delete: DELETE FROM wp_terms WHERE term_id BETWEEN 970 AND 989;
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (970, 'Shirts', 'shirts', 0), (971, 'Summer', 'summer', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (970, 970, 'ext_product_cat', '', 0, 1), (971, 971, 'ext_product_tag', '', 0, 1);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (970, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'A blue shirt.', 'Blue Shirt', '', 'publish',
   'open', 'closed', '', 'blue-shirt', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00',
   '', 0, 'http://default-install.test/?post_type=ext_product&#038;p=970', 0, 'ext_product', '', 0),
  (971, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 'Red Hat', '', 'draft',
   'open', 'closed', '', '', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00',
   '', 0, 'http://default-install.test/?post_type=ext_product&#038;p=971', 0, 'ext_product', '', 0),
  (975, 1, '2026-11-04 10:00:00', '2026-11-04 10:00:00', '', 'save10', 'Ten <em>off</em>', 'publish',
   'closed', 'closed', '', 'save10', '', '', '2026-11-04 10:00:00', '2026-11-04 10:00:00',
   '', 0, 'http://default-install.test/?post_type=ext_coupon&#038;p=975', 0, 'ext_coupon', '', 0),
  (976, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'freeship', '', 'publish',
   'closed', 'closed', '', 'freeship', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00',
   '', 0, 'http://default-install.test/?post_type=ext_coupon&#038;p=976', 0, 'ext_coupon', '', 0),
  (980, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '', 'Guide', '', 'publish',
   'closed', 'closed', '', 'guide', '', '', '2026-11-06 10:00:00', '2026-11-06 10:00:00',
   '', 0, 'http://default-install.test/?post_type=ext_doc&#038;p=980', 0, 'ext_doc', '', 0),
  (981, 1, '2026-11-07 10:00:00', '2026-11-07 10:00:00', '', 'Intro', '', 'publish',
   'closed', 'closed', '', 'intro', '', '', '2026-11-07 10:00:00', '2026-11-07 10:00:00',
   '', 980, 'http://default-install.test/?post_type=ext_doc&#038;p=981', 0, 'ext_doc', '', 0);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES
  (970, 970, 0), (970, 971, 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (970, 970, '_ext_sku', 'SH-1'), (971, 970, '_ext_price', '19.99'), (972, 971, '_ext_price', '5'),
  (975, 975, '_ext_amount', '10'), (976, 975, '_ext_kind', 'percent'), (977, 976, '_ext_amount', '0');
