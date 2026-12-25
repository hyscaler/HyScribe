-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- One state of Twenty Twenty-One's custom background that
-- reference/classic-head/golden.sh records the head of: a color that is no hex code.
DELETE FROM wp_options WHERE option_name = 'theme_mods_twentytwentyone';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('theme_mods_twentytwentyone', 'a:1:{s:16:"background_color";s:3:"red";}', 'auto');
