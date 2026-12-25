-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/trace-golden.sh adds to the default install and
-- deletes after: a post with the archives block, a gallery of one
-- attachment, and a comment; and a post with the legacy comments block and
-- a comment, whose dates and times the legacy comments' template prints;
-- and a post of its own author with the category, legacy widget, embed,
-- image and author blocks, and an Additional CSS post for Twenty Twenty-Five.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7311, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00',
    '<!-- wp:archives {"showPostCounts":true} /-->\n\n<!-- wp:archives {"displayAsDropdown":true} /-->\n\n<!-- wp:archives {"type":"postbypost"} /-->\n\n<!-- wp:shortcode -->\n[gallery ids="7312"]\n<!-- /wp:shortcode -->',
    'Traced', '', 'publish', 'open', 'open', '', 'traced', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7311', 0, 'post', '', 1),
  (7312, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 'traced picture', '', 'inherit', 'open', 'closed', '',
    'traced-picture', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 7311,
    'http://127.0.0.1:8081/wp-content/uploads/2026/11/traced.png', 0, 'attachment', 'image/png', 0),
  (7313, 1, '2026-11-03 11:00:00', '2026-11-03 11:00:00', '<!-- wp:comments {"legacy":true} /-->',
    'Traced comments', '', 'publish', 'open', 'open', '', 'traced-comments', '', '', '2026-11-03 11:00:00',
    '2026-11-03 11:00:00', '', 0, 'http://127.0.0.1:8081/?p=7313', 0, 'post', '', 1);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (7351, 7312, '_wp_attached_file', '2026/11/traced.png'),
  (7352, 7312, '_wp_attachment_metadata', 'a:5:{s:5:"width";i:600;s:6:"height";i:400;s:4:"file";s:18:"2026/11/traced.png";s:8:"filesize";i:900;s:10:"image_meta";a:0:{}}');
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (7311, 7311, 'Visitor', 'visitor@example.test', '', '127.0.0.1', '2026-11-04 09:30:00',
    '2026-11-04 09:30:00', 'A comment.', 0, '1', '', 'comment', 0, 0),
  (7312, 7313, 'Visitor', 'visitor@example.test', '', '127.0.0.1', '2026-11-04 14:45:30',
    '2026-11-04 14:45:30', 'Another comment.', 0, '1', '', 'comment', 0, 0);
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name) VALUES
  (7311, 'traced-author', '', 'traced-author', 'traced@example.test', '', '2026-11-01 10:00:00', '', 0, 'Traced Author');
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES
  (7351, 7311, 'description', 'About the traced author.');
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7314, 7311, '2026-11-05 10:00:00', '2026-11-05 10:00:00',
    '<!-- wp:categories {"showPostCounts":true} /-->\n\n<!-- wp:categories {"showHierarchy":true,"showOnlyTopLevel":true} /-->\n\n<!-- wp:legacy-widget {"idBase":"categories","instance":{"raw":{"title":"Cats","count":1,"hierarchical":0,"dropdown":0}}} /-->\n\n<!-- wp:legacy-widget {"idBase":"tag_cloud","instance":{"raw":{"title":"","taxonomy":"category","count":1}}} /-->\n\n<!-- wp:legacy-widget {"idBase":"custom_html","instance":{"raw":{"title":"","content":"<p>Hi</p>"}}} /-->\n\n<!-- wp:shortcode -->\n[embed]https://embed.test/a[/embed]\n<!-- /wp:shortcode -->\n\n<!-- wp:image {"id":7312,"sizeSlug":"full"} -->\n<figure class="wp-block-image size-full"><img src="http://127.0.0.1:8081/wp-content/uploads/2026/11/traced.png" alt="" class="wp-image-7312"/></figure>\n<!-- /wp:image -->\n\n<!-- wp:post-author {"showBio":true} /-->\n\n<!-- wp:post-author-name /-->\n\n<!-- wp:post-author-biography /-->',
    'Traced more', '', 'publish', 'open', 'open', '', 'traced-more', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7314', 0, 'post', '', 0),
  (7315, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '.traced { color: red; }', 'twentytwentyfive', '', 'publish',
    'closed', 'closed', '', 'twentytwentyfive', '', '', '2026-11-06 10:00:00', '2026-11-06 10:00:00', '.traced { color: red; }', 0,
    'http://127.0.0.1:8081/?p=7315', 0, 'custom_css', '', 0);
