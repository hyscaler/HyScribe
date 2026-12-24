<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The write oracle's classic image editor: wp_ajax_image_editor()'s save
// and scale (wp_save_image()) and wp_ajax_crop_image(), as admin-ajax.php
// runs them, on an attachment of the image corpus (golden.sh copies it
// beside these files) with the ID 9301, as user 1. The attachment, its
// files and its rows are the case's setup, so its rows are not in the
// diff: the file photo.jpg, two sizes the editor replaces, and metadata
// written out in full. What a case answers and the files it leaves are
// written to answers.tsv as JSON, masked as the rows are, which golden.sh
// copies to crates/hyscribe-http/tests/golden/image-editor-answers.tsv.
// The files written under the uploads folder are deleted after, as the
// rows are rolled back.

$editor_corpus = __DIR__ . '/corpus/';

// Every file under the uploads folder.
$editor_list = function () {
	$dir = wp_upload_dir()['basedir'];
	wp_mkdir_p( $dir );
	$all = array();
	foreach ( new RecursiveIteratorIterator( new RecursiveDirectoryIterator( $dir, FilesystemIterator::SKIP_DOTS ) ) as $file ) {
		$all[] = $file->getPathname();
	}
	sort( $all );
	return $all;
};

// The attachment 9301: photo.jpg and the two sizes it names, and its rows.
$editor_attachment = function ( $backup = null ) use ( $editor_corpus ) {
	$dir  = wp_upload_dir();
	$file = $dir['subdir'] ? ltrim( $dir['subdir'], '/' ) . '/photo.jpg' : 'photo.jpg';
	wp_mkdir_p( $dir['path'] );
	copy( $editor_corpus . 'photo.jpg', $dir['path'] . '/photo.jpg' );
	copy( $editor_corpus . 'small.jpg', $dir['path'] . '/photo-150x150.jpg' );
	copy( $editor_corpus . 'small.jpg', $dir['path'] . '/photo-300x200.jpg' );
	$size = getimagesize( $dir['path'] . '/photo.jpg' );
	$id   = wp_insert_attachment(
		array(
			'import_id'      => 9301,
			'post_title'     => 'Oracle photo',
			'post_mime_type' => 'image/jpeg',
			'post_author'    => 1,
		),
		$file
	);
	$meta = array(
		'width'      => $size[0],
		'height'     => $size[1],
		'file'       => $file,
		'filesize'   => filesize( $dir['path'] . '/photo.jpg' ),
		'sizes'      => array(
			'thumbnail' => array(
				'file'      => 'photo-150x150.jpg',
				'width'     => 150,
				'height'    => 150,
				'mime-type' => 'image/jpeg',
				'filesize'  => 1000,
			),
			'medium'    => array(
				'file'      => 'photo-300x200.jpg',
				'width'     => 300,
				'height'    => 200,
				'mime-type' => 'image/jpeg',
				'filesize'  => 2000,
			),
		),
		'image_meta' => wp_read_image_metadata( $dir['path'] . '/photo.jpg' ),
	);
	wp_update_attachment_metadata( $id, $meta );
	if ( $backup ) {
		update_post_meta( $id, '_wp_attachment_backup_sizes', $backup );
	}
	return $id;
};

// The value with what depends on the run masked, as the rows are.
$editor_mask = function ( $text ) {
	$text = str_replace( gmdate( 'Y/m/' ), '%ym%/', $text );
	return preg_replace( '/-e\d{13}/', '-e%suffix%', $text );
};

// admin-ajax.php's `$action` over `$fields`: what it printed.
$editor_ajax = function ( $action, $fields ) {
	$_GET     = array();
	$_POST    = wp_slash( $fields + array( 'action' => $action ) );
	$_REQUEST = $_POST;
	$stop     = fn() => fn() => throw new Exception( 'stopped' );
	add_filter( 'wp_die_handler', $stop );
	add_filter( 'wp_die_ajax_handler', $stop );
	add_filter( 'wp_doing_ajax', '__return_true' );
	ob_start();
	try {
		call_user_func( 'wp_ajax_' . str_replace( '-', '_', $action ), '' );
	} catch ( Exception $stopped ) {
		unset( $stopped );
	}
	$out = ob_get_clean();
	remove_filter( 'wp_die_handler', $stop );
	remove_filter( 'wp_die_ajax_handler', $stop );
	remove_filter( 'wp_doing_ajax', '__return_true' );
	return $out;
};

