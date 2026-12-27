<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What SimplePie's date parser answers for dates whose numbers are longer
// than its patterns take, one `date<TAB>Unix time or -` a line:
//   docker run --rm -i wordpress:7.2-php8.4-apache php < reference/rss/dates-golden.php \
//     > crates/hyscribe-render/tests/golden/rss-dates.tsv
date_default_timezone_set( 'UTC' );
require '/usr/src/wordpress/wp-includes/SimplePie/src/Parse/Date.php';
$parser = SimplePie\Parse\Date::get();
$long   = str_repeat( '2', 17 );
foreach ( array(
	'Wed, 04 Nov 2026 12:00:00 GMT',
	"Wed, {$long}04 Nov 2026 12:00:00 GMT",
	'Wed, 104 Nov 2026 12:00:00 GMT',
	'Wed, x4 Nov 2026 12:00:00 GMT',
	'Wed, -4 Nov 2026 12:00:00 GMT',
	"Wed, 04 Nov {$long}26 12:00:00 GMT",
	'Wed, 04 Nov 20261 12:00:00 GMT',
	'Wed, 04 Nov 99 12:00:00 GMT',
	'Wed, 04 Nov 0126 12:00:00 GMT',
	"Wed, 04 Nov 2026 {$long}:00:00 GMT",
	"Wed, 04 Nov 2026 12:{$long}:00 GMT",
	"Wed, 04 Nov 2026 12:00:{$long} GMT",
	'Wed, 04 Nov 2026 112:00:00 GMT',
	'Wed, 04 Nov 2026 99:99:99 GMT',
	"Wed, 04 Nov 2026 12:00:00 +{$long}",
	"{$long}-11-04",
	"2026-11-{$long}",
	"2026-11-04T12:00:{$long}Z",
) as $date ) {
	$time = $parser->parse( $date );
	echo $date, "\t", false === $time ? '-' : $time, "\n";
}
