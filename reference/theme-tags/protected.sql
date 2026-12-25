-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/theme-tags/golden.sh adds to the default install and
-- deletes after: a post that asks for a password, with a comment.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (965, 1, '2026-10-21 10:00:00', '2026-10-21 10:00:00', '<p>Secret</p>', 'Guarded', '', 'publish', 'open', 'open',
    'secret', 'guarded', '', '', '2026-10-21 10:00:00', '2026-10-21 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=965', 0, 'post', '', 1);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (963, 965, 'Hidden', 'hidden@example.test', '', '127.0.0.1', '2026-10-28 09:00:00', '2026-10-28 09:00:00',
    'Kept behind the password.', 0, '1', '', 'comment', 0, 0);
