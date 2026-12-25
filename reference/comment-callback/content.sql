-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/comment-callback/golden.sh adds to the default install
-- after reference/theme-tags/content.sql and deletes after: on the first
-- post a comment held for a visitor, a chain of replies deep enough to pass
-- the depth the thread nests to (5), one by a user and one with the empty
-- type comments had before WordPress named them.
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (965, 1, 'Held visitor', 'held@example.test', 'https://held.test/', '127.0.0.1', '2026-11-02 09:00:00',
    '2026-11-02 09:00:00', 'Held <b>bold</b> text and a link http://held.test/page here.', 0, '0', '', 'comment', 0, 0),
  (966, 1, 'Deep', 'deep@example.test', 'https://deep.test/', '127.0.0.1', '2026-11-03 09:00:00',
    '2026-11-03 09:00:00', 'Level three.', 0, '1', '', 'comment', 961, 0),
  (967, 1, 'Deeper', 'deeper@example.test', '', '127.0.0.1', '2026-11-04 09:00:00',
    '2026-11-04 09:00:00', 'Level four.', 0, '1', '', 'comment', 966, 0),
  (968, 1, 'Deepest', 'deepest@example.test', '', '127.0.0.1', '2026-11-05 09:00:00',
    '2026-11-05 09:00:00', 'Level five.', 0, '1', '', 'comment', 967, 0),
  (969, 1, 'Beyond', 'beyond@example.test', '', '127.0.0.1', '2026-11-06 09:00:00',
    '2026-11-06 09:00:00', 'Level six, shown in the fifth.', 0, '1', '', 'comment', 968, 0),
  (970, 1, '', 'admin@example.test', '', '127.0.0.1', '2026-11-07 09:00:00',
    '2026-11-07 09:00:00', 'By the administrator.', 0, '1', '', 'comment', 0, 1),
  (971, 1, 'Old', 'old@example.test', '', '127.0.0.1', '2026-11-08 09:00:00',
    '2026-11-08 09:00:00', 'Typed by none.', 0, '1', '', '', 0, 0);
