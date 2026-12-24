-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Over content.sql: one menu at each of five locations.
UPDATE wp_options SET option_value = 'a:1:{s:18:"nav_menu_locations";a:5:{s:7:"primary";i:901;s:3:"two";i:901;s:5:"three";i:901;s:4:"four";i:901;s:4:"five";i:0;}}' WHERE option_name = 'theme_mods_twentytwentyfive';
