-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/privacy/golden.sh carries personal data requests out over,
-- after reference/rest/users.sql: three persons (a user with a profile, a
-- location, sessions, comments and files; a guest; a user with more comments
-- and files than a page takes), another person's data beside theirs, a user
-- who may manage options but not delete users, and the requests.
SET @old = '2026-10-28 08:00:00';
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (705, 'subject', 'x', 'subject', 'Subject@example.test', 'https://subject.example/?a=1&b=2', '2026-10-01 10:00:00', '', 0, 'Sub "J" Ect <b>'),
  (706, 'bulk', 'x', 'bulk', 'bulk@example.test', '', '2026-10-01 10:00:00', '', 0, 'bulk'),
  (707, 'keeper', '$wp$2y$12$H0NCQv.BOqgC8HC3RvJ7u.sQwrqr14ruxSEt.fWE6FVneSAfNtBYy', 'keeper', 'keeper@example.test', '', '2026-10-01 10:00:00', '', 0, 'keeper');
INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES
  (705, 'nickname', 'subby'), (705, 'first_name', 'Sub'), (705, 'last_name', '0'),
  (705, 'description', 'Line one\n<em>two</em> <script>alert(1)</script> C:\\dir & "q"'),
  (705, 'wp_capabilities', 'a:1:{s:10:"subscriber";b:1;}'), (705, 'wp_user_level', '0'),
  (705, 'community-events-location', 'a:4:{s:11:"description";s:6:"Berlin";s:7:"country";s:2:"DE";s:8:"latitude";s:7:"52.5200";s:9:"longitude";s:7:"13.4100";}'),
  (705, 'session_tokens', 'a:2:{s:64:"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";a:4:{s:10:"expiration";i:4102444800;s:2:"ip";s:9:"192.0.2.7";s:2:"ua";s:11:"Agent <1.0>";s:5:"login";i:1793000000;}s:64:"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";a:2:{s:10:"expiration";i:4102444801;s:5:"login";i:0;}}'),
  (706, 'nickname', 'bulk'), (706, 'first_name', ''), (706, 'last_name', ''), (706, 'description', ''),
  (706, 'wp_capabilities', 'a:1:{s:10:"subscriber";b:1;}'), (706, 'wp_user_level', '0'),
  (706, 'community-events-location', 'a:1:{s:2:"ip";s:9:"192.0.2.0";}'),
  (707, 'wp_capabilities', 'a:2:{s:6:"editor";b:1;s:14:"manage_options";b:1;}'), (707, 'wp_user_level', '7');
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (7801, 1, 'Sub & "J"', 'subject@example.test', 'https://subject.example/', '203.0.113.77', @old, @old, 'Hi <b>there</b> <script>alert(2)</script> C:\\x', 0, '1', 'Mozilla/5.0', 'comment', 0, 705),
  (7802, 1, 'Sub', 'SUBJECT@example.test', '', '2001:db8:1:2:3:4:5:6', @old, @old, 'https://example.test/a?b=1&c=2', 0, '0', '', '', 7801, 0),
  (7803, 1, 'Sub', 'subject@example.test', '', '', @old, @old, 'Spam', 0, 'spam', '', 'comment', 0, 0),
  (7804, 1, 'Sub', 'subject@example.test', '', '203.0.113.77', @old, @old, 'A note', 0, '1', '', 'note', 0, 705),
  (7805, 1, 'Else', 'else@example.test', '', '203.0.113.78', @old, @old, 'Another person', 0, '1', 'Else/1.0', 'comment', 0, 705),
  (7806, 1, 'Guest', 'guest@example.test', '', '::ffff:203.0.113.9', @old, @old, 'A guest', 0, '1', 'Guest/1.0', 'comment', 0, 0),
  (7807, 1, 'Sub', 'subject@example.test', 'https://ping.example/', '203.0.113.79', @old, @old, 'Pinged', 0, '1', '', 'pingback', 0, 0);
