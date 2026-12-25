<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Reads a page on stdin and prints what the form checks need to compare, a
// token a line: the extension's marks and field, each form's name, the names
// of its inputs and textareas, its end and the login error. Pages differ in
// their addresses between PHP and HyScribe, which a token leaves out.
$page = stream_get_contents( STDIN );
preg_match_all(
	'#<!--ext-[^>]*-->|<p class="ext-check">|<form[^>]*?(?:name|id)="([\w-]+)"|<input[^>]*?name="([\w-]+)"|<textarea[^>]*?name="([\w-]+)"|</form>|<div[^>]*id="login_error"[^>]*>.*?</div>#s',
	$page,
	$all,
	PREG_SET_ORDER
);
foreach ( $all as $m ) {
	$token = $m[0];
	if ( 0 === strpos( $token, '<!--' ) ) {
		echo $token, "\n";
	} elseif ( '<p class="ext-check">' === $token ) {
		echo "field\n";
	} elseif ( 0 === strpos( $token, '<form' ) ) {
		echo 'form:', $m[1], "\n";
	} elseif ( 0 === strpos( $token, '<input' ) ) {
		echo 'input:', $m[2], "\n";
	} elseif ( 0 === strpos( $token, '<textarea' ) ) {
		echo 'textarea:', $m[3], "\n";
	} elseif ( '</form>' === $token ) {
		echo "/form\n";
	} else {
		echo 'error:', trim( preg_replace( '/\s+/', ' ', $token ) ), "\n";
	}
}
