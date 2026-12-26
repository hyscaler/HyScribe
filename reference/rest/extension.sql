-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Posts and meta reference/rest/golden.sh adds for reference/rest/extension.list over the
-- default install and deletes after with the statements below `-- cleanup`, in mysqldump's
-- form so the tests read them too: the test extension's queries read a published post, a
-- private post by a user who is none of the roles', a child page and a post in the trash,
-- and items of its own type, two of them of a status it registers, with meta under the keys it is granted; the `secret_key` option, which wp_hash()
-- with a plugin's scheme signs under and would draw at random; the stored
-- `category_children`, which a category query would otherwise write; and user meta of the
-- administrator, an author of published posts, and of users.sql's editor and subscriber
-- (twice), who have no posts.
INSERT INTO `wp_posts` VALUES (9801,1,'2026-10-01 09:00:00','2026-10-01 09:00:00','<!-- wp:paragraph -->\n<p>Alpha.</p>\n<!-- /wp:paragraph -->','Alpha','An excerpt.','publish','open','open','','alpha','','','2026-10-05 10:00:00','2026-10-05 10:00:00','',0,'http://127.0.0.1:8081/?p=9801',0,'post','',0),(9802,9,'2026-10-02 09:00:00','2026-10-02 09:00:00','<p>Hidden.</p>','Hidden','','private','open','open','','hidden','','','2026-10-02 09:00:00','2026-10-02 09:00:00','',0,'http://127.0.0.1:8081/?p=9802',0,'post','',0),(9803,1,'2026-10-03 09:00:00','2026-10-03 09:00:00','','Child','','publish','closed','closed','','child','','','2026-10-03 09:00:00','2026-10-03 09:00:00','',2,'http://127.0.0.1:8081/?page_id=9803',3,'page','',0),(9804,1,'2026-10-04 09:00:00','2026-10-04 09:00:00','','Binned','','trash','open','open','','binned__trashed','','','2026-10-04 09:00:00','2026-10-04 09:00:00','',0,'http://127.0.0.1:8081/?p=9804',0,'post','',0),(9805,1,'2026-10-05 09:00:00','2026-10-05 09:00:00','','Held','','ext_hold','open','open','','held','','','2026-10-05 09:00:00','2026-10-05 09:00:00','',0,'http://127.0.0.1:8081/?p=9805',0,'ext_item','',0),(9806,1,'2026-10-06 09:00:00','2026-10-06 09:00:00','','Closed','','ext_closed','open','open','','closed','','','2026-10-06 09:00:00','2026-10-06 09:00:00','',0,'http://127.0.0.1:8081/?p=9806',0,'ext_item','',0),(9807,1,'2026-10-07 09:00:00','2026-10-07 09:00:00','','Item','','publish','open','open','','item','','','2026-10-07 09:00:00','2026-10-07 09:00:00','',0,'http://127.0.0.1:8081/?p=9807',0,'ext_item','',0);
INSERT INTO `wp_postmeta` VALUES (9801,9801,'_ext_hash','abc123def'),(9802,9802,'_ext_hash','ABD999'),(9803,9803,'_ext_hash','xyz'),(9804,9801,'_ext_note','a_b%c'),(9805,1,'_ext_note','hello world'),(9806,9804,'_wp_trash_meta_status','publish');
INSERT INTO `wp_options` VALUES (9801,'secret_key','A key the oracle stores, in place of a random one.','auto'),(9802,'category_children','a:0:{}','auto');
INSERT INTO `wp_usermeta` VALUES (9801,1,'_ext_bio','The administrator.'),(9802,701,'_ext_bio','An editor.'),(9803,704,'_ext_bio','A subscriber.'),(9804,704,'_ext_bio','Twice.');
-- cleanup
DELETE FROM wp_options WHERE option_id BETWEEN 9801 AND 9899;
DELETE FROM wp_posts WHERE ID BETWEEN 9801 AND 9899;
DELETE FROM wp_postmeta WHERE meta_id BETWEEN 9801 AND 9899;
DELETE FROM wp_usermeta WHERE umeta_id BETWEEN 9801 AND 9899;
