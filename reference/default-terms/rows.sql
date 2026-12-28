-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What a request of reference/default-terms/cases.list leaves, a line each,
-- read alike by golden.sh and by the test.
SELECT CONCAT_WS('|', 'term', t.term_id, t.name, t.slug, t.term_group, x.term_taxonomy_id, x.taxonomy, x.description, x.parent, x.count) FROM wp_term_taxonomy x JOIN wp_terms t ON t.term_id = x.term_id WHERE x.taxonomy LIKE 'ext\_%' ORDER BY x.term_taxonomy_id;
SELECT CONCAT_WS('|', 'option', option_name, option_value, autoload) FROM wp_options WHERE option_name LIKE 'default\_term\_%' OR option_name LIKE 'ext\_%\_children' ORDER BY option_name;
SELECT CONCAT_WS('|', 'posts', object_id, term_taxonomy_id) FROM wp_term_relationships WHERE object_id < 9000 ORDER BY object_id, term_taxonomy_id;
