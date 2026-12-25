-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/theme-tags/golden.sh adds to the default install and
-- deletes after, for the tags about attachments: a post with a gallery
-- shortcode and a gallery block and three images attached to it, ordered
-- by menu order, then the attachment pages of the images.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (980, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '<p>Photos</p>[gallery ids="981,982,983" columns="2"]\n\n<!-- wp:gallery {"linkTo":"none"} --><figure class="wp-block-gallery"><!-- wp:image {"id":981} --><figure class="wp-block-image"><img src="http://127.0.0.1:8081/wp-content/uploads/2026/11/g1.png" alt=""/></figure><!-- /wp:image --></figure><!-- /wp:gallery -->', 'Photos', '', 'publish', 'closed', 'closed', '', 'photos', '', '',
    '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=980', 0, 'post', '', 0),
  (981, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'Image 1', '', 'inherit', 'open', 'closed', '', 'image-1', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 980, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/g1.png', 2, 'attachment', 'image/png', 0),
  (982, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 'Image 2', '', 'inherit', 'open', 'closed', '', 'image-2', '', '',
    '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 980, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/g2.png', 1, 'attachment', 'image/png', 0),
  (983, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 'Image 3', '', 'inherit', 'open', 'closed', '', 'image-3', '', '',
    '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 980, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/g3.png', 3, 'attachment', 'image/png', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (985, 981, '_wp_attached_file', '2026/11/g1.png'),
  (986, 981, '_wp_attachment_metadata', 'a:5:{s:5:"width";i:600;s:6:"height";i:400;s:4:"file";s:14:"2026/11/g1.png";s:5:"sizes";a:1:{s:9:"thumbnail";a:4:{s:4:"file";s:14:"g1-150x150.png";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:9:"image/png";}}s:10:"image_meta";a:0:{}}'),
  (987, 982, '_wp_attached_file', '2026/11/g2.png'),
  (988, 982, '_wp_attachment_metadata', 'a:5:{s:5:"width";i:600;s:6:"height";i:400;s:4:"file";s:14:"2026/11/g2.png";s:5:"sizes";a:1:{s:9:"thumbnail";a:4:{s:4:"file";s:14:"g2-150x150.png";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:9:"image/png";}}s:10:"image_meta";a:0:{}}'),
  (989, 983, '_wp_attached_file', '2026/11/g3.png'),
  (990, 983, '_wp_attachment_metadata', 'a:5:{s:5:"width";i:600;s:6:"height";i:400;s:4:"file";s:14:"2026/11/g3.png";s:5:"sizes";a:1:{s:9:"thumbnail";a:4:{s:4:"file";s:14:"g3-150x150.png";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:9:"image/png";}}s:10:"image_meta";a:0:{}}');
-- The attachment pages, which a default install redirects to the file.
UPDATE wp_options SET option_value = '1' WHERE option_name = 'wp_attachment_pages_enabled';
