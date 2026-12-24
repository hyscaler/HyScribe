<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// get_attachment_link() of each attachment ID named in the environment
// variable HYSCRIBE_LINK_IDS (space separated) on a site with the options of
// HYSCRIBE_LINK_OPTIONS (a query string), printed as
//   ID<TAB>link
// for reference/attachment-page/golden.sh. It is the `link` that
// wp_prepare_attachment_for_js() gives the media library and the REST API
// gives an attachment. Run in the PHP container as a visitor; nothing is
// written.

require '/var/www/html/wp-load.php';

parse_str( (string) getenv( 'HYSCRIBE_LINK_OPTIONS' ), $options );
foreach ( $options as $name => $value ) {
	add_filter( "pre_option_$name", static fn() => $value );
}
$GLOBALS['wp_rewrite']->init();
foreach ( explode( ' ', (string) getenv( 'HYSCRIBE_LINK_IDS' ) ) as $id ) {
	echo $id, "\t", get_attachment_link( (int) $id ), "\n";
}
