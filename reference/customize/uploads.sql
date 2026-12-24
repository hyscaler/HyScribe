-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/customize/golden.sh adds to the default install and deletes
-- after, for the variants of uploaded header images: custom headers of
-- Twenty Twenty-One (951 with its metadata, alt text and last use, 952 cropped
-- from 905, 955 with no metadata at all), one of Twenty Twenty-Five (953) and
-- one in the trash (954), a private one (956) and a draft (957).
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (951, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 'Crop-One', '', 'inherit', 'open', 'closed', '', 'crop-one', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/wp-content/uploads/2026/05/crop-one.jpg', 0, 'attachment', 'image/jpeg', 0),
  (952, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 'Crop-Two', '', 'inherit', 'open', 'closed', '', 'crop-two', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 905, 'http://default-install.test/wp-content/uploads/2026/05/crop-two.jpg', 0, 'attachment', 'image/jpeg', 0),
  (953, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 'Crop-Other-Theme', '', 'inherit', 'open', 'closed', '', 'crop-other-theme', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/wp-content/uploads/2026/05/crop-other-theme.jpg', 0, 'attachment', 'image/jpeg', 0),
  (954, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 'Crop-Trashed', '', 'trash', 'open', 'closed', '', 'crop-trashed', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/wp-content/uploads/2026/05/crop-trashed.jpg', 0, 'attachment', 'image/jpeg', 0),
  (955, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 'Crop-Bare', '', 'inherit', 'open', 'closed', '', 'crop-bare', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/wp-content/uploads/2026/05/crop-bare.jpg', 0, 'attachment', 'image/jpeg', 0),
  (956, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 'Crop-Private', '', 'private', 'open', 'closed', '', 'crop-private', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/wp-content/uploads/2026/05/crop-private.jpg', 0, 'attachment', 'image/jpeg', 0),
  (957, 1, '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 'Crop-Draft', '', 'draft', 'open', 'closed', '', 'crop-draft', '', '', '2026-05-06 07:08:09', '2026-05-06 07:08:09', '', 0, 'http://default-install.test/wp-content/uploads/2026/05/crop-draft.jpg', 0, 'attachment', 'image/jpeg', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (9101, 951, '_wp_attached_file', '2026/05/crop-one.jpg'),
  (9102, 951, '_wp_attachment_metadata', 'a:5:{s:5:"width";i:1000;s:6:"height";i:250;s:4:"file";s:20:"2026/05/crop-one.jpg";s:8:"filesize";i:25000;s:17:"attachment_parent";i:905;}'),
  (9103, 951, '_wp_attachment_is_custom_header', 'twentytwentyone'),
  (9104, 951, '_wp_attachment_image_alt', 'First crop'),
  (9105, 951, '_wp_attachment_custom_header_last_used_twentytwentyone', '1778000000'),
  (9106, 952, '_wp_attached_file', '2026/05/crop-two.jpg'),
  (9107, 952, '_wp_attachment_metadata', 'a:5:{s:5:"width";i:900;s:6:"height";i:200;s:4:"file";s:20:"2026/05/crop-two.jpg";s:8:"filesize";i:18000;s:17:"attachment_parent";i:905;}'),
  (9108, 952, '_wp_attachment_is_custom_header', 'twentytwentyone'),
  (9109, 953, '_wp_attached_file', '2026/05/crop-other-theme.jpg'),
  (9110, 953, '_wp_attachment_is_custom_header', 'twentytwentyfive'),
  (9111, 954, '_wp_attached_file', '2026/05/crop-trashed.jpg'),
  (9112, 954, '_wp_attachment_is_custom_header', 'twentytwentyone'),
  (9113, 955, '_wp_attached_file', '2026/05/crop-bare.jpg'),
  (9114, 955, '_wp_attachment_is_custom_header', 'twentytwentyone'),
  (9115, 956, '_wp_attached_file', '2026/05/crop-private.jpg'),
  (9116, 956, '_wp_attachment_is_custom_header', 'twentytwentyone'),
  (9117, 957, '_wp_attached_file', '2026/05/crop-draft.jpg'),
  (9118, 957, '_wp_attachment_is_custom_header', 'twentytwentyone');
-- cleanup
DELETE FROM wp_postmeta WHERE post_id BETWEEN 951 AND 957;
DELETE FROM wp_posts WHERE ID BETWEEN 951 AND 957;
