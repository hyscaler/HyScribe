-- SPDX-License-Identifier: AGPL-3.0-or-later
-- What the plugin of keeps.php keeps from visitors: two posts, a page with
-- the latest comments block, three pictures, a category and comments of a
-- type of its own.
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (870, 'Kept shelf', 'kept-shelf', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES (870, 870, 'category', '', 0, 1);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
(871, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '<!-- wp:paragraph -->\n<p>Kept words.</p>\n<!-- /wp:paragraph -->', 'Kept product', '', 'publish', 'open', 'open', '', 'kept-product', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=871', 0, 'post', '', 3),
(872, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', '<!-- wp:paragraph -->\n<p>Open words.</p>\n<!-- /wp:paragraph -->', 'Open post', '', 'publish', 'open', 'open', '', 'open-post', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=872', 0, 'post', '', 1),
(873, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '<!-- wp:latest-comments {"commentsToShow":2,"displayAvatar":false} /-->', 'Talk', '', 'publish', 'open', 'closed', '', 'talk', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=873', 0, 'page', '', 1),
(874, 1, '2026-11-04 10:00:00', '2026-11-04 10:00:00', '', 'Kept picture', '', 'inherit', 'open', 'closed', '', 'kept-picture', '', '', '2026-11-04 10:00:00', '2026-11-04 10:00:00', '', 871, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/kept.png', 0, 'attachment', 'image/png', 0),
(875, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 'Open picture', '', 'inherit', 'open', 'closed', '', 'open-picture', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 872, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/open.png', 0, 'attachment', 'image/png', 0),
(876, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '', 'A loose picture', '', 'inherit', 'open', 'closed', '', 'loose-picture', '', '', '2026-11-06 10:00:00', '2026-11-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/11/loose.png', 0, 'attachment', 'image/png', 0);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (871, 870, 0), (872, 1, 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
(8701, 871, 'keep_from', 'visitors'),
(8702, 874, '_wp_attached_file', '2026/11/kept.png'),
(8703, 874, 'keep_from', 'visitors'),
(8704, 875, '_wp_attached_file', '2026/11/open.png'),
(8705, 876, '_wp_attached_file', '2026/11/loose.png'),
(8706, 874, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:40;s:6:"height";i:30;s:4:"file";s:16:"2026/11/kept.png";s:8:"filesize";i:100;s:5:"sizes";a:0:{}s:10:"image_meta";a:0:{}}'),
(8707, 875, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:40;s:6:"height";i:30;s:4:"file";s:16:"2026/11/open.png";s:8:"filesize";i:100;s:5:"sizes";a:0:{}s:10:"image_meta";a:0:{}}'),
(8708, 876, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:40;s:6:"height";i:30;s:4:"file";s:17:"2026/11/loose.png";s:8:"filesize";i:100;s:5:"sizes";a:0:{}s:10:"image_meta";a:0:{}}');
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url, comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent, comment_type, comment_parent, user_id) VALUES
(871, 871, 'Asha', 'asha@example.com', '', '127.0.0.1', '2026-11-07 10:00:00', '2026-11-07 10:00:00', 'A plain word on the product.', 0, '1', '', 'comment', 0, 0),
(872, 872, 'Bela', 'bela@example.com', '', '127.0.0.1', '2026-11-07 11:00:00', '2026-11-07 11:00:00', 'A word on the open post.', 0, '1', '', 'comment', 0, 0),
(873, 873, 'Chen', 'chen@example.com', '', '127.0.0.1', '2026-11-07 12:00:00', '2026-11-07 12:00:00', 'A word on the page.', 0, '1', '', 'comment', 0, 0),
(874, 871, 'Dara', 'dara@example.com', '', '127.0.0.1', '2026-11-07 13:00:00', '2026-11-07 13:00:00', 'Kept review one.', 0, '1', '', 'review', 0, 0),
(875, 871, 'Emil', 'emil@example.com', '', '127.0.0.1', '2026-11-07 14:00:00', '2026-11-07 14:00:00', 'Kept review two.', 0, '1', '', 'review', 0, 0);
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('category_children', 'a:0:{}', 'auto');
UPDATE wp_options SET option_value = 'a:1:{i:0;i:872;}' WHERE option_name = 'sticky_posts';
