-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- reference/rest/own-variations.list's state: the test extension's post
-- types and taxonomies registered.
DELETE FROM wp_options WHERE option_name IN ('ext_catalog', 'active_plugins');
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_catalog', '1', 'on'), ('active_plugins', 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}', 'on');
-- cleanup
UPDATE wp_options SET option_value = 'a:0:{}' WHERE option_name = 'active_plugins';
DELETE FROM wp_options WHERE option_name = 'ext_catalog';
