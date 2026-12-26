-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/customize-refresh/golden.sh adds beside the logo and the
-- photo of reference/theme-tags/content.sql: a video for the header, and
-- the photo's alternative text.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (980, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'clip', '', 'inherit', 'open', 'closed', '', 'clip', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/clip.mp4',
    0, 'attachment', 'video/mp4', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (990, 980, '_wp_attached_file', '2026/11/clip.mp4'),
  (991, 966, '_wp_attachment_image_alt', 'A "wide" photo');
