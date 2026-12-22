-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/init-golden.sh adds to the default install and
-- deletes after: the plugin's own table, as its activation makes it, and a
-- term "Shoes" in each of the taxonomies its `init` may register while the
-- option `ext_init` is `taxonomies`.
CREATE TABLE IF NOT EXISTS wp_ext_log (
  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',
  level varchar(20) NOT NULL DEFAULT 'info',
  message longtext NOT NULL,
  PRIMARY KEY  (id),
  KEY level (level)
) DEFAULT CHARSET=utf8mb4;
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (8001, 'Shoes', 'shoes', 0), (8002, 'Shoes', 'shoes-tag', 0), (8003, 'Shoes', 'shoes-plain', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (8001, 8001, 'ext_product_cat', '', 0, 0), (8002, 8002, 'ext_product_tag', '', 0, 0), (8003, 8003, 'ext_cat_plain', '', 0, 0);
