<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for hyscribe-mail's attachment types: the MIME type PHPMailer gives
// an attached file by its name, for every extension of its own table and names
// of other shapes. Lines are `name <TAB> type`.
//   docker run --rm -i --network none wordpress:7.2-php8.4-apache php /dev/stdin /usr/src/wordpress \
//     < reference/mail/types-golden.php > crates/hyscribe-mail/tests/golden/attachment-types.tsv

$source = rtrim( $argv[1], '/' ) . '/wp-includes/PHPMailer/PHPMailer.php';
require $source;

preg_match_all( "/^\s+'(\w+)' => '[a-z]+\//m", file_get_contents( $source ), $found );
$names = array_map( fn( $ext ) => "file.$ext", $found[1] );
$names = array_merge( $names, array( 'README', 'a.pdf.log', 'a.log.unknown', 'UPPER.PDF', 'a.', 'a-b_c.1' ) );
foreach ( $names as $name ) {
	echo $name, "\t", PHPMailer\PHPMailer\PHPMailer::filenameToType( "/uploads/$name" ), "\n";
}
