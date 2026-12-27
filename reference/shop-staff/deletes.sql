-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What the customers of customers.sql wrote, for deletes.list: a post, a
-- page and a draft each of ann and dan, a comment and a user meta of each.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_type)
  SELECT u.ID * 10 + n.n, u.ID, '2026-11-02 00:00:00', '2026-11-02 00:00:00', '', CONCAT(u.user_login, n.n), '', n.status,
    CONCAT(u.user_login, '-', n.n), '', '', '2026-11-02 00:00:00', '2026-11-02 00:00:00', '', n.type
  FROM wp_users u JOIN (SELECT 1 AS n, 'publish' AS status, 'post' AS type UNION SELECT 2, 'publish', 'page'
    UNION SELECT 3, 'draft', 'post') n WHERE u.ID IN (8601, 8604);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_date, comment_date_gmt,
  comment_content, comment_approved, comment_type, user_id)
  SELECT u.ID, 1, u.user_login, u.user_email, '2026-11-02 00:00:00', '2026-11-02 00:00:00', 'Fine', '1', 'comment', u.ID
  FROM wp_users u WHERE u.ID IN (8601, 8604);
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES (8621, 8601, 'billing_city', 'Bern'), (8624, 8604, 'billing_city', 'Basel');
