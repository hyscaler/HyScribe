-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What `reference/theme-tags/golden.sh more` adds to media.sql and deletes
-- after: posts of each form of gallery, a header image of Hello Elementor's
-- with its stored sizes, a header video, and terms of two taxonomies.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (780, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '<!-- wp:group --><div class="wp-block-group"><!-- wp:gallery {"ids":[982,"983",982,99999]} --><ul class="wp-block-gallery"><li><img src="b.png"/></li></ul><!-- /wp:gallery --></div><!-- /wp:group -->', 'Listed', '', 'publish', 'closed', 'closed', '', 'listed', '', '',
    '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=780', 0, 'post', '', 0),
  (781, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '<!-- wp:gallery --><ul class="wp-block-gallery"><li><img src="b.png"/><img SRC=\'c d.png\'/><img src="b.png"/></li></ul><!-- /wp:gallery -->', 'Markup', '', 'publish', 'closed', 'closed', '', 'markup', '', '',
    '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=781', 0, 'post', '', 0),
  (782, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '[gallery id="980" link="file" size="medium" own]', 'Attributes', '', 'publish', 'closed', 'closed', '', 'attributes', '', '',
    '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=782', 0, 'post', '', 0),
  (783, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '<!-- wp:gallery --><figure class="wp-block-gallery"><!-- wp:image {"id":981} --><figure class="wp-block-image"><img src="a.png"/></figure><!-- /wp:image --><!-- wp:image --><figure class="wp-block-image"><img src="z.png"/></figure><!-- /wp:image --><!-- wp:image {"id":983} --><figure class="wp-block-image"><img src="c.png"/></figure><!-- /wp:image --></figure><!-- /wp:gallery -->', 'Blocks', '', 'publish', 'closed', 'closed', '', 'blocks', '', '',
    '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=783', 0, 'post', '', 0),
  (784, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '<!-- wp:gallery --><ul class="wp-block-gallery"></ul><!-- /wp:gallery -->', 'Bare', '', 'publish', 'closed', 'closed', '', 'bare', '', '',
    '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=784', 0, 'post', '', 0),
  (787, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '[gallery]', 'Children', '', 'publish', 'closed', 'closed', '', 'children', '', '',
    '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=787', 0, 'post', '', 0),
  (785, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'Header', '', 'inherit', 'open', 'closed', '', 'header', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/header.jpg', 0, 'attachment', 'image/jpeg', 0),
  (786, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'Video', '', 'inherit', 'open', 'closed', '', 'video', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/v.mp4', 0, 'attachment', 'video/mp4', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (780, 785, '_wp_attached_file', '2026/11/header.jpg'),
  (781, 785, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:1200;s:6:"height";i:400;s:4:"file";s:18:"2026/11/header.jpg";s:5:"sizes";a:2:{s:6:"medium";a:4:{s:4:"file";s:18:"header-300x100.jpg";s:5:"width";i:300;s:6:"height";i:100;s:9:"mime-type";s:10:"image/jpeg";}s:12:"medium_large";a:4:{s:4:"file";s:18:"header-768x256.jpg";s:5:"width";i:768;s:6:"height";i:256;s:9:"mime-type";s:10:"image/jpeg";}}s:10:"image_meta";a:0:{}s:17:"attachment_parent";i:980;}'),
  (782, 785, '_wp_attachment_image_alt', ' Sea & "sky" <b>'),
  (783, 785, '_wp_attachment_is_custom_header', 'hello-elementor'),
  (784, 786, '_wp_attached_file', '2026/11/v.mp4');
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (781, 'Alpha', 'alpha', 0), (782, 'Beta', 'zeta', 0), (783, 'Gamma', 'gamma', 0), (784, 'post-format-aside', 'post-format-aside', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (791, 781, 'post_tag', '', 0, 2), (792, 782, 'category', 'Second', 0, 1), (793, 783, 'category', '', 782, 1), (794, 784, 'post_format', '', 0, 1);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (1, 791, 0), (980, 791, 0), (980, 792, 0), (980, 793, 0), (781, 791, 0), (781, 794, 0);
