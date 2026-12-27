-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/compose-golden.sh adds to the default install and
-- deletes after: posts whose blocks render their inner blocks once for each
-- post they list, one of them inside another, the posts listed (a draft, a
-- private one and one with a password among them), and blocks whose data
-- the plugin's filter changes.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7711, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:hyscribe-test/each {"ids":[7712,1,7713,7714,7716,99999],"text":"\\u003c!\\u002d\\u002d wp:paragraph \\u002d\\u002d\\u003e\\u003cp\\u003eOwn\\u003c/p\\u003e\\u003c!\\u002d\\u002d /wp:paragraph \\u002d\\u002d\\u003e\\u003c!\\u002d\\u002d wp:hyscribe-test/card {\\u0022label\\u0022:\\u0022text\\u0022} /\\u002d\\u002d\\u003e\\u003c!\\u002d\\u002d wp:post-title /\\u002d\\u002d\\u003e","tools":true,"align":"wide","backgroundColor":"accent-1","fontSize":"large","style":{"elements":{"link":{"color":{"text":"#00ff00"}}},"spacing":{"padding":{"top":"10px"}}}} -->\n<!-- wp:post-title {"isLink":true} /-->\n<!-- wp:post-excerpt /-->\n<!-- wp:hyscribe-test/card {"label":"item"} -->\n<!-- wp:paragraph -->\n<p>In</p>\n<!-- /wp:paragraph -->\n<!-- /wp:hyscribe-test/card -->\n<!-- wp:paragraph {"style":{"elements":{"link":{"color":{"text":"#ff0000"}}}}} -->\n<p class="has-link-color">A <a href="#a">link</a></p>\n<!-- /wp:paragraph -->\n<!-- wp:group {"layout":{"type":"flex"}} -->\n<div class="wp-block-group"><!-- wp:paragraph -->\n<p>Flex</p>\n<!-- /wp:paragraph --></div>\n<!-- /wp:group -->\n<!-- /wp:hyscribe-test/each -->',
    'Each', '', 'publish', 'closed', 'closed', '', 'each', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7711', 0, 'post', '', 0),
  (7712, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:paragraph -->\n<p>Words of the listed post</p>\n<!-- /wp:paragraph -->',
    'Listed & <b>shown</b>', '', 'publish', 'closed', 'closed', '', 'listed', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7712', 0, 'post', '', 0),
  (7713, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:paragraph -->\n<p>Draft words</p>\n<!-- /wp:paragraph -->',
    'Draft', '', 'draft', 'closed', 'closed', '', 'draft', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7713', 0, 'post', '', 0),
  (7714, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:paragraph -->\n<p>Locked words</p>\n<!-- /wp:paragraph -->',
    'Locked', '', 'publish', 'closed', 'closed', 'secret', 'locked', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7714', 0, 'post', '', 0),
  (7715, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:hyscribe-test/each {"ids":[7712,1],"text":"\\u003c!\\u002d\\u002d wp:hyscribe-test/card {\\u0022label\\u0022:\\u0022after\\u0022} /\\u002d\\u002d\\u003e"} -->\n<!-- wp:hyscribe-test/card {"label":"outer"} /-->\n<!-- wp:hyscribe-test/each {"ids":[1]} -->\n<!-- wp:hyscribe-test/card {"label":"inner"} /-->\n<!-- wp:post-title /-->\n<!-- /wp:hyscribe-test/each -->\n<!-- wp:post-title /-->\n<!-- /wp:hyscribe-test/each -->',
    'Nested', '', 'publish', 'closed', 'closed', '', 'nested', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7715', 0, 'post', '', 0),
  (7716, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:paragraph -->\n<p>Private words</p>\n<!-- /wp:paragraph -->',
    'Private', '', 'private', 'closed', 'closed', '', 'private', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7716', 0, 'post', '', 0),
  (7717, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:hyscribe-test/card {"label":"data"} -->\n<!-- wp:hyscribe-test/card {"label":"data"} /-->\n<!-- wp:paragraph {"className":"swap"} -->\n<p class="swap">Inner</p>\n<!-- /wp:paragraph -->\n<!-- /wp:hyscribe-test/card -->\n<!-- wp:paragraph {"className":"swap"} -->\n<p class="swap">Root</p>\n<!-- /wp:paragraph -->\n<!-- wp:hyscribe-test/each {"ids":[7712]} -->\n<!-- wp:hyscribe-test/card {"label":"data"} /-->\n<!-- /wp:hyscribe-test/each -->',
    'Data', '', 'publish', 'closed', 'closed', '', 'data', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7717', 0, 'post', '', 0),
  (7718, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:hyscribe-test/each {"ids":[],"className":"own"} -->\n<!-- wp:post-title /-->\n<!-- /wp:hyscribe-test/each -->',
    'Empty', '', 'publish', 'closed', 'closed', '', 'empty', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7718', 0, 'post', '', 0);
