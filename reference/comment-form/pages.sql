-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Rows reference/comment-form/pages-golden.sh adds over reference/rest/users.sql's
-- users: comments by users on the Hello world! post (the administrator's), a
-- reply three deep, held comments of two users and of a visitor, and a post
-- by the author and a page by the editor with comments open, each with
-- approved and held comments of users, and a post by the author whose content
-- is the legacy comments block (the old comment template and its walker). Dates are fixed, and so are the IDs.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (861, 702, '2026-11-02 10:00:00', '2026-11-02 10:00:00', '<!-- wp:paragraph -->\n<p>Author words</p>\n<!-- /wp:paragraph -->', 'Author post', '', 'publish', 'open', 'open', '', 'author-post', '', '',
   '2026-11-02 10:00:00', '2026-11-02 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=861', 0, 'post', '', 1),
  (862, 701, '2026-11-02 11:00:00', '2026-11-02 11:00:00', '<!-- wp:paragraph -->\n<p>Editor page words</p>\n<!-- /wp:paragraph -->', 'Editor page', '', 'publish', 'open', 'open', '', 'editor-page', '', '',
   '2026-11-02 11:00:00', '2026-11-02 11:00:00', '', 0, 'http://127.0.0.1:8081/?page_id=862', 0, 'page', '', 1),
  (863, 702, '2026-11-02 12:00:00', '2026-11-02 12:00:00', '<!-- wp:comments {"legacy":true} /-->', 'Legacy comments', '', 'publish', 'open', 'open', '', 'legacy-comments', '', '',
   '2026-11-02 12:00:00', '2026-11-02 12:00:00', '', 0, 'http://127.0.0.1:8081/?p=863', 0, 'post', '', 2);
INSERT INTO wp_comments (comment_ID, comment_post_ID, comment_author, comment_author_email, comment_author_url, comment_author_IP, comment_date, comment_date_gmt, comment_content, comment_karma, comment_approved, comment_agent, comment_type, comment_parent, user_id) VALUES
  (301, 1, 'author', 'author@example.test', '', '', '2026-11-03 09:00:00', '2026-11-03 09:00:00', 'Approved by the author.', 0, '1', '', 'comment', 0, 702),
  (302, 1, 'subscriber', 'subscriber@example.test', '', '', '2026-11-03 09:10:00', '2026-11-03 09:10:00', 'Approved by the subscriber, a reply.', 0, '1', '', 'comment', 301, 704),
  (303, 1, 'subscriber', 'subscriber@example.test', '', '', '2026-11-03 09:20:00', '2026-11-03 09:20:00', 'Held by the subscriber.', 0, '0', '', 'comment', 0, 704),
  (304, 1, 'contributor', 'contributor@example.test', '', '', '2026-11-03 09:30:00', '2026-11-03 09:30:00', 'Held by the contributor.', 0, '0', '', 'comment', 302, 703),
  (305, 1, 'admin', 'admin@example.test', '', '', '2026-11-03 09:40:00', '2026-11-03 09:40:00', 'Approved by the administrator, a reply three deep.', 0, '1', '', 'comment', 302, 1),
  (306, 1, 'Visitor', 'visitor@example.test', '', '', '2026-11-03 09:50:00', '2026-11-03 09:50:00', 'Held by a visitor.', 0, '0', '', 'comment', 0, 0),
  (311, 861, 'subscriber', 'subscriber@example.test', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', 'Approved on the author post.', 0, '1', '', 'comment', 0, 704),
  (312, 861, 'contributor', 'contributor@example.test', '', '', '2026-11-03 10:10:00', '2026-11-03 10:10:00', 'Held on the author post.', 0, '0', '', 'comment', 0, 703),
  (331, 863, 'subscriber', 'subscriber@example.test', '', '', '2026-11-03 11:00:00', '2026-11-03 11:00:00', 'Approved on the legacy post.', 0, '1', '', 'comment', 0, 704),
  (332, 863, 'subscriber', 'subscriber@example.test', '', '', '2026-11-03 11:10:00', '2026-11-03 11:10:00', 'Held by the subscriber on the legacy post.', 0, '0', '', 'comment', 331, 704),
  (333, 863, 'contributor', 'contributor@example.test', '', '', '2026-11-03 11:20:00', '2026-11-03 11:20:00', 'Held by the contributor on the legacy post.', 0, '0', '', 'comment', 0, 703),
  (334, 863, 'author', 'author@example.test', '', '', '2026-11-03 11:30:00', '2026-11-03 11:30:00', 'Approved by the author on the legacy post.', 0, '1', '', 'comment', 331, 702),
  (321, 862, 'subscriber', 'subscriber@example.test', '', '', '2026-11-03 10:20:00', '2026-11-03 10:20:00', 'Approved on the editor page.', 0, '1', '', 'comment', 0, 704);
UPDATE wp_posts SET comment_count = 4 WHERE ID = 1;
