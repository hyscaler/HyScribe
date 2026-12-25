<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/customize/golden.sh: prints the SHA-256 of the pane's script
// (customize_pane_settings()) of the masked page in argv[1], a tab, and the
// SHA-256 of the data its background and header controls localize, each as
// a line "var <name> = <json>;".
$page  = file_get_contents( $argv[1] );
$start = strrpos( $page, "<script>\n\t\t\tvar _wpCustomizeSettings = " );
$mark  = "//# sourceURL=WP_Customize_Manager%3A%3Acustomize_pane_settings\n</script>\n";
$end   = strpos( $page, $mark, $start ) + strlen( $mark );
$extra = '';
foreach ( array( '_wpCustomizeBackground', '_wpCustomizeHeader' ) as $name ) {
	if ( preg_match( '/^var ' . $name . ' = .*;$/m', $page, $found ) ) {
		$extra .= $found[0] . "\n";
	}
}
echo hash( 'sha256', substr( $page, $start, $end - $start ) ), "\t", hash( 'sha256', $extra );
