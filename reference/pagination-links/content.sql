-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- A page of a query that does not inherit the page's own: two posts a page
-- and its previous, numbers and next blocks, which page by `query-7-page`.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, post_name, to_ping, pinged, post_content_filtered, post_type, post_mime_type, post_parent, guid) VALUES
(9001, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '<!-- wp:query {"queryId":7,"query":{"perPage":2,"pages":0,"offset":0,"postType":"post","order":"desc","orderBy":"date","inherit":false}} --><div class="wp-block-query"><!-- wp:post-template --><!-- wp:post-title /--><!-- /wp:post-template --><!-- wp:query-pagination --><!-- wp:query-pagination-previous /--><!-- wp:query-pagination-numbers /--><!-- wp:query-pagination-next /--><!-- /wp:query-pagination --></div><!-- /wp:query -->', 'Own pages', '', 'publish', 'own-pages', '', '', '', 'page', '', 0, 'http://127.0.0.1:8081/?page_id=9001');
