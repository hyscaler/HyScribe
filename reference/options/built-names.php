<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Lists the option names WordPress builds at run time for what core
// registers, one per line, as crates/hyscribe-ext/src/grants/built-options.txt:
// the option and alternative option of each core widget (widget_{id_base}),
// {taxonomy}_children, default_term_{taxonomy} and default_{taxonomy} of each
// core taxonomy, and the paused extensions' and lock names built from
// a fixed word. The families whose names carry a key, an ID or a theme
// (theme_mods_*, _transient_*, new_user_*, plugins_delete_result_*,
// revision-upgrade-*, connectors_*) are refused by prefix in grants.rs.
// Only reads. Run in the PHP container over a fresh db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/options/built-names.php > crates/hyscribe-ext/src/grants/built-options.txt
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );
global $wp_widget_factory;
$names = array();
foreach ( $wp_widget_factory->widgets as $widget ) {
	$names[] = $widget->option_name;
	if ( ! empty( $widget->alt_option_name ) ) {
		$names[] = $widget->alt_option_name;
	}
}
foreach ( get_taxonomies() as $taxonomy ) {
	array_push( $names, "{$taxonomy}_children", "default_term_{$taxonomy}", "default_{$taxonomy}" );
}
array_push( $names, 'plugin_paused_extensions', 'theme_paused_extensions', 'term_split.lock', 'update_comment_type.lock' );
$names = array_unique( $names );
sort( $names );
echo implode( "\n", $names ), "\n";
