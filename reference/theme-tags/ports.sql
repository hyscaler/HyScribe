-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What `reference/theme-tags/golden.sh ports` adds to media.sql and
-- protected.sql: an image with a caption.
UPDATE wp_posts SET post_excerpt = 'A <em>caption</em>' WHERE ID = 981;
