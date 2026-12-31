-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/settings/icon-golden.sh adds to the default install and
-- deletes after: images and a PDF to serve as the Site Icon.
--   961 an image with alternative text that holds markup; 962 one without;
--   963 one whose alternative text is 0; 964 one whose file name holds a space, a
--   quote, an ampersand and a letter beyond ASCII; 965 a PDF with no preview
--   image, so that no icon is found for it, with alternative text.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (961, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'icon alt', '', 'inherit', 'open', 'closed', '', 'icon-alt', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/icon-alt.png',
    0, 'attachment', 'image/png', 0),
  (962, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'icon plain', '', 'inherit', 'open', 'closed', '', 'icon-plain', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/icon-plain.png',
    0, 'attachment', 'image/png', 0),
  (963, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'icon zero', '', 'inherit', 'open', 'closed', '', 'icon-zero', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/icon-zero.png',
    0, 'attachment', 'image/png', 0),
  (964, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'icon odd', '', 'inherit', 'open', 'closed', '', 'icon-odd', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/icon-odd.png',
    0, 'attachment', 'image/png', 0),
  (965, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'doc', '', 'inherit', 'open', 'closed', '', 'doc', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/doc.pdf',
    0, 'attachment', 'application/pdf', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (961, 961, '_wp_attached_file', '2026/11/icon-alt.png'),
  (962, 961, '_wp_attachment_metadata', 'a:4:{s:5:"width";i:512;s:6:"height";i:512;s:5:"sizes";a:0:{}s:10:"image_meta";a:0:{}}'),
  (963, 961, '_wp_attachment_image_alt', 'Our "logo" & <b>mark</b>'),
  (964, 962, '_wp_attached_file', '2026/11/icon-plain.png'),
  (965, 962, '_wp_attachment_metadata', 'a:4:{s:5:"width";i:512;s:6:"height";i:512;s:5:"sizes";a:0:{}s:10:"image_meta";a:0:{}}'),
  (966, 963, '_wp_attached_file', '2026/11/icon-zero.png'),
  (967, 963, '_wp_attachment_metadata', 'a:4:{s:5:"width";i:512;s:6:"height";i:512;s:5:"sizes";a:0:{}s:10:"image_meta";a:0:{}}'),
  (968, 963, '_wp_attachment_image_alt', '0'),
  (969, 964, '_wp_attached_file', '2026/11/café icon & co''s "q".png'),
  (970, 964, '_wp_attachment_metadata', 'a:4:{s:5:"width";i:512;s:6:"height";i:512;s:5:"sizes";a:0:{}s:10:"image_meta";a:0:{}}'),
  (971, 965, '_wp_attached_file', '2026/11/doc.pdf'),
  (972, 965, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";i:5000;}'),
  (973, 965, '_wp_attachment_image_alt', 'Doc alt');
