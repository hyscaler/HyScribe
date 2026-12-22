-- SPDX-License-Identifier: AGPL-3.0-or-later
-- Over the default install: no published post, and a static front page alone.
UPDATE wp_posts SET post_status = 'draft' WHERE ID != 2;
UPDATE wp_options SET option_value = 'page' WHERE option_name = 'show_on_front';
UPDATE wp_options SET option_value = '2' WHERE option_name = 'page_on_front';
