-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/block-assets-golden.sh adds to the default install
-- and deletes after: a post with the test extension's block of assets, one
-- with it replaced in a group by `pre_render_block`, one with it replaced at
-- the top, one without it, and one with its block of asset files.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7801, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00',
    '<!-- wp:hyscribe-test/assets {"label":"one"} -->\n<div class="ext-ba">one</div>\n<!-- /wp:hyscribe-test/assets -->',
    'Assets', '', 'publish', 'open', 'open', '', 'assets', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7801', 0, 'post', '', 0),
  (7802, 1, '2026-11-03 11:00:00', '2026-11-03 11:00:00',
    '<!-- wp:group -->\n<div class="wp-block-group"><!-- wp:hyscribe-test/assets {"label":"replaced"} -->\n<div class="ext-ba">replaced</div>\n<!-- /wp:hyscribe-test/assets --></div>\n<!-- /wp:group -->',
    'Replaced', '', 'publish', 'open', 'open', '', 'replaced', '', '', '2026-11-03 11:00:00', '2026-11-03 11:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7802', 0, 'post', '', 0),
  (7803, 1, '2026-11-03 12:00:00', '2026-11-03 12:00:00',
    '<!-- wp:hyscribe-test/assets {"label":"replaced"} /-->',
    'Top', '', 'publish', 'open', 'open', '', 'top', '', '', '2026-11-03 12:00:00', '2026-11-03 12:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7803', 0, 'post', '', 0),
  (7804, 1, '2026-11-03 13:00:00', '2026-11-03 13:00:00',
    '<!-- wp:paragraph -->\n<p>Plain</p>\n<!-- /wp:paragraph -->',
    'Plain', '', 'publish', 'open', 'open', '', 'plain', '', '', '2026-11-03 13:00:00', '2026-11-03 13:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7804', 0, 'post', '', 0),
  (7805, 1, '2026-11-03 14:00:00', '2026-11-03 14:00:00',
    '<!-- wp:hyscribe-test/data -->\n<div class="ext-ba">data</div>\n<!-- /wp:hyscribe-test/data -->',
    'Data', '', 'publish', 'open', 'open', '', 'data', '', '', '2026-11-03 14:00:00', '2026-11-03 14:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7805', 0, 'post', '', 0);
