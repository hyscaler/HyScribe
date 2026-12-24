<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// For reference/customize/golden.sh: argv[1] and the pages after it are the
// masked pages of the stored media variants. Prints, as JSON, the attachment each media control
// holds there by ID, as PHP's Customizer shows it in the admin, where
// wp_prepare_attachment_for_js() has the admin's filters, with the
// theme's content width: what the tests answer a control's attachment from.
$out = array();
foreach ( array_slice( $argv, 1 ) as $file ) {
	$page = file_get_contents( $file );
	foreach ( array( 'site_icon', 'custom_logo', 'header_video', 'header_image', 'background_image' ) as $id ) {
		if ( preg_match( '/^c\["' . $id . '"\] = (.*);$/m', $page, $found ) ) {
			$control = json_decode( $found[1], true );
			if ( isset( $control['attachment']['id'] ) ) {
				$out[ $control['attachment']['id'] ] = $control['attachment'];
			}
		}
	}
}
ksort( $out );
$out[999] = null;
echo json_encode( $out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES ), "\n";