// What the answer shows of an attachment's JSON: the panel is a hash of nothing.
$editor_answer = function ( $out ) use ( $editor_mask ) {
	$json = json_decode( $out, true );
	if ( isset( $json['data']['html'] ) ) {
		$json['data']['html'] = '%html%';
	}
	if ( isset( $json['data']['filename'] ) ) {
		$json['data'] = array_intersect_key(
			$json['data'],
			array_flip( array( 'success', 'context', 'type', 'subtype', 'mime', 'width', 'height', 'filename', 'url', 'title', 'sizes' ) )
		);
		$json['data']['sizes'] = array_keys( $json['data']['sizes'] ?? array() );
	}
	return $editor_mask( wp_json_encode( $json, JSON_UNESCAPED_SLASHES ) );
};

// A case: the attachment (after `$prepare( $id )`), then `$action` over `$fields( $id )`, its answer and the files it leaves noted under `$name`.
$editor_case = function ( $name, $action, $fields, $prepare = null, $backup = null ) use ( $editor_list, $editor_attachment, $editor_ajax, $editor_answer, $editor_mask ) {
	return array(
		'setup'  => function () use ( $editor_list, $editor_attachment, $prepare, $backup ) {
			$kept = $editor_list();
			$id   = $editor_attachment( $backup );
			if ( $prepare ) {
				$prepare( $id );
			}
			return array( $kept, $id, $editor_list() );
		},
		'action' => function ( $state ) use ( $name, $action, $fields, $editor_list, $editor_ajax, $editor_answer, $editor_mask ) {
			list( $kept, $id, $start ) = $state;
			$out   = $editor_ajax( $action, $fields( $id ) );
			$made  = array_values( array_diff( $editor_list(), $start ) );
			$uploads = wp_upload_dir()['basedir'] . '/';
			$files = array_map( fn( $path ) => $editor_mask( substr( $path, strlen( $uploads ) ) ), $made );
			file_put_contents( __DIR__ . '/answers.tsv', $name . "\t" . $editor_answer( $out ) . "\t" . wp_json_encode( $files, JSON_UNESCAPED_SLASHES ) . "\n", FILE_APPEND );
			foreach ( array_diff( $editor_list(), $kept ) as $file ) {
				unlink( $file );
			}
		},
	);
};

// The fields of wp_ajax_image_editor()'s `$do` over the attachment `$id`, with `$more`.
$editor_fields = function ( $do, $more ) {
	return function ( $id ) use ( $do, $more ) {
		return $more + array(
			'postid'      => (string) $id,
			'do'          => $do,
			'_ajax_nonce' => wp_create_nonce( "image_editor-$id" ),
		);
	};
};

// A turn, then an edit of the attachment before: what the first leaves behind.
$editor_first = function ( $id ) use ( $editor_ajax ) {
	$editor_ajax(
		'image-editor',
		array(
			'postid'      => (string) $id,
			'do'          => 'save',
			'history'     => '[{"f":1}]',
			'target'      => 'all',
			'_ajax_nonce' => wp_create_nonce( "image_editor-$id" ),
		)
	);
};

// wp_ajax_crop_image() over the attachment `$id`, cropped as `$context`.
$editor_crop = function ( $context, $details = null ) {
	return function ( $id ) use ( $context, $details ) {
		return array(
			'id'          => (string) $id,
			'context'     => $context,
			'nonce'       => wp_create_nonce( "image_editor-$id" ),
			'cropDetails' => $details ?? array(
				'x1'         => '10',
				'y1'         => '20',
				'width'      => '200',
				'height'     => '200',
				'dst_width'  => '100',
				'dst_height' => '100',
			),
		);
	};
};

$editor_turn = '[{"r":-90}]';

// A case that refuses before it writes: it records an empty golden.
$editor_none = fn( $case ) => $case + array( 'nothing' => true );

// A case that makes the site icon of the first attachment.
$editor_icon = function ( $id ) {
	add_post_meta( $id, '_wp_attachment_context', 'site-icon', true );
};

