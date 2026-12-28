-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- For reference/shop-admin/golden.sh, after reference/catalog/content.sql: an
-- attachment under a post of each kind of type, as WordPress stores them.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (970, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'No screen', '', 'publish', 'closed', 'closed', '', 'no-screen', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=970', 0, 'ext_closed', '', 0),
  (971, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Revised', '', 'inherit', 'closed', 'closed', '', '1-revision-v1', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 1, 'http://127.0.0.1:8081/?p=971', 0, 'revision', '', 0),
  (972, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Menu', '', 'publish', 'closed', 'closed', '', 'menu', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=972', 0, 'wp_navigation', '', 0),
  (973, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Single', '', 'publish', 'closed', 'closed', '', 'single', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=973', 0, 'wp_template', '', 0),
  (974, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Header', '', 'publish', 'closed', 'closed', '', 'header', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=974', 0, 'wp_template_part', '', 0),
  (975, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Pattern', '', 'publish', 'closed', 'closed', '', 'pattern', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=975', 0, 'wp_block', '', 0),
  (976, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Gone', '', 'publish', 'closed', 'closed', '', 'gone', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=976', 0, 'ext_gone', '', 0),
  (977, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '{}', 'Styles', '', 'publish', 'closed', 'closed', '', 'wp-global-styles-twentytwentyfive', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=977', 0, 'wp_global_styles', '', 0),
  (980, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under product', '', 'inherit', 'closed', 'closed', '', 'under-product', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 951, 'http://127.0.0.1:8081/?p=980', 0, 'attachment', 'application/zip', 0),
  (981, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under no-screen', '', 'inherit', 'closed', 'closed', '', 'under-no-screen', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 970, 'http://127.0.0.1:8081/?p=981', 0, 'attachment', 'application/zip', 0),
  (982, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under revision', '', 'inherit', 'closed', 'closed', '', 'under-revision', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 971, 'http://127.0.0.1:8081/?p=982', 0, 'attachment', 'application/zip', 0),
  (983, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under navigation', '', 'inherit', 'closed', 'closed', '', 'under-navigation', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 972, 'http://127.0.0.1:8081/?p=983', 0, 'attachment', 'application/zip', 0),
  (984, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under template', '', 'inherit', 'closed', 'closed', '', 'under-template', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 973, 'http://127.0.0.1:8081/?p=984', 0, 'attachment', 'application/zip', 0),
  (985, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under part', '', 'inherit', 'closed', 'closed', '', 'under-part', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 974, 'http://127.0.0.1:8081/?p=985', 0, 'attachment', 'application/zip', 0),
  (986, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under pattern', '', 'inherit', 'closed', 'closed', '', 'under-pattern', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 975, 'http://127.0.0.1:8081/?p=986', 0, 'attachment', 'application/zip', 0),
  (987, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under gone', '', 'inherit', 'closed', 'closed', '', 'under-gone', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 976, 'http://127.0.0.1:8081/?p=987', 0, 'attachment', 'application/zip', 0),
  (988, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under styles', '', 'inherit', 'closed', 'closed', '', 'under-styles', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 977, 'http://127.0.0.1:8081/?p=988', 0, 'attachment', 'application/zip', 0),
  (989, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under missing', '', 'inherit', 'closed', 'closed', '', 'under-missing', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 99999, 'http://127.0.0.1:8081/?p=989', 0, 'attachment', 'application/zip', 0),
  (990, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under post', '', 'inherit', 'closed', 'closed', '', 'under-post', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 1, 'http://127.0.0.1:8081/?p=990', 0, 'attachment', 'application/zip', 0),
  (991, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Under none', '', 'inherit', 'closed', 'closed', '', 'under-none', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=991', 0, 'attachment', 'application/zip', 0);
INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES
  (980, '_wp_attached_file', '2026/11/product.zip'),
  (981, '_wp_attached_file', '2026/11/no-screen.zip'),
  (982, '_wp_attached_file', '2026/11/revision.zip'),
  (983, '_wp_attached_file', '2026/11/navigation.zip'),
  (984, '_wp_attached_file', '2026/11/template.zip'),
  (985, '_wp_attached_file', '2026/11/part.zip'),
  (986, '_wp_attached_file', '2026/11/pattern.zip'),
  (987, '_wp_attached_file', '2026/11/gone.zip'),
  (988, '_wp_attached_file', '2026/11/styles.zip'),
  (989, '_wp_attached_file', '2026/11/missing.zip'),
  (990, '_wp_attached_file', '2026/11/post.zip'),
  (990, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";i:2048;}'),
  (991, '_wp_attached_file', '2026/11/none.zip');
