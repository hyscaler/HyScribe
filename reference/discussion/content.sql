-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/discussion/golden.sh adds to the default install and
-- deletes after: a page of the blocks that count comments and the legacy
-- comments block, with one comment.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7601, 1, '2026-01-02 10:00:00', '2026-01-02 10:00:00',
    '<!-- wp:post-comments-link /-->\n\n<!-- wp:post-comments-count /-->\n\n<!-- wp:post-comments /-->', 'Counted', '',
    'publish', 'open', 'closed', '', 'counted', '', '', '2026-01-02 10:00:00', '2026-01-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?page_id=7601', 0, 'page', '', 1);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (7601, 7601, 'Ann', 'ann@example.test', '', '', '2026-01-03 10:00:00', '2026-01-03 10:00:00', 'Counted.', 0, '1', '',
    'comment', 0, 0);
