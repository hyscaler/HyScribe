-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/attachment-page/golden.sh adds to the default install, over
-- reference/attachment-edit/content.sql, and deletes after: a block that is
-- no page a visitor can reach, with an image attached to it; an image whose
-- parent does not exist; an image that is its own parent; an image with no
-- file and no address; a file of a type with its own template name; and an imported file, whose type
-- has no slash; and, for attachment-links.tsv, a draft post and images with no
-- parent and with a published post, the draft and a page for a parent, one
-- named as a slug starting with a digit.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (9001, 1, '2026-06-01 10:00:00', '2026-06-01 10:00:00', '<!-- wp:paragraph --><p>Block</p><!-- /wp:paragraph -->', 'A block', '', 'publish', 'closed', 'closed', '', 'a-block', '', '', '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=9001', 0, 'wp_block', '', 0),
  (9002, 1, '2026-06-01 10:00:00', '2026-06-01 10:00:00', 'On a block', 'On a block', '', 'inherit', 'open', 'closed', '', 'on-a-block', '', '', '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 9001, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/9002.png', 0, 'attachment', 'image/png', 0),
  (9003, 1, '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 'Orphan', '', 'inherit', 'open', 'closed', '', 'orphan', '', '', '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 99999, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/9003.png', 0, 'attachment', 'image/png', 0),
  (9004, 1, '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 'Itself', '', 'inherit', 'open', 'closed', '', 'itself', '', '', '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 9004, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/9004.png', 0, 'attachment', 'image/png', 0),
  (9005, 1, '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 'Nowhere', '', 'inherit', 'open', 'closed', '', 'nowhere', '', '', '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 0, '', 0, 'attachment', 'image/png', 0),
  (9006, 1, '2026-06-01 10:00:00', '2026-06-01 10:00:00', 'A zip', 'Archive', '', 'inherit', 'open', 'closed', '', 'archive', '', '', '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 1, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/archive.zip', 0, 'attachment', 'application/zip', 0),
  (9007, 1, '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 'Twin', '', 'inherit', 'open', 'closed', '', 'twin', '', '', '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/twin.png', 0, 'attachment', 'image/png', 0),
  (9008, 1, '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 'Imported', '', 'inherit', 'open', 'closed', '', 'imported', '', '', '2026-06-01 10:00:00', '2026-06-01 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/imp.png', 0, 'attachment', 'import', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (9001, 9002, '_wp_attached_file', '2026/06/9002.png'),
  (9002, 9003, '_wp_attached_file', '2026/06/9003.png'),
  (9003, 9004, '_wp_attached_file', '2026/06/9004.png'),
  (9004, 9006, '_wp_attached_file', '2026/06/archive.zip'),
  (9005, 9007, '_wp_attached_file', '2026/06/twin.png'),
  (9006, 9008, '_wp_attached_file', '2026/06/imp.png');

INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (9010, 1, '2026-06-02 10:00:00', '2026-06-02 10:00:00', 'Draft', 'Draft post', '', 'draft', 'open', 'open', '', 'draft-post', '', '', '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=9010', 0, 'post', '', 0),
  (9011, 1, '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 'Photo', '', 'inherit', 'open', 'closed', '', 'photo', '', '', '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/photo.png', 0, 'attachment', 'image/png', 0),
  (9012, 1, '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 'Uuid', '', 'inherit', 'open', 'closed', '', '6abcb394-a073-4b11-b7da-c7107ad3b841', '', '', '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/6abcb394-a073-4b11-b7da-c7107ad3b841.png', 0, 'attachment', 'image/png', 0),
  (9013, 1, '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 'Photo on post', '', 'inherit', 'open', 'closed', '', 'photo-on-post', '', '', '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 1, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/photo-on-post.png', 0, 'attachment', 'image/png', 0),
  (9014, 1, '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 'Uuid on post', '', 'inherit', 'open', 'closed', '', '6abcb394-a073-4b11-b7da-c7107ad3b842', '', '', '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 1, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/6abcb394-a073-4b11-b7da-c7107ad3b842.png', 0, 'attachment', 'image/png', 0),
  (9015, 1, '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 'Photo on draft', '', 'inherit', 'open', 'closed', '', 'photo-on-draft', '', '', '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 9010, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/photo-on-draft.png', 0, 'attachment', 'image/png', 0),
  (9016, 1, '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 'Photo on page', '', 'inherit', 'open', 'closed', '', 'photo-on-page', '', '', '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 2, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/photo-on-page.png', 0, 'attachment', 'image/png', 0),
  (9017, 1, '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 'Uuid on page', '', 'inherit', 'open', 'closed', '', '6abcb394-a073-4b11-b7da-c7107ad3b843', '', '', '2026-06-02 10:00:00', '2026-06-02 10:00:00', '', 2, 'http://127.0.0.1:8081/wp-content/uploads/2026/06/6abcb394-a073-4b11-b7da-c7107ad3b843.png', 0, 'attachment', 'image/png', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (9011, 9011, '_wp_attached_file', '2026/06/photo.png'),
  (9012, 9012, '_wp_attached_file', '2026/06/6abcb394-a073-4b11-b7da-c7107ad3b841.png'),
  (9013, 9013, '_wp_attached_file', '2026/06/photo-on-post.png'),
  (9014, 9014, '_wp_attached_file', '2026/06/6abcb394-a073-4b11-b7da-c7107ad3b842.png'),
  (9015, 9015, '_wp_attached_file', '2026/06/photo-on-draft.png'),
  (9016, 9016, '_wp_attached_file', '2026/06/photo-on-page.png'),
  (9017, 9017, '_wp_attached_file', '2026/06/6abcb394-a073-4b11-b7da-c7107ad3b843.png');
