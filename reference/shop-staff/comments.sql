-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/shop-staff/golden.sh adds for comments.list, after
-- reference/rest/users.sql: a product of the administrator's and one of the
-- author's, with reviews approved, held and spam, one of whose kept status
-- is missing, and an ordinary comment and a note.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (8501, 1, '2026-10-01 10:00:00', '2026-10-01 10:00:00', 'Cup.', 'Cup', '', 'publish', 'open', 'closed',
    '', 'cup', '', '', '2026-10-01 10:00:00', '2026-10-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=8501', 0, 'post', '', 2),
  (8502, 702, '2026-10-01 10:00:00', '2026-10-01 10:00:00', 'Hat.', 'Hat', '', 'publish', 'open', 'closed',
    '', 'hat', '', '', '2026-10-01 10:00:00', '2026-10-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=8502', 0, 'post', '', 1);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (8501, 8501, 'Ann', 'ann@example.test', '', '', '2026-10-02 10:00:00', '2026-10-02 10:00:00', 'Good.', 0, '1', '', 'review', 0, 0),
  (8502, 8501, 'Bob', 'bob@example.test', '', '', '2026-10-02 11:00:00', '2026-10-02 11:00:00', 'Bad.', 0, '0', '', 'review', 0, 0),
  (8503, 8501, 'Cat', 'cat@example.test', '', '', '2026-10-02 12:00:00', '2026-10-02 12:00:00', 'Buy.', 0, 'spam', '', 'ext_review', 0, 0),
  (8504, 8501, 'Dan', 'dan@example.test', '', '', '2026-10-02 13:00:00', '2026-10-02 13:00:00', 'Hello.', 0, '1', '', 'comment', 0, 0),
  (8505, 8501, 'Eve', 'eve@example.test', '', '', '2026-10-02 14:00:00', '2026-10-02 14:00:00', 'Note.', 0, '1', '', 'note', 0, 1),
  (8506, 8502, 'Fay', 'fay@example.test', '', '', '2026-10-02 15:00:00', '2026-10-02 15:00:00', 'Warm.', 0, '1', '', 'review', 0, 0);
