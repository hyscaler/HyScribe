-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/private-comments-golden.sh adds and deletes after:
-- on the default install's first post a comment of a type the test plugin
-- keeps private, one more held for moderation by the same author, and a
-- plain held comment of theirs, the post's stored count as WordPress counts
-- it, and a post with the Latest Comments block.
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (7601, 1, 'Shop', 'held@example.test', '', '', '2026-10-28 08:08:15', '2026-10-28 08:08:15', 'Private note', 0, '1', '', 'ext_private', 0, 0),
  (7602, 1, 'Shop', 'held@example.test', '', '', '2026-10-28 08:09:15', '2026-10-28 08:09:15', 'Held private note', 0, '0', '', 'ext_private', 0, 0),
  (7603, 1, 'Shop', 'held@example.test', '', '', '2026-10-28 08:10:15', '2026-10-28 08:10:15', 'Held comment', 0, '0', '', 'comment', 0, 0);
UPDATE wp_posts SET comment_count = 2 WHERE ID = 1;
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_modified, post_modified_gmt, post_content, post_title,
  post_excerpt, post_status, post_name, to_ping, pinged, post_content_filtered, guid) VALUES
  (7604, 1, '2026-10-27 08:00:00', '2026-10-27 08:00:00', '2026-10-27 08:00:00', '2026-10-27 08:00:00', '<!-- wp:latest-comments /-->', 'Latest comments', '', 'publish',
  'latest-comments', '', '', '', 'http://127.0.0.1:8081/?p=7604');