INSERT INTO wp_comments (comment_post_ID, comment_author, comment_author_email, comment_author_url, comment_author_IP,
  comment_date, comment_date_gmt, comment_content, comment_approved, comment_agent, comment_type)
  SELECT 1, 'Bulk', 'bulk@example.test', '', '198.51.100.23', @old, @old, 'More', '1', 'Bulk/1.0', 'comment'
  FROM (SELECT 0 d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4) a
  CROSS JOIN (SELECT 0 d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4) b
  CROSS JOIN (SELECT 0 d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3) c
  CROSS JOIN (SELECT 0 d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4 UNION ALL SELECT 5) e
  LIMIT 503;
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_modified, post_modified_gmt, post_content, post_title,
  post_excerpt, post_status, post_password, post_name, to_ping, pinged, post_content_filtered, post_type, post_mime_type, guid,
  comment_status, ping_status) VALUES
  (7720, 705, @old, @old, @old, @old, '', 'one', '', 'inherit', '', 'one', '', '', '', 'attachment', 'image/png', 'http://127.0.0.1:8081/one', 'open', 'closed'),
  (7721, 705, @old, @old, @old, @old, '', 'two', '', 'private', '', 'two', '', '', '', 'attachment', 'image/png', 'http://127.0.0.1:8081/two', 'open', 'closed'),
  (7722, 705, @old, @old, @old, @old, '', 'gone', '', 'trash', '', 'gone', '', '', '', 'attachment', 'image/png', 'http://127.0.0.1:8081/gone', 'open', 'closed'),
  (7723, 1, @old, @old, @old, @old, '', 'admins', '', 'inherit', '', 'admins', '', '', '', 'attachment', 'image/png', 'http://127.0.0.1:8081/admins', 'open', 'closed'),
  (7701, 705, @old, @old, @old, @old, '[]', 'subject@example.test', '', 'request-confirmed', 'key', 'export_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7702, 0, @old, @old, @old, @old, '[]', 'guest@example.test', '', 'request-confirmed', 'key', 'export_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7703, 0, @old, @old, @old, @old, '[]', 'guest@example.test', '', 'request-confirmed', 'key', 'export_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7704, 706, @old, @old, @old, @old, '[]', 'bulk@example.test', '', 'request-pending', 'key', 'export_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7705, 0, @old, @old, @old, @old, '[]', 'nobody@example.test', '', 'request-completed', '', 'export_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7706, 0, @old, @old, @old, @old, '[]', 'not an address', '', 'request-confirmed', '', 'export_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7711, 705, @old, @old, @old, @old, '[]', 'subject@example.test', '', 'request-confirmed', 'key', 'remove_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7712, 706, @old, @old, @old, @old, '[]', 'bulk@example.test', '', 'request-pending', 'key', 'remove_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7713, 0, @old, @old, @old, @old, '[]', 'guest@example.test', '', 'request-confirmed', 'key', 'remove_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7714, 0, @old, @old, @old, @old, '[]', 'nobody@example.test', '', 'request-confirmed', 'key', 'remove_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7715, 0, @old, @old, @old, @old, '[]', 'not an address', '', 'request-confirmed', '', 'remove_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed'),
  (7717, 0, @old, @old, @old, @old, '[]', 'subject@example.test', '', 'publish', '', 'export_personal_data', '', '', '', 'post', '', '', 'closed', 'closed');
INSERT INTO wp_posts (post_author, post_date, post_date_gmt, post_modified, post_modified_gmt, post_content, post_title,
  post_excerpt, post_status, post_name, to_ping, pinged, post_content_filtered, post_type, post_mime_type, guid)
  SELECT 706, @old, @old, @old, @old, '', 'file', '', 'inherit', 'file', '', '', '', 'attachment', 'image/png', 'http://127.0.0.1:8081/file'
  FROM (SELECT 0 d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4 UNION ALL SELECT 5 UNION ALL SELECT 6) a
  CROSS JOIN (SELECT 0 d UNION ALL SELECT 1 UNION ALL SELECT 2 UNION ALL SELECT 3 UNION ALL SELECT 4 UNION ALL SELECT 5 UNION ALL SELECT 6 UNION ALL SELECT 7) b
  LIMIT 51;
INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES
  (7720, '_wp_attached_file', '2026/10/one two.png'),
  (7705, '_export_file_path', '/var/www/html/wp-content/uploads/wp-personal-data-exports/wp-personal-data-file-nobody-at-example-test-abcdefghijklmnopqrstuvwxyzABCDEF.zip'),
  (7705, '_export_file_url', 'http://127.0.0.1:8081/old.zip'),
  (7714, '_wp_user_notified', '1');
UPDATE wp_options SET option_value = 'A &amp; B "site"' WHERE option_name = 'blogname';
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (708, 'unset', 'x', 'unset', 'unset@example.test', '', '2026-10-01 10:00:00', '', 0, 'unset');
INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES
  (708, 'nickname', NULL), (708, 'first_name', NULL), (708, 'last_name', 'Last'), (708, 'description', NULL),
  (708, 'community-events-location', NULL), (708, 'session_tokens', NULL), (708, 'wp_capabilities', NULL);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_modified, post_modified_gmt, post_content, post_title,
  post_excerpt, post_status, post_password, post_name, to_ping, pinged, post_content_filtered, post_type, post_mime_type, guid,
  comment_status, ping_status) VALUES
  (7718, 0, @old, @old, @old, @old, '[]', 'unset@example.test', '', 'request-confirmed', 'key', 'export_personal_data', '', '', '', 'user_request', '', '', 'closed', 'closed');
