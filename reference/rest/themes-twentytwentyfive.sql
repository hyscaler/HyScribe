-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The global styles posts of reference/rest/themes.list, active theme Twenty Twenty-Five: Twenty Twenty-Five is active with its post; Twenty Twenty-Four has two published posts (the newer is its link), Twenty Twenty-Three a draft (no link) and Twenty Twenty-Two none.
-- Added by reference/rest/golden.sh and deleted after with the statements below `-- cleanup`, in
-- mysqldump's form so the tests read it too. The navigation menu PHP's fallback creates on
-- php.sh's first page view, not in the fixture, is taken out first.
DELETE FROM wp_posts WHERE ID = 4 AND post_type = 'wp_navigation';
INSERT INTO `wp_terms` VALUES (911,'twentytwentyfive','twentytwentyfive',0);
INSERT INTO `wp_term_taxonomy` VALUES (911,911,'wp_theme','',0,1);
INSERT INTO `wp_terms` VALUES (912,'twentytwentyfour','twentytwentyfour',0);
INSERT INTO `wp_term_taxonomy` VALUES (912,912,'wp_theme','',0,1);
INSERT INTO `wp_terms` VALUES (913,'twentytwentythree','twentytwentythree',0);
INSERT INTO `wp_term_taxonomy` VALUES (913,913,'wp_theme','',0,1);
INSERT INTO `wp_posts` VALUES (911,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true }','Custom Styles','','publish','closed','closed','','wp-global-styles-twentytwentyfive-911','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=911',0,'wp_global_styles','',0);
INSERT INTO `wp_term_relationships` VALUES (911,911,0);
INSERT INTO `wp_posts` VALUES (912,1,'2026-11-01 10:00:00','2026-11-01 10:00:00','{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true }','Custom Styles','','publish','closed','closed','','wp-global-styles-twentytwentyfour-912','','','2026-11-01 10:00:00','2026-11-01 10:00:00','',0,'http://127.0.0.1:8081/?p=912',0,'wp_global_styles','',0);
INSERT INTO `wp_term_relationships` VALUES (912,912,0);
INSERT INTO `wp_posts` VALUES (914,1,'2026-11-03 10:00:00','2026-11-03 10:00:00','{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true }','Custom Styles','','publish','closed','closed','','wp-global-styles-twentytwentyfour-914','','','2026-11-03 10:00:00','2026-11-03 10:00:00','',0,'http://127.0.0.1:8081/?p=914',0,'wp_global_styles','',0);
INSERT INTO `wp_term_relationships` VALUES (914,912,0);
INSERT INTO `wp_posts` VALUES (913,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true }','Custom Styles','','draft','closed','closed','','wp-global-styles-twentytwentythree-913','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=913',0,'wp_global_styles','',0);
INSERT INTO `wp_term_relationships` VALUES (913,913,0);
-- cleanup
DELETE FROM wp_posts WHERE ID IN (911,912,914,913);
DELETE FROM wp_term_relationships WHERE object_id IN (911,912,914,913);
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id IN (911,912,913);
DELETE FROM wp_terms WHERE term_id IN (911,912,913);
