-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/duplicate/golden.sh products adds to content.sql: products
-- of an author and of the administrator, in the shop's categories and tags,
-- and the option that registers the shop's types.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (8008, 702, '2026-10-07 10:00:00', '2026-10-07 10:00:00', 'A blue shirt.', 'Blue shirt', 'Soft', 'publish', 'closed', 'closed',
    '', 'blue-shirt', '', '', '2026-10-07 10:00:00', '2026-10-07 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_product&#038;p=8008', 0, 'ext_product', '', 0),
  (8009, 1, '2026-10-08 10:00:00', '2026-10-08 10:00:00', 'A mug.', 'Mug', '', 'draft', 'closed', 'closed',
    '', 'mug', '', '', '2026-10-08 10:00:00', '2026-10-08 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_product&#038;p=8009', 0, 'ext_product', '', 0);
INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (8008, 'price', '12');
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (8811, 'Clothing', 'clothing', 0), (8812, 'Shirts', 'shirts', 0), (8813, 'Blue', 'blue', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (8811, 8811, 'ext_product_cat', '', 0, 0), (8812, 8812, 'ext_product_cat', '', 8811, 1), (8813, 8813, 'ext_product_tag', '', 0, 1);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (8008, 8812, 0), (8008, 8813, 0), (8009, 8812, 0);
INSERT INTO wp_options (option_name, option_value, autoload) VALUES
  ('ext_catalog', '1', 'auto'), ('ext_product_cat_children', 'a:1:{i:8811;a:1:{i:0;i:8812;}}', 'auto');
