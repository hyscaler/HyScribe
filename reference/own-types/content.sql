-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Rows reference/own-types/golden.sh adds and deletes after, as WordPress
-- would store them: another user (an author), tickets of the administrator
-- (published, in the Trash, private) and of the author (published, a
-- draft), a lease, a post of the type without a screen and one of a type no
-- extension registers.
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (801, 'other', '', 'other', 'other@example.test', '', '2026-11-01 00:00:00', '', 0, 'other');
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES
  (801, 801, 'nickname', 'other'), (802, 801, 'wp_capabilities', 'a:1:{s:6:"author";b:1;}'),
  (803, 801, 'wp_user_level', '2');
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt,
  post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified,
  post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type,
  comment_count) VALUES
  (951, 1, '2026-11-02 00:00:00', '2026-11-02 00:00:00', 'First ticket.', 'First ticket', '', 'publish',
   'open', 'closed', '', 'first-ticket', '', '', '2026-11-02 00:00:00', '2026-11-02 00:00:00', '', 0,
   'http://default-install.test/?post_type=ext_ticket&p=951', 0, 'ext_ticket', '', 0),
  (952, 801, '2026-11-02 00:00:00', '2026-11-02 00:00:00', 'Other ticket.', 'Other ticket', '', 'publish',
   'open', 'closed', '', 'other-ticket', '', '', '2026-11-02 00:00:00', '2026-11-02 00:00:00', '', 0,
   'http://default-install.test/?post_type=ext_ticket&p=952', 0, 'ext_ticket', '', 0),
  (953, 1, '2026-11-03 00:00:00', '2026-11-03 00:00:00', 'Trashed ticket.', 'Trashed ticket', '', 'trash',
   'open', 'closed', '', 'trashed-ticket__trashed', '', '', '2026-11-03 00:00:00', '2026-11-03 00:00:00', '',
   0, 'http://default-install.test/?post_type=ext_ticket&p=953', 0, 'ext_ticket', '', 0),
  (954, 1, '2026-11-04 00:00:00', '2026-11-04 00:00:00', '', 'A lease', '', 'publish',
   'closed', 'closed', '', 'a-lease', '', '', '2026-11-04 00:00:00', '2026-11-04 00:00:00', '', 0,
   'http://default-install.test/?post_type=ext_lease&p=954', 0, 'ext_lease', '', 0),
  (955, 1, '2026-11-05 00:00:00', '2026-11-05 00:00:00', 'Closed.', 'Closed', '', 'publish',
   'closed', 'closed', '', 'closed', '', '', '2026-11-05 00:00:00', '2026-11-05 00:00:00', '', 0,
   'http://default-install.test/?post_type=ext_closed&p=955', 0, 'ext_closed', '', 0),
  (956, 1, '2026-11-06 00:00:00', '2026-11-06 00:00:00', 'Gone.', 'Gone', '', 'publish',
   'closed', 'closed', '', 'gone', '', '', '2026-11-06 00:00:00', '2026-11-06 00:00:00', '', 0,
   'http://default-install.test/?post_type=ext_gone&p=956', 0, 'ext_gone', '', 0),
  (957, 801, '2026-11-07 00:00:00', '2026-11-07 00:00:00', 'A draft.', 'Draft ticket', '', 'draft',
   'open', 'closed', '', 'draft-ticket', '', '', '2026-11-07 00:00:00', '2026-11-07 00:00:00', '', 0,
   'http://default-install.test/?post_type=ext_ticket&p=957', 0, 'ext_ticket', '', 0),
  (958, 1, '2026-11-08 00:00:00', '2026-11-08 00:00:00', 'Private.', 'Private ticket', '', 'private',
   'open', 'closed', '', 'private-ticket', '', '', '2026-11-08 00:00:00', '2026-11-08 00:00:00', '', 0,
   'http://default-install.test/?post_type=ext_ticket&p=958', 0, 'ext_ticket', '', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (951, 953, '_wp_trash_meta_status', 'publish'), (952, 953, '_wp_trash_meta_time', '1793750400');
-- cleanup
DELETE FROM wp_users WHERE ID = 801;
DELETE FROM wp_usermeta WHERE user_id = 801;
DELETE FROM wp_posts WHERE ID BETWEEN 951 AND 958;
DELETE FROM wp_postmeta WHERE post_id BETWEEN 951 AND 958;
