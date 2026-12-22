-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- A published post of the test extension's type `ext_item`, whose link is
-- its query var with the slug, for reference/export/cases.list.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (9904, 1, '2026-10-02 09:00:00', '2026-10-02 09:00:00', 'A published item', 'Published item', '', 'publish', 'closed',
    'closed', '', 'published-item', '', '', '2026-10-02 09:00:00', '2026-10-02 09:00:00', '', 0,
    'http://127.0.0.1:8081/?ext_item=published-item', 0, 'ext_item', '', 0);
