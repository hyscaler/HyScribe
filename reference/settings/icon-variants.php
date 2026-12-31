<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/settings/icon-golden.sh, through filters
// only: the Site Icon of each variant is the attachment named below, and
// i1gone's is an ID with no post, i1noup (icon 961) takes upload_files from
// everyone, and every date of now is printed at
// 1794500000, the test site's clock.
$hyscribe_icons = array(
	'i1alt'   => '961',
	'i1plain' => '962',
	'i1zero'  => '963',
	'i1odd'   => '964',
	'i1pdf'   => '965',
	'i1gone'  => '969',
	'i1noup'  => '961',
);
$hyscribe_variant = $_COOKIE['hyscribe_variant'] ?? '';
if ( isset( $hyscribe_icons[ $hyscribe_variant ] ) ) {
	add_filter( 'pre_option_site_icon', fn() => $hyscribe_icons[ $hyscribe_variant ] );
}
if ( 'i1noup' === $hyscribe_variant ) {
	add_filter( 'user_has_cap', fn( $caps ) => array_merge( $caps, array( 'upload_files' => false ) ) );
}
add_filter(
	'date_i18n',
	fn( $date, $format, $timestamp, $gmt ) => wp_date( $format, 1794500000, $gmt ? new DateTimeZone( 'UTC' ) : null ),
	10,
	4
);
