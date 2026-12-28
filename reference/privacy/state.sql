-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- The rows reference/privacy/golden.sh records after each request and
-- crates/hyscribe-http/src/admin/privacy/tests.rs reads the same way, a
-- text a row: the requests, their meta, the persons' comments, and how many
-- of the many comments keep their address, and what the test extension's
-- eraser kept. Times written now are `now`.
SELECT CONCAT_WS('|', 'request', ID, post_status, post_title, post_name, post_password, post_content, post_author,
  IF(post_modified = '2026-10-28 08:00:00', 'old', 'now')) AS line FROM wp_posts WHERE ID BETWEEN 7701 AND 7717
UNION ALL (SELECT CONCAT_WS('|', 'meta', post_id, meta_key,
  IF(meta_key LIKE '%_timestamp', 'now', meta_value)) FROM wp_postmeta WHERE post_id BETWEEN 7701 AND 7717)
UNION ALL (SELECT CONCAT_WS('|', 'comment', comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url,
  comment_author_IP, comment_date, comment_content, comment_approved, comment_agent, comment_type, comment_parent, user_id)
  FROM wp_comments WHERE comment_ID BETWEEN 7801 AND 7807)
UNION ALL (SELECT CONCAT_WS('|', 'bulk', comment_author, comment_author_email, comment_author_IP, comment_agent, COUNT(*))
  FROM wp_comments WHERE comment_ID > 7807 GROUP BY comment_author, comment_author_email, comment_author_IP, comment_agent)
UNION ALL (SELECT CONCAT_WS('|', 'option', option_name, option_value) FROM wp_options WHERE option_name = 'ext_ran')
