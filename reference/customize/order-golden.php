<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for the order of a setting's own callbacks and a plugin's filters of
// the same priority, 10, which the plugin added as it loaded. One value per
// line, as crates/hyscribe-http/tests/golden/customize-order.tsv:
//   setting <TAB> value <TAB> JSON of what sanitize() answers
// Only reads. Run in the PHP container over a fresh db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/customize/order-golden.php > crates/hyscribe-http/tests/golden/customize-order.tsv
define( 'DISABLE_WP_CRON', true );
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );

add_filter( 'customize_sanitize_hyscribe_typed', fn( $value ) => $value . '5' );
add_filter( 'customize_sanitize_custom_logo', fn( $value ) => $value . '5' );

require_once ABSPATH . WPINC . '/class-wp-customize-manager.php';
$manager = new WP_Customize_Manager();
$manager->register_controls();
$manager->add_setting(
	'hyscribe_typed',
	array(
		'type'              => 'hyscribe',
		'sanitize_callback' => fn( $value ) => $value . '10',
	)
);
foreach ( array( 'hyscribe_typed' => 'v', 'custom_logo' => '1' ) as $id => $value ) {
	echo $id, "\t$value\t", json_encode( $manager->get_setting( $id )->sanitize( $value ) ), "\n";
}
