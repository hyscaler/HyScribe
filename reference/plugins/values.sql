-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/values-golden.sh adds to the default install and
-- deletes after, as Appearance > Menus and the editor would store it: a
-- menu "Ext Values" of a page, a custom link with a child and a category;
-- an image attachment as the first post's featured image; a password
-- protected post; and a comment of the administrator's on the first post,
-- whose avatar an extension is told the user's ID of, where the other
-- comment's has an address only; and a page of avatar blocks for users who
-- are not there, with a reaction and a pingback.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7301, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', '', '', 'publish', 'closed', 'closed', '', '7301', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7301', 1, 'nav_menu_item', '', 0),
  (7302, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'Elsewhere', 'Away', 'publish', 'closed', 'closed', '',
    '7302', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7302', 2,
    'nav_menu_item', '', 0),
  (7303, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'Child', '', 'publish', 'closed', 'closed', '', '7303',
    '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7303', 3, 'nav_menu_item',
    '', 0),
  (7304, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', '', '', 'publish', 'closed', 'closed', '', '7304', '', '',
    '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7304', 4, 'nav_menu_item', '', 0),
  (7305, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 'picture', '', 'inherit', 'open', 'closed', '', 'picture',
    '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0,
    'http://127.0.0.1:8081/wp-content/uploads/2026/11/picture.png', 0, 'attachment', 'image/png', 0),
  (7306, 1, '2026-10-30 10:00:00', '2026-10-30 10:00:00', '<!-- wp:paragraph -->\n<p>Hidden words.</p>\n<!-- /wp:paragraph -->',
    'Protected', '', 'publish', 'open', 'open', 'secret', 'protected', '', '', '2026-10-30 10:00:00',
    '2026-10-30 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7306', 0, 'post', '', 0),
  (7307, 1, '2026-10-29 10:00:00', '2026-10-29 10:00:00', '<!-- wp:avatar {"userId":99} /--><!-- wp:avatar {"userId":-99} /--><!-- wp:avatar {"userId":-1} /-->',
    'Avatars', '', 'publish', 'closed', 'closed', '', 'avatars', '', '', '2026-10-29 10:00:00', '2026-10-29 10:00:00', '', 0,
    'http://127.0.0.1:8081/?page_id=7307', 0, 'page', '', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (7301, 7301, '_menu_item_type', 'post_type'),
  (7302, 7301, '_menu_item_menu_item_parent', '0'),
  (7303, 7301, '_menu_item_object_id', '2'),
  (7304, 7301, '_menu_item_object', 'page'),
  (7305, 7301, '_menu_item_target', ''),
  (7306, 7301, '_menu_item_classes', 'a:1:{i:0;s:0:"";}'),
  (7307, 7301, '_menu_item_xfn', ''),
  (7308, 7301, '_menu_item_url', ''),
  (7309, 7302, '_menu_item_type', 'custom'),
  (7310, 7302, '_menu_item_menu_item_parent', '0'),
  (7311, 7302, '_menu_item_object_id', '7302'),
  (7312, 7302, '_menu_item_object', 'custom'),
  (7313, 7302, '_menu_item_target', '_blank'),
  (7314, 7302, '_menu_item_classes', 'a:1:{i:0;s:4:"mine";}'),
  (7315, 7302, '_menu_item_xfn', 'nofollow'),
  (7316, 7302, '_menu_item_url', 'https://example.test/'),
  (7317, 7303, '_menu_item_type', 'custom'),
  (7318, 7303, '_menu_item_menu_item_parent', '7302'),
  (7319, 7303, '_menu_item_object_id', '7303'),
  (7320, 7303, '_menu_item_object', 'custom'),
  (7321, 7303, '_menu_item_target', ''),
  (7322, 7303, '_menu_item_classes', 'a:1:{i:0;s:0:"";}'),
  (7323, 7303, '_menu_item_xfn', ''),
  (7324, 7303, '_menu_item_url', 'https://example.test/child'),
  (7325, 7304, '_menu_item_type', 'taxonomy'),
  (7326, 7304, '_menu_item_menu_item_parent', '0'),
  (7327, 7304, '_menu_item_object_id', '1'),
  (7328, 7304, '_menu_item_object', 'category'),
  (7329, 7304, '_menu_item_target', ''),
  (7330, 7304, '_menu_item_classes', 'a:1:{i:0;s:0:"";}'),
  (7331, 7304, '_menu_item_xfn', ''),
  (7332, 7304, '_menu_item_url', ''),
  (7333, 7305, '_wp_attached_file', '2026/11/picture.png'),
  (7334, 7305, '_wp_attachment_metadata', 'a:6:{s:5:"width";i:1200;s:6:"height";i:800;s:4:"file";s:19:"2026/11/picture.png";s:8:"filesize";i:9000;s:5:"sizes";a:1:{s:6:"medium";a:4:{s:4:"file";s:19:"picture-300x200.png";s:5:"width";i:300;s:6:"height";i:200;s:9:"mime-type";s:9:"image/png";}}s:10:"image_meta";a:0:{}}'),
  (7335, 1, '_thumbnail_id', '7305');
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (7301, 'Ext Values', 'ext-values', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (7301, 7301, 'nav_menu', '', 0, 4);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES
  (7301, 7301, 0), (7302, 7301, 0), (7303, 7301, 0), (7304, 7301, 0), (7306, 1, 0);
UPDATE wp_term_taxonomy SET count = count + 1 WHERE term_taxonomy_id = 1;
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (7301, 1, 'admin', 'admin@example.test', 'http://127.0.0.1:8081', '127.0.0.1', '2026-11-02 10:00:00',
    '2026-11-02 10:00:00', 'A reply by the administrator.', 0, '1', '', 'comment', 0, 1),
  (7302, 7307, 'Ann', 'ann@example.test', '', '127.0.0.1', '2026-11-02 11:00:00', '2026-11-02 11:00:00', '1f44d', 0, '1', '',
    'reaction', 0, 0),
  (7303, 7307, 'Elsewhere', '', 'https://example.test/', '127.0.0.1', '2026-11-02 12:00:00', '2026-11-02 12:00:00',
    'A mention.', 0, '1', '', 'pingback', 0, 0);
