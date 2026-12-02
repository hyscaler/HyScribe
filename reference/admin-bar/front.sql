-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Over reference/private-views/content.sql, which turns the toolbar off for
-- every user: the administrator's "Show Toolbar when viewing site" on again,
-- and the other users without the setting, which shows it too.
UPDATE wp_usermeta SET meta_value = 'true' WHERE user_id = 1 AND meta_key = 'show_admin_bar_front';
DELETE FROM wp_usermeta WHERE user_id IN (701, 702, 703, 704) AND meta_key = 'show_admin_bar_front';
-- Attachment pages on, for an attachment's own page.
UPDATE wp_options SET option_value = '1' WHERE option_name = 'wp_attachment_pages_enabled';
-- A tag and a post format on the administrator's published post.
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES (801, 'Toolbar tag', 'toolbar-tag', 0), (802, 'Aside', 'post-format-aside', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (801, 801, 'post_tag', '', 0, 1), (802, 802, 'post_format', '', 0, 1);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (908, 801, 0), (908, 802, 0);
