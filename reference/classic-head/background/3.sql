-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- One state of Twenty Twenty-One's custom background that
-- reference/classic-head/golden.sh records the head of: an image with values the style does not allow.
DELETE FROM wp_options WHERE option_name = 'theme_mods_twentytwentyone';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('theme_mods_twentytwentyone', 'a:7:{s:16:"background_color";s:6:"d1e4dd";s:16:"background_image";s:55:"http://127.0.0.1:8081/wp-content/uploads/2026/11/bg.png";s:21:"background_position_x";s:8:"sideways";s:21:"background_position_y";s:3:"top";s:15:"background_size";s:4:"tiny";s:17:"background_repeat";s:5:"again";s:21:"background_attachment";s:5:"local";}', 'auto');
