-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Three attachments for the uploaded item async-upload.php fetches
-- (reference/media-ajax/golden.sh adds them before its first `titles`
-- case): a title past wp_html_excerpt()'s 60 characters with tags, an
-- entity and a script, a file name with markup, and a PDF with the
-- previews wp_generate_attachment_metadata() stores for one (`full` and
-- its sub-sizes, in the order it makes them).
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (832, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '',
    'A <b>bold</b> title &amp; more <script>alert(1)</script> words, well past the sixty characters wp_html_excerpt() keeps', '', 'inherit',
    'open', 'closed', '', 'marked', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/06/832.png', 0, 'attachment', 'image/png', 0),
  (833, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', '', '', 'inherit', 'open', 'closed', '',
    'angled', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/06/a<b>&amp;c.pdf', 0, 'attachment', 'application/pdf', 0),
  (834, 1, '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 'Previewed', '', 'inherit', 'open', 'closed', '',
    'previewed', '', '', '2026-06-10 12:00:00', '2026-06-10 12:00:00', '', 0,
    'http://default-install.test/wp-content/uploads/2026/06/previewed.pdf', 0, 'attachment', 'application/pdf', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (855, 832, '_wp_attached_file', '2026/06/832.png'),
  (856, 832, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:10;s:6:"height";i:10;s:4:"file";s:15:"2026/06/832.png";s:8:"filesize";i:100;s:5:"sizes";a:0:{}s:10:"image_meta";a:0:{}}'),
  (857, 833, '_wp_attached_file', '2026/06/a<b>&amp;c.pdf'),
  (858, 834, '_wp_attached_file', '2026/06/previewed.pdf'),
  (859, 834, '_wp_attachment_metadata', 'a:2:{s:5:"sizes";a:4:{s:4:"full";a:5:{s:4:"file";s:17:"previewed-pdf.jpg";s:5:"width";i:1088;s:6:"height";i:1408;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:98765;}s:6:"medium";a:5:{s:4:"file";s:25:"previewed-pdf-232x300.jpg";s:5:"width";i:232;s:6:"height";i:300;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:12345;}s:5:"large";a:5:{s:4:"file";s:26:"previewed-pdf-791x1024.jpg";s:5:"width";i:791;s:6:"height";i:1024;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:65432;}s:9:"thumbnail";a:5:{s:4:"file";s:25:"previewed-pdf-116x150.jpg";s:5:"width";i:116;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:4321;}}s:8:"filesize";i:456789;}');
