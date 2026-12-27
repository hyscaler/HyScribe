SELECT CONCAT_WS('|', ID, user_login, LEFT(user_pass, 7), user_nicename, user_email, user_activation_key, display_name) FROM wp_users ORDER BY ID;
SELECT CONCAT(user_id, '.', meta_key, '=', meta_value) FROM wp_usermeta WHERE user_id >= 8601 AND meta_key NOT IN ('session_tokens') ORDER BY umeta_id;
