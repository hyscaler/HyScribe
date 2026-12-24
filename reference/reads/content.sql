-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Content reference/reads/golden.sh adds and deletes after, as WordPress
-- would store it: a writer with a site, a profile and a published post and
-- pages, a reader with no posts, an editor, a category under another and an empty one, two
-- tags, one unused, and posts open, protected and private.
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (801, 'writer.one', '', 'writer-one', 'writer@example.test', 'http://writer.example.test', '2026-11-01 00:00:00', '', 0, 'Wren Writer'),
  (802, 'reader', '', 'reader', 'reader@example.test', '', '2026-11-01 00:00:00', '', 0, 'Rae Reader'),
  (803, 'editor.one', '', 'editor-one', 'editor@example.test', '', '2026-11-01 00:00:00', '', 0, 'Eli Editor');
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES
  (801, 801, 'nickname', 'writer.one'), (802, 801, 'wp_capabilities', 'a:1:{s:6:"author";b:1;}'),
  (803, 801, 'wp_user_level', '2'),
  (804, 802, 'nickname', 'reader'), (805, 802, 'wp_capabilities', 'a:1:{s:10:"subscriber";b:1;}'),
  (806, 802, 'wp_user_level', '0'),
  (807, 801, 'description', 'Writes <em>words</em>'), (808, 801, 'facebook', 'https://facebook.example.test/wren'),
  (809, 801, 'twitter', 'wrenwrites'), (810, 801, 'ext_title', 'Wren''s title'),
  (811, 801, 'ext_note_list', 'a:2:{i:0;s:1:"a";s:1:"k";i:5;}'), (812, 801, 'ext_note_broken', 'a:1:{i:0;s:9:"a";}'),
  (813, 801, 'ext_title', 'A second title'),
  (814, 802, 'description', 'Reads'), (815, 802, 'ext_note_a', 'seen'),
  (816, 803, 'nickname', 'editor.one'), (817, 803, 'wp_capabilities', 'a:1:{s:6:"editor";b:1;}'),
  (818, 803, 'wp_user_level', '7');
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (811, 'Parent', 'parent', 0), (812, 'Child', 'child', 0), (813, 'Empty', 'empty', 0),
  (821, 'alpha', 'alpha', 0), (822, 'beta', 'beta', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (811, 811, 'category', 'Above <b>Child</b>', 0, 1), (812, 812, 'category', '', 811, 1),
  (813, 813, 'category', '', 0, 0),
  (821, 821, 'post_tag', 'First', 0, 1), (822, 822, 'post_tag', '', 0, 0);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (831, 801, '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'Written words', 'Written', '', 'publish', 'closed', 'closed', '', 'written', '', '',
   '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=831', 0, 'post', '', 2),
  (832, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', 'Protected words', 'Protected', '', 'publish', 'open', 'closed', 'secret', 'protected', '', '',
   '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=832', 0, 'post', '', 0),
  (833, 801, '2026-11-04 10:00:00', '2026-11-04 10:00:00', 'Private words', 'Private', '', 'private', 'open', 'closed', '', 'private', '', '',
   '2026-11-04 10:00:00', '2026-11-04 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=833', 0, 'post', '', 0),
  (834, 801, '2026-11-02 11:00:00', '2026-11-02 11:00:00', 'Above', 'Above', '', 'publish', 'closed', 'closed', '', 'above', '', '',
   '2026-11-02 11:00:00', '2026-11-02 11:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=834', 0, 'page', '', 0),
  (835, 801, '2026-11-02 12:00:00', '2026-11-02 12:00:00', 'Below', 'Below', '', 'publish', 'closed', 'closed', '', 'below', '', '',
   '2026-11-02 12:00:00', '2026-11-02 12:00:00', '', 834, 'http://127.0.0.1:8081/?page_id=835', 0, 'page', '', 0);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES
  (831, 812, 0), (831, 821, 0), (832, 811, 0), (833, 811, 0);
-- The hierarchy as _get_term_hierarchy() stores it once a category query asks, kept here so
-- a query by categories with their children reads the same stored option under both.
DELETE FROM wp_options WHERE option_name = 'category_children';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('category_children', 'a:1:{i:811;a:1:{i:0;i:812;}}', 'auto');
