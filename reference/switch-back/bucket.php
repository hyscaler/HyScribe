<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The last check of the switch-back suite's bucket mode, run by run.sh in the
// PHP container once the pages are read, as it writes and deletes: PHP
// WordPress with S3 Uploads uploads each file HyScribe uploaded, and both
// attachments must come out the same but for what has to differ (the ID, the
// month, the "-1" of the second name and the sizes in bytes, as another
// encoder wrote them). Then PHP deletes HyScribe's attachments and its own,
// and no object of them may stay in the bucket.
$failures = array();
require '/var/www/html/wp-load.php';
require_once ABSPATH . 'wp-admin/includes/file.php';
require_once ABSPATH . 'wp-admin/includes/image.php';
global $wpdb;
wp_set_current_user( 1 );

// HyScribe took these files before the suite installed the plugin, so PHP
// makes them without the image sizes the plugin adds.
foreach ( array( 'ext_wide', 'ext_crop', 'ext_corner' ) as $size ) {
	remove_image_size( $size );
}

$upload = wp_get_upload_dir();
if ( ! str_starts_with( $upload['basedir'], 's3://' ) ) {
	echo "FAIL S3 Uploads is not at work: the uploads are in {$upload['basedir']}\n";
	exit( 1 );
}

// The meta the suite's later steps give an attachment, not its upload: the
// alternative text, the edit screen's lock and the slug it had before.
const HYSCRIBE_BUCKET_LATER = array( '_wp_attachment_image_alt', '_edit_lock', '_wp_old_slug' );

// What a reader of the attachment sees, the parts that must differ masked.
function hyscribe_bucket_seen( $id ) {
	$file = get_post_meta( $id, '_wp_attached_file', true );
	$stem = preg_replace( '/-(rotated|scaled)$/', '', pathinfo( $file, PATHINFO_FILENAME ) );
	$mask = function ( $value ) use ( &$mask, $stem ) {
		if ( is_array( $value ) ) {
			foreach ( $value as $key => $part ) {
				$value[ $key ] = in_array( $key, array( 'filesize', 'filesizeHumanReadable' ), true ) ? '%bytes%' : $mask( $part );
			}
			return $value;
		}
		return is_string( $value ) ? preg_replace( array( '#\b20\d\d/\d\d/#', '#' . preg_quote( $stem, '#' ) . '(?=[.-])#' ), array( '%month%/', '%name%' ), $value ) : $value;
	};
	$request = new WP_REST_Request( 'GET', "/wp/v2/media/$id" );
	$request->set_param( 'context', 'edit' );
	$rest = rest_do_request( $request )->get_data();
	$keys = array_keys( get_post_meta( $id ) );
	sort( $keys );
	return $mask(
		array(
			'attached file' => $file,
			'metadata'      => get_post_meta( $id, '_wp_attachment_metadata', true ),
			'meta keys'     => array_values( array_diff( $keys, HYSCRIBE_BUCKET_LATER ) ),
			'guid'          => get_post( $id )->guid,
			'URL'           => wp_get_attachment_url( $id ),
			'srcset'        => wp_get_attachment_image_srcset( $id, 'full' ),
			'REST'          => array_intersect_key( json_decode( wp_json_encode( $rest ), true ), array_flip( array( 'guid', 'media_type', 'mime_type', 'media_details', 'source_url', 'missing_image_sizes' ) ) ),
		)
	);
}

function hyscribe_bucket_diff( $php, $hyscribe, $at ) {
	if ( ! is_array( $php ) || ! is_array( $hyscribe ) ) {
		return $php === $hyscribe ? array() : array( "$at: " . wp_json_encode( $hyscribe ) . ' from HyScribe, ' . wp_json_encode( $php ) . ' from PHP' );
	}
	$diff = array();
	foreach ( array_unique( array_merge( array_keys( $php ), array_keys( $hyscribe ) ) ) as $key ) {
		$diff = array_merge( $diff, hyscribe_bucket_diff( $php[ $key ] ?? null, $hyscribe[ $key ] ?? null, "$at/$key" ) );
	}
	if ( ! $diff && array_keys( $php ) !== array_keys( $hyscribe ) ) {
		$diff[] = "$at: the keys in another order";
	}
	return $diff;
}

