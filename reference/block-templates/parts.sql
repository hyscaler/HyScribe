-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Pages for reference/block-templates/golden.sh that show the test plugin's
-- template parts through `core/template-part` blocks of its theme
-- `hyscribe-test/hyscribe-test`: the parts, with a tag and nested; the
-- blocks that find none (another theme, the bare namespace, an unknown
-- slug, a tag that is none); and a part the site saved its own of, as a
-- `wp_template_part` post of that theme.
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (982, 'hyscribe-test/hyscribe-test', 'hyscribe-test-hyscribe-test', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (982, 982, 'wp_theme', '', 0, 1);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (984, 1, '2026-11-07 10:00:00', '2026-11-07 10:00:00', '<!-- wp:template-part {"slug":"checkout-header","theme":"hyscribe-test/hyscribe-test"} /-->\n\n<!-- wp:template-part {"slug":"mini-cart","theme":"hyscribe-test/hyscribe-test","tagName":"aside"} /-->\n\n<!-- wp:template-part {"slug":"footer-note","theme":"hyscribe-test/hyscribe-test","tagName":"footer"} /-->\n\n<!-- wp:template-part {"slug":"nested-part","theme":"hyscribe-test/hyscribe-test"} /-->\n\n<!-- wp:template-part {"slug":"loop-part","theme":"hyscribe-test/hyscribe-test"} /-->', 'Parts', '', 'publish', 'closed', 'closed', '', 'ext-parts', '', '',
   '2026-11-07 10:00:00', '2026-11-07 10:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=984', 0, 'page', '', 0),
  (985, 1, '2026-11-07 11:00:00', '2026-11-07 11:00:00', '<!-- wp:template-part {"slug":"checkout-header","theme":"twentytwentyfive"} /-->\n\n<!-- wp:template-part {"slug":"checkout-header","theme":"hyscribe-test"} /-->\n\n<!-- wp:template-part {"slug":"nothing","theme":"hyscribe-test/hyscribe-test"} /-->\n\n<!-- wp:template-part {"slug":"mini-cart","theme":"hyscribe-test/hyscribe-test","tagName":"Section"} /-->\n\n<!-- wp:template-part {"slug":"mini-cart","theme":"hyscribe-test/hyscribe-test","tagName":"bad tag"} /-->\n\n<!-- wp:template-part {"theme":"hyscribe-test/hyscribe-test"} /-->\n\n<!-- wp:paragraph -->\n<p>After the parts.</p>\n<!-- /wp:paragraph -->', 'No parts', '', 'publish', 'closed', 'closed', '', 'ext-no-parts', '', '',
   '2026-11-07 11:00:00', '2026-11-07 11:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=985', 0, 'page', '', 0),
  (986, 1, '2026-11-07 12:00:00', '2026-11-07 12:00:00', '<!-- wp:template-part {"slug":"site-part","theme":"hyscribe-test/hyscribe-test"} /-->', 'Site part', '', 'publish', 'closed', 'closed', '', 'ext-site-part', '', '',
   '2026-11-07 12:00:00', '2026-11-07 12:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=986', 0, 'page', '', 0),
  (987, 1, '2026-11-07 13:00:00', '2026-11-07 13:00:00', '<!-- wp:paragraph -->\n<p>The site own site part.</p>\n<!-- /wp:paragraph -->', 'Site Part', 'Saved by the site.', 'publish', 'closed', 'closed', '', 'site-part', '', '',
   '2026-11-07 13:00:00', '2026-11-07 13:00:00', '', 0, 'http://127.0.0.1:8081/?p=987', 0, 'wp_template_part', '', 0);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (987, 982, 0);
