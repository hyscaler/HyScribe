-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What `reference/comment-callback/golden.sh arguments` adds after
-- content.sql and deletes after: replies to a pingback, which a list of
-- comments alone leaves without their parent, a second reply to the first
-- comment, and one to a comment that is gone.
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (972, 1, 'Pinged', 'pinged@example.test', '', '127.0.0.1', '2026-11-09 09:00:00',
    '2026-11-09 09:00:00', 'A reply to a pingback.', 0, '1', '', 'comment', 963, 0),
  (973, 1, 'Again', 'again@example.test', '', '127.0.0.1', '2026-11-10 09:00:00',
    '2026-11-10 09:00:00', 'A reply to that reply.', 0, '1', '', 'comment', 972, 0),
  (974, 1, 'Late', 'late@example.test', '', '127.0.0.1', '2026-11-11 09:00:00',
    '2026-11-11 09:00:00', 'Another reply to the first.', 0, '1', '', 'comment', 1, 0),
  (975, 1, 'Orphan', 'orphan@example.test', '', '127.0.0.1', '2026-11-12 09:00:00',
    '2026-11-12 09:00:00', 'A reply to a comment that is gone.', 0, '1', '', 'comment', 999, 0);
