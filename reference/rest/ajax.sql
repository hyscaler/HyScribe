-- SPDX-License-Identifier: AGPL-3.0-or-later
--
-- What reference/rest/golden.sh adds for reference/rest/ajax.list and
-- deletes after with the statements below `-- cleanup`: the `secret_key`
-- option, which wp_hash() with a plugin's scheme signs under and would draw
-- at random, and a language of the author's own (users.sql).
INSERT INTO `wp_options` VALUES (9801,'secret_key','A key the oracle stores.','auto');
INSERT INTO `wp_usermeta` VALUES (9801,702,'locale','de_DE');
-- cleanup
DELETE FROM wp_options WHERE option_id = 9801;
DELETE FROM wp_usermeta WHERE umeta_id = 9801;
