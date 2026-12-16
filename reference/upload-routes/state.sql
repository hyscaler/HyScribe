-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The state reference/upload-routes/golden.sh records over: the default
-- install as the tests load it, with an untitled draft of user 1 (900) to
-- upload to, so a new attachment gets the ID it gets there, and the
-- attachments 801 to 814 (below 900) the fetch cases ask for. The navigation
-- menu PHP's fallback creates on php.sh's first page view is taken
-- out, and the posts' counter put back; db.sh resets the database after.
DELETE FROM wp_posts WHERE ID = 4 AND post_type = 'wp_navigation';
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt,
  post_status, comment_status, ping_status, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, post_type)
  VALUES (900, 1, '2026-01-05 10:00:00', '2026-01-05 10:00:00', '', '', '', 'draft', 'open', 'open', '',
  '', '', '2026-01-05 10:00:00', '2026-01-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=900', 'post');

-- The attachments reference/upload-routes/golden.sh's fetch cases ask for:
-- an image with its sizes and one without, a PDF, a song, a clip, text and
-- other files, titles with markup, empty or "0", a file name with markup,
-- one without a file, one of the author and one attached to the draft.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt,
  post_status, comment_status, ping_status, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, post_type, post_mime_type) VALUES
(801, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'A photo', '', 'inherit', 'open', 'closed', 'att-801', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/photo.jpg', 'attachment', 'image/jpeg'),
(802, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'No sizes', '', 'inherit', 'open', 'closed', 'att-802', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/plain.png', 'attachment', 'image/png'),
(803, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'A <b>bold</b> & "quoted" <i>PDF</i>', '', 'inherit', 'open', 'closed', 'att-803', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/report.pdf', 'attachment', 'application/pdf'),
(804, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'A song', '', 'inherit', 'open', 'closed', 'att-804', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/song.mp3', 'attachment', 'audio/mpeg'),
(805, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'A clip', '', 'inherit', 'open', 'closed', 'att-805', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/clip.mp4', 'attachment', 'video/mp4'),
(806, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'Some notes', '', 'inherit', 'open', 'closed', 'att-806', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/notes.txt', 'attachment', 'text/plain'),
(807, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', '', '', 'inherit', 'open', 'closed', 'att-807', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/sub/Fish & ''chips''.jpg', 'attachment', 'image/jpeg'),
(808, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', '0', '', 'inherit', 'open', 'closed', 'att-808', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/archive.zip', 'attachment', 'application/zip'),
(809, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'A very long title that is longer than sixty characters and goes on, with an entity &amp; &eacute;té and more über', '', 'inherit', 'open', 'closed', 'att-809', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/long.doc', 'attachment', 'application/msword'),
(810, 702, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'By the author', '', 'inherit', 'open', 'closed', 'att-810', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/mine.jpg', 'attachment', 'image/jpeg'),
(811, 702, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'Attached to a draft', '', 'inherit', 'open', 'closed', 'att-811', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 900, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/attached.jpg', 'attachment', 'image/jpeg'),
(812, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', '<script>alert(1)</script>', '', 'inherit', 'open', 'closed', 'att-812', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/x"y<z>.bin', 'attachment', 'application/octet-stream'),
(813, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'No file', '', 'inherit', 'open', 'closed', 'att-813', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/', 'attachment', 'image/jpeg'),
(814, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'Pdf with sizes', '', 'inherit', 'open', 'closed', 'att-814', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2025/05/doc2.pdf', 'attachment', 'application/pdf');
INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES
(801, '_wp_attached_file', '2025/05/photo.jpg'),
(801, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:600;s:6:"height";i:400;s:4:"file";s:17:"2025/05/photo.jpg";s:8:"filesize";i:1234;s:5:"sizes";a:2:{s:9:"thumbnail";a:5:{s:4:"file";s:17:"photo-150x150.jpg";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:100;}s:6:"medium";a:5:{s:4:"file";s:17:"photo-300x200.jpg";s:5:"width";i:300;s:6:"height";i:200;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:200;}}s:10:"image_meta";a:1:{s:8:"aperture";s:1:"0";}}'),
(802, '_wp_attached_file', '2025/05/plain.png'),
(802, '_wp_attachment_metadata', 'a:3:{s:5:"width";i:50;s:6:"height";i:40;s:4:"file";s:17:"2025/05/plain.png";}'),
(803, '_wp_attached_file', '2025/05/report.pdf'),
(804, '_wp_attached_file', '2025/05/song.mp3'),
(804, '_wp_attachment_metadata', 'a:3:{s:8:"filesize";i:10;s:9:"mime_type";s:10:"audio/mpeg";s:6:"length";i:5;}'),
(805, '_wp_attached_file', '2025/05/clip.mp4'),
(805, '_wp_attachment_metadata', 'a:4:{s:8:"filesize";i:10;s:9:"mime_type";s:9:"video/mp4";s:5:"width";i:320;s:6:"height";i:240;}'),
(806, '_wp_attached_file', '2025/05/notes.txt'),
(807, '_wp_attached_file', '2025/05/sub/Fish & ''chips''.jpg'),
(808, '_wp_attached_file', '2025/05/archive.zip'),
(809, '_wp_attached_file', '2025/05/long.doc'),
(810, '_wp_attached_file', '2025/05/mine.jpg'),
(810, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:300;s:6:"height";i:300;s:4:"file";s:16:"2025/05/mine.jpg";s:8:"filesize";i:1234;s:5:"sizes";a:2:{s:9:"thumbnail";a:5:{s:4:"file";s:16:"mine-150x150.jpg";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:100;}s:6:"medium";a:5:{s:4:"file";s:16:"mine-300x200.jpg";s:5:"width";i:300;s:6:"height";i:200;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:200;}}s:10:"image_meta";a:1:{s:8:"aperture";s:1:"0";}}'),
(811, '_wp_attached_file', '2025/05/attached.jpg'),
(811, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:300;s:6:"height";i:300;s:4:"file";s:20:"2025/05/attached.jpg";s:8:"filesize";i:1234;s:5:"sizes";a:2:{s:9:"thumbnail";a:5:{s:4:"file";s:20:"attached-150x150.jpg";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:100;}s:6:"medium";a:5:{s:4:"file";s:20:"attached-300x200.jpg";s:5:"width";i:300;s:6:"height";i:200;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:200;}}s:10:"image_meta";a:1:{s:8:"aperture";s:1:"0";}}'),
(812, '_wp_attached_file', '2025/05/x"y<z>.bin'),
(814, '_wp_attached_file', '2025/05/doc2.pdf'),
(814, '_wp_attachment_metadata', 'a:1:{s:5:"sizes";a:2:{s:4:"full";a:4:{s:4:"file";s:12:"doc2-pdf.jpg";s:5:"width";i:400;s:6:"height";i:300;s:9:"mime-type";s:10:"image/jpeg";}s:9:"thumbnail";a:4:{s:4:"file";s:20:"doc2-pdf-150x150.jpg";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";}}}');

ALTER TABLE wp_posts AUTO_INCREMENT = 1;
