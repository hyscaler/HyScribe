-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/duplicate/golden.sh adds to the default install (after
-- reference/rest/users.sql) and deletes after: posts and pages of several
-- people in several statuses, with custom fields, a featured image and
-- terms, for the copies of the Ajax action ext_duplicate.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (8001, 702, '2026-10-01 10:00:00', '2026-10-01 10:00:00', 'Own words <script>alert(1)</script> and <b>bold</b>.', 'Author''s post', 'Short', 'publish', 'open', 'open',
    '', 'authors-post', '', '', '2026-10-01 10:00:00', '2026-10-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=8001', 3, 'post', '', 0),
  (8002, 1, '2026-10-02 10:00:00', '2026-10-02 10:00:00', 'Admin draft.', 'Admin draft', '', 'draft', 'closed', 'closed',
    '', 'admin-draft', '', '', '2026-10-02 10:00:00', '2026-10-02 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=8002', 0, 'post', '', 0),
  (8003, 1, '2026-10-03 10:00:00', '2026-10-03 10:00:00', 'Private words.', 'Admin private', '', 'private', 'closed', 'closed',
    '', 'admin-private', '', '', '2026-10-03 10:00:00', '2026-10-03 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=8003', 0, 'post', '', 0),
  (8005, 1, '2026-10-04 10:00:00', '2026-10-04 10:00:00', 'Hidden parent.', 'Hidden parent', '', 'private', 'closed', 'closed',
    '', 'hidden-parent', '', '', '2026-10-04 10:00:00', '2026-10-04 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=8005', 0, 'page', '', 0),
  (8004, 1, '2026-10-04 11:00:00', '2026-10-04 11:00:00', 'A child page.', 'Child page', '', 'publish', 'closed', 'closed',
    '', 'child-page', '', '', '2026-10-04 11:00:00', '2026-10-04 11:00:00', '', 8005, 'http://127.0.0.1:8081/?page_id=8004', 2, 'page', '', 0),
  (8006, 703, '2026-10-05 10:00:00', '2026-10-05 10:00:00', 'Contributor draft.', 'Contributor draft', '', 'draft', 'open', 'open',
    '', 'contributor-draft', '', '', '2026-10-05 10:00:00', '2026-10-05 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=8006', 0, 'post', '', 0),
  (8007, 1, '2026-10-06 10:00:00', '2026-10-06 10:00:00', '', 'Picture', '', 'inherit', 'open', 'closed',
    '', 'picture', '', '', '2026-10-06 10:00:00', '2026-10-06 10:00:00', '', 0, 'http://127.0.0.1:8081/wp-content/uploads/picture.png', 0, 'attachment', 'image/png', 0);
INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES
  (8001, 'color', 'red'), (8001, 'color', 'blue'), (8001, 'shape', 'it''s "round"'), (8001, '_secret_note', 'hidden'),
  (8001, '_edit_lock', '1:1'), (8001, '_wp_old_slug', 'old'), (8001, '_thumbnail_id', '8007'),
  (8006, 'color', 'green'), (8004, 'weight', '5'), (8007, '_wp_attached_file', '2026/10/picture.png');
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (8801, 'Cats', 'cats', 0), (8802, 'Fresh tag', 'fresh-tag', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (8801, 8801, 'category', '', 0, 1), (8802, 8802, 'post_tag', '', 0, 1);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (8001, 8801, 0), (8001, 8802, 0);
