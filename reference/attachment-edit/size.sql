-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Attachments whose metadata holds no usable filesize, for
-- reference/attachment-edit/size-golden.sh, added to the default install
-- with its own files (made by the script) and deleted after.
--   841 no metadata, the file there; 842 no metadata, the file gone;
--   843 no metadata, an empty file; 844 a filesize that is text; 845 a negative
--   filesize; 846 a filesize that is a numeric string, no file;
--   847 metadata that is not an array, the file there; 848 a filesize of 0, the file there.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (841, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Size there', '', 'inherit', 'open', 'closed', '',
    'size-there', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/07/size-there.png', 0, 'attachment', 'image/png', 0),
  (842, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Size gone', '', 'inherit', 'open', 'closed', '',
    'size-gone', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/07/size-gone.png', 0, 'attachment', 'image/png', 0),
  (843, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Size empty', '', 'inherit', 'open', 'closed', '',
    'size-empty', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/07/size-empty.png', 0, 'attachment', 'image/png', 0),
  (844, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Size text', '', 'inherit', 'open', 'closed', '',
    'size-text', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/07/size-text.png', 0, 'attachment', 'image/png', 0),
  (845, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Size negative', '', 'inherit', 'open', 'closed', '',
    'size-negative', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/07/size-negative.png', 0, 'attachment', 'image/png', 0),
  (846, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Size string', '', 'inherit', 'open', 'closed', '',
    'size-string', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/07/size-string.png', 0, 'attachment', 'image/png', 0),
  (847, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Size junk', '', 'inherit', 'open', 'closed', '',
    'size-junk', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/07/size-junk.png', 0, 'attachment', 'image/png', 0),
  (848, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Size zero', '', 'inherit', 'open', 'closed', '',
    'size-zero', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/07/size-zero.png', 0, 'attachment', 'image/png', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (861, 841, '_wp_attached_file', '2026/07/size-there.png'),
  (862, 842, '_wp_attached_file', '2026/07/size-gone.png'),
  (863, 843, '_wp_attached_file', '2026/07/size-empty.png'),
  (864, 844, '_wp_attached_file', '2026/07/size-text.png'),
  (865, 844, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";s:3:"abc";}'),
  (866, 845, '_wp_attached_file', '2026/07/size-negative.png'),
  (867, 845, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";i:-5;}'),
  (868, 846, '_wp_attached_file', '2026/07/size-string.png'),
  (869, 846, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";s:4:"4096";}'),
  (870, 847, '_wp_attached_file', '2026/07/size-junk.png'),
  (871, 847, '_wp_attachment_metadata', 'junk'),
  (872, 848, '_wp_attached_file', '2026/07/size-zero.png'),
  (873, 848, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";i:0;}');
