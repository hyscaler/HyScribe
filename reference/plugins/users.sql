-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Two users reference/plugins/users-golden.sh adds before it saves their
-- profiles, one whose login the plugin the test extension stands in for
-- makes illegal (while ext_hooks is illegal), as WordPress would store them.
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (611, 'blocked', '', 'blocked', 'blocked@example.test', '', '2026-11-01 00:00:00', '', 0, 'blocked'),
  (612, 'edited', '', 'edited', 'edited@example.test', '', '2026-11-01 00:00:00', '', 0, 'edited');
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES
  (931, 611, 'nickname', 'blocked'), (932, 611, 'wp_capabilities', 'a:1:{s:10:"subscriber";b:1;}'), (933, 611, 'wp_user_level', '0'),
  (934, 612, 'nickname', 'edited'), (935, 612, 'wp_capabilities', 'a:1:{s:10:"subscriber";b:1;}'), (936, 612, 'wp_user_level', '0');
