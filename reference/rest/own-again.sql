-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The state reference/rest/golden.sh records reference/rest/own-again.list
-- over, and the tests load: the test extension in its `again` state of
-- `ext_screens`, a ticket, another below it, a lease and a closed item, with
-- terms of the taxonomies registered for them.
DELETE FROM wp_posts WHERE ID = 4 AND post_type = 'wp_navigation';
DELETE FROM wp_options WHERE option_name IN ('ext_screens', 'active_plugins');
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_screens', 'again', 'on'), ('active_plugins', 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}', 'on');
INSERT INTO `wp_posts` VALUES (9801,1,'2026-10-28 10:00:00','2026-10-28 10:00:00','Text.','Ticket','','publish','open','closed','','a-ticket','','','2026-10-28 10:00:00','2026-10-28 10:00:00','',0,'http://127.0.0.1:8081/?p=9801',0,'ext_ticket','',0),(9802,1,'2026-10-28 10:00:00','2026-10-28 10:00:00','Text.','Below','','publish','open','closed','','below','','','2026-10-28 10:00:00','2026-10-28 10:00:00','',9801,'http://127.0.0.1:8081/?p=9802',0,'ext_ticket','',0),(9803,1,'2026-10-28 10:00:00','2026-10-28 10:00:00','Text.','Lease','','publish','open','closed','','a-lease','','','2026-10-28 10:00:00','2026-10-28 10:00:00','',0,'http://127.0.0.1:8081/?p=9803',0,'ext_lease','',0),(9804,1,'2026-10-28 10:00:00','2026-10-28 10:00:00','Text.','Shut','','publish','open','closed','','shut','','','2026-10-28 10:00:00','2026-10-28 10:00:00','',0,'http://127.0.0.1:8081/?p=9804',0,'ext_closed','',0);
INSERT INTO `wp_terms` VALUES (9801,'Bug','bug',0),(9811,'North','north',0),(9821,'Hidden','hidden',0);
INSERT INTO `wp_term_taxonomy` VALUES (9801,9801,'ext_ticket_kind','',0,1),(9811,9811,'ext_label','',0,1),(9821,9821,'ext_hidden','',0,1);
INSERT INTO `wp_term_relationships` VALUES (9801,9801,0),(9801,9811,0),(9801,9821,0),(9801,1,0),(9804,1,0);
-- cleanup
DELETE FROM wp_posts WHERE ID >= 9801;
DELETE FROM wp_terms WHERE term_id >= 9801;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id >= 9801;
DELETE FROM wp_term_relationships WHERE object_id >= 9801;
UPDATE wp_options SET option_value = 'a:0:{}' WHERE option_name = 'active_plugins';
DELETE FROM wp_options WHERE option_name = 'ext_screens';
