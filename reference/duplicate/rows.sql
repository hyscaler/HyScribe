SELECT CONCAT_WS('|', ID, post_author, IF(post_date > UTC_TIMESTAMP() - INTERVAL 1 HOUR, 'now', post_date), REPLACE(post_content, CHAR(10), '\\n'), post_title, post_excerpt, post_status, comment_status, ping_status, post_name, post_parent, menu_order, post_type, guid) FROM wp_posts WHERE ID > 8007 ORDER BY ID;
SELECT CONCAT(post_id, '.', meta_key, '=', REPLACE(meta_value, CHAR(10), '\\n')) FROM wp_postmeta WHERE post_id > 8007 ORDER BY meta_id;
SELECT CONCAT(object_id, ':', term_taxonomy_id) FROM wp_term_relationships WHERE object_id > 8007 ORDER BY object_id, term_taxonomy_id;
SELECT CONCAT('count', term_taxonomy_id, '=', count) FROM wp_term_taxonomy ORDER BY term_taxonomy_id;
