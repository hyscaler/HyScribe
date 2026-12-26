-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The state reference/rest/golden.sh records reference/rest/null-meta.list
-- over, and the tests load: meta rows whose value is NULL, of core's own
-- keys, and one whose key is NULL too.
DELETE FROM wp_posts WHERE ID = 4 AND post_type = 'wp_navigation';
INSERT INTO `wp_posts` VALUES (9731,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','The text.','Unset','','publish','open','closed','','unset','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'http://127.0.0.1:8081/?p=9731',0,'post','',0),(9732,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','The text.','Unset pattern','','publish','open','closed','','unset-pattern','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'http://127.0.0.1:8081/?p=9732',0,'wp_block','',0),(9733,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','','Unset file','','inherit','open','closed','','unset-file','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'http://127.0.0.1:8081/?p=9733',0,'attachment','image/png',0),(9734,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','The text.','Unset page','','publish','open','closed','','unset-page','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'http://127.0.0.1:8081/?p=9734',0,'page','',0);
INSERT INTO `wp_postmeta` VALUES (9731,9731,'footnotes',NULL),(9732,9731,'_thumbnail_id',NULL),(9733,9731,'_wp_page_template',NULL),(9734,9731,NULL,NULL),(9735,9732,'wp_pattern_sync_status',NULL),(9736,9732,'footnotes',NULL),(9737,9733,'_wp_attached_file',NULL),(9738,9733,'_wp_attachment_metadata',NULL),(9739,9733,'_wp_attachment_image_alt',NULL),(9740,9734,'_wp_page_template',NULL),(9741,9734,'_thumbnail_id',NULL);
INSERT INTO `wp_usermeta` VALUES (9731,1,'wp_persisted_preferences',NULL),(9732,701,'wp_persisted_preferences',NULL),(9733,702,'wp_persisted_preferences',NULL),(9734,703,'wp_persisted_preferences',NULL),(9735,704,'wp_persisted_preferences',NULL);
UPDATE wp_usermeta SET meta_value = NULL WHERE user_id IN (1, 702) AND meta_key IN ('nickname', 'first_name', 'description', 'locale');
INSERT INTO `wp_commentmeta` VALUES (9731,1,'rating',NULL);
INSERT INTO `wp_termmeta` VALUES (9731,1,'order',NULL);
-- cleanup
DELETE FROM wp_posts WHERE ID BETWEEN 9731 AND 9739;
DELETE FROM wp_postmeta WHERE meta_id BETWEEN 9731 AND 9749;
DELETE FROM wp_usermeta WHERE umeta_id BETWEEN 9731 AND 9739;
DELETE FROM wp_commentmeta WHERE meta_id = 9731;
DELETE FROM wp_termmeta WHERE meta_id = 9731;
