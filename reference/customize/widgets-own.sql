-- SPDX-License-Identifier: AGPL-3.0-or-later
-- A widget of the test extension in a sidebar beside core's.
UPDATE wp_options SET option_value = 'a:3:{s:19:"wp_inactive_widgets";a:0:{}s:9:"sidebar-1";a:2:{i:0;s:12:"ext_widget-2";i:1;s:6:"text-2";}s:13:"array_version";i:3;}' WHERE option_name = 'sidebars_widgets';
DELETE FROM wp_options WHERE option_name = 'widget_ext_widget';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('widget_ext_widget', 'a:2:{i:2;a:1:{s:5:"title";s:3:"Own";}s:12:"_multiwidget";i:1;}', 'on');
