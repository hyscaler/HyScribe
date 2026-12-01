-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/plugins/content-golden.sh adds to the default install and
-- deletes after: a post of classic text and one of blocks holding the
-- shortcode of the plugin the test extension stands in for, escaped,
-- nested in text and among tags of no one's, and a text attachment whose
-- description holds it, with the file size its metadata keeps.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status,
  comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt,
  post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
  (7401, 1, '2026-10-01 10:00:00', '2026-10-01 10:00:00',
    'Before [ext id="5" name=\'Ann\' /] after "quotes".\n\n[ext]Inner "words" here[/ext]\n\n[ext 7 x=1 /]\n\nEscaped [[ext]] and [ext_gone] and [unknown a="b"].',
    'Shortcodes', '', 'publish', 'closed', 'closed', '', 'shortcodes', '', '', '2026-10-01 10:00:00',
    '2026-10-01 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7401', 0, 'post', '', 0),
  (7402, 1, '2026-10-02 10:00:00', '2026-10-02 10:00:00',
    '<!-- wp:paragraph -->\n<p>Para [ext id="7" /] end.</p>\n<!-- /wp:paragraph -->\n\n<!-- wp:shortcode -->\n[ext name="b"]Inside "it"[/ext]\n<!-- /wp:shortcode -->',
    'Shortcode blocks', '', 'publish', 'closed', 'closed', '', 'shortcode-blocks', '', '', '2026-10-02 10:00:00',
    '2026-10-02 10:00:00', '', 0, 'http://127.0.0.1:8081/?p=7402', 0, 'post', '', 0),
  (7403, 1, '2026-10-03 10:00:00', '2026-10-03 10:00:00', 'Described [ext id="9" /].', 'notes', '', 'inherit',
    'closed', 'closed', '', 'notes', '', '', '2026-10-03 10:00:00', '2026-10-03 10:00:00', '', 0,
    'http://127.0.0.1:8081/wp-content/uploads/2026/10/notes.txt', 0, 'attachment', 'text/plain', 0);
INSERT INTO wp_postmeta (meta_id, post_id, meta_key, meta_value) VALUES
  (7401, 7403, '_wp_attached_file', '2026/10/notes.txt'),
  (7402, 7403, '_wp_attachment_metadata', 'a:1:{s:8:"filesize";i:12;}');
