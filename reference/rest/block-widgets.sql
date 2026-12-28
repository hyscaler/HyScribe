-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Widgets of several classes in the sidebars of hs-widgets
-- (reference/package-themes), a widget no class registers and a text widget no
-- sidebar lists, which the first sidebars or widgets request drops and puts
-- among the inactive ones. reference/rest/golden.sh adds this for
-- reference/rest/block-widgets.list.
DELETE FROM wp_options WHERE option_name IN ('sidebars_widgets', 'widget_text', 'widget_search', 'widget_custom_html', 'widget_nav_menu');
INSERT INTO `wp_options` VALUES (9921,'sidebars_widgets','a:4:{s:19:\"wp_inactive_widgets\";a:2:{i:0;s:8:\"search-2\";i:1;s:6:\"gone-3\";}s:9:\"sidebar-1\";a:4:{i:0;s:7:\"block-2\";i:1;s:7:\"block-3\";i:2;s:6:\"text-2\";i:3;s:13:\"custom_html-3\";}s:9:\"sidebar-2\";a:3:{i:0;s:7:\"block-5\";i:1;s:7:\"block-6\";i:2;s:10:\"nav_menu-2\";}s:13:\"array_version\";i:3;}','auto');
INSERT INTO `wp_options` VALUES (9922,'widget_text','a:3:{i:2;a:4:{s:5:\"title\";s:8:\"Say & do\";s:4:\"text\";s:21:\"One\n\nTwo <b>three</b>\";s:6:\"filter\";b:1;s:6:\"visual\";b:1;}i:4;a:3:{s:5:\"title\";s:0:\"\";s:4:\"text\";s:17:\"<!-- old --> text\";s:6:\"filter\";b:0;}s:12:\"_multiwidget\";i:1;}','auto');
INSERT INTO `wp_options` VALUES (9923,'widget_search','a:2:{i:2;a:1:{s:5:\"title\";s:4:\"Find\";}s:12:\"_multiwidget\";i:1;}','auto');
INSERT INTO `wp_options` VALUES (9924,'widget_custom_html','a:2:{i:3;a:2:{s:5:\"title\";s:4:\"Code\";s:7:\"content\";s:8:\"<p>x</p>\";}s:12:\"_multiwidget\";i:1;}','auto');
INSERT INTO `wp_options` VALUES (9925,'widget_nav_menu','a:2:{i:2;a:2:{s:5:\"title\";s:4:\"Menu\";s:8:\"nav_menu\";i:0;}s:12:\"_multiwidget\";i:1;}','auto');
