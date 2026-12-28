-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The state reference/rest/golden.sh records reference/rest/core-taxes.list
-- over: the test extension active, its option naming four taxonomies of
-- core's posts and pages, with terms on the first post and the first page and
-- a draft of the author's.
DELETE FROM wp_posts WHERE ID = 4 AND post_type = 'wp_navigation';
DELETE FROM wp_options WHERE option_name IN ('ext_classic', 'active_plugins');
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_classic', '{"@core":[["ext_topic",["post","page"],{"hierarchical":true,"show_in_rest":true,"rest_base":"topics","labels":{"name":"Topics","singular_name":"Topic"}}],["ext_mark",["post","page"],{"show_in_rest":true,"labels":{"name":"Marks","singular_name":"Mark"}}],["ext_kept",["post"],{"show_in_rest":true,"public":false,"show_ui":true,"capabilities":{"manage_terms":"ext_manage","edit_terms":"ext_edit","delete_terms":"ext_delete","assign_terms":"ext_assign"}}],["ext_plain",["post"],{"show_admin_column":true}]]}', 'on'), ('active_plugins', 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}', 'on'), ('ext_topic_children', 'a:1:{i:9801;a:1:{i:0;i:9802;}}', 'on');
INSERT INTO `wp_posts` VALUES (9801,702,'2026-10-28 10:00:00','2026-10-28 10:00:00','A draft.','Their draft','','draft','open','open','','','','','2026-10-28 10:00:00','2026-10-28 10:00:00','',0,'http://127.0.0.1:8081/?p=9801',0,'post','',0),(9802,1,'2026-10-28 10:00:00','0000-00-00 00:00:00','','','','draft','open','open','','','','','2026-10-28 10:00:00','2026-10-28 10:00:00','',0,'http://127.0.0.1:8081/?p=9802',0,'post','',0);
INSERT INTO `wp_terms` VALUES (9801,'Rivers','rivers',0),(9802,'Small','small',0),(9803,'Red','red',0),(9804,'Blue','blue',0),(9805,'Kept','kept',0),(9806,'Plain','plain',0);
INSERT INTO `wp_term_taxonomy` VALUES (9801,9801,'ext_topic','',0,1),(9802,9802,'ext_topic','',9801,1),(9803,9803,'ext_mark','',0,2),(9804,9804,'ext_mark','',0,0),(9805,9805,'ext_kept','',0,1),(9806,9806,'ext_plain','',0,1);
INSERT INTO `wp_term_relationships` VALUES (1,9801,0),(1,9803,0),(1,9805,0),(1,9806,0),(2,9802,0),(2,9803,0),(9801,9804,0);
-- cleanup
DELETE FROM wp_posts WHERE ID >= 9801;
DELETE FROM wp_terms WHERE term_id >= 9801;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id >= 9801;
DELETE FROM wp_term_relationships WHERE term_taxonomy_id >= 9801;
UPDATE wp_options SET option_value = 'a:0:{}' WHERE option_name = 'active_plugins';
DELETE FROM wp_options WHERE option_name IN ('ext_classic', 'ext_topic_children');
