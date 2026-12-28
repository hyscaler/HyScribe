-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- Template parts saved in areas a plugin registers, and in one nothing
-- registers, that reference/rest/golden.sh adds for
-- reference/rest/part-areas.list and deletes after with the statements below
-- `-- cleanup`.
INSERT INTO wp_terms VALUES (711,'twentytwentyfive','twentytwentyfive',0),(712,'ext-aside','ext-aside',0),(713,'ext-plain','ext-plain',0),(714,'ext-gone','ext-gone',0);
INSERT INTO wp_term_taxonomy VALUES (711,711,'wp_theme','',0,3),(712,712,'wp_template_part_area','',0,1),(713,713,'wp_template_part_area','',0,1),(714,714,'wp_template_part_area','',0,1);
INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, post_mime_type, comment_count) VALUES
(711,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','<!-- wp:paragraph -->\n<p>Beside</p>\n<!-- /wp:paragraph -->','Beside','','publish','closed','closed','','beside','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=711',0,'wp_template_part','',0),
(712,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','<!-- wp:paragraph -->\n<p>Plain</p>\n<!-- /wp:paragraph -->','Plain','','publish','closed','closed','','plain','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=712',0,'wp_template_part','',0),
(713,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','<!-- wp:paragraph -->\n<p>Gone</p>\n<!-- /wp:paragraph -->','Gone','','publish','closed','closed','','gone','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=713',0,'wp_template_part','',0);
INSERT INTO wp_term_relationships VALUES (711,711,0),(711,712,0),(712,711,0),(712,713,0),(713,711,0),(713,714,0);
-- cleanup
DELETE FROM wp_posts WHERE ID BETWEEN 711 AND 713;
DELETE FROM wp_term_relationships WHERE object_id BETWEEN 711 AND 713;
DELETE FROM wp_term_taxonomy WHERE term_taxonomy_id BETWEEN 711 AND 714;
DELETE FROM wp_terms WHERE term_id BETWEEN 711 AND 714;
