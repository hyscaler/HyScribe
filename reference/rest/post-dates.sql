-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Posts, a page and a named time zone reference/rest/golden.sh adds for
-- reference/rest/post-dates.list over the default install and deletes after
-- with the statements below `-- cleanup`, in mysqldump's form so the tests
-- read them too: published posts and a draft whose publish and modified times
-- differ, and a published page, under Asia/Kolkata (+05:30).
DELETE FROM wp_options WHERE option_name = 'timezone_string';
INSERT INTO `wp_options` VALUES (9941,'timezone_string','Asia/Kolkata','on');
INSERT INTO `wp_posts` VALUES (9401,1,'2026-11-01 10:00:00','2026-11-01 04:30:00','First dated post.','Autumn note one','','publish','open','open','','autumn-note-one','','','2026-11-05 14:00:00','2026-11-05 08:30:00','',0,'http://127.0.0.1:8081/?p=9401',0,'post','',0),(9402,1,'2026-11-02 10:00:00','2026-11-02 04:30:00','Second dated post.','Autumn note two','','publish','open','open','','autumn-note-two','','','2026-11-02 12:00:00','2026-11-02 06:30:00','',0,'http://127.0.0.1:8081/?p=9402',0,'post','',0),(9403,1,'2026-11-03 10:00:00','2026-11-03 04:30:00','Third dated post.','Autumn note three','','publish','open','open','','autumn-note-three','','','2026-11-04 16:00:00','2026-11-04 10:30:00','',0,'http://127.0.0.1:8081/?p=9403',0,'post','',0),(9404,701,'2026-11-02 18:00:00','2026-11-02 12:30:00','Draft dated post.','Autumn draft','','draft','open','open','','','','','2026-11-03 09:00:00','2026-11-03 03:30:00','',0,'http://127.0.0.1:8081/?p=9404',0,'post','',0),(9405,1,'2026-11-02 15:00:00','2026-11-02 09:30:00','A dated page.','Dated page','','publish','closed','closed','','dated-page','','','2026-11-06 11:00:00','2026-11-06 05:30:00','',0,'http://127.0.0.1:8081/?page_id=9405',0,'page','',0);
-- cleanup
DELETE FROM wp_options WHERE option_id = 9941;
INSERT INTO wp_options (option_id, option_name, option_value, autoload) VALUES (81, 'timezone_string', '', 'on');
DELETE FROM wp_posts WHERE ID BETWEEN 9401 AND 9499;
