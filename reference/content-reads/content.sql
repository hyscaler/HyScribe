-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Content reference/content-reads/golden.sh adds and deletes after, as
-- WordPress would store it: a classic post with quotes, a link, a caption
-- and a more tag, a post of blocks, a private post, a page with a child,
-- a protected post, and attachments: a photo of the classic post, its
-- thumbnail, with its sizes, and one of its file's name in other case; an
-- image of the private post; a PDF of no post with its previews.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (861, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00',
   '"Quoted" words -- and a dash...\n\nA <a href="http://127.0.0.1:8081/?p=1">link</a> to the first post and [caption id="attachment_0" align="alignnone" width="300"]<img src="http://127.0.0.1:8081/wp-content/uploads/2026/11/x.jpg" alt="" width="300" height="200" /> A caption[/caption]\n\n[gallery ids="871,873" columns="2"]\n\n<!--more-->\nAfter the more tag.',
   'Classic', '', 'publish', 'open', 'open', '', 'classic', '', '',
   '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=861', 0, 'post', '', 0),
  (862, 1, '2026-11-05 11:00:00', '2026-11-05 11:00:00',
   '<!-- wp:paragraph -->\n<p>Block <strong>words</strong> with a <a href="http://127.0.0.1:8081/?page_id=2">page link</a>.</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:heading -->\n<h2 class="wp-block-heading">A heading</h2>\n<!-- /wp:heading -->\n\n<!-- wp:list -->\n<ul class="wp-block-list"><!-- wp:list-item -->\n<li>One</li>\n<!-- /wp:list-item -->\n\n<!-- wp:list-item -->\n<li>Two</li>\n<!-- /wp:list-item --></ul>\n<!-- /wp:list -->\n\n<!-- wp:image {"id":871,"sizeSlug":"large"} -->\n<figure class="wp-block-image size-large"><img src="http://127.0.0.1:8081/wp-content/uploads/2026/11/photo-1024x683.jpg" alt="" class="wp-image-871"/></figure>\n<!-- /wp:image -->\n\n<!-- wp:image {"sizeSlug":"large"} -->\n<figure class="wp-block-image size-large"><img src="http://example.test/picture.jpg" alt="A picture"/></figure>\n<!-- /wp:image -->\n\n<!-- wp:separator -->\n<hr class="wp-block-separator has-alpha-channel-opacity"/>\n<!-- /wp:separator -->',
   'Blocks', '', 'publish', 'open', 'open', '', 'blocks', '', '',
   '2026-11-05 11:00:00', '2026-11-05 11:00:00', '', 0, 'http://127.0.0.1:8081/?p=862', 0, 'post', '', 0),
  (863, 1, '2026-11-05 12:00:00', '2026-11-05 12:00:00', 'Hidden words', 'Hidden', '', 'private', 'open', 'open', '',
   'hidden', '', '', '2026-11-05 12:00:00', '2026-11-05 12:00:00', '', 0, 'http://127.0.0.1:8081/?p=863', 0, 'post', '', 0),
  (864, 1, '2026-11-05 13:00:00', '2026-11-05 13:00:00', 'Above', 'Above', '', 'publish', 'closed', 'closed', '',
   'above-page', '', '', '2026-11-05 13:00:00', '2026-11-05 13:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=864', 0, 'page', '', 0),
  (865, 1, '2026-11-05 14:00:00', '2026-11-05 14:00:00', 'Below', 'Below', '', 'publish', 'closed', 'closed', '',
   'below-page', '', '', '2026-11-05 14:00:00', '2026-11-05 14:00:00', '', 864, 'http://127.0.0.1:8081/?page_id=865', 0, 'page', '', 0),
  (866, 1, '2026-11-05 14:30:00', '2026-11-05 14:30:00', 'Locked words', 'Locked', '', 'publish', 'open', 'open', 'secret',
   'locked', '', '', '2026-11-05 14:30:00', '2026-11-05 14:30:00', '', 0, 'http://127.0.0.1:8081/?p=866', 0, 'post', '', 0),
  (871, 1, '2026-11-05 15:00:00', '2026-11-05 15:00:00', 'A description', 'Photo', 'A caption', 'inherit', 'open', 'closed', '',
   'photo', '', '', '2026-11-05 15:00:00', '2026-11-05 15:00:00', '', 861, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/photo.jpg', 0, 'attachment', 'image/jpeg', 0),
  (872, 1, '2026-11-05 16:00:00', '2026-11-05 16:00:00', '', 'Hidden image', '', 'inherit', 'open', 'closed', '',
   'hidden-image', '', '', '2026-11-05 16:00:00', '2026-11-05 16:00:00', '', 863, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/hidden.png', 0, 'attachment', 'image/png', 0),
  (873, 1, '2026-11-05 17:00:00', '2026-11-05 17:00:00', '', 'Paper', '', 'inherit', 'open', 'closed', '',
   'paper', '', '', '2026-11-05 17:00:00', '2026-11-05 17:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/paper.pdf', 0, 'attachment', 'application/pdf', 0),
  (874, 1, '2026-11-05 18:00:00', '2026-11-05 18:00:00', '', 'Photo again', '', 'inherit', 'open', 'closed', '',
   'photo-again', '', '', '2026-11-05 18:00:00', '2026-11-05 18:00:00', '', 861, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/Photo.jpg', 0, 'attachment', 'image/jpeg', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (869, 874, '_wp_attachment_metadata', 'a:0:{}'),
  (870, 874, '_wp_attached_file', '2026/11/Photo.jpg'),
  (871, 871, '_wp_attached_file', '2026/11/photo.jpg'),
  (872, 871, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:1200;s:6:"height";i:800;s:4:"file";s:17:"2026/11/photo.jpg";s:8:"filesize";i:123456;s:5:"sizes";a:4:{s:6:"medium";a:5:{s:4:"file";s:17:"photo-300x200.jpg";s:5:"width";i:300;s:6:"height";i:200;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:12000;}s:5:"large";a:5:{s:4:"file";s:18:"photo-1024x683.jpg";s:5:"width";i:1024;s:6:"height";i:683;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:90000;}s:9:"thumbnail";a:5:{s:4:"file";s:17:"photo-150x150.jpg";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:5000;}s:12:"medium_large";a:5:{s:4:"file";s:17:"photo-768x512.jpg";s:5:"width";i:768;s:6:"height";i:512;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:50000;}}s:10:"image_meta";a:12:{s:8:"aperture";s:3:"2.8";s:6:"credit";s:0:"";s:6:"camera";s:11:"Test Camera";s:7:"caption";s:0:"";s:17:"created_timestamp";s:10:"1764000000";s:9:"copyright";s:0:"";s:12:"focal_length";s:2:"35";s:3:"iso";s:3:"100";s:13:"shutter_speed";s:5:"0.004";s:5:"title";s:0:"";s:11:"orientation";s:1:"1";s:8:"keywords";a:0:{}}}'),
  (873, 871, '_wp_attachment_image_alt', 'A <b>photo</b>'),
  (874, 872, '_wp_attached_file', '2026/11/hidden.png'),
  (875, 872, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:640;s:6:"height";i:480;s:4:"file";s:18:"2026/11/hidden.png";s:8:"filesize";i:2000;s:5:"sizes";a:1:{s:9:"thumbnail";a:5:{s:4:"file";s:18:"hidden-150x150.png";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:9:"image/png";s:8:"filesize";i:900;}}s:10:"image_meta";a:0:{}}'),
  (876, 873, '_wp_attached_file', '2026/11/paper.pdf'),
  (877, 873, '_wp_attachment_metadata', 'a:2:{s:5:"sizes";a:4:{s:4:"full";a:5:{s:4:"file";s:13:"paper-pdf.jpg";s:5:"width";i:1088;s:6:"height";i:1408;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:80000;}s:6:"medium";a:5:{s:4:"file";s:21:"paper-pdf-232x300.jpg";s:5:"width";i:232;s:6:"height";i:300;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:9000;}s:5:"large";a:5:{s:4:"file";s:22:"paper-pdf-791x1024.jpg";s:5:"width";i:791;s:6:"height";i:1024;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:60000;}s:9:"thumbnail";a:5:{s:4:"file";s:21:"paper-pdf-116x150.jpg";s:5:"width";i:116;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";s:8:"filesize";i:4000;}}s:8:"filesize";i:300000;}'),
  (878, 861, '_thumbnail_id', '871'),
  (879, 862, '_thumbnail_id', '872');
