-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Additional rows for singular.list, alongside content.sql.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (870, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 'Catalogue photo', '', 'inherit', 'closed', 'closed', '', 'catalogue-photo', '', '',
   '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 851, 'http://127.0.0.1:8081/wp-content/uploads/photo.jpg', 0, 'attachment', 'image/jpeg', 0),
  (871, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', 'Staff copy', 'Staff notes', '', 'private', 'closed', 'closed', '', 'staff-notes', '', '',
   '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=871', 0, 'post', '', 0),
  (872, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', 'The book.', 'Book', '', 'publish', 'closed', 'closed', '', 'book', '', '',
   '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_product&#038;p=872', 0, 'ext_product', '', 0);
UPDATE wp_options SET option_value = '1' WHERE option_name = 'wp_attachment_pages_enabled';
