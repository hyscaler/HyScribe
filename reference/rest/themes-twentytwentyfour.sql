-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The global styles posts of reference/rest/themes.list, active theme: Twenty Twenty-Four is active with its post, and Twenty Twenty-Five has one too.
-- Added by reference/rest/golden.sh and deleted after with the statements below `-- cleanup`, in
-- mysqldump's form so the tests read it too. The navigation menu PHP's fallback creates on
-- php.sh's first page view, not in the fixture, is taken out first.
DELETE FROM wp_posts WHERE ID = 4 AND post_type = 'wp_navigation';
INSERT INTO `wp_terms` VALUES (921,'twentytwentyfour','twentytwentyfour',0);
INSERT INTO `wp_term_taxonomy` VALUES (921,921,'wp_theme','',0,1);
INSERT INTO `wp_terms` VALUES (922,'twentytwentyfive','twentytwentyfive',0);
INSERT INTO `wp_term_taxonomy` VALUES (922,922,'wp_theme','',0,1);
INSERT INTO `wp_posts` VALUES (921,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true }','Custom Styles','','publish','closed','closed','','wp-global-styles-twentytwentyfour-921','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=921',0,'wp_global_styles','',0);
INSERT INTO `wp_term_relationships` VALUES (921,921,0);
INSERT INTO `wp_posts` VALUES (922,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true }','Custom Styles','','publish','closed','closed','','wp-global-styles-twentytwentyfive-922','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=922',0,'wp_global_styles','',0);
INSERT INTO `wp_term_relationships` VALUES (922,922,0);
-- cleanup
DELETE FROM wp_posts WHERE ID IN (921,922);
DELETE FROM wp_term_relationships WHERE object_id IN (921,922);
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id IN (921,922);
DELETE FROM wp_terms WHERE term_id IN (921,922);
