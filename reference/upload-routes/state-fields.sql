-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/upload-routes/cases-fields.list is recorded over, after
-- state.sql: the test extension active, in the state that registers meta for
-- attachments.
DELETE FROM wp_options WHERE option_name IN ('ext_media', 'active_plugins');
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_media', '1', 'on'), ('active_plugins', 'a:1:{i:0;s:31:"hyscribe-test/hyscribe-test.php";}', 'on');
