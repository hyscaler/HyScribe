<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The bucket of the switch-back suite, over the AWS SDK for PHP and without
// WordPress:
//   php bucket.php make <bucket>   the bucket, its objects readable by all
//   php bucket.php list <bucket>   each key and its size, sorted
require '/opt/s3-uploads/vendor/autoload.php';
list( , $verb, $bucket ) = $argv;
$s3 = new Aws\S3\S3Client(
	array(
		'version'                 => 'latest',
		'region'                  => 'us-east-1',
		'endpoint'                => 'http://minio:9000',
		'use_path_style_endpoint' => true,
		'credentials'             => array(
			'key'    => 'hyscribe-test',
			'secret' => 'reference-only-secret',
		),
	)
);
if ( 'make' === $verb ) {
	$s3->createBucket( array( 'Bucket' => $bucket ) );
	$read = array(
		'Effect'    => 'Allow',
		'Principal' => array( 'AWS' => array( '*' ) ),
		'Action'    => array( 's3:GetObject' ),
		'Resource'  => array( "arn:aws:s3:::$bucket/*" ),
	);
	$s3->putBucketPolicy(
		array(
			'Bucket' => $bucket,
			'Policy' => json_encode(
				array(
					'Version'   => '2012-10-17',
					'Statement' => array( $read ),
				)
			),
		)
	);
} elseif ( 'list' === $verb ) {
	foreach ( $s3->getPaginator( 'ListObjectsV2', array( 'Bucket' => $bucket ) ) as $page ) {
		foreach ( $page['Contents'] ?? array() as $object ) {
			echo $object['Key'], "\t", $object['Size'], "\n";
		}
	}
} else {
	exit( 2 );
}
