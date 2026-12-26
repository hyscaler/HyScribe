<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by reference/classic-editor/golden.sh with plain PHP: prints as hex
// the answer in the file $argv[1] of the case $argv[2], with the nonces of
// the file $argv[3] masked as %nonce:<action>% and what depends on the time
// of the request as `%now%`: the lock, the clock of the heartbeat, how long
// ago a revision was made, `cur_*` in the date's fields, and those fields
// where the post is published immediately. The link to the comments of an
// address, the container's, is left out.

$page = file_get_contents( $argv[1] );
foreach ( file( $argv[3], FILE_IGNORE_NEW_LINES ) as $line ) {
	list( $nonce, $action ) = explode( "\t", $line );
	$page = str_replace( $nonce, "%nonce:$action%", $page );
}
$from = strpos( $page, '<div id="screen-meta"' );
$to   = strpos( $page, '<div class="clear"></div></div><!-- wpbody-content -->' );
if ( ! str_starts_with( $argv[2], 'page-' ) && false !== $from && false !== $to ) {
	$page = substr( $page, $from, $to - $from );
}
$masks = array(
	'/("time":"|"server_time":)\d+/'                        => '$1%now%',
	'/(id="active_post_lock" value=")\d+/'                  => '$1%now%',
	'/("new_lock":")\d+/'                                   => '$1%now%',
	'/\d+ (?:sec|min|minute|hour|day|week|month|year)s? ago/' => '%now%',
	'/\d+:\d\d:\d\d [ap]m/'                                 => '%now%',
	'/<a href="[^"]*edit-comments\.php\?s=[^"]*">[^<]*<\/a>/' => '',
	'/(name="cur_\w\w" value=")\d+/'                        => '$1%now%',
);
if ( str_contains( $page, 'Publish <b>immediately</b>' ) ) {
	$masks['/(name="(?:hidden_)?(?:mm|jj|aa|hh|mn|ss)" value=")\d+/'] = '$1%now%';
	$masks['/(<option value="\d\d" data-text="\w+" ) selected=\'selected\'/'] = '$1';
}
echo bin2hex( preg_replace( array_keys( $masks ), $masks, $page ) );
