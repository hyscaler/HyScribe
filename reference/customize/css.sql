-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/customize/golden.sh adds to the default install and deletes
-- after: the Additional CSS the Customizer shows, a custom_css post for
-- each of Twenty Twenty-Five and Twenty Twenty-One, as WordPress stores it.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (911, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', 'a { color: red; }\n/* it''s "quoted" & </style> */', 'twentytwentyfive', '', 'publish', 'closed', 'closed', '', 'twentytwentyfive', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/?p=911', 0, 'custom_css', '', 0),
  (912, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', 'body { margin: 0; }', 'twentytwentyone', '', 'publish', 'closed', 'closed', '', 'twentytwentyone', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/?p=912', 0, 'custom_css', '', 0);
-- cleanup
DELETE FROM wp_posts WHERE ID IN (911, 912);
