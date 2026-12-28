-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/interactivity-golden.sh adds to the default install
-- and deletes after: a post with two of the test extension's interactive
-- blocks, a post with one, a post with two whose state is derived, and a post
-- with core's accordion.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7711, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00',
    '<!-- wp:hyscribe-test/live /-->\n<!-- wp:paragraph -->\n<p>Between</p>\n<!-- /wp:paragraph -->\n<!-- wp:hyscribe-test/live /-->',
    'Live', '', 'publish', 'open', 'open', '', 'live', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7711', 0, 'post', '', 0),
  (7712, 1, '2026-11-03 11:00:00', '2026-11-03 11:00:00',
    '<!-- wp:hyscribe-test/live /-->',
    'Once', '', 'publish', 'open', 'open', '', 'once', '', '', '2026-11-03 11:00:00', '2026-11-03 11:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7712', 0, 'post', '', 0),
  (7713, 1, '2026-11-03 12:00:00', '2026-11-03 12:00:00',
    '<!-- wp:hyscribe-test/live {"derived":true} /-->\n<!-- wp:hyscribe-test/live {"derived":true} /-->',
    'Derived', '', 'publish', 'open', 'open', '', 'derived', '', '', '2026-11-03 12:00:00', '2026-11-03 12:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7713', 0, 'post', '', 0),
  (7714, 1, '2026-11-03 13:00:00', '2026-11-03 13:00:00',
    '<!-- wp:accordion --><div role="group" class="wp-block-accordion"><!-- wp:accordion-item --><div class="wp-block-accordion-item"><!-- wp:accordion-heading --><h3 class="wp-block-accordion-heading"><button class="wp-block-accordion-heading__toggle"><span class="wp-block-accordion-heading__toggle-title">Shut</span><span class="wp-block-accordion-heading__toggle-icon" aria-hidden="true">+</span></button></h3><!-- /wp:accordion-heading --><!-- wp:accordion-panel --><div role="region" class="wp-block-accordion-panel"><!-- wp:paragraph --><p>Answer</p><!-- /wp:paragraph --></div><!-- /wp:accordion-panel --></div><!-- /wp:accordion-item --><!-- wp:accordion-item {"openByDefault":true} --><div class="wp-block-accordion-item"><!-- wp:accordion-heading --><h3 class="wp-block-accordion-heading"><button class="wp-block-accordion-heading__toggle"><span class="wp-block-accordion-heading__toggle-title">Open</span><span class="wp-block-accordion-heading__toggle-icon" aria-hidden="true">+</span></button></h3><!-- /wp:accordion-heading --><!-- wp:accordion-panel --><div role="region" class="wp-block-accordion-panel"><!-- wp:paragraph --><p>Answer</p><!-- /wp:paragraph --></div><!-- /wp:accordion-panel --></div><!-- /wp:accordion-item --></div><!-- /wp:accordion -->',
    'Accordion', '', 'publish', 'open', 'open', '', 'accordion', '', '', '2026-11-03 13:00:00', '2026-11-03 13:00:00', '', 0,
    'http://127.0.0.1:8081/?p=7714', 0, 'post', '', 0);
