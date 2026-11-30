<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for the scripts a theme or plugin registers on the front end, as
// hyscribe-admin's WP_Scripts port prints them: each case registers its
// scripts through wp_register_script() with in_footer, strategy and
// fetchpriority, adds inline scripts and translations and enqueues some,
// then prints wp_print_head_scripts() and wp_print_footer_scripts(). One
// case per line, as crates/hyscribe-admin/tests/golden/scripts.tsv:
//   case <TAB> JSON of its scripts <TAB> hex(head) <TAB> hex(footer)
// each script [handle, src, deps, ver, in_footer, strategy, fetchpriority,
// before, after, translations, enqueued], an empty src an alias. Only
// reads. Run in the PHP container over a fresh db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/scripts/golden.php > crates/hyscribe-admin/tests/golden/scripts.tsv
define( 'DISABLE_WP_CRON', true );
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );

function s( $handle, $deps = array(), $more = array() ) {
	return array_replace(
		array( $handle, "/wp-content/plugins/demo/$handle.js", $deps, '1.0', false, '', '', '', '', false, true ),
		$more
	);
}

$cases = array(
	'head'         => array( s( 'a', array( 'jquery' ), array( 7 => 'var before = 1;' ) ) ),
	'footer'       => array( s( 'a', array(), array( 4 => true, 5 => 'defer' ) ) ),
	'async'        => array( s( 'a', array(), array( 3 => '', 5 => 'async' ) ) ),
	'after'        => array( s( 'a', array(), array( 5 => 'async', 8 => 'after();' ) ) ),
	'chain'        => array( s( 'a', array(), array( 5 => 'defer' ) ), s( 'b', array( 'a' ), array( 5 => 'async' ) ) ),
	'blocking'     => array( s( 'a', array(), array( 5 => 'async' ) ), s( 'b', array( 'a' ) ) ),
	'moved'        => array( s( 'a', array(), array( 5 => 'async', 10 => false ) ), s( 'b', array( 'a' ), array( 4 => true ) ) ),
	'unqueued'     => array( s( 'a', array(), array( 5 => 'async' ) ), s( 'b', array( 'a' ), array( 10 => false ) ) ),
	'deferred'     => array( s( 'a', array(), array( 5 => 'async' ) ), s( 'b', array( 'a' ), array( 5 => 'defer' ) ) ),
	'alias'        => array( s( 'a', array( 'jquery' ), array( 1 => '', 5 => 'defer', 6 => 'high', 7 => 'x();' ) ) ),
	'aliased'      => array( s( 'a', array(), array( 5 => 'async' ) ), s( 'b', array( 'a' ), array( 1 => '' ) ) ),
	'priority'     => array( s( 'a', array(), array( 6 => 'low' ) ), s( 'b', array( 'a' ), array( 6 => 'high' ) ) ),
	'auto'         => array( s( 'a', array(), array( 6 => 'low' ) ), s( 'b', array( 'a' ), array( 6 => '' ) ) ),
	'invalid'      => array( s( 'a', array(), array( 5 => 'later', 6 => 'urgent' ) ) ),
	'translations' => array( s( 'a', array(), array( 4 => true, 9 => true ) ) ),
	'version'      => array( s( 'a', array(), array( 3 => '1.0 beta' ) ), s( 'b', array(), array( 3 => '' ) ) ),
	'tags'         => array( s( 'a', array(), array( 7 => '<SCRIPT type="x">one()</script> ', 8 => ' a</script>b' ) ) ),
	'diamond'      => array(
		s( 'a', array(), array( 5 => 'async', 6 => 'low' ) ),
		s( 'b', array( 'a' ), array( 5 => 'async', 10 => false ) ),
		s( 'c', array( 'a' ), array( 5 => 'defer', 10 => false ) ),
		s( 'd', array( 'b', 'c' ), array( 5 => 'async', 6 => 'high' ) ),
	),
	'nested'       => array( s( 'a', array( 'b' ) ), s( 'b', array( 'nope' ), array( 10 => false ) ), s( 'c' ) ),
	'blocked'      => array( s( 'a', array(), array( 5 => 'async' ) ), s( 'b', array( 'a' ) ), s( 'c', array( 'a' ), array( 5 => 'async' ) ) ),
	'regroup'      => array( s( 'c', array(), array( 4 => true, 10 => false ) ), s( 'b', array( 'c' ), array( 4 => true ) ), s( 'a', array( 'b' ) ) ),
	'escape'       => array( s( 'a', array(), array( 7 => "a = '<Script>' + '</scriptx<script/';" ) ) ),
	'empty'        => array( s( 'a', array(), array( 7 => '0', 8 => '' ) ) ),
	'core'         => array( s( 'jquery', array(), array( 4 => true ) ), s( 'a', array( 'jquery' ), array( 4 => true ) ) ),
	'missing'      => array( s( 'a', array( 'nope' ) ), s( 'b', array(), array( 10 => false ) ) ),
);
foreach ( $cases as $name => $scripts ) {
	$GLOBALS['wp_scripts'] = null;
	wp_scripts();
	foreach ( $scripts as $script ) {
		list( $handle, $src, $deps, $ver, $footer, $strategy, $priority, $before, $after, $translations ) = $script;
		$args = array( 'in_footer' => $footer );
		if ( '' !== $strategy ) {
			$args['strategy'] = $strategy;
		}
		if ( '' !== $priority ) {
			$args['fetchpriority'] = $priority;
		}
		wp_register_script( $handle, '' === $src ? false : site_url( $src ), $deps, '' === $ver ? false : $ver, $args );
		wp_add_inline_script( $handle, $before, 'before' );
		wp_add_inline_script( $handle, $after );
		if ( $translations ) {
			wp_set_script_translations( $handle, 'demo' );
		}
	}
	foreach ( $scripts as $script ) {
		if ( $script[10] ) {
			wp_enqueue_script( $script[0] );
		}
	}
	ob_start();
	wp_print_head_scripts();
	$head = ob_get_clean();
	ob_start();
	print_footer_scripts();
	$footer = ob_get_clean();
	echo $name, "\t", json_encode( $scripts ), "\t", bin2hex( $head ), "\t", bin2hex( $footer ), "\n";
}
