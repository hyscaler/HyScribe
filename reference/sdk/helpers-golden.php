<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What PHP answers for the helpers the SDK runs in the component (SDK 0.8),
// absint() of strings and sanitize_key(), and for the host's helpers it
// asks for: sanitize_text_field(), sanitize_email(), esc_js(),
// wp_kses_post(), add_query_arg() and remove_query_arg(), as
// crates/hyscribe-sdk/tests/golden/helpers.tsv: function<TAB>hex(input)<TAB>hex(output)
// (the query functions' input is the URL, their arguments fixed below).
// Run in the PHP container:
//   docker exec -i hyscribe-default-install-php php /dev/stdin < reference/sdk/helpers-golden.php \
//     > crates/hyscribe-sdk/tests/golden/helpers.tsv
require '/var/www/html/wp-load.php';

$cases = array(
	'absint'              => array( '12', '-12', ' 7x', "\t\n3", '+4', '1.9', '-1.9', '1e3', '2.5e1', '.5', 'abc', '', '0x1A', '9223372036854775807', '1e', '1e+2', '00012' ),
	'sanitize_key'        => array( 'My-Key_1', 'a b!c', 'ÉLAN', '', 'UPPER', 'a.b/c' ),
	'sanitize_text_field' => array( " a\t<b>b</b>%20 ", "x < y", "a\nb", '<script>x</script>y', 'ok' ),
	'sanitize_email'      => array( 'a b@x.test', 'Ann@Example.Test', 'bad', 'a@b' ),
	'esc_js'              => array( "it's \"q\"\n<b>", "a\rb", '&amp;&#039;' ),
	'wp_kses_post'        => array( '<b onclick="x">a</b><script>y</script>', '<a href="javascript:x">l</a>' ),
	'add_query_arg'       => array( 'http://a.test/x?b=1', 'http://a.test/x?c=2#f', '/rel', 'http://a.test/' ),
	'remove_query_arg'    => array( 'http://a.test/x?b=1&c=2&d=3', '/y?c=1' ),
);
foreach ( $cases as $function => $inputs ) {
	foreach ( $inputs as $input ) {
		switch ( $function ) {
			case 'add_query_arg':
				$output = add_query_arg( array( 'c' => 'x y', 'b' => false, 'n' => '1' ), $input );
				break;
			case 'remove_query_arg':
				$output = remove_query_arg( array( 'c', 'd' ), $input );
				break;
			default:
				$output = (string) $function( $input );
		}
		printf( "%s\t%s\t%s\n", $function, bin2hex( $input ), bin2hex( $output ) );
	}
}
