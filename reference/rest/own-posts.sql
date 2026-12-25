-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Posts of the types reference/rest/own-posts.php registers, with a term of
-- their taxonomy and a meta value, reference/rest/golden.sh adds for
-- reference/rest/own-posts.list over the default install and deletes after
-- with the statements below `-- cleanup`, in mysqldump's form so the tests
-- read them too: a published ticket by an author, a draft, a private and a
-- trashed one, a note, and a post of a type not in REST.
INSERT INTO `wp_posts` VALUES (9801,702,'2026-10-28 10:00:00','2026-10-28 10:00:00','The ticket.','Ticket one','An excerpt.','publish','open','open','','ticket-one','','','2026-10-28 10:00:00','2026-10-28 10:00:00','',0,'http://127.0.0.1:8081/?post_type=ext_ticket&p=9801',0,'ext_ticket','',0),(9802,1,'2026-10-28 11:00:00','2026-10-28 11:00:00','A draft.','Ticket draft','','draft','open','open','','','','','2026-10-28 11:00:00','2026-10-28 11:00:00','',0,'http://127.0.0.1:8081/?post_type=ext_ticket&p=9802',0,'ext_ticket','',0),(9803,1,'2026-10-28 12:00:00','2026-10-28 12:00:00','Private.','Ticket private','','private','open','open','','ticket-private','','','2026-10-28 12:00:00','2026-10-28 12:00:00','',0,'http://127.0.0.1:8081/?post_type=ext_ticket&p=9803',0,'ext_ticket','',0),(9804,1,'2026-10-28 13:00:00','2026-10-28 13:00:00','Gone.','Ticket trashed','','trash','open','open','','ticket-trashed__trashed','','','2026-10-28 13:00:00','2026-10-28 13:00:00','',0,'http://127.0.0.1:8081/?post_type=ext_ticket&p=9804',0,'ext_ticket','',0),(9805,1,'2026-10-28 14:00:00','2026-10-28 14:00:00','A note.','A note','','publish','open','open','','a-note','','','2026-10-28 14:00:00','2026-10-28 14:00:00','',0,'http://127.0.0.1:8081/?post_type=ext_note&p=9805',0,'ext_note','',0),(9806,1,'2026-10-28 15:00:00','2026-10-28 15:00:00','Hidden.','Hidden one','','publish','open','open','','hidden-one','','','2026-10-28 15:00:00','2026-10-28 15:00:00','',0,'http://127.0.0.1:8081/?post_type=ext_hidden&p=9806',0,'ext_hidden','',0),(9808,1,'2026-10-28 15:00:00','2026-10-28 15:00:00','Hidden.','Hidden one','','publish','open','open','','fields-one','','','2026-10-28 15:00:00','2026-10-28 15:00:00','',0,'http://127.0.0.1:8081/?post_type=ext_fields&p=9806',0,'ext_fields','',0),(9807,702,'2026-10-28 16:00:00','2026-10-28 16:00:00','Second.','Ticket two','','publish','open','open','','ticket-two','','','2026-10-28 16:00:00','2026-10-28 16:00:00','',0,'http://127.0.0.1:8081/?post_type=ext_ticket&p=9807',0,'ext_ticket','',0);
INSERT INTO `wp_terms` VALUES (9801,'Bug','bug',0);
INSERT INTO `wp_term_taxonomy` VALUES (9801,9801,'ext_ticket_kind','',0,1);
INSERT INTO `wp_term_relationships` VALUES (9801,9801,0);
INSERT INTO `wp_postmeta` VALUES (9801,9801,'ext_other','high'),(9802,9801,'_private','x');
-- cleanup
DELETE FROM wp_posts WHERE ID BETWEEN 9801 AND 9899;
DELETE FROM wp_terms WHERE term_id BETWEEN 9801 AND 9899;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 9801 AND 9899;
DELETE FROM wp_term_relationships WHERE object_id BETWEEN 9801 AND 9899;
DELETE FROM wp_postmeta WHERE meta_id BETWEEN 9801 AND 9899;