// HyScribe's uploads: the attachments of the last day, by the corpus file each is.
$made = array();
foreach ( $wpdb->get_col( "SELECT ID FROM $wpdb->posts WHERE post_type = 'attachment' AND post_date_gmt > UTC_TIMESTAMP() - INTERVAL 1 DAY ORDER BY ID" ) as $theirs ) {
	// Not $id, a global WordPress sets itself.
	$theirs = (int) $theirs;
	$name   = basename( get_post_meta( $theirs, '_wp_attached_file', true ) );
	$corpus = '/tmp/hyscribe-corpus/' . preg_replace( '/-rotated(?=\.\w+$)/', '', $name );
	if ( ! file_exists( $corpus ) ) {
		$corpus = preg_replace( '/-\d+(?=\.\w+$)/', '', $corpus );
	}
	if ( ! file_exists( $corpus ) ) {
		$failures[] = "attachment $theirs: no corpus file for $name";
		continue;
	}
	$request = new WP_REST_Request( 'POST', '/wp/v2/media' );
	$request->set_header( 'Content-Type', wp_check_filetype( $corpus )['type'] );
	$request->set_header( 'Content-Disposition', 'attachment; filename="' . basename( $corpus ) . '"' );
	$request->set_body( file_get_contents( $corpus ) );
	$parent = (int) get_post( $theirs )->post_parent;
	if ( $parent ) {
		$request->set_param( 'post', $parent );
	}
	$response = rest_do_request( $request );
	if ( 201 !== $response->get_status() ) {
		$failures[] = "PHP could not upload $name: " . wp_json_encode( $response->get_data() );
		continue;
	}
	$own    = (int) $response->get_data()['id'];
	$made[] = $theirs;
	$made[] = $own;
	// The bytes of the original are the corpus file's on both sides.
	foreach ( array( $theirs => 'HyScribe', $own => 'PHP' ) as $one => $who ) {
		$original = wp_get_original_image_path( $one ) ?: get_attached_file( $one );
		if ( sha1_file( $original ) !== sha1_file( $corpus ) ) {
			$failures[] = "attachment $one: the object $who put is not the file uploaded";
		}
	}
	if ( get_attached_file( $theirs ) === get_attached_file( $own ) ) {
		$failures[] = "attachment $theirs: PHP's upload took the same name, $name";
	}
	// WordPress's image editors give each size its bytes, as HyScribe does;
	// S3 Uploads' editor answers without them. The bytes are the object's.
	$php      = hyscribe_bucket_seen( $own );
	$hyscribe = hyscribe_bucket_seen( $theirs );
	foreach ( wp_get_attachment_metadata( $theirs )['sizes'] as $size => $info ) {
		$bytes = filesize( path_join( dirname( get_attached_file( $theirs ) ), $info['file'] ) );
		if ( $bytes !== ( $info['filesize'] ?? null ) ) {
			$failures[] = "attachment $theirs: the size $size is $bytes bytes, its metadata says " . wp_json_encode( $info['filesize'] ?? null );
		}
		if ( ! isset( $php['metadata']['sizes'][ $size ]['filesize'] ) ) {
			unset( $hyscribe['metadata']['sizes'][ $size ]['filesize'], $hyscribe['REST']['media_details']['sizes'][ $size ]['filesize'] );
		}
	}
	foreach ( hyscribe_bucket_diff( $php, $hyscribe, $name ) as $diff ) {
		$failures[] = "attachment $theirs differs at $diff";
	}
}
echo count( $made ) / 2, " uploads compared\n";
if ( count( $made ) < 2 ) {
	$failures[] = 'no upload was compared';
}

foreach ( $made as $theirs ) {
	if ( ! wp_delete_attachment( $theirs, true ) ) {
		$failures[] = "PHP could not delete the attachment $theirs";
	}
}

foreach ( $failures as $failure ) {
	echo "FAIL $failure\n";
}
echo count( $failures ), " failures\n";
exit( $failures ? 1 : 0 );
