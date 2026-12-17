<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records get_post_class() under callbacks on the post_class filter, as
// crates/hyscribe-render/tests/golden/post-class-filter.tsv:
//   case<TAB>post ID<TAB>hex($class argument)<TAB>hex(classes joined by spaces)
// Only reads. Run in the PHP container over a fresh db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/post-class/golden.php > crates/hyscribe-render/tests/golden/post-class-filter.tsv
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );

$filters = array(
	'none'    => null,
	'add'     => function ( $classes ) {
		return array_merge( $classes, array( 'product', 'type-product', 'instock' ) );
	},
	'remove'  => function ( $classes ) {
		return array_values( array_diff( $classes, array( 'hentry', 'status-publish' ) ) );
	},
	'repeat'  => function ( $classes ) {
		return array_merge( $classes, array( 'hentry', 'post-1', 'again', 'again' ) );
	},
	'replace' => function () {
		return array( 'only' );
	},
	'raw'     => function ( $classes ) {
		$classes[] = 'a"b<c';
		return $classes;
	},
	'args'    => function ( $classes, $class, $post_id ) {
		$classes[] = 'args-' . implode( '_', $class ) . '-' . $post_id;
		return $classes;
	},
	'first'   => function ( $classes ) {
		array_unshift( $classes, 'first' );
		return $classes;
	},
);
foreach ( $filters as $name => $callback ) {
	if ( $callback ) {
		add_filter( 'post_class', $callback, 10, 3 );
	}
	foreach ( array( 1, 2 ) as $id ) {
		foreach ( array( '', 'wp-block-post  x' ) as $class ) {
			$classes = get_post_class( $class, $id );
			echo $name, "\t", $id, "\t", bin2hex( $class ), "\t", bin2hex( implode( ' ', $classes ) ), "\n";
		}
	}
	if ( $callback ) {
		remove_filter( 'post_class', $callback, 10 );
	}
}
