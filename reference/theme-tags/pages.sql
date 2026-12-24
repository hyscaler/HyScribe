-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/theme-tags/golden.sh adds to the default install and
-- deletes after: pages in three levels, an untitled one and one with a
-- later modified date, for the page list tags.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (970, 1, '2026-09-01 10:00:00', '2026-09-01 10:00:00', '<p>Top</p>', 'Top level', '', 'publish', 'closed', 'closed',
    '', 'top-level', '', '', '2026-11-05 08:00:00', '2026-11-05 08:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=970', 5, 'page', '', 0),
  (971, 1, '2026-09-02 10:00:00', '2026-09-02 10:00:00', '<p>Child</p>', 'Child & "page"', '', 'publish', 'closed', 'closed',
    '', 'child-page', '', '', '2026-09-02 10:00:00', '2026-09-02 10:00:00', '', 970, 'http://127.0.0.1:8081/?page_id=971', 1, 'page', '', 0),
  (972, 1, '2026-09-03 10:00:00', '2026-09-03 10:00:00', '<p>Grandchild</p>', 'Grandchild', '', 'publish', 'closed', 'closed',
    '', 'grandchild', '', '', '2026-09-03 10:00:00', '2026-09-03 10:00:00', '', 971, 'http://127.0.0.1:8081/?page_id=972', 0, 'page', '', 0),
  (973, 1, '2026-09-04 10:00:00', '2026-09-04 10:00:00', '<p>None</p>', '', '', 'publish', 'closed', 'closed',
    '', 'untitled', '', '', '2026-09-04 10:00:00', '2026-09-04 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=973', 9, 'page', '', 0),
  (974, 1, '2026-09-05 10:00:00', '2026-09-05 10:00:00', '<p>Another</p>', 'Another top', '', 'publish', 'closed', 'closed',
    '', 'another-top', '', '', '2026-09-05 10:00:00', '2026-09-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=974', 5, 'page', '', 0);
