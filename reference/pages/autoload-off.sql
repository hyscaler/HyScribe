-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Rows for reference/pages/autoload-off.list: a front page, a posts page, a
-- privacy policy page, a sticky post and a post, and options of several
-- areas stored with autoload off, no or auto-off, as an import tool, a plugin
-- or hand-written SQL leaves them. get_option() reads such a row by name.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (801, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', 'Front body', 'Front page', '', 'publish', 'closed', 'closed', '', 'front', '', '',
   '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=801', 0, 'page', '', 0),
  (802, 1, '2026-11-10 11:00:00', '2026-11-10 11:00:00', 'Journal body', 'Journal', '', 'publish', 'closed', 'closed', '', 'journal', '', '',
   '2026-11-10 11:00:00', '2026-11-10 11:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=802', 0, 'page', '', 0),
  (803, 1, '2026-11-10 12:00:00', '2026-11-10 12:00:00', 'Privacy body', 'Privacy', '', 'publish', 'closed', 'closed', '', 'privacy', '', '',
   '2026-11-10 12:00:00', '2026-11-10 12:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=803', 0, 'page', '', 0),
  (804, 1, '2026-10-01 10:00:00', '2026-10-01 10:00:00', 'Pinned body', 'Pinned', '', 'publish', 'open', 'open', '', 'pinned', '', '',
   '2026-10-01 10:00:00', '2026-10-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=804', 0, 'post', '', 0),
  (805, 1, '2026-11-08 10:00:00', '2026-11-08 04:30:00', 'Plain body', 'Plain post', '', 'publish', 'open', 'open', '', 'plain-post', '', '',
   '2026-11-08 10:00:00', '2026-11-08 04:30:00', '', 0, 'http://127.0.0.1:8081/?p=805', 0, 'post', '', 0);

INSERT INTO wp_options (option_name, option_value, autoload) VALUES
  ('show_on_front', 'page', 'off'),
  ('page_on_front', '801', 'no'),
  ('page_for_posts', '802', 'auto-off'),
  ('permalink_structure', '/%postname%/', 'off'),
  ('blog_public', '0', 'no'),
  ('posts_per_page', '2', 'off'),
  ('default_comment_status', 'closed', 'auto-off'),
  ('users_can_register', '1', 'off'),
  ('wp_page_for_privacy_policy', '803', 'no'),
  ('sticky_posts', 'a:1:{i:0;i:804;}', 'off'),
  ('timezone_string', 'Asia/Kolkata', 'no'),
  ('date_format', 'Y/m/d', 'off'),
  ('blogname', 'Off name', 'off'),
  ('widget_search', 'a:2:{i:2;a:1:{s:5:"title";s:6:"Looked";}s:12:"_multiwidget";i:1;}', 'off'),
  ('theme_mods_twentytwentyfive', 'a:1:{s:18:"nav_menu_locations";a:0:{}}', 'off'),
  ('sidebars_widgets', 'a:2:{s:19:"wp_inactive_widgets";a:0:{}s:13:"array_version";i:3;}', 'off')
  ON DUPLICATE KEY UPDATE option_value = VALUES(option_value), autoload = VALUES(autoload);
