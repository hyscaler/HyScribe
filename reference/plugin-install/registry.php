<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Must-use plugin for reference/plugin-install/golden.sh: Add Plugins as
// HyScribe shows it with EXTENSION_BROWSER_INSTALL=on (ADR 0024), through
// WordPress's own hooks only, so the screen around it stays PHP's. One tab,
// Registry, lists the kept registry index's plugins (ids, versions and SDKs
// alone) through plugins_api; the help, the sentences and the upload form
// are HyScribe's, and its install button links to update.php without the
// install-now class, so updates.js leaves it a link. The index holds no
// icons, so each card shows HyScribe's mark, which the admin serves. In the x30none variant
// the registry cannot be used. Nothing is written.

// The kept index of the tests: id, version, SDK.
const HYSCRIBE_REGISTRY = array(
	array( 'hyscribe-forms', '0.3.0', '0.8' ),
	array( 'hyscribe-test', '0.1.0', '0.8' ),
);

const HYSCRIBE_UNUSABLE = 'Installing from the plugin registry is not available yet: this HyScribe has no registry keys to check it with. You can still upload a signed plugin package.';

add_filter(
	'install_plugins_tabs',
	function ( $tabs ) {
		$shown = array();
		if ( isset( $tabs['search'] ) ) {
			$shown['search'] = $tabs['search'];
		}
		$shown['registry'] = 'Registry';
		if ( isset( $tabs['upload'] ) ) {
			$shown['upload'] = $tabs['upload'];
		}
		return $shown;
	}
);
add_filter(
	'install_plugins_table_api_args_registry',
	function () {
		return array(
			'page'     => $GLOBALS['wp_list_table']->get_pagenum(),
			'per_page' => 36,
			'browse'   => 'registry',
		);
	}
);
add_action( 'install_plugins_registry', 'display_plugins_table' );

add_filter(
	'plugins_api',
	function ( $result, $action, $args ) {
		if ( 'query_plugins' !== $action ) {
			return $result;
		}
		if ( 'x30none' === ( $_COOKIE['hyscribe_variant'] ?? '' ) ) {
			return new WP_Error( 'plugins_api_failed', HYSCRIBE_UNUSABLE );
		}
		$args    = (array) $args;
		$plugins = array();
		foreach ( HYSCRIBE_REGISTRY as list( $id, $version, $sdk ) ) {
			if ( isset( $args['author'] ) || isset( $args['tag'] ) ) {
				continue;
			}
			if ( isset( $args['search'] ) && false === stripos( $id, $args['search'] ) ) {
				continue;
			}
			$plugins[] = array(
				'name'              => $id,
				'slug'              => $id,
				'version'           => $version,
				'author'            => '',
				'short_description' => "Version $version, for HyScribe SDK $sdk.",
				'icons'             => array( 'default' => admin_url( 'images/hyscribe-mark.svg' ) ),
				'rating'            => 0,
				'num_ratings'       => 0,
				'active_installs'   => 0,
				'last_updated'      => '',
				'download_link'     => "registry:$id",
			);
		}
		return (object) array(
			'info'    => array(
				'page'    => 1,
				'pages'   => 1,
				'results' => count( $plugins ),
			),
			'plugins' => $plugins,
		);
	},
	10,
	3
);

// The buttons without More Details, which has nothing to show; the install
// button a link to the page that shows what the plugin asks for first.
add_filter(
	'plugin_install_action_links',
	function ( $links ) {
		return str_replace( 'class="install-now button button-compact"', 'class="button button-compact"', array_slice( $links, 0, 1 ) );
	}
);

// HyScribe's form, the package and its signature, in place of core's.
add_action(
	'admin_init',
	function () {
		remove_action( 'install_plugins_upload', 'install_plugins_upload' );
	}
);
add_action(
	'install_plugins_upload',
	function () {
		?>
<div class="upload-plugin">
	<p class="install-help">If you have a plugin package (.hyx) and its signature (.hyx.minisig), you may install it by uploading both here. The package must be signed by the plugin registry or by a key this site trusts.</p>
	<form method="post" enctype="multipart/form-data" class="wp-upload-form" action="<?php echo esc_url( self_admin_url( 'update.php?action=upload-plugin' ) ); ?>">
		<?php wp_nonce_field( 'plugin-upload' ); ?>
		<label class="screen-reader-text" for="pluginzip">Plugin package</label>
		<input type="file" id="pluginzip" name="pluginzip" accept=".hyx" />
		<label class="screen-reader-text" for="pluginsig">Plugin package signature</label>
		<input type="file" id="pluginsig" name="pluginsig" accept=".minisig" />
		<?php submit_button( _x( 'Install Now', 'plugin' ), '', 'install-plugin-submit', false ); ?>
	</form>
</div>
		<?php
	}
);

const HYSCRIBE_INSTALL_TEXT = array(
	'Plugins extend and expand the functionality of WordPress. You may install plugins from the <a href="%s">WordPress Plugin Directory</a> right on this page, or upload a plugin in .zip format by clicking the button above.' => 'Plugins extend and expand the functionality of HyScribe. You may install plugins from the plugin registry right on this page, or upload a signed plugin package by clicking the button above.',
);
add_filter(
	'gettext',
	function ( $translation, $text, $domain ) {
		return 'default' === $domain && isset( HYSCRIBE_INSTALL_TEXT[ $text ] ) ? HYSCRIBE_INSTALL_TEXT[ $text ] : $translation;
	},
	20,
	3
);

add_action(
	'admin_head',
	function () {
		$screen = get_current_screen();
		if ( 'plugin-install' !== $screen->id ) {
			return;
		}
		$screen->remove_help_tabs();
		$screen->add_help_tab(
			array(
				'id'      => 'overview',
				'title'   => 'Overview',
				'content' => '<p>Plugins hook into HyScribe to extend its functionality with custom features. HyScribe installs a plugin as a signed extension package, which runs only with what its activation approves.</p><p>You can find new plugins to install by searching or browsing the plugin registry right here in your own Plugins section. <span id="live-search-desc" class="hide-if-no-js">The search results will be updated as you type.</span></p>',
			)
		);
		$screen->add_help_tab(
			array(
				'id'      => 'adding-plugins',
				'title'   => 'Adding Plugins',
				'content' => '<p>If you know what you are looking for, Search is your best bet: it finds the plugins of the registry whose names contain the words you type. The Registry tab lists every plugin the registry offers for this version of HyScribe.</p><p>If you have a plugin package, click the Upload Plugin button above the plugins list and choose the package (.hyx) and its signature (.hyx.minisig). A package installs only when the plugin registry or a key this site trusts signed it.</p><p>Before a plugin installs, the screen shows what it asks for, and your password confirms the install. It runs once you activate it from the Plugins screen, which approves what it asks for.</p>',
			)
		);
	}
);
