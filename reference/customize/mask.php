<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/customize/golden.sh: argv[1] is the page, argv[2] the file
// of nonces and their actions, argv[3] the query, argv[4] the status and
// argv[5] where the masked page is kept. A page that is not a 200 prints
// as hex with the nonces and time masked. A 200 is made what hs-admin
// prints (its URLs, as hs_admin_page() of hyscribe-testkit puts them) with
// every nonce as %nonce%, a changeset UUID PHP made as %uuid%, the server's
// date as %date%, its millisecond clock as 0, the time of userSettings as
// %time% and each HyScribe version as %version%; it prints the SHA-256.
$page = file_get_contents( $argv[1] );
foreach ( file( $argv[2], FILE_IGNORE_NEW_LINES ) as $line ) {
	list( $nonce, $action ) = explode( "\t", $line );
	$page = str_replace( $nonce, "%nonce:$action%", $page );
}
$page = preg_replace( '/"time":"[0-9]+"/', '"time":"%time%"', $page );
if ( '200' !== $argv[4] ) {
	file_put_contents( $argv[5], $page );
	echo bin2hex( $page );
	exit;
}
if ( false === strpos( $argv[3], 'changeset_uuid=0' ) ) {
	$page = preg_replace( '/"uuid":"[0-9a-f-]{36}"/', '"uuid":"%uuid%"', $page );
}
$page = preg_replace( '/"(initialServerDate|publishDate)":"[0-9: -]{19}"/', '"$1":"%date%"', $page );
$page = preg_replace( '/"initialServerTimestamp":[0-9]+/', '"initialServerTimestamp":0', $page );

/** Each path after $from under $to, without `.php`. */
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

$page = hyscribe_paths( $page, '/wp-admin/', '/hs-admin/', "'?\"\\" );
$page = hyscribe_paths( $page, '\/wp-admin\/', '\/hs-admin\/', "'?\"" );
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
$page = preg_replace( '/(<p id="footer-upgrade" class="alignright">\n\t\tHyScribe )[^\t]*/', '$1%version%', $page );
$page = preg_replace( '#(https://github\.com/hyscaler/HyScribe/releases/tag/v)[^"]*#', '$1%version%', $page );
$page = preg_replace( '/(Learn more about the ).*?( version\.)/', '$1%version%$2', $page );
$page = preg_replace( '/(HyScribe%20version%3A%20).*?(%0D)/', '$1%version%$2', $page );
file_put_contents( $argv[5], $page );
echo 'sha256:', hash( 'sha256', $page );
