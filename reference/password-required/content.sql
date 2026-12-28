-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/password-required/golden.sh adds to the default install and
-- deletes after: a post behind a password with a comment, both newer than the
-- install's.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7701, 1, '2026-01-02 10:00:00', '2026-01-02 10:00:00',
    '<!-- wp:paragraph -->\n<p>Words behind it.</p>\n<!-- /wp:paragraph -->', 'Locked', '',
    'publish', 'open', 'closed', 'secret', 'locked', '', '', '2026-01-02 10:00:00', '2026-01-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7701', 0, 'post', '', 1);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (7701, 7701, 'Ann', 'ann@example.test', '', '', '2026-01-03 10:00:00', '2026-01-03 10:00:00', 'Said behind it.', 0, '1', '',
    'comment', 0, 0);
