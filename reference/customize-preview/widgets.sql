-- SPDX-License-Identifier: AGPL-3.0-or-later
-- The widgets reference/customize-preview/widgets-golden.sh previews over.
UPDATE wp_options SET option_value = 'a:4:{s:19:"wp_inactive_widgets";a:1:{i:0;s:6:"meta-9";}s:9:"sidebar-1";a:2:{i:0;s:6:"text-2";i:1;s:13:"custom_html-2";}s:9:"sidebar-2";a:0:{}s:13:"array_version";i:3;}' WHERE option_name = 'sidebars_widgets';
UPDATE wp_options SET option_value = 'a:2:{i:2;a:4:{s:5:"title";s:3:"One";s:4:"text";s:5:"First";s:6:"filter";b:0;s:6:"visual";b:0;}s:12:"_multiwidget";i:1;}' WHERE option_name = 'widget_text';
UPDATE wp_options SET option_value = 'a:2:{i:2;a:2:{s:5:"title";s:0:"";s:7:"content";s:11:"<b>Html</b>";}s:12:"_multiwidget";i:1;}' WHERE option_name = 'widget_custom_html';
