-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- reference/rest/own-patterns.list's state: the test plugin's patterns on,
-- a page and a template part that name them, and what is no pattern.
DELETE FROM wp_options WHERE option_name = 'active_plugins';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('active_plugins', 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}', 'on');
INSERT INTO wp_options (option_id, option_name, option_value, autoload) VALUES (9811, 'ext_hooks', 'patterns', 'auto');
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (9811, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00',
    '<!-- wp:pattern {"slug":"hyscribe-test/page"} /-->\n<!-- wp:pattern {"slug":"hyscribe-test/twice"} /-->\n<!-- wp:pattern {"slug":"hyscribe-test/gone"} /-->\n<!-- wp:pattern {"slug":"core/query-small-posts"} /-->',
    'Patterns', '', 'publish', 'closed', 'closed', '', 'patterns', '', '', '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0,
    'http://127.0.0.1:8081/?page_id=9811', 0, 'page', '', 0),
  (9812, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00',
    '<!-- wp:pattern {"slug":"hyscribe-test/page"} /-->', 'Ext part', '', 'publish', 'closed', 'closed', '', 'ext-part',
    '', '', '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=9812', 0, 'wp_template_part', '', 0);
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (9811, 'twentytwentyfive', 'twentytwentyfive', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES (9811, 9811, 'wp_theme', '', 0, 1);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (9812, 9811, 0);
-- cleanup
UPDATE wp_options SET option_value = 'a:0:{}' WHERE option_name = 'active_plugins';
DELETE FROM wp_options WHERE option_id = 9811;
DELETE FROM wp_posts WHERE ID IN (9811, 9812);
DELETE FROM wp_term_relationships WHERE object_id = 9812;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id = 9811;
DELETE FROM wp_terms WHERE term_id = 9811;
