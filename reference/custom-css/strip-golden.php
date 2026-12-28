<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Oracle for the custom CSS WordPress takes out of what a person without
// `edit_css` saves. Each line is
//   same, kept or null<TAB>hex(content)<TAB>hex(wp_strip_custom_css_from_blocks(content))<TAB>hex(content_save_pre of it for a visitor)
// `kept` marks content whose CSS WordPress keeps and still renders, `null` the
// same where `wp_kses_force_legacy_parser` answers true. Run through golden.sh
// inside the PHP WordPress oracle; nothing is written to the database.

require '/var/www/html/wp-load.php';

wp_set_current_user( 0 );

$group = static fn( $attrs ) => "<!-- wp:group $attrs -->\n<div class=\"wp-block-group\"><p>x</p></div>\n<!-- /wp:group -->";
$css   = '"css":"color:red;"';
$same  = array(
	'',
	'plain {"style":{"css":"x"}}',
	$group( '{}' ),
	$group( '{"style":{}}' ),
	$group( '{"style":"css"}' ),
	$group( '{"style":{"color":{"text":"red"}}}' ),
	$group( "{\"style\":{{$css}}}" ),
	$group( "{\"style\":{{$css}},\"layout\":{\"type\":\"flex\"}}" ),
	$group( "{\"align\":\"wide\",\"style\":{\"color\":{\"text\":\"red\"},$css},\"tagName\":\"main\"}" ),
	$group( '{"style":{"css":null}}' ),
	$group( '{"style":{"css":["a"]}}' ),
	$group( "{\"style\":{\":hover\":{{$css}}}}" ),
	$group( "{\"style\":{\":hover\":{{$css},\"color\":{\"text\":\"red\"}}}}" ),
	$group( "{\"style\":{\"@mobile\":{{$css},\":hover\":{{$css}}}}}" ),
	$group( "{\"style\":{\"@mobile\":{\"color\":{\"text\":\"red\"},\":hover\":{{$css}}}}}" ),
	$group( "{\"style\":{\":hover\":{{$css}},\"@mobile\":{{$css},\"a\":1}}}" ),
	$group( '{"style":{":hover":{}}}' ),
	$group( '{"style":{":hover":"x","@mobile":[]}}' ),
	$group( "{\"style\":{\"elements\":{\"link\":{{$css}}}}}" ),
	$group( "{\"css\":\"a\",\"style\":[{{$css}}]}" ),
	$group( "{\"style\":{{$css}},\"content\":\"a \\u003cb\\u003e \\u0022 \\u002d\\u002d \\u0026 \\\\ é\"}" ),
	$group( "{\"style\":{{$css}}" ),
	$group( "{\"style\":{{$css}},}" ),
	$group( "{\"style\":{{$css}},\"style\":{\"color\":{\"text\":\"red\"}}}" ),
	"<!-- wp:site-title {\"style\":{{$css}}} /-->",
	"<!-- wp:site-title {\"style\":{{$css}}}   /--> after",
	"<!-- wp:site-title {\"level\":2,\"style\":{{$css}}} /-->",
	"<!-- wp:acme/box {\"style\":{{$css}}} -->a<!-- /wp:acme/box -->",
	"before <!-- wp:site-title {\"style\":{{$css}}} /--> between <!-- wp:group -->" . $group( "{\"style\":{{$css},\"a\":1}}" ) . '<!-- /wp:group -->',
	"<!-- wp:group {\"style\":{{$css}}} -->never closed",
	"<!-- wp:group -->a<!-- /wp:group {\"style\":{{$css}}} -->",
	"<!--  wp:site-title {\"style\":{{$css}}} /--><!-- wp:more -->a<!-- /wp:more -->",
);
$kept  = array( "<!--\twp:site-title {\"style\":{{$css}}} /-->" );
$null  = array( "<!-- w\0p:site-title {\"style\":{{$css}}} /-->" );

foreach ( array( 'same' => $same, 'kept' => $kept, 'null' => $null ) as $mark => $cases ) {
	if ( 'null' === $mark ) {
		add_filter( 'wp_kses_force_legacy_parser', '__return_true', 11 );
	}
	foreach ( $cases as $content ) {
		$stripped = stripslashes( wp_strip_custom_css_from_blocks( addslashes( $content ) ) );
		$saved    = stripslashes( apply_filters( 'content_save_pre', addslashes( $content ) ) );
		echo $mark, "\t", bin2hex( $content ), "\t", bin2hex( $stripped ), "\t", bin2hex( $saved ), "\n";
	}
}
