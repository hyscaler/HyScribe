<?php // SPDX-License-Identifier: AGPL-3.0-or-later ?>
<head>
<?php wp_head(); ?>
</head>
<body>
<?php
while ( have_posts() ) {
	the_post();
	the_content();
}
?>
<?php wp_footer(); ?>
</body>
