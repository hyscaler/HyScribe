-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- A page with a legacy Meta widget block, and the author of
-- reference/rest/users.sql holding ext_cap; the administrator lists one page
-- at a time.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, guid, post_type) VALUES
  (9701, 1, '2026-11-01 00:00:00', '2026-11-01 00:00:00', '<!-- wp:legacy-widget {"idBase":"meta"} /-->', 'Meta', '', 'publish',
  'closed', 'closed', 'meta', '', '', '2026-11-01 00:00:00', '2026-11-01 00:00:00', '', 'http://127.0.0.1:8081/?page_id=9701', 'page');
UPDATE wp_usermeta SET meta_value = 'a:2:{s:6:"author";b:1;s:7:"ext_cap";b:1;}' WHERE user_id = 702 AND meta_key = 'wp_capabilities';
INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES (1, 'edit_page_per_page', '1');
