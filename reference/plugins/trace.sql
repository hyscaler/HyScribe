-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/trace-golden.sh adds to the default install and
-- deletes after: a post with the archives block, a gallery of one
-- attachment, and a comment; and a post with the legacy comments block and
-- a comment, whose dates and times the legacy comments' template prints.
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
