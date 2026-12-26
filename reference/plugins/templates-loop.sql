-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/templates-golden.sh adds to templates.sql for the
-- state `loop`: comments on the product 7501, two to a page, and a product
-- that asks for a password.
INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_loop', '1', 'auto');
UPDATE wp_options SET option_value = '1' WHERE option_name = 'page_comments';
UPDATE wp_options SET option_value = '2' WHERE option_name = 'comments_per_page';
UPDATE wp_posts SET comment_status = 'open', comment_count = 3 WHERE ID = 7501;
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7504, 1, '2026-10-31 10:00:00', '2026-10-31 10:00:00', 'A secret gadget.', 'Locked', '', 'publish', 'open', 'closed', 'secret',
    'locked', '', '', '2026-10-31 10:00:00', '2026-10-31 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7504', 0,
    'ext_product', '', 0);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url, comment_date,
  comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent, comment_type, comment_parent, user_id) VALUES
  (7501, 7501, 'Ann', 'ann@example.test', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'It "works".', 0, '1', '', 'comment', 0, 0),
  (7502, 7501, 'Bob', 'bob@example.test', '', '2026-11-02 11:00:00', '2026-11-02 11:00:00', 'A reply.', 0, '1', '', 'comment', 7501, 0),
  (7503, 7501, 'Cee', 'cee@example.test', '', '2026-11-02 12:00:00', '2026-11-02 12:00:00', 'Another.', 0, '1', '', 'comment', 0, 0),
  (7504, 7501, 'Dee', 'dee@example.test', '', '2026-11-02 13:00:00', '2026-11-02 13:00:00', 'A third.', 0, '1', '', 'comment', 0, 0);
