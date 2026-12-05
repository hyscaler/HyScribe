-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The global styles posts of reference/rest/themes.list, active theme: the fixture child is active with its post, and Twenty Twenty-Five has one too.
-- Added by reference/rest/golden.sh and deleted after with the statements below `-- cleanup`, in
-- mysqldump's form so the tests read it too. The navigation menu PHP's fallback creates on
-- php.sh's first page view, not in the fixture, is taken out first.
DELETE FROM wp_posts WHERE ID = 4 AND post_type = 'wp_navigation';
INSERT INTO `wp_terms` VALUES (931,'hyscribe-fixture-child','hyscribe-fixture-child',0);
INSERT INTO `wp_term_taxonomy` VALUES (931,931,'wp_theme','',0,1);
INSERT INTO `wp_terms` VALUES (932,'twentytwentyfive','twentytwentyfive',0);
INSERT INTO `wp_term_taxonomy` VALUES (932,932,'wp_theme','',0,1);
INSERT INTO `wp_posts` VALUES (931,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true }','Custom Styles','','publish','closed','closed','','wp-global-styles-hyscribe-fixture-child-931','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=931',0,'wp_global_styles','',0);
INSERT INTO `wp_term_relationships` VALUES (931,931,0);
INSERT INTO `wp_posts` VALUES (932,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true }','Custom Styles','','publish','closed','closed','','wp-global-styles-twentytwentyfive-932','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=932',0,'wp_global_styles','',0);
INSERT INTO `wp_term_relationships` VALUES (932,932,0);
-- cleanup
DELETE FROM wp_posts WHERE ID IN (931,932);
DELETE FROM wp_term_relationships WHERE object_id IN (931,932);
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id IN (931,932);
DELETE FROM wp_terms WHERE term_id IN (931,932);
