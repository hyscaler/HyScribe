-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/customize/golden.sh adds to the default install and deletes
-- after: a second user, and changesets as WordPress stores them (one of each
-- state the Customizer opens), a lock of the second user's on one, and an
-- autosave of the first user's on another.
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered, user_activation_key, user_status, display_name) VALUES
  (2, 'second', '', 'second', 'second@example.com', '', '2026-05-06 07:08:09', '', 0, 'Second User');
INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES
  (2, 'wp_capabilities', 'a:1:{s:6:"editor";b:1;}'), (2, 'wp_user_level', '7');
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (921, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '{"blogname":{"value":"Changed name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"},"blogdescription":{"value":"Changed tagline","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'draft', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000001', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/?p=921', 0, 'customize_changeset', '', 0),
  (922, 1, '2026-05-06 07:08:10', '2026-05-06 07:08:10', '{"blogname":{"value":"Auto name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'auto-draft', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000002', '', '', '2026-05-06 07:08:10', '2026-05-06 07:08:10', '', 0, 'http://default-install.test/?p=922', 0, 'customize_changeset', '', 0),
  (923, 2, '2026-05-06 07:08:11', '2026-05-06 07:08:11', '{"blogname":{"value":"Other name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'draft', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000003', '', '', '2026-05-06 07:08:11', '2026-05-06 07:08:11', '', 0, 'http://default-install.test/?p=923', 0, 'customize_changeset', '', 0),
  (924, 1, '2099-05-06 07:08:12', '2099-05-06 07:08:12', '{"blogname":{"value":"Future name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'future', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000004', '', '', '2099-05-06 07:08:12', '2099-05-06 07:08:12', '', 0, 'http://default-install.test/?p=924', 0, 'customize_changeset', '', 0),
  (925, 1, '2020-05-06 07:08:13', '2020-05-06 07:08:13', '{"blogname":{"value":"Past name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'future', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000005', '', '', '2020-05-06 07:08:13', '2020-05-06 07:08:13', '', 0, 'http://default-install.test/?p=925', 0, 'customize_changeset', '', 0),
  (926, 1, '2026-05-06 07:08:14', '2026-05-06 07:08:14', '{"blogname":{"value":"Published name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'publish', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000006', '', '', '2026-05-06 07:08:14', '2026-05-06 07:08:14', '', 0, 'http://default-install.test/?p=926', 0, 'customize_changeset', '', 0),
  (927, 1, '2026-05-06 07:08:15', '2026-05-06 07:08:15', '{"blogname":{"value":"Trashed name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'trash', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000007', '', '', '2026-05-06 07:08:15', '2026-05-06 07:08:15', '', 0, 'http://default-install.test/?p=927', 0, 'customize_changeset', '', 0),
  (929, 1, '2026-05-06 07:08:17', '2026-05-06 07:08:17', '{"blogname":{"value":"Locked name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'draft', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000009', '', '', '2026-05-06 07:08:17', '2026-05-06 07:08:17', '', 0, 'http://default-install.test/?p=929', 0, 'customize_changeset', '', 0),
  (930, 1, '2026-05-06 07:08:18', '2026-05-06 07:08:18', '{"blogname":{"value":"Saved name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'draft', 'closed', 'closed', '', 'aaaaaaaa-0000-4000-8000-000000000010', '', '', '2026-05-06 07:08:18', '2026-05-06 07:08:18', '', 0, 'http://default-install.test/?p=930', 0, 'customize_changeset', '', 0),
  (931, 1, '2026-05-06 07:08:19', '2026-05-06 07:08:19', '{"blogname":{"value":"Autosaved name","type":"option","user_id":1,"date_modified_gmt":"2026-05-06 07:08:09"}}', '', '', 'inherit', 'closed', 'closed', '', '930-autosave-v1', '', '', '2026-05-06 07:08:19', '2026-05-06 07:08:19', '', 930, 'http://default-install.test/?p=931', 0, 'revision', '', 0);
INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (929, '_edit_lock', '4102444800:2');
-- cleanup
DELETE FROM wp_postmeta WHERE post_id BETWEEN 921 AND 931;
DELETE FROM wp_posts WHERE ID BETWEEN 921 AND 931;
DELETE FROM wp_usermeta WHERE user_id = 2;
DELETE FROM wp_users WHERE ID = 2;
