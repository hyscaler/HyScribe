-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/classic-editor/golden.sh adds to the default install for
-- each case, as WordPress would store it: an editor, user 2, and an author,
-- user 3; records of the plugin's classic state (a published one with every
-- box filled, its parent, an empty draft, one scheduled, one pending, one
-- private, one behind a password, one of the author's, one in the Trash and
-- an auto draft), an image, two revisions, two comments; and a product, a
-- lease and a guide page under another.
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (2, 'locker', '', 'locker', 'locker@example.test', '', '2026-11-01 00:00:00', '', 0, 'Lock &amp; Holder'),
  (3, 'writer', '', 'writer', 'writer@example.test', '', '2026-11-01 00:00:00', '', 0, 'Writer');
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES
  (801, 2, 'nickname', 'locker'), (802, 2, 'wp_capabilities', 'a:1:{s:6:"editor";b:1;}'), (803, 2, 'wp_user_level', '7'),
  (804, 3, 'nickname', 'writer'), (805, 3, 'wp_capabilities', 'a:1:{s:6:"author";b:1;}'), (806, 3, 'wp_user_level', '2');
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (970, 'Shirts', 'shirts', 0), (971, 'Summer', 'summer', 0), (972, 'News', 'news', 0), (973, 'Local', 'local', 0),
  (974, 'Tall', 'tall', 0), (975, 'Blue &amp; green', 'blue-green', 0), (976, 'Long sleeves', 'long-sleeves', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (970, 970, 'ext_product_cat', '', 0, 1), (971, 971, 'ext_product_tag', '', 0, 1), (972, 972, 'category', '', 0, 1),
  (973, 973, 'category', '', 972, 1), (974, 974, 'post_tag', '', 0, 1), (975, 975, 'post_tag', '', 0, 1),
  (976, 976, 'ext_product_cat', '', 970, 0);
INSERT INTO wp_options (option_name, option_value, autoload) VALUES
  ('category_children', 'a:1:{i:972;a:1:{i:0;i:973;}}', 'auto'),
  ('ext_product_cat_children', 'a:1:{i:970;a:1:{i:0;i:976;}}', 'auto');
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (1001, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'The first paragraph.\n\nA <strong>second</strong> &amp; last one, "quoted" <a href="http://example.com/?a=1&amp;b=2">there</a>.',
   'First "record" &amp; more', 'Its <em>excerpt</em> &amp; end', 'publish', 'open', 'closed', '', 'first-record', '', 'http://example.com/pinged',
   '2026-11-03 11:12:13', '2026-11-03 11:12:13', '', 1002, 'http://default-install.test/?post_type=ext_record&#038;p=1001', 4, 'ext_record', '', 1),
  (1002, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', 'The shelf.', 'Parent record', '', 'publish', 'closed', 'closed', '', 'parent-record', '', '',
   '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1002', 0, 'ext_record', '', 0),
  (1003, 1, '2026-11-04 10:00:00', '0000-00-00 00:00:00', '', '', '', 'draft', 'open', 'closed', '', '', '', '',
   '2026-11-04 10:00:00', '2026-11-04 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1003', 0, 'ext_record', '', 0),
  (1004, 1, '2099-11-05 10:11:12', '2099-11-05 10:11:12', 'Later.', 'Scheduled record', '', 'future', 'open', 'open', '', 'scheduled-record', '', '',
   '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1004', 0, 'ext_record', '', 0),
  (1005, 3, '2026-11-06 10:00:00', '0000-00-00 00:00:00', 'Wait.', 'Pending record', '', 'pending', 'open', 'closed', '', '', '', '',
   '2026-11-06 10:00:00', '2026-11-06 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1005', 0, 'ext_record', '', 0),
  (1006, 1, '2026-11-07 10:00:00', '2026-11-07 10:00:00', 'Hidden.', 'Private record', '', 'private', 'closed', 'closed', '', 'private-record', '', '',
   '2026-11-07 10:00:00', '2026-11-07 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1006', 0, 'ext_record', '', 0),
  (1007, 1, '2026-11-08 10:00:00', '2026-11-08 10:00:00', 'Locked.', 'Protected record', '', 'publish', 'closed', 'closed', 'open "it"', 'protected-record', '', '',
   '2026-11-08 10:00:00', '2026-11-08 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1007', 0, 'ext_record', '', 0),
  (1008, 3, '2026-11-09 10:00:00', '2026-11-09 10:00:00', 'Theirs.', 'Their record', '', 'publish', 'open', 'closed', '', 'their-record', '', '',
   '2026-11-09 10:00:00', '2026-11-09 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1008', 0, 'ext_record', '', 0),
  (1009, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', 'Gone.', 'Trashed record', '', 'trash', 'open', 'closed', '', 'trashed-record__trashed', '', '',
   '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1009', 0, 'ext_record', '', 0),
  (1010, 1, '2026-11-01 09:00:00', '2026-11-01 09:00:00', '', 'Cover', '', 'inherit', 'open', 'closed', '', 'cover', '', '',
   '2026-11-01 09:00:00', '2026-11-01 09:00:00', '', 0, 'http://default-install.test/wp-content/uploads/2026/11/cover.jpg', 0, 'attachment', 'image/jpeg', 0),
  (1011, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'A blue shirt.', 'Blue Shirt', '', 'publish', 'open', 'closed', '', 'blue-shirt', '', '',
   '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_product&#038;p=1011', 0, 'ext_product', '', 0),
  (1012, 1, '2026-11-11 10:00:00', '2026-11-11 10:00:00', '', 'Floor three', '', 'publish', 'closed', 'closed', '', 'floor-three', '', '',
   '2026-11-11 10:00:00', '2026-11-11 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_lease&#038;p=1012', 2, 'ext_lease', '', 0),
  (1013, 1, '2026-11-12 10:00:00', '2026-11-12 10:00:00', 'How to start.', 'Guide', '', 'publish', 'closed', 'closed', '', 'guide', '', '',
   '2026-11-12 10:00:00', '2026-11-12 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_doc&#038;p=1013', 0, 'ext_doc', '', 0),
  (1014, 1, '2026-11-12 10:00:00', '2026-11-12 10:00:00', 'First steps.', 'Intro', '', 'publish', 'closed', 'closed', '', 'intro', '', '',
   '2026-11-12 10:00:00', '2026-11-12 10:00:00', '', 1013, 'http://default-install.test/?post_type=ext_doc&#038;p=1014', 0, 'ext_doc', '', 0),
  (1015, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'The first paragraph.', 'First record', '', 'inherit', 'closed', 'closed', '', '1001-revision-v1', '', '',
   '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 1001, 'http://default-install.test/?p=1015', 0, 'revision', '', 0),
  (1016, 1, '2026-11-03 11:12:13', '2026-11-03 11:12:13', 'The first paragraph.\n\nA <strong>second</strong> &amp; last one, "quoted" <a href="http://example.com/?a=1&amp;b=2">there</a>.',
   'First "record" &amp; more', 'Its <em>excerpt</em> &amp; end', 'inherit', 'closed', 'closed', '', '1001-revision-v1', '', '',
   '2026-11-03 11:12:13', '2026-11-03 11:12:13', '', 1001, 'http://default-install.test/?p=1016', 0, 'revision', '', 0),
  (1017, 1, '2026-11-13 10:00:00', '0000-00-00 00:00:00', '', 'Auto Draft', '', 'auto-draft', 'open', 'closed', '', '', '', '',
   '2026-11-13 10:00:00', '2026-11-13 10:00:00', '', 0, 'http://default-install.test/?post_type=ext_record&#038;p=1017', 0, 'ext_record', '', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (1001, 1001, '_thumbnail_id', '1010'), (1002, 1001, 'size', 'L'), (1003, 1001, 'colour', 'Blue "sky" &amp; <b>sea</b>'),
  (1004, 1001, '_hidden', 'x'), (1005, 1001, 'list', 'a:1:{i:0;s:1:"a";}'), (1006, 1001, '_edit_last', '2'),
  (1007, 1010, '_wp_attached_file', '2026/11/cover.jpg'),
  (1008, 1010, '_wp_attachment_metadata', 'a:4:{s:5:"width";i:640;s:6:"height";i:480;s:4:"file";s:17:"2026/11/cover.jpg";s:5:"sizes";a:1:{s:9:"thumbnail";a:4:{s:4:"file";s:17:"cover-150x150.jpg";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:10:"image/jpeg";}}}'),
  (1009, 1009, '_wp_trash_meta_status', 'publish'), (1010, 1009, '_wp_trash_meta_time', '1762768800'),
  (1011, 1009, '_wp_desired_post_slug', 'trashed-record');
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES
  (1001, 972, 0), (1001, 973, 0), (1001, 974, 0), (1001, 975, 0), (1011, 970, 0), (1011, 971, 0);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url, comment_author_IP,
  comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent, comment_type, comment_parent, user_id) VALUES
  (1001, 1001, 'Ann', 'ann@example.test', '', '', '2026-11-04 10:00:00', '2026-11-04 10:00:00', 'A fine record.', 0, '1', '', 'comment', 0, 0),
  (1002, 1001, 'Bob', 'bob@example.test', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', 'Held.', 0, '0', '', 'comment', 0, 0);
