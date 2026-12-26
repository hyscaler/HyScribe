<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by golden.sh inside the PHP container: what wp_new_comment() does with
// a comment `$wpdb` refuses to insert, invalid UTF-8 or a text longer than its
// column, which it strips, filters and checks again. Every case runs in a
// transaction that is rolled back. Prints, tab separated:
//   <case> <the fields changed, JSON of hex> <answer> <outcome>
//   <the row, hex joined by |> <pre_comment_approved's calls> <comment_post's>
// where the answer is `none` for the status given back, the outcome `id`,
// `false` or `error:<code>`, a row its author, email, URL, content, agent
// and status, a call `status:hex( content ):hex( author )`, and comment_post's
// the same of the data it is handed.

define( 'WP_USE_THEMES', false );
require '/var/www/html/wp-load.php';
global $wpdb;
$wpdb->suppress_errors();

add_filter( 'pre_wp_mail', '__return_true' );
$long  = str_repeat( 'a', 300 );
$cases = array(
	'valid'              => array(),
	'content'            => array( 'comment_content' => "Bad \xff text" ),
	'content-cut'        => array( 'comment_content' => "Cut \xe2\x82 here \xf0\x9f\x98\x80" ),
	'content-markup'     => array( 'comment_content' => "A <b title=\"\xff\">bold\xff</b> <script>x\xff()</script>text" ),
	'content-only'       => array( 'comment_content' => "\xff\xfe" ),
	'content-long'       => array( 'comment_content' => str_repeat( 'b', 65540 ) ),
	'content-long-markup' => array( 'comment_content' => str_repeat( 'b', 65530 ) . '<a href="http://example.test/">x</a>' ),
	'content-long-utf8'  => array( 'comment_content' => str_repeat( "\xc3\xa9", 32770 ) ),
	'author'             => array( 'comment_author' => "Ann \xff Lee" ),
	'author-long'        => array( 'comment_author' => $long ),
	'author-long-utf8'   => array( 'comment_author' => 'a' . str_repeat( "\xc3\xa9", 130 ) ),
	'email'              => array( 'comment_author_email' => "an\xffn@example.test" ),
	'email-long'         => array( 'comment_author_email' => $long . '@example.test' ),
	'url'                => array( 'comment_author_url' => "http://example.test/\xff" ),
	'url-long'           => array( 'comment_author_url' => "http://example.test/$long" ),
	'agent'              => array( 'comment_agent' => "Agent \xff" ),
	'agent-long'         => array( 'comment_agent' => $long ),
	'content-and-agent'  => array( 'comment_content' => "Bad \xff text", 'comment_agent' => "Agent \xff" ),
	'content-duplicate'  => array( 'comment_content' => "Said \xffalready" ),
	'content-disallowed' => array( 'comment_content' => "A bad\xffword" ),
	'content-quotes'     => array( 'comment_content' => "It's \\ \"bad\" \xff" ),
);
foreach ( $cases as $case => $fields ) {
	foreach ( array( 'none', 'spam', 0 ) as $answer ) {
		$wpdb->query( 'START TRANSACTION' );
		if ( 'content-duplicate' === $case ) {
			$wpdb->insert(
				$wpdb->comments,
				array(
					'comment_post_ID'      => 1,
					'comment_author'       => 'Ann',
					'comment_author_email' => 'ann@example.test',
					'comment_content'      => 'Said already',
					'comment_approved'     => '1',
					'comment_date'         => '2026-10-27 08:00:00',
					'comment_date_gmt'     => '2026-10-27 08:00:00',
				)
			);
		}
		if ( 'content-disallowed' === $case ) {
			add_filter( 'pre_option_disallowed_keys', fn() => 'badword' );
		}
		$calls = array();
		$said  = array();
		$told  = fn( $status, $data ) => $status . ':' . bin2hex( wp_unslash( $data['comment_content'] ) ) . ':' . bin2hex( wp_unslash( $data['comment_author'] ) );
		add_filter(
			'pre_comment_approved',
			function ( $approved, $data ) use ( &$calls, $answer, $told ) {
				$calls[] = $told( $approved, $data );
				return 'none' === $answer ? $approved : $answer;
			},
			10,
			2
		);
		add_action(
			'comment_post',
			function ( $id, $approved, $data ) use ( &$said, $told ) {
				$said[] = $told( $approved, $data );
			},
			10,
			3
		);
		$id  = wp_new_comment(
			wp_slash(
				$fields + array(
					'comment_post_ID'      => 1,
					'comment_author'       => 'Ann',
					'comment_author_email' => 'ann@example.test',
					'comment_author_url'   => '',
					'comment_content'      => 'A plain comment.',
					'comment_type'         => 'comment',
					'comment_parent'       => 0,
					'user_id'              => 0,
					'comment_author_IP'    => '192.0.2.7',
					'comment_agent'        => 'Oracle',
				)
			),
			true
		);
		$row = '';
		if ( is_wp_error( $id ) ) {
			$outcome = 'error:' . $id->get_error_code();
		} elseif ( ! $id ) {
			$outcome = 'false';
		} else {
			$outcome = 'id';
			$found   = $wpdb->get_row( $wpdb->prepare( "SELECT comment_author, comment_author_email, comment_author_url, comment_content, comment_agent, comment_approved FROM {$wpdb->comments} WHERE comment_ID = %d", $id ), ARRAY_N );
			$row     = implode( '|', array_map( 'bin2hex', $found ) );
		}
		echo $case, "\t", wp_json_encode( (object) array_map( 'bin2hex', $fields ) ), "\t", $answer, "\t", $outcome, "\t", $row, "\t", implode( ',', $calls ), "\t", implode( ',', $said ), "\n";
		remove_all_filters( 'pre_comment_approved' );
		remove_all_actions( 'comment_post' );
		remove_all_filters( 'pre_option_disallowed_keys' );
		$wpdb->query( 'ROLLBACK' );
		wp_cache_flush();
	}
}
