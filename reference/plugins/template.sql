-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/values-golden.sh adds to the default install for its
-- template state and deletes after: a post with a "more" mark, a long post
-- for excerpts, and a page of a calendar block.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7311, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00',
    'The first part of a post that runs on for many more words than any excerpt would keep.\n\n<!--more-->\n\nThe second part follows the mark.',
    'More mark', '', 'publish', 'closed', 'closed', '', 'more-mark', '', '', '2026-11-05 10:00:00',
    '2026-11-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7311', 0, 'post', '', 0),
  (7312, 1, '2026-11-04 10:00:00', '2026-11-04 10:00:00',
    '<!-- wp:paragraph -->\n<p>One two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen.</p>\n<!-- /wp:paragraph -->',
    'Long words', '', 'publish', 'closed', 'closed', '', 'long-words', '', '', '2026-11-04 10:00:00',
    '2026-11-04 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7312', 0, 'post', '', 0),
  (7313, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '<!-- wp:calendar /-->', 'Calendar page', '', 'publish',
    'closed', 'closed', '', 'calendar-page', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0,
    'http://127.0.0.1:8081/?page_id=7313', 0, 'page', '', 0);
