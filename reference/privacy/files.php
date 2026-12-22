<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by reference/privacy/golden.sh after each request: the mails
// capture.php kept, then the names in the exports folder and what is in
// each file written since the last run, the export's time as `%now%`.

$mails = '/tmp/hyscribe-mails';
if ( is_file( $mails ) ) {
	echo file_get_contents( $mails );
	unlink( $mails );
}
$dir  = '/var/www/html/wp-content/uploads/wp-personal-data-exports/';
$seen = is_file( '/tmp/hyscribe-seen' ) ? unserialize( file_get_contents( '/tmp/hyscribe-seen' ) ) : array();
$files = glob( $dir . '*' );
$names = preg_replace( '/^(wp-personal-data-file-)[A-Za-z0-9]{32}(?=\.zip$)/', '$1%key%', array_map( 'basename', $files ) );
sort( $names );
echo 'files|', implode( '|', $names ), "\n";
foreach ( $files as $file ) {
	$hash = md5_file( $file );
	if ( ( $seen[ $file ] ?? '' ) === $hash ) {
		continue;
	}
	$seen[ $file ] = $hash;
	if ( ! str_ends_with( $file, '.zip' ) ) {
		echo 'entry|', basename( $file ), "\n", file_get_contents( $file );
		continue;
	}
	$zip = new ZipArchive();
	$zip->open( $file );
	for ( $i = 0; $i < $zip->numFiles; $i++ ) {
		$body = $zip->getFromIndex( $i );
		$body = preg_replace( '/("name":"On","value":"|<th>On<\/th><td>)[-0-9: ]{19}/', '$1%now%', $body );
		echo 'entry|', $zip->getNameIndex( $i ), "\n", $body, "\n";
	}
}
file_put_contents( '/tmp/hyscribe-seen', serialize( $seen ) );
