-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Over content.sql: more tags than one page of their box lists, all but one
-- without posts.
INSERT INTO wp_terms (term_id, name, slug, term_group) WITH RECURSIVE n AS (SELECT 1 AS i UNION ALL SELECT i + 1 FROM n WHERE i < 108) SELECT 1000 + i, CONCAT('Tag ', LPAD(i, 3, '0')), CONCAT('tag-', LPAD(i, 3, '0')), 0 FROM n;
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) SELECT term_id, term_id, 'post_tag', '', 0, 0 FROM wp_terms WHERE term_id > 1000;
