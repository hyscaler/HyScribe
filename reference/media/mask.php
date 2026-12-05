<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/media/golden.sh: prints the page in argv[1] with the
// nonces of argv[2] and the time masked, hex encoded. With argv[3] set,
// a Theme Test Data page, whose content is not ours to commit, it prints
// hashes instead, of the page under hs-admin's URLs (as hs_admin_page() of
// hyscribe-testkit put it before ADR 0008's 2026-11-17 amendment, keeping
// relative form actions' `.php`; the oracle shows no update notice) with every
// nonce as %nonce% and each HyScribe version it prints as %version%: sha256
// of its screen meta and content, a tab, and
// sha256 of all of it. A list sorted
// by author or parent, or the search for jpg (its results tie on their dates),
// whose ties the database breaks as it goes, is
// hashed without its rows (argv[4] is the screen).
$page = file_get_contents( $argv[1] );
foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
	list( $nonce, $action ) = explode( "\t", $line );
	$page = str_replace( $nonce, "%nonce:$action%", $page );
}
$page = preg_replace( '/"time":"[0-9]+"/', '"time":"%time%"', $page );
$page = preg_replace( '/(id="active_post_lock" value=")[0-9]+:/', '$1%now%:', $page );
// Refusals and redirects hold none of the fixture's content.
if ( empty( $argv[3] ) || preg_match( "/^(302|403)\t/", $page ) ) {
	echo bin2hex( $page );
	exit;
}

/** `admin_paths()`: each path after $from under $to, without `.php`. */
function hyscribe_paths( $page, $from, $to, $stops ) {
	$out = '';
	while ( false !== ( $at = strpos( $page, $from ) ) ) {
		$out .= substr( $page, 0, $at ) . $to;
		$tail = substr( $page, $at + strlen( $from ) );
		$end  = strcspn( $tail, $stops );
		$file = substr( $tail, 0, $end );
		$out .= str_ends_with( $file, '.php' ) ? substr( $file, 0, -4 ) : $file;
		$page = substr( $tail, $end );
	}
	return $out . $page;
}

$page = hyscribe_paths( $page, '/wp-admin/', '/hs-admin/', "'?\"" );
$page = hyscribe_paths( $page, '%2Fwp-admin%2F', '%2Fhs-admin%2F', "%'\"&" );
$page = str_replace( '/wp-login.php', '/hs-login', $page );
foreach ( array( "href='", 'href="', '"url":"' ) as $prefix ) {
	$out = '';
	while ( false !== ( $at = strpos( $page, $prefix ) ) ) {
		$out .= substr( $page, 0, $at + strlen( $prefix ) );
		$tail = substr( $page, $at + strlen( $prefix ) );
		$end  = strcspn( $tail, "'?\"" );
		$file = substr( $tail, 0, $end );
		$out .= str_ends_with( $file, '.php' ) && ! str_contains( $file, '/' ) ? substr( $file, 0, -4 ) : $file;
		$page = substr( $tail, $end );
	}
	$page = $out . $page;
}
$page = preg_replace( '/%nonce:[^%]*%/', '%nonce%', $page );
// Every HyScribe version the admin's look prints (the footer, the welcome
// panel's release notes link and text, the porting mail's body), so a release
// leaves the hashes as they are.
$page = preg_replace( '/(<p id="footer-upgrade" class="alignright">\n\t\tHyScribe )[^\t]*/', '$1%version%', $page );
$page = preg_replace( '#(https://github\.com/hyscaler/HyScribe/releases/tag/v)[^"]*#', '$1%version%', $page );
$page = preg_replace( '/(Learn more about the ).*?( version\.)/', '$1%version%$2', $page );
$page = preg_replace( '/(HyScribe%20version%3A%20).*?(%0D)/', '$1%version%$2', $page );
if ( preg_match( '/orderby=(author|parent)|s=jpg/', $argv[4] ) ) {
	$start = strpos( $page, '<tbody id="the-list"' );
	$page  = substr( $page, 0, $start ) . substr( $page, strpos( $page, "\t</tbody>" ) );
}
$start = strpos( $page, '<div id="screen-meta"' );
$own   = false === $start ? $page : substr( $page, $start, strpos( $page, '<!-- wpbody-content -->' ) - $start );
echo hash( 'sha256', $own ), "\t", hash( 'sha256', $page );
