-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/own-caps/golden.sh asks PHP of, over the users of
-- reference/rest/users.sql: a keeper with the capabilities of the test
-- extension's tickets and no role, a clerk with two of them who wrote two
-- tickets, the administrator holding them all and the editor none, tickets
-- and posts no visitor sees, a private one of the clerk's, a page whose query
-- block lists the tickets, and a comment on each but those two.
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (705, 'keeper', '$wp$2y$12$H0NCQv.BOqgC8HC3RvJ7u.sQwrqr14ruxSEt.fWE6FVneSAfNtBYy', 'keeper', 'keeper@example.test', '', '2026-11-01 00:00:00', '', 0, 'keeper'),
  (706, 'clerk', '$wp$2y$12$H0NCQv.BOqgC8HC3RvJ7u.sQwrqr14ruxSEt.fWE6FVneSAfNtBYy', 'clerk', 'clerk@example.test', '', '2026-11-01 00:00:00', '', 0, 'clerk');
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES
  (711, 705, 'wp_capabilities', 'a:10:{s:12:"edit_tickets";b:1;s:19:"edit_others_tickets";b:1;s:14:"delete_tickets";b:1;s:15:"publish_tickets";b:1;s:20:"read_private_tickets";b:1;s:22:"delete_private_tickets";b:1;s:24:"delete_published_tickets";b:1;s:21:"delete_others_tickets";b:1;s:20:"edit_private_tickets";b:1;s:22:"edit_published_tickets";b:1;}'),
  (712, 706, 'wp_capabilities', 'a:2:{s:12:"edit_tickets";b:1;s:14:"delete_tickets";b:1;}');
UPDATE wp_usermeta SET meta_value = 'a:11:{s:13:"administrator";b:1;s:12:"edit_tickets";b:1;s:19:"edit_others_tickets";b:1;s:14:"delete_tickets";b:1;s:15:"publish_tickets";b:1;s:20:"read_private_tickets";b:1;s:22:"delete_private_tickets";b:1;s:24:"delete_published_tickets";b:1;s:21:"delete_others_tickets";b:1;s:20:"edit_private_tickets";b:1;s:22:"edit_published_tickets";b:1;}'
  WHERE user_id = 1 AND meta_key = 'wp_capabilities';
INSERT INTO wp_posts VALUES
  (9801, 1, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9801.', 'Kept 9801', '', 'publish', 'open', 'open', '', 'kept-9801', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_ticket&#038;p=9801', 0, 'ext_ticket', '', 0),
  (9802, 1, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9802.', 'Kept 9802', '', 'draft', 'open', 'open', '', 'kept-9802', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_ticket&#038;p=9802', 0, 'ext_ticket', '', 0),
  (9803, 1, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9803.', 'Kept 9803', '', 'private', 'open', 'open', '', 'kept-9803', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_ticket&#038;p=9803', 0, 'ext_ticket', '', 0),
  (9804, 1, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9804.', 'Kept 9804', '', 'trash', 'open', 'open', '', 'kept-9804__trashed', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_ticket&#038;p=9804', 0, 'ext_ticket', '', 0),
  (9805, 706, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9805.', 'Kept 9805', '', 'draft', 'open', 'open', '', 'kept-9805', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_ticket&#038;p=9805', 0, 'ext_ticket', '', 0),
  (9806, 706, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9806.', 'Kept 9806', '', 'trash', 'open', 'open', '', 'kept-9806__trashed', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_ticket&#038;p=9806', 0, 'ext_ticket', '', 0),
  (9807, 1, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9807.', 'Kept 9807', '', 'draft', 'open', 'open', '', 'kept-9807', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=post&#038;p=9807', 0, 'post', '', 0),
  (9808, 1, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9808.', 'Kept 9808', '', 'private', 'open', 'open', '', 'kept-9808', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=post&#038;p=9808', 0, 'post', '', 0),
  (9809, 706, '2026-10-28 10:00:00', '2026-10-28 10:00:00', 'Text 9809.', 'Kept 9809', '', 'private', 'open', 'open', '', 'kept-9809', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_ticket&#038;p=9809', 0, 'ext_ticket', '', 0),
  (9810, 1, '2026-10-28 10:00:00', '2026-10-28 10:00:00', '<!-- wp:query {"query":{"perPage":10,"postType":"ext_ticket","inherit":false}} --><div class="wp-block-query"><!-- wp:post-template --><!-- wp:post-title /--><!-- /wp:post-template --></div><!-- /wp:query -->', 'Tickets', '', 'publish', 'closed', 'closed', '', 'tickets', '', '', '2026-10-28 10:00:00', '2026-10-28 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=9810', 0, 'page', '', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (9801, 9804, '_wp_trash_meta_status', 'publish'), (9802, 9806, '_wp_trash_meta_status', 'publish');
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_date,
  comment_date_gmt, comment_content, comment_approved, comment_type) VALUES
  (9801, 9801, 'Ann', 'ann@example.test', '2026-10-28 11:00:00', '2026-10-28 11:00:00', 'On 9801.', '1', 'comment'),
  (9802, 9802, 'Ann', 'ann@example.test', '2026-10-28 11:00:00', '2026-10-28 11:00:00', 'On 9802.', '1', 'comment'),
  (9803, 9803, 'Ann', 'ann@example.test', '2026-10-28 11:00:00', '2026-10-28 11:00:00', 'On 9803.', '1', 'comment'),
  (9804, 9804, 'Ann', 'ann@example.test', '2026-10-28 11:00:00', '2026-10-28 11:00:00', 'On 9804.', '1', 'comment'),
  (9805, 9805, 'Ann', 'ann@example.test', '2026-10-28 11:00:00', '2026-10-28 11:00:00', 'On 9805.', '1', 'comment'),
  (9806, 9806, 'Ann', 'ann@example.test', '2026-10-28 11:00:00', '2026-10-28 11:00:00', 'On 9806.', '1', 'comment'),
  (9807, 9807, 'Ann', 'ann@example.test', '2026-10-28 11:00:00', '2026-10-28 11:00:00', 'On 9807.', '1', 'comment'),
  (9808, 9808, 'Ann', 'ann@example.test', '2026-10-28 11:00:00', '2026-10-28 11:00:00', 'On 9808.', '1', 'comment');
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_screens', '1', 'off');
