-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Over content.sql: a static front page, a posts page and a published privacy
-- policy, a location whose menu is gone, a user who chose the boxes and
-- columns they see.
UPDATE wp_options SET option_value = 'page' WHERE option_name = 'show_on_front';
UPDATE wp_options SET option_value = '2' WHERE option_name = 'page_on_front';
UPDATE wp_options SET option_value = '935' WHERE option_name = 'page_for_posts';
UPDATE wp_options SET option_value = '3' WHERE option_name = 'wp_page_for_privacy_policy';
UPDATE wp_posts SET post_status = 'publish' WHERE ID = 3;
UPDATE wp_posts SET post_password = 'x' WHERE ID = 936;
UPDATE wp_options SET option_value = 'a:1:{s:18:"nav_menu_locations";a:2:{s:7:"primary";i:9999;s:6:"footer";i:902;}}' WHERE option_name = 'theme_mods_twentytwentyfive';
INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES
(1, 'metaboxhidden_nav-menus', 'a:2:{i:0;s:18:"add-post-type-page";i:1;s:12:"add-category";}'),
(1, 'closedpostboxes_nav-menus', 'a:1:{i:0;s:18:"add-post-type-post";}'),
(1, 'managenav-menuscolumnshidden', 'a:1:{i:0;s:3:"xfn";}'),
(1, 'nav_menu_recently_edited', '902');
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('sticky_posts', 'a:1:{i:0;i:1;}', 'auto') ON DUPLICATE KEY UPDATE option_value = VALUES(option_value);
