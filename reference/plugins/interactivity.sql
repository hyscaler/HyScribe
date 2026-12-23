-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/interactivity-golden.sh adds to the default install
-- and deletes after: a post with two of the test extension's interactive
-- blocks, and a post with one.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7711, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00',
    '<!-- wp:hyscribe-test/live /-->\n<!-- wp:paragraph -->\n<p>Between</p>\n<!-- /wp:paragraph -->\n<!-- wp:hyscribe-test/live /-->',
    'Live', '', 'publish', 'open', 'open', '', 'live', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7711', 0, 'post', '', 0),
  (7712, 1, '2026-11-03 11:00:00', '2026-11-03 11:00:00',
    '<!-- wp:hyscribe-test/live /-->',
    'Once', '', 'publish', 'open', 'open', '', 'once', '', '', '2026-11-03 11:00:00', '2026-11-03 11:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7712', 0, 'post', '', 0);
