-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/theme-tags/golden.sh adds to the default install and
-- deletes after for paging.list: six posts titled "Paging post N" (not in date order, with dates of change and menu orders of their own), the
-- first five in a category "Paging", the first with four comments, so the
-- home page, the category, a search and a date archive take several pages
-- of two and the first post several comment pages of one.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (1101, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '<p>One</p>', 'Paging post 3', '', 'publish', 'open', 'open', '', 'paging-one', '', '', '2026-11-10 10:00:00', '2026-11-10 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=1101', 5, 'post', '', 4),
  (1102, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', '<p>Two</p>', 'Paging post 5', '', 'publish', 'open', 'open', '', 'paging-two', '', '', '2026-11-12 10:00:00', '2026-11-12 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=1102', 3, 'post', '', 0),
  (1103, 1, '2026-11-04 10:00:00', '2026-11-04 10:00:00', '<p>Three</p>', 'Paging post 1', '', 'publish', 'open', 'open', '', 'paging-three', '', '', '2026-11-09 10:00:00', '2026-11-09 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=1103', 4, 'post', '', 0),
  (1104, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '<p>Four</p>', 'Paging post 6', '', 'publish', 'open', 'open', '', 'paging-four', '', '', '2026-11-11 10:00:00', '2026-11-11 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=1104', 1, 'post', '', 0),
  (1105, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', '<p>Five</p>', 'Paging post 2', '', 'publish', 'open', 'open', '', 'paging-five', '', '', '2026-11-08 10:00:00', '2026-11-08 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=1105', 2, 'post', '', 0),
  (1106, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '<p>Six</p>', 'Paging post 4', '', 'publish', 'open', 'open', '', 'paging-six', '', '', '2026-11-13 10:00:00', '2026-11-13 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=1106', 6, 'post', '', 0);
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (1101, 'Paging', 'paging', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES (1101, 1101, 'category', '', 0, 5);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES
  (1101, 1101, 0), (1102, 1101, 0), (1103, 1101, 0), (1104, 1101, 0), (1105, 1101, 0),
  (1101, 1, 0), (1102, 1, 0), (1103, 1, 0), (1104, 1, 0), (1105, 1, 0), (1106, 1, 0);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent,
  comment_type, comment_parent, user_id) VALUES
  (1101, 1101, 'First', 'first@example.test', '', '127.0.0.1', '2026-11-06 11:00:00', '2026-11-06 11:00:00', 'One.', 0, '1', '', 'comment', 0, 0),
  (1102, 1101, 'Second', 'second@example.test', '', '127.0.0.1', '2026-11-06 12:00:00', '2026-11-06 12:00:00', 'Two.', 0, '1', '', 'comment', 0, 0),
  (1103, 1101, 'Third', 'third@example.test', '', '127.0.0.1', '2026-11-06 13:00:00', '2026-11-06 13:00:00', 'Three.', 0, '1', '', 'comment', 0, 0),
  (1104, 1101, 'Fourth', 'fourth@example.test', '', '127.0.0.1', '2026-11-06 14:00:00', '2026-11-06 14:00:00', 'Four.', 0, '1', '', 'comment', 0, 0);
UPDATE wp_term_taxonomy SET count = count + 6 WHERE term_taxonomy_id = 1;
