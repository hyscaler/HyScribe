<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
// A classic theme whose only template prints the head and the footer.
?><!DOCTYPE html>
<html <?php language_attributes(); ?>>
<head><meta charset="<?php bloginfo( 'charset' ); ?>"><?php wp_head(); ?></head>
<body <?php body_class(); ?>><?php wp_body_open(); ?><?php wp_footer(); ?></body>
</html>
