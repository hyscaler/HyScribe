-- The protected posts of reference/postpass/golden.sh: the default install's
-- post 1 and sample page 2, both with the password pw, and a second
-- approved comment on each (IDs 201 and 202, fixed dates), the page's
-- comments open. golden.sh runs undo.sql after.
UPDATE wp_posts SET post_password = 'pw' WHERE ID IN (1, 2);
UPDATE wp_posts SET comment_status = 'open', comment_count = 1 WHERE ID = 2;
UPDATE wp_posts SET comment_count = 2 WHERE ID = 1;
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url, comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent, comment_type, comment_parent, user_id) VALUES
(201, 1, 'Ann', 'ann@example.test', '', '', '2026-10-27 09:00:00', '2026-10-27 09:00:00', 'A comment on the protected post.', 0, '1', '', 'comment', 0, 0),
(202, 2, 'Bob', 'bob@example.test', '', '', '2026-10-27 09:10:00', '2026-10-27 09:10:00', 'A comment on the protected page.', 0, '1', '', 'comment', 0, 0);
