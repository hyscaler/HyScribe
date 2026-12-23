-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Content reference/admin-terms/golden.sh adds and deletes after, as
-- WordPress would store it: terms of the taxonomies the plugin the test
-- extension stands in for registers while `ext_catalog` and
-- `ext_term_screens` are set, a category tree among them.
-- delete: DELETE FROM wp_terms WHERE term_id BETWEEN 990 AND 999;
-- delete: DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 990 AND 999;
-- delete: DELETE FROM wp_termmeta WHERE term_id BETWEEN 990 AND 999;
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (990, 'Shirts', 'shirts', 0), (991, 'Summer shirts', 'summer-shirts', 0),
  (992, 'Hats', 'hats', 0), (993, 'Sale', 'sale', 0), (994, 'Acme', 'acme', 0),
  (995, 'Zenith', 'zenith', 0), (996, 'Notes', 'notes', 0), (997, 'Secret', 'secret', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (990, 990, 'ext_product_cat', 'A <b>bold</b> description', 0, 3),
  (991, 991, 'ext_product_cat', '', 990, 1),
  (992, 992, 'ext_product_cat', '', 0, 0),
  (993, 993, 'ext_product_tag', 'Reduced', 0, 2),
  (994, 994, 'ext_brand', '', 0, 1),
  (995, 995, 'ext_brand', 'Quiet', 0, 0),
  (996, 996, 'ext_label', '', 0, 0),
  (997, 997, 'ext_private', '', 0, 0);
