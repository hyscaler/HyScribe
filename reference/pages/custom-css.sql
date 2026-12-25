-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Rows for reference/pages/custom-css.list and reference/custom-css/classic-golden.sh:
-- the site's Additional CSS as the Customizer stores it, `custom_css` posts
-- named for a theme (twentytwentyfive has two, the newer published), one for
-- another theme, and posts a theme mod `custom_css_post_id` names whatever
-- their name: text that would close the style tag, comment openers and
-- quotes, a draft, "0", only whitespace.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7401, 1, '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'body { background: #fafafa; }
.a > .b { margin: 0; }', 'twentytwentyfive', '', 'publish', 'closed', 'closed', '', 'twentytwentyfive', '', '', '2026-11-02 10:00:00', '2026-11-02 10:00:00', 'body { background: #fafafa; }
.a > .b { margin: 0; }', 0, 'http://127.0.0.1:8081/?p=7401', 0, 'custom_css', '', 0),
  (7407, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', '.older { color: gray; }', 'twentytwentyfive', '', 'draft', 'closed', 'closed', '', 'twentytwentyfive', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', '.older { color: gray; }', 0, 'http://127.0.0.1:8081/?p=7407', 0, 'custom_css', '', 0),
  (7402, 1, '2026-11-03 10:00:00', '2026-11-03 10:00:00', '.other-theme { color: blue; }', 'twentytwentyfour', '', 'publish', 'closed', 'closed', '', 'twentytwentyfour', '', '', '2026-11-03 10:00:00', '2026-11-03 10:00:00', '.other-theme { color: blue; }', 0, 'http://127.0.0.1:8081/?p=7402', 0, 'custom_css', '', 0),
  (7403, 1, '2026-11-04 10:00:00', '2026-11-04 10:00:00', 'p::after { content: ''</style><script>alert(1)</script>''; }', 'closing', '', 'publish', 'closed', 'closed', '', 'closing', '', '', '2026-11-04 10:00:00', '2026-11-04 10:00:00', 'p::after { content: ''</style><script>alert(1)</script>''; }', 0, 'http://127.0.0.1:8081/?p=7403', 0, 'custom_css', '', 0),
  (7404, 1, '2026-11-05 10:00:00', '2026-11-05 10:00:00', 'p::before { content: "it''s <!-- x --> & \\"q\\" &amp; "; }
/* <!-- c --> */
.x > .y { color: red }  ', 'quotes', '', 'publish', 'closed', 'closed', '', 'quotes', '', '', '2026-11-05 10:00:00', '2026-11-05 10:00:00', 'p::before { content: "it''s <!-- x --> & \\"q\\" &amp; "; }
/* <!-- c --> */
.x > .y { color: red }  ', 0, 'http://127.0.0.1:8081/?p=7404', 0, 'custom_css', '', 0),
  (7405, 1, '2026-11-06 10:00:00', '2026-11-06 10:00:00', '.draft { color: green; }', 'drafted', '', 'draft', 'closed', 'closed', '', 'drafted', '', '', '2026-11-06 10:00:00', '2026-11-06 10:00:00', '.draft { color: green; }', 0, 'http://127.0.0.1:8081/?p=7405', 0, 'custom_css', '', 0),
  (7406, 1, '2026-11-07 10:00:00', '2026-11-07 10:00:00', '0', 'zero', '', 'publish', 'closed', 'closed', '', 'zero', '', '', '2026-11-07 10:00:00', '2026-11-07 10:00:00', '0', 0, 'http://127.0.0.1:8081/?p=7406', 0, 'custom_css', '', 0),
  (7408, 1, '2026-11-08 10:00:00', '2026-11-08 10:00:00', '  
	 ', 'blank', '', 'publish', 'closed', 'closed', '', 'blank', '', '', '2026-11-08 10:00:00', '2026-11-08 10:00:00', '  
	 ', 0, 'http://127.0.0.1:8081/?p=7408', 0, 'custom_css', '', 0),
  (7409, 1, '2026-11-09 10:00:00', '2026-11-09 10:00:00', '.y { color: red }
</STYLE >
.z { color: blue }', 'upper', '', 'publish', 'closed', 'closed', '', 'upper', '', '', '2026-11-09 10:00:00', '2026-11-09 10:00:00', '.y { color: red }
</STYLE >
.z { color: blue }', 0, 'http://127.0.0.1:8081/?p=7409', 0, 'custom_css', '', 0),
  (7410, 1, '2026-11-10 10:00:00', '2026-11-10 10:00:00', '.h { background: url(http://127.0.0.1:8081/wp-content/uploads/a.png) }', 'http', '', 'publish', 'closed', 'closed', '', 'http', '', '', '2026-11-10 10:00:00', '2026-11-10 10:00:00', '.h { background: url(http://127.0.0.1:8081/wp-content/uploads/a.png) }', 0, 'http://127.0.0.1:8081/?p=7410', 0, 'custom_css', '', 0);
