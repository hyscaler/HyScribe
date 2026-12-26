-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Posts for reference/post-query/golden.sh, no two of one date: a price as
-- text, number and nothing, a day, a time, two rows of one key, categories
-- within one another, tags, two authors and a sticky post. A term's ID is
-- not its term_taxonomy_id. A statement ends its line with `;`.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt,
  post_status, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_type, menu_order) VALUES
  (901, 1, '2026-01-01 10:00:00', '2026-01-01 10:00:00', '', 'Post H', '', 'publish', 'post-h', '', '', '2026-01-01 10:00:00', '2026-01-01 10:00:00', '', 'post', 8),
  (902, 2, '2026-01-02 10:00:00', '2026-01-02 10:00:00', '', 'Post G', '', 'publish', 'post-g', '', '', '2026-01-02 10:00:00', '2026-01-02 10:00:00', '', 'post', 7),
  (903, 1, '2026-01-03 10:00:00', '2026-01-03 10:00:00', '', 'Post F', '', 'publish', 'post-f', '', '', '2026-01-03 10:00:00', '2026-01-03 10:00:00', '', 'post', 6),
  (904, 2, '2026-01-04 10:00:00', '2026-01-04 10:00:00', '', 'Post E', '', 'publish', 'post-e', '', '', '2026-01-04 10:00:00', '2026-01-04 10:00:00', '', 'post', 5),
  (905, 3, '2026-01-05 10:00:00', '2026-01-05 10:00:00', '', 'Post D', '', 'publish', 'post-d', '', '', '2026-01-05 10:00:00', '2026-01-05 10:00:00', '', 'post', 4),
  (906, 1, '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'Post C', '', 'publish', 'post-c', '', '', '2026-01-06 10:00:00', '2026-01-06 10:00:00', '', 'post', 3),
  (907, 2, '2026-01-07 10:00:00', '2026-01-07 10:00:00', '', 'Post B', '', 'draft', 'post-b', '', '', '2026-01-07 10:00:00', '2026-01-07 10:00:00', '', 'post', 2),
  (908, 3, '2026-01-08 10:00:00', '2026-01-08 10:00:00', '', 'Post A', '', 'publish', 'post-a', '', '', '2026-01-08 10:00:00', '2026-01-08 10:00:00', '', 'post', 1);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (901, 901, 'price', '10'), (902, 902, 'price', '9'), (903, 903, 'price', '100'), (904, 904, 'price', '9.5'),
  (905, 905, 'price', '-3'), (906, 906, 'price', 'free'), (907, 907, 'price', '50'),
  (911, 901, 'day', '2026-03-01'), (912, 902, 'day', '20260215'), (913, 903, 'day', '2025-12-31'), (914, 904, 'day', '2026-03-01 08:00:00'),
  (921, 901, 'clock', '10:30:00'), (922, 902, 'clock', '09:15:00'), (923, 903, 'clock', '23:00:00'),
  (931, 901, 'color', 'red'), (932, 901, 'color', 'blue'), (933, 902, 'color', 'Red'), (934, 903, 'color', 'green'), (935, 904, 'color', ''), (936, 905, 'color', 'dark red'),
  (941, 903, 'date', 'b'), (942, 904, 'date', 'c'), (943, 905, 'date', 'a');
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (901, 'News', 'news', 0), (902, 'Local', 'local', 0), (903, 'Sport', 'sport', 0),
  (911, 'Red', 'red', 0), (912, 'Blue', 'blue', 0), (913, 'Green Tea', 'green-tea', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (951, 901, 'category', '', 0, 2), (952, 902, 'category', '', 901, 2), (953, 903, 'category', '', 0, 2),
  (961, 911, 'post_tag', '', 0, 3), (962, 912, 'post_tag', '', 0, 2), (963, 913, 'post_tag', '', 0, 1);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES
  (901, 951, 0), (902, 952, 0), (903, 953, 0), (904, 952, 0), (904, 953, 0), (905, 951, 0), (906, 1, 0), (908, 1, 0),
  (901, 961, 0), (901, 962, 0), (902, 961, 0), (903, 962, 0), (905, 961, 0), (906, 963, 0);
DELETE FROM wp_options WHERE option_name IN ('category_children', 'sticky_posts');
INSERT INTO wp_options (option_name, option_value, autoload) VALUES
  ('category_children', 'a:1:{i:901;a:1:{i:0;i:902;}}', 'auto'), ('sticky_posts', 'a:1:{i:0;i:905;}', 'auto');
