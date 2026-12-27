SELECT CONCAT_WS('|', ID, user_login, user_email) FROM wp_users ORDER BY ID;
SELECT CONCAT(user_id, '.', meta_key, '=', meta_value) FROM wp_usermeta WHERE user_id >= 8601 AND meta_key NOT IN ('session_tokens') ORDER BY umeta_id;
SELECT CONCAT_WS('|', ID, post_author, post_status, post_name, post_type) FROM wp_posts WHERE ID >= 86010 OR post_author >= 8601 ORDER BY ID;
SELECT CONCAT_WS('|', comment_ID, comment_post_ID, comment_approved, user_id) FROM wp_comments WHERE comment_ID >= 8601 ORDER BY comment_ID;
SELECT CONCAT('user_count=', option_value) FROM wp_options WHERE option_name = 'user_count';
