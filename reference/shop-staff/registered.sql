-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Tickets and leases of the customers, the author and the contributor.
-- The subscriber has just a lease.
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_screens', 'rest', 'on');
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_type)
  SELECT u.ID * 10 + n.n, u.ID, '2026-11-02 00:00:00', '2026-11-02 00:00:00', '', CONCAT(u.user_login, n.n), '', n.status,
    CONCAT(u.user_login, '-', n.n), '', '', '2026-11-02 00:00:00', '2026-11-02 00:00:00', '', n.type
  FROM wp_users u CROSS JOIN (SELECT 1 AS n, 'publish' AS status, 'ext_ticket' AS type UNION SELECT 2, 'draft', 'ext_ticket'
    UNION SELECT 3, 'private', 'ext_lease') n WHERE u.ID IN (702, 703, 8601, 8604, 8606) OR (u.ID = 704 AND n.n = 3);
