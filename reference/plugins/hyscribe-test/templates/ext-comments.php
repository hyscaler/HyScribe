<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * The comments of the extension's page template: the list, its pages and
 * the form.
 *
 * @package hyscribe-test
 */

if ( have_comments() ) {
	echo '<ol>';
	wp_list_comments( array( 'style' => 'ol' ) );
	echo '</ol>';
	paginate_comments_links();
}
comment_form( array( 'title_reply' => 'Say it' ) );
