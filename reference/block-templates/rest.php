<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// The template routes' answers for reference/block-templates/golden.sh, as
// the administrator, each `target<TAB>status<TAB>body` with the body as the
// REST server sends it, under HyScribe's `DISALLOW_UNFILTERED_HTML`. Run in
// the PHP container.
define( 'DISALLOW_UNFILTERED_HTML', true );
require '/var/www/html/wp-load.php';
wp_set_current_user( 1 );
$fields  = '_fields=id,slug,source,origin,title,description,status,wp_id,has_theme_file,is_custom,author,author_text,original_source,plugin';
$targets = array(
	'/wp/v2/templates?' . $fields,
	'/wp/v2/templates?post_type=ext_product&' . $fields,
	'/wp/v2/templates?post_type=page&' . $fields,
	'/wp/v2/templates/twentytwentyfive//single-ext_product?context=edit',
	'/wp/v2/templates/twentytwentyfive//single-ext_product?context=edit&source=plugin',
	'/wp/v2/templates/twentytwentyfour//single-ext_product',
	'/wp/v2/templates/twentytwentyfive//page-ext-cart?context=edit',
	'/wp/v2/templates/twentytwentyfive//ext-landing',
	'/wp/v2/templates/twentytwentyfive//404?context=edit',
	'/wp/v2/templates/twentytwentyfive//archive-ext_product?context=edit',
	'/wp/v2/templates/twentytwentyfive//archive-ext_product?context=edit&source=plugin',
	'/wp/v2/templates/lookup?slug=page-ext-cart',
	'/wp/v2/templates/lookup?slug=taxonomy-ext_product_cat&template_prefix=taxonomy',
	'/wp/v2/template-parts?_fields=id',
	'/wp/v2/template-parts/twentytwentyfive//single-ext_product',
);
$part_fields = '_fields=id,slug,theme,type,source,origin,title,description,status,wp_id,has_theme_file,author,author_text,original_source,area';
$targets     = array_merge(
	$targets,
	array(
		'/wp/v2/template-parts?' . $part_fields,
		'/wp/v2/template-parts?area=header&' . $part_fields,
		'/wp/v2/template-parts?area=footer&' . $part_fields,
		'/wp/v2/template-parts/hyscribe-test/hyscribe-test//checkout-header?context=edit',
		'/wp/v2/template-parts/hyscribe-test/hyscribe-test//footer-note',
		'/wp/v2/template-parts/hyscribe-test/hyscribe-test//nested-part?context=edit',
		'/wp/v2/template-parts/hyscribe-test/hyscribe-test//site-part?context=edit',
		'/wp/v2/template-parts/hyscribe-test/hyscribe-test//nothing',
		'/wp/v2/template-parts/hyscribe-test//checkout-header',
		'/wp/v2/template-parts/twentytwentyfive//checkout-header',
		'/wp/v2/templates/hyscribe-test/hyscribe-test//checkout-header',
	)
);
$server = rest_get_server();
foreach ( $targets as $target ) {
	list( $route, $query ) = explode( '?', $target, 2 ) + array( '', '' );
	$request = new WP_REST_Request( 'GET', $route );
	parse_str( $query, $params );
	$request->set_query_params( $params );
	// As serve_request() filters it, `_fields` among those filters.
	$response = rest_do_request( $request );
	$response = apply_filters( 'rest_post_dispatch', rest_ensure_response( $response ), $server, $request );
	$data     = $server->response_to_data( $response, false );
	echo $target, "\t", $response->get_status(), "\t", wp_json_encode( $data ), "\n";
}
