-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- One state of Twenty Twenty-One's custom background that
-- reference/classic-head/golden.sh records the head of: an image with no scheme, which gains the request's.
DELETE FROM wp_options WHERE option_name = 'theme_mods_twentytwentyone';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('theme_mods_twentytwentyone', 'a:2:{s:16:"background_color";s:6:"d1e4dd";s:16:"background_image";s:25:"//cdn.example.test/bg.png";}', 'auto');
