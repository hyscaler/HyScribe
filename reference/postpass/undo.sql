DELETE FROM wp_comments WHERE comment_ID IN (201, 202);
UPDATE wp_posts SET post_password = '', comment_count = 1 WHERE ID = 1;
UPDATE wp_posts SET post_password = '', comment_count = 0 WHERE ID = 2;
UPDATE wp_posts SET comment_status = 'closed' WHERE ID = 2;
