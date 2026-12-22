-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/blocks-golden.sh adds to the default install and
-- deletes after: posts holding the test extension's card block, one nested
-- in another with a paragraph between, and a page with a query loop of its
-- own around a card.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7701, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00',
    '<!-- wp:hyscribe-test/card {"label":"outer"} -->\n<!-- wp:paragraph -->\n<p>Between</p>\n<!-- /wp:paragraph -->\n<!-- wp:hyscribe-test/card {"label":"inner"} /-->\n<!-- /wp:hyscribe-test/card -->',
    'Cards', '', 'publish', 'open', 'open', '', 'cards', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7701', 0, 'post', '', 0),
  (7702, 1, '2026-11-02 11:00:00', '2026-11-02 11:00:00',
    '<!-- wp:query {"queryId":7,"query":{"perPage":2,"pages":0,"offset":0,"postType":"post","order":"desc","orderBy":"date","inherit":false}} -->\n<div class="wp-block-query"><!-- wp:post-template -->\n<!-- wp:hyscribe-test/card {"label":"in-loop"} /-->\n<!-- /wp:post-template --></div>\n<!-- /wp:query -->',
    'Loop', '', 'publish', 'open', 'open', '', 'loop', '', '', '2026-11-02 11:00:00', '2026-11-02 11:00:00', '', 0,
    'http://127.0.0.1:8081/?page_id=7702', 0, 'page', '', 0),
  (7703, 1, '2026-11-02 12:00:00', '2026-11-02 12:00:00',
    '<!-- wp:hyscribe-test/card {"label":"add"} -->\n<!-- wp:hyscribe-test/card {"label":"add"} /-->\n<!-- /wp:hyscribe-test/card -->',
    'Add', '', 'publish', 'open', 'open', '', 'add', '', '', '2026-11-02 12:00:00', '2026-11-02 12:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7703', 0, 'post', '', 0),
  (7704, 1, '2026-11-02 12:00:00', '2026-11-02 12:00:00',
    '<!-- wp:hyscribe-test/card {"label":"drop"} -->\n<!-- wp:hyscribe-test/card {"label":"drop"} /-->\n<!-- /wp:hyscribe-test/card -->',
    'Drop', '', 'publish', 'open', 'open', '', 'drop', '', '', '2026-11-02 12:00:00', '2026-11-02 12:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7704', 0, 'post', '', 0),
  (7705, 1, '2026-11-02 12:00:00', '2026-11-02 12:00:00',
    '<!-- wp:hyscribe-test/card {"label":"top"} -->\n<!-- wp:hyscribe-test/card {"label":"change"} -->\n<!-- wp:hyscribe-test/card {"label":"leaf"} /-->\n<!-- /wp:hyscribe-test/card -->\n<!-- /wp:hyscribe-test/card -->',
    'Change', '', 'publish', 'open', 'open', '', 'change', '', '', '2026-11-02 12:00:00', '2026-11-02 12:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7705', 0, 'post', '', 0);
