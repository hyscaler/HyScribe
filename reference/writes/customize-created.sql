-- Posts made for the menus of a changeset not published yet, and such a changeset saved by a user who is gone.
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
(8101, 1, '2026-01-02 00:00:00', '0000-00-00 00:00:00', '', 'Sample page', '', 'auto-draft', 'closed', 'closed', '', '', '', '', '2026-01-02 00:00:00', '2026-01-02 00:00:00', '', 0, 'http://127.0.0.1:8081/?p=8101', 0, 'page', '', 0),
(8102, 1, '2026-01-02 00:00:00', '0000-00-00 00:00:00', '', 'It''s \\ new', '', 'auto-draft', 'closed', 'closed', '', '', '', '', '2026-01-02 00:00:00', '2026-01-02 00:00:00', '', 0, 'http://127.0.0.1:8081/?p=8102', 0, 'post', '', 0),
(8103, 1, '2026-01-02 00:00:00', '0000-00-00 00:00:00', '', 'Drafted', '', 'draft', 'closed', 'closed', '', '', '', '', '2026-01-02 00:00:00', '2026-01-02 00:00:00', '', 0, 'http://127.0.0.1:8081/?p=8103', 0, 'page', '', 0),
(8104, 1, '2026-01-02 00:00:00', '0000-00-00 00:00:00', '', 'File', '', 'draft', 'closed', 'closed', '', '', '', '', '2026-01-02 00:00:00', '2026-01-02 00:00:00', '', 0, 'http://127.0.0.1:8081/?p=8104', 0, 'attachment', '', 0),
(8110, 1, '2026-01-02 00:00:00', '0000-00-00 00:00:00', '{"nav_menus_created_posts":{"value":[8101,8103],"type":"option","user_id":999999,"date_modified_gmt":"2026-01-02 00:00:00"}}', '', '', 'draft', 'closed', 'closed', '', 'c0ffee00-0000-4000-8000-000000000234', '', '', '2026-01-02 00:00:00', '2026-01-02 00:00:00', '', 0, 'http://127.0.0.1:8081/?p=8110', 0, 'customize_changeset', '', 0);
INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES
(8101, '_customize_draft_post_name', 'sample-page'),
(8101, '_customize_changeset_uuid', 'c0ffee00-0000-4000-8000-000000000231'),
(8102, '_customize_draft_post_name', 'its-new'),
(8104, '_customize_draft_post_name', '');
