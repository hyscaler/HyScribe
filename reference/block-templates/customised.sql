-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The test plugin's `archive-ext_product` template as the site editor saves
-- it for the active theme: a `wp_template` post of its slug, its title and
-- description, with the `wp_theme` term and the `origin` meta `plugin`.
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (981, 'twentytwentyfive', 'twentytwentyfive', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (981, 981, 'wp_theme', '', 0, 1);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (983, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '<!-- wp:template-part {"slug":"header","theme":"twentytwentyfive"} /-->\n\n<!-- wp:paragraph -->\n<p>Saved catalog.</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:template-part {"slug":"footer","theme":"twentytwentyfive"} /-->', 'Product Catalog', 'Displays the products.', 'publish', 'closed', 'closed', '', 'archive-ext_product', '', '',
   '2026-11-06 10:00:00', '2026-11-06 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=983', 0, 'wp_template', '', 0);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (983, 981, 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES (982, 983, 'origin', 'plugin');
