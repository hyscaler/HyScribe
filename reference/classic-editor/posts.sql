-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/classic-editor/golden.sh posts adds over content.sql: its
-- records as posts, the parent, the lease and the guides as pages, and a post
-- made of blocks, one of classic text with a format, a page's draft and its
-- auto draft, and an author's draft.
UPDATE wp_posts SET post_type = 'post', post_parent = 0, menu_order = 0, guid = CONCAT('http://default-install.test/?p=', ID) WHERE post_type = 'ext_record';
UPDATE wp_posts SET post_type = 'page', guid = CONCAT('http://default-install.test/?page_id=', ID) WHERE ID IN (1002, 1012, 1013, 1014);
UPDATE wp_posts SET post_parent = 1002, post_content = 'Up the stairs.' WHERE ID = 1012;
UPDATE wp_posts SET post_type = 'post', guid = 'http://default-install.test/?p=1011', post_content = '<!-- wp:paragraph {"align":"center","style":{"color":{"text":"#123456"}}} -->\n<p class="has-text-align-center">One &amp; two "three"<br>four</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:html -->\n<b>Own</b>\n<!-- /wp:html -->\n\n<!-- wp:latest-posts {"postsToShow":3} /-->' WHERE ID = 1011;
DELETE FROM wp_term_relationships WHERE object_id = 1011;
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (977, 'post-format-aside', 'post-format-aside', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES (977, 977, 'post_format', '', 0, 1);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (1011, 972, 0), (1021, 972, 0), (1021, 977, 0);
UPDATE wp_term_taxonomy SET count = 3 WHERE term_taxonomy_id = 972;
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (1021, 1, '2026-11-14 10:00:00', '2026-11-14 10:00:00', 'First line\nbroken\n\n<!--more-->\n\n<ul>\n<li>One</li>\n</ul>\n\n&nbsp;\n\nhttp://example.com/video\n\n<pre>a\n\nb &lt; c</pre>',
   'Classic text', '', 'publish', 'open', 'open', '', 'classic-text', '', '', '2026-11-14 10:00:00', '2026-11-14 10:00:00', '', 0, 'http://default-install.test/?p=1021', 0, 'post', '', 0),
  (1022, 1, '2026-11-15 10:00:00', '0000-00-00 00:00:00', 'Half.', 'Draft page', '', 'draft', 'closed', 'closed', '', '', '', '', '2026-11-15 10:00:00', '2026-11-15 10:00:00', '', 0, 'http://default-install.test/?page_id=1022', 0, 'page', '', 0),
  (1023, 1, '2026-11-16 10:00:00', '0000-00-00 00:00:00', '', 'Auto Draft', '', 'auto-draft', 'closed', 'closed', '', '', '', '', '2026-11-16 10:00:00', '2026-11-16 10:00:00', '', 0, 'http://default-install.test/?page_id=1023', 0, 'page', '', 0),
  (1024, 3, '2026-11-17 10:00:00', '0000-00-00 00:00:00', 'Mine.', 'Their draft', '', 'draft', 'open', 'open', '', '', '', '', '2026-11-17 10:00:00', '2026-11-17 10:00:00', '', 0, 'http://default-install.test/?p=1024', 0, 'post', '', 0);
