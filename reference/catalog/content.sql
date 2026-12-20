-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- A shop's content for reference/catalog/golden.sh, as WordPress stores it
-- with the test plugin's `catalog` types registered: three published
-- products and a draft, a product category under another, a product tag,
-- a gadget, and a Shop page whose slug is the products' archive, as
-- WooCommerce's is. Two posts a page, so the archives have a second page.
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (951, 'Clothing', 'clothing', 0), (952, 'Shirts', 'shirts', 0), (953, 'Blue', 'blue', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (951, 951, 'ext_product_cat', 'Things to wear', 0, 1), (952, 952, 'ext_product_cat', '', 951, 2),
  (953, 953, 'ext_product_tag', '', 0, 2);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (951, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '<!-- wp:paragraph -->\n<p>A blue shirt.</p>\n<!-- /wp:paragraph -->', 'Blue Shirt', '', 'publish', 'closed', 'closed', '', 'blue-shirt', '', '',
   '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_product&#038;p=951', 0, 'ext_product', '', 0),
  (952, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', '<!-- wp:paragraph -->\n<p>A red hat.</p>\n<!-- /wp:paragraph -->', 'Red Hat', 'Warm', 'publish', 'closed', 'closed', '', 'red-hat', '', '',
   '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_product&#038;p=952', 0, 'ext_product', '', 0),
  (953, 1, '2026-11-04 10:00:00', '2026-11-04 10:00:00', 'A mug.', 'Draft Mug', '', 'draft', 'closed', 'closed', '', 'draft-mug', '', '',
   '2026-11-04 10:00:00', '2026-11-04 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_product&#038;p=953', 0, 'ext_product', '', 0),
  (954, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '<!-- wp:paragraph -->\n<p>A green shirt.</p>\n<!-- /wp:paragraph -->', 'Green Shirt', '', 'publish', 'closed', 'closed', '', 'green-shirt', '', '',
   '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_product&#038;p=954', 0, 'ext_product', '', 0),
  (958, 1, '2026-11-01 09:00:00', '2026-11-01 09:00:00', 'The shop page.', 'Shop', '', 'publish', 'closed', 'closed', '', 'ext-shop', '', '',
   '2026-11-01 09:00:00', '2026-11-01 09:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=958', 0, 'page', '', 0),
  (960, 1, '2026-11-01 08:00:00', '2026-11-01 08:00:00', 'A phone.', 'Phone', '', 'publish', 'closed', 'closed', '', 'phone', '', '',
   '2026-11-01 08:00:00', '2026-11-01 08:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_gadget&#038;p=960', 0, 'ext_gadget', '', 0);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (961, 1, '2026-11-01 07:00:00', '2026-11-01 07:00:00', 'The guide.', 'Guide', '', 'publish', 'closed', 'closed', '', 'guide', '', '',
   '2026-11-01 07:00:00', '2026-11-01 07:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_doc&#038;p=961', 0, 'ext_doc', '', 0),
  (962, 1, '2026-11-01 07:01:00', '2026-11-01 07:01:00', 'The guide intro.', 'Intro', '', 'publish', 'closed', 'closed', '', 'intro', '', '',
   '2026-11-01 07:01:00', '2026-11-01 07:01:00', '', 961, 'http://127.0.0.1:8081/?post_type=ext_doc&#038;p=962', 0, 'ext_doc', '', 0),
  (963, 1, '2026-11-01 07:02:00', '2026-11-01 07:02:00', 'Another section.', 'Other', '', 'publish', 'closed', 'closed', '', 'other', '', '',
   '2026-11-01 07:02:00', '2026-11-01 07:02:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_doc&#038;p=963', 0, 'ext_doc', '', 0),
  (964, 1, '2026-11-01 07:03:00', '2026-11-01 07:03:00', 'Work in progress.', 'Wip', '', 'draft', 'closed', 'closed', '', 'wip', '', '',
   '2026-11-01 07:03:00', '2026-11-01 07:03:00', '', 961, 'http://127.0.0.1:8081/?post_type=ext_doc&#038;p=964', 0, 'ext_doc', '', 0);
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (954, 'Parent', 'parent', 0), (955, 'Red', 'red', 0), (956, 'Parent', 'parent', 0), (957, 'Red', 'red', 0),
  (958, 'Parent', 'parent', 0), (959, 'Red', 'red', 0), (960, 'post-format-aside', 'post-format-aside', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (954, 954, 'ext_cat_plain', '', 0, 0), (955, 955, 'ext_cat_plain', '', 954, 0),
  (956, 956, 'ext_cat_off', '', 0, 0), (957, 957, 'ext_cat_off', '', 956, 0),
  (958, 958, 'ext_flat_path', '', 0, 0), (959, 959, 'ext_flat_path', '', 0, 0),
  (960, 960, 'post_format', '', 0, 1);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES
  (951, 952, 0), (951, 953, 0), (952, 951, 0), (954, 952, 0), (954, 953, 0), (953, 952, 0), (1, 960, 0);
-- The hierarchy as _get_term_hierarchy() keeps it, so PHP's page views write nothing.
INSERT INTO wp_options (option_name, option_value, autoload) VALUES
  ('ext_product_cat_children', 'a:1:{i:951;a:1:{i:0;i:952;}}', 'auto'),
  ('ext_cat_plain_children', 'a:1:{i:954;a:1:{i:0;i:955;}}', 'auto'),
  ('ext_cat_off_children', 'a:1:{i:956;a:1:{i:0;i:957;}}', 'auto'),
  ('ext_catalog', '1', 'auto');
UPDATE wp_options SET option_value = '2' WHERE option_name IN ('posts_per_page', 'posts_per_rss');
