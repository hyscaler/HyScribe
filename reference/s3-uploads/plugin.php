<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin that loads Human Made's S3 Uploads, unchanged, from
// /opt/s3-uploads (reference/s3-uploads/pin.sh) and points its client at the
// MinIO of reference/default-install/db.sh. The plugin's S3_UPLOADS_*
// constants are in wp-config.php.
require_once '/opt/s3-uploads/vendor/autoload.php';

add_filter(
	's3_uploads_s3_client_params',
	function ( $params ) {
		$params['endpoint']                = 'http://minio:9000';
		$params['use_path_style_endpoint'] = true;
		return $params;
	}
);

require_once '/opt/s3-uploads/vendor/humanmade/s3-uploads/s3-uploads.php';
