-- SPDX-License-Identifier: AGPL-3.0-or-later
-- State for reference/rest/own-settings.list: ext_layout holds what its
-- schema does not take.
INSERT INTO wp_options (option_name, option_value, autoload) VALUES
  ('ext_layout', 'a:1:{s:4:"rows";i:3;}', 'auto');
-- cleanup
DELETE FROM wp_options WHERE option_name IN ('ext_layout', 'ext_shown', 'ext_unshown');
