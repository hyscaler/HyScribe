-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/global-golden.sh adds to the default install and
-- deletes after: two posts, a page and a text attachment without an excerpt,
-- whose excerpts the plugin the test extension stands in for ends with the ID,
-- title and link of the post it is made for.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7411, 1, '2026-10-11 10:00:00', '2026-10-11 10:00:00', 'One two three four five six seven', 'Alpha', '',
    'publish', 'closed', 'closed', '', 'alpha', '', '', '2026-10-11 10:00:00', '2026-10-11 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7411', 0, 'post', '', 0),
  (7412, 1, '2026-10-12 10:00:00', '2026-10-12 10:00:00', 'Eight nine ten eleven twelve', 'Beta', '',
    'publish', 'closed', 'closed', '', 'beta', '', '', '2026-10-12 10:00:00', '2026-10-12 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7412', 0, 'post', '', 0),
  (7413, 1, '2026-10-13 10:00:00', '2026-10-13 10:00:00', 'Gamma delta epsilon zeta eta', 'Gamma', '', 'inherit',
    'closed', 'closed', '', 'gamma', '', '', '2026-10-13 10:00:00', '2026-10-13 10:00:00', '', 0,
    'http://127.0.0.1:8081/wp-content/uploads/2026/10/gamma.txt', 0, 'attachment', 'text/plain', 0),
  (7414, 1, '2026-10-14 10:00:00', '2026-10-14 10:00:00', 'Theta iota kappa lambda mu', 'Delta', '', 'publish',
    'closed', 'closed', '', 'delta', '', '', '2026-10-14 10:00:00', '2026-10-14 10:00:00', '', 0,
    'http://127.0.0.1:8081/?page_id=7414', 0, 'page', '', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (7411, 7413, '_wp_attached_file', '2026/10/gamma.txt'),
  (7412, 7413, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";i:12;}');
