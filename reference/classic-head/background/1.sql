-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- One state of Twenty Twenty-One's custom background that
-- reference/classic-head/golden.sh records the head of: a full set of mods.
DELETE FROM wp_options WHERE option_name = 'theme_mods_twentytwentyone';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('theme_mods_twentytwentyone', 'a:7:{s:16:"background_color";s:6:"ffffff";s:16:"background_image";s:55:"http://127.0.0.1:8081/wp-content/uploads/2026/11/bg.png";s:21:"background_position_x";s:6:"center";s:21:"background_position_y";s:6:"bottom";s:15:"background_size";s:5:"cover";s:17:"background_repeat";s:9:"no-repeat";s:21:"background_attachment";s:5:"fixed";}', 'auto');
