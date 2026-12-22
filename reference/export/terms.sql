-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Terms of the taxonomy the test extension registers, `ext_kind`, a child
-- named before its parent, and a draft of its post type `ext_item` filed
-- under the child, for reference/export/cases.list.
INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES
  (9901, 'Kind B', 'kind-b', 0),
  (9902, 'Kind A', 'kind-a', 0);
INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, count) VALUES
  (9901, 9901, 'ext_kind', 'The parent', 0, 0),
  (9902, 9902, 'ext_kind', '', 9901, 1);
INSERT INTO wp_termmeta (term_id, meta_key, meta_value) VALUES (9902, 'ext_order', '2');
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (9903, 1, '2026-10-01 09:00:00', '0000-00-00 00:00:00', 'An item', 'Item', '', 'draft', 'closed', 'closed', '', '', '',
    '', '2026-10-01 09:00:00', '2026-10-01 09:00:00', '', 0, 'http://127.0.0.1:8081/?post_type=ext_item&p=9903', 0,
    'ext_item', '', 0);
INSERT INTO wp_term_relationships (object_id, term_taxonomy_id, term_order) VALUES (9903, 9902, 0);