return array(
	'image-editor-save'                  => $editor_case( 'image-editor-save', 'image-editor', $editor_fields( 'save', array( 'history' => $editor_turn, 'target' => 'all' ) ) ),
	'image-editor-save-full'             => $editor_case( 'image-editor-save-full', 'image-editor', $editor_fields( 'save', array( 'history' => '[{"c":{"x":10,"y":10,"w":100,"h":80,"r":2}}]', 'target' => 'full', 'context' => 'edit-attachment' ) ) ),
	'image-editor-save-nothumb'          => $editor_case( 'image-editor-save-nothumb', 'image-editor', $editor_fields( 'save', array( 'history' => '[{"f":2},{"r":90}]', 'target' => 'nothumb' ) ) ),
	'image-editor-save-no-target'        => $editor_none( $editor_case( 'image-editor-save-no-target', 'image-editor', $editor_fields( 'save', array( 'history' => $editor_turn ) ) ) ),
	'image-editor-save-twice'            => $editor_case( 'image-editor-save-twice', 'image-editor', $editor_fields( 'save', array( 'history' => $editor_turn, 'target' => 'all' ) ), $editor_first ),
	'image-editor-save-kept-backup'      => $editor_case(
		'image-editor-save-kept-backup',
		'image-editor',
		$editor_fields( 'save', array( 'history' => $editor_turn, 'target' => 'all' ) ),
		null,
		array(
			'full-orig'      => array( 'width' => 50, 'height' => 40, 'filesize' => 100, 'file' => 'photo-first.jpg' ),
			'thumbnail-orig' => array( 'file' => 'photo-first-150x150.jpg', 'width' => 150, 'height' => 150, 'mime-type' => 'image/jpeg', 'filesize' => 10 ),
		)
	),
	'image-editor-save-empty-history'    => $editor_none( $editor_case( 'image-editor-save-empty-history', 'image-editor', $editor_fields( 'save', array( 'history' => '[]', 'target' => 'all' ) ) ) ),
	'image-editor-save-nothing'          => $editor_none( $editor_case( 'image-editor-save-nothing', 'image-editor', $editor_fields( 'save', array( 'target' => 'all' ) ) ) ),
	'image-editor-save-thumbnail-only'   => $editor_case( 'image-editor-save-thumbnail-only', 'image-editor', $editor_fields( 'save', array( 'history' => '[{"c":{"x":0,"y":0,"w":320,"h":240,"r":1}}]', 'target' => 'thumbnail' ) ), function () {
		add_filter( 'image_edit_thumbnails_separately', '__return_true' );
	} ),
	'image-editor-save-nothumb-separate' => $editor_case( 'image-editor-save-nothumb-separate', 'image-editor', $editor_fields( 'save', array( 'history' => $editor_turn, 'target' => 'nothumb' ) ), function () {
		add_filter( 'image_edit_thumbnails_separately', '__return_true' );
	} ),
	'image-editor-scale'                 => $editor_case( 'image-editor-scale', 'image-editor', $editor_fields( 'scale', array( 'fwidth' => '320', 'fheight' => '240' ) ) ),
	'image-editor-scale-larger'          => $editor_none( $editor_case( 'image-editor-scale-larger', 'image-editor', $editor_fields( 'scale', array( 'fwidth' => '99999', 'fheight' => '240' ) ) ) ),
	'image-editor-scale-ratio'           => $editor_none( $editor_case( 'image-editor-scale-ratio', 'image-editor', $editor_fields( 'scale', array( 'fwidth' => '320', 'fheight' => '10' ) ) ) ),
	'image-editor-scale-none'            => $editor_none( $editor_case( 'image-editor-scale-none', 'image-editor', $editor_fields( 'scale', array( 'fwidth' => '0', 'fheight' => '0' ) ) ) ),
	'crop-image'                         => $editor_case( 'crop-image', 'crop-image', $editor_crop( 'custom_logo' ) ),
	'crop-image-header'                  => $editor_case( 'crop-image-header', 'crop-image', $editor_crop( 'header', array( 'x1' => '0', 'y1' => '0', 'width' => '300', 'height' => '100', 'dst_width' => '0', 'dst_height' => '0' ) ) ),
	'crop-image-beside'                  => $editor_case( 'crop-image-beside', 'crop-image', $editor_crop( 'custom_logo', array( 'x1' => '9999', 'y1' => '0', 'width' => '200', 'height' => '200', 'dst_width' => '100', 'dst_height' => '100' ) ) ),
	'crop-image-site-icon'               => $editor_case( 'crop-image-site-icon', 'crop-image', $editor_crop( 'site_icon' ) ),
	'crop-image-site-icon-again'         => $editor_none( $editor_case( 'crop-image-site-icon-again', 'crop-image', $editor_crop( 'site_icon' ), $editor_icon ) ),
);
