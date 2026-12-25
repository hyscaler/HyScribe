<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * The extension's page template, as the SDK's plugin_templates adds it: the
 * theme's header and footer around a mark naming the file.
 *
 * @package hyscribe-test
 */

get_header();
echo '<main class="ext-template">templates/ext-archive.php</main>';
get_footer();
