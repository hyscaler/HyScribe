-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/templates-golden.sh adds to the default install and
-- deletes after: a published post of the type ext_product, two pages (the shop
-- 7502 and the cart 7503), and the widgets of the sidebar sidebar-1: the extension's widget as instance 2, a widget
-- of a plugin that is not there, and the instance the widget prints.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7501, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', 'A gadget.', 'Gadget', '', 'publish', 'closed', 'closed', '',
    'gadget', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7501', 0,
    'ext_product', '', 0),
  (7502, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', 'The shop.', 'Shop', '', 'publish', 'closed', 'closed', '',
    'shop', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=7502', 0,
    'page', '', 0),
  (7503, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', 'The cart.', 'Cart', '', 'publish', 'closed', 'closed', '',
    'cart', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=7503', 0,
    'page', '', 0);
UPDATE wp_options SET option_value = 'a:2:{s:9:"sidebar-1";a:2:{i:0;s:12:"ext_widget-2";i:1;s:10:"ext_gone-3";}s:13:"array_version";i:3;}'
  WHERE option_name = 'sidebars_widgets';
INSERT INTO wp_options (option_name, option_value, autoload) VALUES
  ('widget_ext_widget', 'a:2:{i:2;a:2:{s:5:"title";s:3:"Hey";s:5:"count";i:3;}s:12:"_multiwidget";i:1;}', 'auto');
