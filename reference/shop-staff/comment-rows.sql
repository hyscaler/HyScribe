SELECT CONCAT_WS('|', comment_ID, comment_post_ID, comment_approved, comment_type, comment_parent) FROM wp_comments WHERE comment_ID >= 8501 ORDER BY comment_ID;
SELECT CONCAT(comment_id, '.', meta_key, '=', IF(meta_key = '_wp_trash_meta_time', IF(meta_value > UNIX_TIMESTAMP() - 3600, 'now', meta_value), meta_value)) FROM wp_commentmeta WHERE comment_id >= 8501 ORDER BY meta_id;
SELECT CONCAT('count', ID, '=', comment_count) FROM wp_posts WHERE ID >= 8501 ORDER BY ID;
