SELECT CONCAT_WS('|', user_login, LEFT(user_pass, 7), user_nicename, user_email, user_url, user_activation_key, user_status, display_name, IF(user_registered > UTC_TIMESTAMP() - INTERVAL 1 HOUR, 'now', user_registered)) FROM wp_users WHERE ID > 1 ORDER BY ID;
SELECT CONCAT(u.user_login, '.', m.meta_key, '=', m.meta_value) FROM wp_usermeta m JOIN wp_users u ON u.ID = m.user_id WHERE u.ID > 1 AND m.meta_key <> 'session_tokens' ORDER BY m.umeta_id;
SELECT CONCAT('user_count=', option_value) FROM wp_options WHERE option_name = 'user_count';
