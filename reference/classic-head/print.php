<?php // SPDX-License-Identifier: AGPL-3.0-or-later ?>
<head>
<?php wp_head(); ?>
</head>
<body>
<?php
// What _print names of each post, or the footer sidebar.
$hyscribe_print = $GLOBALS['hyscribe_supports']['_print'];
if ( 'sidebar' === $hyscribe_print ) {
	dynamic_sidebar( 'sidebar-1' );
}
while ( 'sidebar' !== $hyscribe_print && have_posts() ) {
	the_post();
	switch ( $hyscribe_print ) {
		case 'content':
			the_content();
			break;
		case 'excerpt':
			the_excerpt();
			break;
		case 'filter':
			echo apply_filters( 'the_content', get_the_content() );
			break;
	}
}
?>
<?php wp_footer(); ?>
</body>
