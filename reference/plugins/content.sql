-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/content-golden.sh adds to the default install and
-- deletes after: a post of classic text and one of blocks holding the
-- shortcode of the plugin the test extension stands in for, escaped,
-- nested in text and among tags of no one's, a text attachment whose
-- description holds it, with the file size its metadata keeps, and a post
-- and a page whose shortcode prints where it runs, and a post whose
-- shortcode prints two attachments' images among its own. The first post's
-- first shortcode expands its content with do_shortcode(), its own tags too.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7401, 1, '2026-10-01 10:00:00', '2026-10-01 10:00:00',
    '[ext nest=1]Out [ext id="2" /] and [ext nest=1][ext nest=1]deep[/ext][/ext]\n\nBefore [ext id="5" name=\'Ann\' /] after "quotes".\n\n[ext]Inner "words" here[/ext]\n\n[ext 7 x=1 /]\n\nEscaped [[ext]] and [ext_gone] and [unknown a="b"].',
    'Shortcodes', '', 'publish', 'closed', 'closed', '', 'shortcodes', '', '', '2026-10-01 10:00:00',
    '2026-10-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7401', 0, 'post', '', 0),
  (7402, 1, '2026-10-02 10:00:00', '2026-10-02 10:00:00',
    '<!-- wp:paragraph -->\n<p>Para [ext id="7" /] end.</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:shortcode -->\n[ext name="b"]Inside "it"[/ext]\n<!-- /wp:shortcode -->',
    'Shortcode blocks', '', 'publish', 'closed', 'closed', '', 'shortcode-blocks', '', '', '2026-10-02 10:00:00',
    '2026-10-02 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7402', 0, 'post', '', 0),
  (7403, 1, '2026-10-03 10:00:00', '2026-10-03 10:00:00', 'Described [ext id="9" /].', 'notes', '', 'inherit',
    'closed', 'closed', '', 'notes', '', '', '2026-10-03 10:00:00', '2026-10-03 10:00:00', '', 0,
    'http://127.0.0.1:8081/wp-content/uploads/2026/10/notes.txt', 0, 'attachment', 'text/plain', 0),
  (7404, 1, '2026-10-04 10:00:00', '2026-10-04 10:00:00',
    '<!-- wp:paragraph -->\n<p>Where [ext ctx="1" /] runs.</p>\n<!-- /wp:paragraph -->',
    'Shortcode context', '', 'publish', 'closed', 'closed', '', 'shortcode-context', '', '', '2026-10-04 10:00:00',
    '2026-10-04 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7404', 0, 'post', '', 0),
  (7405, 1, '2026-10-05 10:00:00', '2026-10-05 10:00:00', 'A page where [ext ctx="1"] runs.', 'Context page', '',
    'publish', 'closed', 'closed', '', 'context-page', '', '', '2026-10-05 10:00:00', '2026-10-05 10:00:00', '', 0,
    'http://127.0.0.1:8081/?page_id=7405', 0, 'page', '', 0),
  (7406, 1, '2026-10-06 10:00:00', '2026-10-06 10:00:00',
    '[ext img="7407"]\n\n<img src="http://127.0.0.1:8081/wp-content/uploads/2026/10/a.png" width="10" height="10" alt="">\n\n<img src="http://127.0.0.1:8081/wp-content/uploads/2026/10/b.png" width="10" height="10" alt="">\n\n[ext img="7408"]',
    'Shortcode images', '', 'publish', 'closed', 'closed', '', 'shortcode-images', '', '', '2026-10-06 10:00:00',
    '2026-10-06 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7406', 0, 'post', '', 0),
  (7407, 1, '2026-10-06 10:00:00', '2026-10-06 10:00:00', '', 'first', '', 'inherit', 'closed', 'closed', '', 'first',
    '', '', '2026-10-06 10:00:00', '2026-10-06 10:00:00', '', 0,
    'http://127.0.0.1:8081/wp-content/uploads/2026/10/first.png', 0, 'attachment', 'image/png', 0),
  (7408, 1, '2026-10-06 10:00:00', '2026-10-06 10:00:00', '', 'second', '', 'inherit', 'closed', 'closed', '', 'second',
    '', '', '2026-10-06 10:00:00', '2026-10-06 10:00:00', '', 0,
    'http://127.0.0.1:8081/wp-content/uploads/2026/10/second.png', 0, 'attachment', 'image/png', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (7401, 7403, '_wp_attached_file', '2026/10/notes.txt'),
  (7402, 7403, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";i:12;}'),
  (7403, 7407, '_wp_attached_file', '2026/10/first.png'),
  (7404, 7407, '_wp_attachment_metadata', 'a:4:{s:5:"width";i:600;s:6:"height";i:400;s:4:"file";s:17:"2026/10/first.png";s:5:"sizes";a:0:{}}'),
  (7405, 7408, '_wp_attached_file', '2026/10/second.png'),
  (7406, 7408, '_wp_attachment_metadata', 'a:4:{s:5:"width";i:600;s:6:"height";i:400;s:4:"file";s:18:"2026/10/second.png";s:5:"sizes";a:0:{}}');
