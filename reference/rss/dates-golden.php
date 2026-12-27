<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// What SimplePie's date parser answers for each day, month and time zone it
// names, in each of its forms, and for dates its patterns take only in part
// (numbers longer than they read, comments, folded lines), one `date<TAB>Unix
// time or -<TAB>pattern or strtotime` a line, by what answered, a date's tabs
// and line ends written `\t`, `\r` and `\n`:
//   docker run --rm -i wordpress:7.2-php8.4-apache php < reference/rss/dates-golden.php \
//     > crates/hyscribe-render/tests/golden/rss-dates.tsv
date_default_timezone_set( 'UTC' );
require '/usr/src/wordpress/wp-includes/SimplePie/src/Parse/Date.php';
$parser = SimplePie\Parse\Date::get();
$long   = str_repeat( '2', 17 );
$dates  = array(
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
	// RFC 2822.
	'4 Nov 2026 12:00 GMT',
	'4 Nov 2026 9:00 GMT',
	'4 Nov 2026 12:0 GMT',
	'4 Nov 2026 12 GMT',
	'4 Nov 6 12:00 GMT',
	'4 Nov 049 12:00 GMT',
	'4 Nov 050 12:00 GMT',
	'4 Nov 999 12:00 GMT',
	'4 Nov 1000 12:00 GMT',
	'31 Feb 2026 12:00 GMT',
	'0 Nov 2026 12:00 GMT',
	'Published on 4 Nov 2026 12:00 GMT by hand',
	'4 Nov 2026 4 Nov 2025 12:00 GMT',
	'4 4 Nov 2026 12:00 GMT',
	'Wed,4 Nov 2026 12:00 GMT',
	'Wed 4 Nov 2026 12:00 GMT',
	'4Nov 2026 12:00 GMT',
	'4 Nov2026 12:00 GMT',
	'4 Novembers 2026 12:00 GMT',
	"4\tNov\t2026\t12 : 00 : 30\tGMT",
	"4 Nov 2026\r\n 12:00\r\n\t\r\n GMT",
	"4 Nov 2026\n12:00 GMT",
	"4 Nov 2026\r\n12:00 GMT",
	'4 Nov 2026 12:00 +0130',
	'4 Nov 2026 12:00 -0130',
	'4 Nov 2026 12:00 +013012',
	'4 Nov 2026 12:00 +01:30',
	'4 Nov 2026 12:00 +130',
	'4 Nov 2026 12:00 -9999',
	'4 Nov 2026 12:00+0130',
	'4 Nov 2026 12:00:30GMT',
	'4 Nov 2026 12:00 cet',
	'4 Nov 2026 12:00 CETXYZ',
	'4 Nov 2026 12:00 CET+1',
	'4 Nov 2026 12:00 XYZ',
	'4 Nov 2026 12:00 A',
	'4 Nov 2026 12:00 UT',
	'4 Nov 2026 12:00 Z',
	'4 Nov 2026 12:00 (CET)',
	'4 Nov 2026 12:00 (noon) CET',
	'(a (nested) one) 4 (four) Nov 2026 12:00 CET',
	'4 (a \\) bracket) Nov 2026 12:00 CET',
	'4 (a \\( bracket) Nov 2026 12:00 CET',
	'4 \\(four) Nov 2026 12:00 CET',
	'4 (four)Nov 2026 12:00 CET',
	'4 Nov 2026 12:00 CET (open',
	'4 (open Nov 2026 12:00 CET',
	'4 (open \\',
	'4 Nov 2026 12:00 CET)',
	'(',
	')',
	// No time zone: strtotime() reads it, its months in English alone.
	'4 Nov 2026 12:00',
	'Wed, 4 Nov 2026 12:00:30',
	'Wed 4 November 2026 12:00:30',
	'4 Nov 26 12:00',
	'4 Nov 70 12:00',
	'4 Nov 2026 24:00',
	'4 Nov 2026 25:00',
	'4 Nov 2026 12:60',
	'4 Nov 2026 12:00:60',
	'4 Nov 2026 12:00:61',
	'32 Nov 2026 12:00',
	'31 Nov 2026 12:00',
	'0 Nov 2026 12:00',
	'4 sept 2026 12:00',
	'4 Novembre 2026 12:00',
	'4 novembre 2026 12:00',
	'mercredi, 4 Nov 2026 12:00',
	'Tuesday, 4 Nov 2026 12:00',
	'x 4 Nov 2026 12:00',
	'104 Nov 2026 12:00',
	'4 Nov 2026 12:00 x',
	'Wed, 4 Nov 2026 9:00',
	'Wed, 4 Nov 2026 9:5:7 +0130',
	'Wed, 4 Nov 2026 9:00 -0130',
	'Wed, 4 Nov 2026 9:00 +9999',
	'Wed, 4 Nov 2026 9:00 UTC',
	'Wed, 4 Nov 2026 9:00 UT',
	'Wed, 4 Nov 2026 9:00 Z',
	'Wed, 4 Nov 2026 9:00 est',
	'Wed, 4 Nov 2026 9:00 EDT',
	'Wed, 4 Nov 2026 9:00 CST',
	'Wed, 4 Nov 2026 9:00 CDT',
	'Wed, 4 Nov 2026 9:00 MST',
	'Wed, 4 Nov 2026 9:00 MDT',
	'Wed, 4 Nov 2026 9:00 PST',
	'Wed, 4 Nov 2026 9:00 PDT',
	'Sun, 31 Nov 2026 9:00',
	'4 Nov 126 9:00',
	'4 Nov 099 9:00',
	'4 Nov 0026 9:00',
	'4 Nov 0126 9:00',
	'4 Nov 69 9:00',
	'4 Nov 70 9:00',
	'4 Nov 2026 9:00 +2500',
	'4 Nov 2026 9:00 +0159',
	'4 Nov 2026 9:00 +0160',
	'4 Nov 2026 9:00 +0175',
	'4 Nov 2026 9:00 +1459',
	'4 Nov 2026 9:00 +1500',
	'4 Nov 2026  9:00 +0100x',
	'Wed,, 4 Nov 2026 9:00',
	'Wed4 Nov 2026 9:00',
	'4 Nov 2026 9:00:',
	'4 Nov 2026 24:59:60',
	'Mon 4 Nov 2026 9:00',
	'Saturday, 4 Nov 2026 9:00',
	// RFC 850.
	'Wednesday, 04-Nov-26 12:00:30 GMT',
	'wed, 4-nov-49 12:00:30 cet',
	'mercredi, 4-novembre-50 12:00:30 CET',
	'Wednesday, 04-Nov-26 12:00:30 XYZ',
	'Wednesday, 04-Nov-26 12:00:30 TOOLONG',
	'Wednesday, 04-Nov-26 12:00:30 +0100',
	'Wednesday, 04-Nov-26 12:00:30',
	'Wednesday, 04-Nov-2026 12:00:30 GMT',
	'Wednesday,04-Nov-26 12:00:30 GMT',
	'Wednesday 04-Nov-26 12:00:30 GMT',
	'Nobody, 04-Nov-26 12:00:30 GMT',
	'x Wednesday, 04-Nov-26 12:00:30 GMT',
	'Wednesday, 04-Nov-26 12:00 GMT',
	"Wednesday,\t04-Nov-26 \t12:00:30 \tGMT",
	// asctime().
	'Wed Nov  4 12:00:30 2026',
	'mercredi novembre 4 12:00:30 2026',
	'Wed Nov  4 12:00:30 26',
	'Wed Nov  4 12:00:30 0050',
	'Wed Nov  4 12:00:30 0070',
	'Wed Nov  4 12:00:30 0100',
	'Wed Nov  4 12:00:30 0101',
	'Wed Nov  4 12:00 2026',
	'Wed Nov  4 12:00:30 2026 GMT',
	'Wed Nov  104 12:00:30 2026',
	'Nobody Nov  4 12:00:30 2026',
	'x Wed Nov  4 12:00:30 2026',
	// W3C.
	'2026',
	'0050',
	'0070',
	'0100',
	'0101',
	'202611',
	'2026-11',
	'2026-00',
	'2026-13',
	'2026-99',
	'20261104',
	'2026-1104',
	'2026-11-04',
	'2026-11-31',
	'2026-02-99',
	'2026-11-4',
	'2026-110',
	'2026-11T12:00Z',
	'2026-11-04T12Z',
	'2026-11-04T1Z',
	'2026-11-04T1200Z',
	'2026-11-04T120030Z',
	'2026-11-04t12:00:30Z',
	'2026-11-04 12:00:30Z',
	"2026-11-04 \tT 12:00:30Z",
	'2026-11-04T12:00:30z',
	'2026-11-0412:00:30Z',
	'2026-11-04T12:00:30.Z',
	'2026-11-04T12:00:30.4Z',
	'2026-11-04T12:00:30.5Z',
	'2026-11-04T12:00:30,5Z',
	'2026-11-04T12:00.5Z',
	'2026-11-04T12.5Z',
	"2026-11-04T12:00:30\n5Z",
	'2026-11-04T12:00:3095Z',
	'2026-11-04T12:00:30ZZ',
	'2026-11-04T12:00:30Z5Z',
	'2026-11-04T12:00:30.49999999999999999999999Z',
	'2026-11-04T12:00:30.99999999999999999999Z',
	'2026-11-04T12:00:30+01:30',
	'2026-11-04T12:00:30-0130',
	'2026-11-04T12:00:30+1:3',
	'2026-11-04T12:00:30+13',
	'2026-11-04T12:00:30+130',
	'2026-11-04T12:00:30+1',
	'2026-11-04T12:00:30+01300',
	'2026-11-04T12:00:30-05+0130',
	'2026-11-04T12:00:30.5+0130',
	'2026-11-04T99:99:99Z',
	'2026-11-04T12+01:00',
	'2026-11-04T12:00:30 Z',
	// W3C without a time zone: strtotime() reads it.
	'2026-11-04T12:00:30',
	'2026-11-04T12:00:30.7',
	'2026-11-04T12:00',
	'2026-11-04 12:00:30',
	'2026-11-04T12',
	'20261104T120030',
	'2026-11-04T25:00:00',
);
foreach ( array_keys( $parser->day ) as $day ) {
	$dates[] = "$day, 04-Nov-26 12:00:00 GMT";
	$dates[] = strtoupper( $day ) . ' Nov 4 12:00:00 2026';
}
foreach ( array_keys( $parser->month ) as $month ) {
	$dates[] = "4 $month 2026 12:00 GMT";
	$dates[] = 'Wed, 4-' . strtoupper( $month ) . '-26 12:00:00 GMT';
	$dates[] = 'Wed ' . ucfirst( $month ) . ' 4 12:00:00 2026';
}
// A capital that is no ASCII letter is another name.
$dates[] = '4 MÄRZ 2026 12:00 GMT';
$dates[] = '4 янв 2026 12:00 GMT';
foreach ( array_keys( $parser->timezone ) as $zone ) {
	$dates[] = "4 Nov 2026 12:00 $zone";
	$dates[] = 'Wed, 4-Nov-26 12:00:00 ' . strtolower( $zone );
}
// A date of each form cut short at each byte, and with each byte another.
foreach ( array( '4 Nov 2026 12:00:30 +0130', 'Wed, 4 Nov 2026 9:05:07 -0130', 'Wed, 04-Nov-26 12:00:30 CET', 'Wed Nov 4 12:00:30 2026', '2026-11-04T12:00:30.5+01:30' ) as $whole ) {
	for ( $at = 1; $at < strlen( $whole ); $at++ ) {
		// A letter alone is a time zone, of the time now.
		if ( 'W' !== substr( $whole, 0, $at ) ) {
			$dates[] = substr( $whole, 0, $at );
		}
		$dates[] = substr_replace( $whole, '?', $at, 1 );
	}
}
foreach ( $dates as $date ) {
	$time = $parser->parse( $date );
	$read = false;
	foreach ( array( 'w3cdtf', 'rfc2822', 'rfc850', 'asctime' ) as $form ) {
		$read = $read || false !== $parser->{"date_$form"}( $date );
	}
	echo strtr( $date, array( "\t" => '\t', "\r" => '\r', "\n" => '\n' ) ), "\t", false === $time ? '-' : $time, "\t", $read ? 'pattern' : 'strtotime', "\n";
}
