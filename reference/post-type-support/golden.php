<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records the features a post type has after register_post_type() and the
// calls of add_post_type_support() and remove_post_type_support() of each case,
// as crates/hyscribe-ext/tests/golden/post-type-support.tsv:
//   case<TAB>arguments' `supports` as JSON, `-` for none<TAB>calls<TAB>features
// a call `+name` or `-name`, comma separated; the features sorted, `name=1` for
// a feature that is true and `name=args` for one that has arguments. A case named
// `refused-` is one the host refuses, as the arguments could not hold its result.
// Run in the PHP container: only reads, nothing is written.
error_reporting( 0 );
require '/var/www/html/wp-load.php';

$cases = array(
	'default'                => array( '-', '' ),
	'add'                    => array( '-', '+excerpt' ),
	'add-twice'              => array( '-', '+excerpt,+excerpt,+thumbnail' ),
	'remove'                 => array( '-', '-title' ),
	'remove-absent'          => array( '-', '-comments' ),
	'remove-editor'          => array( '-', '-editor' ),
	'remove-all'             => array( '-', '-editor,-autosave,-title' ),
	'false-add'              => array( 'false', '+title' ),
	'false-remove'           => array( 'false', '-title' ),
	'empty-add'              => array( '[]', '+thumbnail' ),
	'list-add'               => array( '["title","excerpt"]', '+comments,-title' ),
	'list-autosave-editor'   => array( '["title"]', '+autosave,+editor' ),
	'list-remove-autosave'   => array( '["title"]', '-autosave' ),
	'editor-again'           => array( '["title","editor","autosave"]', '-editor,+editor' ),
	'args-kept'              => array( '{"editor":{"notes":true},"title":true}', '+excerpt' ),
	'args-replaced'          => array( '{"editor":{"notes":true},"title":true}', '+editor' ),
	'args-removed'           => array( '{"editor":{"notes":true},"title":true}', '-editor,+comments' ),
	'string'                 => array( '"title"', '+excerpt' ),
	'refused-editor-add'     => array( '["title"]', '+editor' ),
	'refused-autosave-drop'  => array( '["title","editor"]', '-autosave' ),
	'refused-default-drop'   => array( '-', '-autosave' ),
);

$n = 0;
foreach ( $cases as $name => $case ) {
	list( $supports, $calls ) = $case;
	$type = 'hs_sup_' . ( ++$n );
	$args = array( 'public' => true );
	if ( '-' !== $supports ) {
		$args['supports'] = json_decode( $supports, true );
	}
	register_post_type( $type, $args );
	foreach ( array_filter( explode( ',', $calls ) ) as $call ) {
		$feature = substr( $call, 1 );
		if ( '+' === $call[0] ) {
			add_post_type_support( $type, $feature );
		} else {
			remove_post_type_support( $type, $feature );
		}
	}
	$features = get_all_post_type_supports( $type );
	ksort( $features );
	$shown = array();
	foreach ( $features as $feature => $given ) {
		$shown[] = $feature . '=' . ( true === $given ? '1' : 'args' );
	}
	echo $name, "\t", $supports, "\t", $calls, "\t", implode( ',', $shown ), "\n";
	unregister_post_type( $type );
}
