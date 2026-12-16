<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// A must-use plugin for reference/rest/rendered.list: every outbound request
// fails as one HyScribe does not make, so an uncached embed stays its URL and
// an RSS block shows its error, and the navigation fallback creates no post.
add_filter( 'pre_http_request', fn() => new WP_Error( 'http_request_failed', 'A valid URL was not provided.' ) );
add_filter( 'wp_navigation_should_create_fallback', '__return_false' );
