-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/shop-staff/golden.sh adds for customers.list, after
-- reference/rest/users.sql and once the role ext_customer is there: customers,
-- people who hold that role and more, and a person who may edit and delete
-- users without being an administrator. Their password is the fixture's.
INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered,
  user_activation_key, user_status, display_name)
  SELECT n.id, n.login, u.user_pass, n.login, CONCAT(n.login, '@shop.test'), '', '2026-11-01 00:00:00', CONCAT('key-', n.login), 0, n.login
  FROM wp_users u JOIN (
    SELECT 8601 AS id, 'ann' AS login UNION SELECT 8602, 'bob' UNION SELECT 8603, 'cat'
    UNION SELECT 8604, 'dan' UNION SELECT 8605, 'lead' UNION SELECT 8606, 'eve') n WHERE u.ID = 704;
INSERT INTO wp_usermeta (umeta_id, user_id, meta_key, meta_value) VALUES
  (8601, 8601, 'wp_capabilities', 'a:1:{s:12:"ext_customer";b:1;}'), (8611, 8601, 'wp_user_level', '0'),
  (8602, 8602, 'wp_capabilities', 'a:2:{s:12:"ext_customer";b:1;s:6:"editor";b:1;}'), (8612, 8602, 'wp_user_level', '7'),
  (8603, 8603, 'wp_capabilities', 'a:2:{s:12:"ext_customer";b:1;s:10:"edit_posts";b:1;}'), (8613, 8603, 'wp_user_level', '0'),
  (8604, 8604, 'wp_capabilities', 'a:1:{s:12:"ext_customer";b:1;}'), (8614, 8604, 'wp_user_level', '0'),
  (8605, 8605, 'wp_capabilities', 'a:3:{s:6:"editor";b:1;s:10:"edit_users";b:1;s:12:"delete_users";b:1;}'), (8615, 8605, 'wp_user_level', '7'),
  (8606, 8606, 'wp_capabilities', 'a:1:{s:12:"ext_customer";b:1;}'), (8616, 8606, 'wp_user_level', '0');
