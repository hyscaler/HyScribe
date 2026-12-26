-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Meta rows without a value and without a key, as a plugin may leave them:
-- of a post, a term and a comment.
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (9501, 1, 'total_sales', NULL), (9502, 1, NULL, 'x'), (9503, 1, NULL, NULL), (9504, 1, '_thumbnail_id', NULL);
INSERT INTO wp_termmeta (meta_id, term_id, meta_key, meta_value) VALUES
  (9501, 1, 'order', NULL), (9502, 1, NULL, 'x');
INSERT INTO wp_commentmeta (meta_id, comment_id, meta_key, meta_value) VALUES
  (9501, 1, 'rating', NULL), (9502, 1, NULL, 'x');
