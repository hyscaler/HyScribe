<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Records plugin stylesheets that need other stylesheets, as
// wp_print_styles() prints a queue of them, as
// crates/hyscribe-http/tests/golden/style-deps.tsv:
//   case<TAB>registered<TAB>queue<TAB>hex(printed)
// `registered` is `handle=dep,dep@media` joined by `;` (media `all` when
// left out), `queue` the handles enqueued in order, with `-` for none.
// Only reads. Run in the PHP container over a fresh db.sh up:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/inline-styles/deps-golden.php > crates/hyscribe-http/tests/golden/style-deps.tsv
require '/var/www/html/wp-load.php';
ini_set( 'display_errors', '0' );

$cases = array(
	'chain'     => array( 'layout=;general=layout;smallscreen=layout@only screen and (max-width: 768px)', 'general,smallscreen' ),
	'later'     => array( 'layout=;general=layout', 'general,layout' ),
	'first'     => array( 'layout=;general=layout', 'layout,general' ),
	'diamond'   => array( 'a=;b=a;c=a;d=b,c', 'd' ),
	'between'   => array( 'a=;b=a;c=', 'b,c,a' ),
	'deep'      => array( 'a=;b=a;c=b;d=c', 'd' ),
	'media'     => array( 'a=@print;b=a@screen', 'b' ),
	'twice'     => array( 'a=;b=a', 'b,b,a' ),
	'missing'   => array( 'a=nobody', 'a' ),
	'unlisted'  => array( 'a=', 'nobody' ),
	'again'     => array( 'a=;a=@print', 'a' ),
	'againdeps' => array( 'a=;a=nobody;b=a', 'b' ),
	'partial'   => array( 'c=;b=nobody;a=c,b', 'a' ),
	'nested'    => array( 'x=;y=nobody;m=x;n=m,y;z=n', 'z' ),
);
foreach ( $cases as $name => list( $registered, $queue ) ) {
	global $wp_styles;
	$wp_styles = new WP_Styles();
	foreach ( explode( ';', $registered ) as $item ) {
		list( $handle, $rest ) = explode( '=', $item, 2 );
		list( $deps, $media )  = array_pad( explode( '@', $rest, 2 ), 2, 'all' );
		$deps = '' === $deps ? array() : explode( ',', $deps );
		wp_register_style( $handle, content_url( "plugins/hyscribe-test/$handle.css" ), $deps, '1.0', $media );
	}
	ob_start();
	wp_print_styles( explode( ',', $queue ) );
	$printed = ob_get_clean();
	echo $name, "\t", $registered, "\t", $queue, "\t", bin2hex( $printed ), "\n";
}
