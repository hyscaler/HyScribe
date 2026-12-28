<?php
/**
 * SPDX-License-Identifier: AGPL-3.0-or-later
 * The plugin hyscribe-keeps (crates/hyscribe-ext/guest/keeps) stands in for:
 * in each state of the option `ext_hooks` it keeps something from visitors,
 * reads the request early, or prints for another plugin.
 */

$state = (string) get_option( 'ext_hooks' );

/** What a state adds to a collection's arguments: posts, terms, comments, users. */
$added = array(
	'keep-notin'  => array(
		array( 'post__not_in' => array( 871, 874 ) ),
		array( 'exclude' => array( 870 ) ),
		array( 'post__not_in' => array( 871 ) ),
		array( 'exclude' => array( 1 ) ),
	),
	'keep-parent' => array( array( 'post_parent__not_in' => array( 871 ) ), array( 'parent' => 870 ), array( 'parent' => 871 ), array() ),
	'keep-in'     => array(
		array( 'post__in' => array( 872, 875 ) ),
		array( 'include' => array( 1 ) ),
		array( 'comment__in' => array( 872, 873 ) ),
		array( 'include' => array( 1 ) ),
	),
	'keep-tax'    => array(
		array(
			'tax_query' => array(
				array(
					'taxonomy' => 'category',
					'field'    => 'term_id',
					'terms'    => array( 870 ),
					'operator' => 'NOT IN',
				),
			),
		),
		array(),
		array(),
		array(),
	),
	'keep-meta'   => array(
		array(
			'meta_query' => array(
				array(
					'key'     => 'keep_from',
					'compare' => 'NOT EXISTS',
				),
			),
		),
		array(),
		array(),
		array(),
	),
	'keep-size'   => array( array( 'posts_per_page' => 1 ), array( 'number' => 1 ), array( 'number' => 1 ), array( 'number' => 1 ) ),
	'keep-order'  => array(
		array(
			'orderby' => 'title',
			'order'   => 'ASC',
		),
		array( 'order' => 'desc' ),
		array( 'order' => 'asc' ),
		array( 'order' => 'desc' ),
	),
);
if ( isset( $added[ $state ] ) ) {
	foreach ( array( 'post', 'page', 'attachment', 'category', 'comment', 'user' ) as $keep_type ) {
		$at = array(
			'category' => 1,
			'comment'  => 2,
			'user'     => 3,
		)[ $keep_type ] ?? 0;
		add_filter(
			"rest_{$keep_type}_query",
			function ( $args ) use ( $added, $state, $at ) {
				return array_merge( $args, $added[ $state ][ $at ] );
			}
		);
	}
}

// `keep-args {...}`: the arguments a collection hands its filter, told in a
// header, and those of the object put on them; `keep-args-admin` as user 1.
if ( str_starts_with( $state, 'keep-args' ) ) {
	list( $keep_as, $keep_more ) = explode( ' ', $state, 2 );
	if ( 'keep-args-admin' === $keep_as ) {
		add_filter(
			'determine_current_user',
			function () {
				return 1;
			},
			99
		);
	}
	foreach ( array( 'post', 'page', 'attachment', 'category', 'post_tag', 'comment', 'user' ) as $keep_type ) {
		add_filter(
			"rest_{$keep_type}_query",
			function ( $args ) use ( $keep_more ) {
				header( 'X-Keep-args: ' . wp_json_encode( $args, JSON_UNESCAPED_SLASHES ) );
				return array_merge( $args, json_decode( $keep_more, true ) );
			}
		);
	}
}

// `keep-asked`: the request an item's filter is handed, told in a header.
if ( 'keep-asked' === $state ) {
	foreach ( array( 'post', 'page', 'attachment', 'category', 'comment', 'user' ) as $keep_type ) {
		add_filter(
			"rest_prepare_{$keep_type}",
			function ( $response, $item, $request ) {
				$asked = array(
					'method' => $request->get_method(),
					'route'  => $request->get_route(),
					'params' => $request->get_params(),
				);
				header( 'X-Keep-asked: ' . wp_json_encode( $asked, JSON_UNESCAPED_SLASHES ) );
				return $response;
			},
			10,
			3
		);
	}
}

$prepared = array(
	'keep-strip'  => function ( $response ) {
		array_walk_recursive(
			$response->data,
			function ( &$text ) {
				$text = is_string( $text ) ? str_replace( 'Kept', 'Held', $text ) : $text;
			}
		);
		return $response;
	},
	'keep-status' => function ( $response ) {
		if ( str_contains( wp_json_encode( $response->data ), 'Kept' ) ) {
			$response->set_status( 404 );
			$response->set_data( array( 'code' => 'kept' ) );
		}
		return $response;
	},
	'keep-fresh'  => function ( $response ) {
		return str_contains( wp_json_encode( $response->data ), 'Kept' ) ? array( 'kept' => true ) : $response;
	},
	'keep-error'  => function ( $response ) {
		return str_contains( wp_json_encode( $response->data ), 'Kept' ) ? new WP_Error( 'kept', 'Not on show.', array( 'status' => 403 ) ) : $response;
	},
);
if ( isset( $prepared[ $state ] ) ) {
	foreach ( array( 'post', 'page', 'attachment', 'category', 'comment', 'user' ) as $keep_type ) {
		add_filter( "rest_prepare_{$keep_type}", $prepared[ $state ] );
	}
}

if ( 'keep-comments' === $state ) {
	add_filter(
		'comments_clauses',
		function ( $clauses ) {
			$clauses['where'] .= " AND comment_type NOT IN ('review')";
			return $clauses;
		}
	);
	add_filter(
		'comment_feed_where',
		function ( $where ) {
			return $where . " AND comment_type NOT IN ('review')";
		}
	);
}
if ( 'keep-comments-pages' === $state ) {
	$keep_where = function ( $where ) {
		global $wpdb;
		return $where . " AND comment_post_ID NOT IN ( SELECT ID FROM {$wpdb->posts} WHERE post_type = 'page' )";
	};
	add_filter(
		'comments_clauses',
		function ( $clauses ) use ( $keep_where ) {
			$clauses['where'] = $keep_where( $clauses['where'] );
			return $clauses;
		}
	);
	add_filter( 'comment_feed_where', $keep_where );
}

if ( 'keep-redirect' === $state ) {
	foreach ( array( 'wp' => 10, 'template_redirect' => 1 ) as $keep_hook => $at ) {
		add_action(
			$keep_hook,
			function () use ( $keep_hook ) {
				$told = array( get_queried_object_id() );
				foreach ( array( 'is_singular', 'is_single', 'is_page', 'is_attachment', 'is_archive', 'is_category', 'is_date', 'is_home', 'is_front_page', 'is_search', 'is_feed', 'is_paged', 'is_404', 'is_comment_feed' ) as $keep_tag ) {
					if ( $keep_tag() ) {
						$told[] = $keep_tag;
					}
				}
				header( 'X-Keep-' . str_replace( 'template_', '', $keep_hook ) . ': ' . implode( ' ', $told ) );
			},
			$at
		);
	}
}

/** The addresses a plugin asks for before any request is read. */
function keep_addresses() {
	return array(
		home_url( '/a' ),
		site_url( '/b' ),
		admin_url( 'c.php' ),
		plugins_url( 'd.css', WP_PLUGIN_DIR . '/hyscribe-keeps/hyscribe-keeps.php' ),
		includes_url( 'e.js' ),
		content_url( 'f' ),
		rest_url( 'g/v1' ),
		wp_login_url(),
	);
}
if ( 'keep-address' === $state ) {
	add_action(
		'init',
		function () {
			register_post_type(
				'keep_item',
				array(
					'label'        => 'Items',
					'public'       => true,
					'show_in_rest' => true,
					'description'  => implode( ' ', keep_addresses() ),
				)
			);
		}
	);
	add_filter(
		'wp_theme_json_data_theme',
		function ( $theme_json ) {
			$at = implode( ' ', keep_addresses() );
			return $theme_json->update_with(
				array(
					'version'  => 3,
					'settings' => array( 'custom' => array( 'keep' => $at ) ),
				)
			);
		}
	);
}

if ( 'keep-fire' === $state ) {
	$keep_print = function ( $said ) {
		return function ( $given = '' ) use ( $said ) {
			echo "[$said " . esc_html( $given ) . ']';
		};
	};
	add_action( 'keep_slot', $keep_print( 'own first' ), 5 );
	add_action( 'keep_slot', $keep_print( 'other' ), 10 );
	add_action( 'keep_slot', $keep_print( 'own last' ), 20 );
	add_action( 'keep_slot', $keep_print( 'other last' ), 30 );
	add_filter(
		'keep_slot_unheard',
		function ( $given ) {
			return $given;
		}
	);
	add_action(
		'wp_footer',
		function () {
			echo '<!-- keep:';
			do_action( 'keep_slot', 'a&b' );
			echo ':';
			do_action( 'keep_slot_unheard', 'a' );
			echo ' -->';
		}
	);
}

if ( 'keep-styles' === $state ) {
	add_action(
		'wp_footer',
		function () {
			$resolved = array( 'transforms' => array( 'resolve-variables' ) );
			$told     = array(
				wp_get_global_styles( array( 'color' ) ),
				wp_get_global_styles( array( 'elements', 'button' ) ),
				wp_get_global_styles( array( 'elements', 'button' ), $resolved ),
				wp_get_global_styles( array( 'typography' ), $resolved ),
				wp_get_global_styles( array( 'spacing', 'padding' ), $resolved ),
				wp_get_global_styles( array( 'color' ), $resolved + array( 'block_name' => 'core/code' ) ),
				wp_get_global_styles( array( 'elements', 'button', 'color', 'text' ), $resolved ),
			);
			echo '<!-- keep:' . wp_json_encode( $told, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE ) . ' -->';
		}
	);
}
if ( 'keep-unfed' === $state ) {
	add_action(
		'wp_head',
		function () {
			echo '<!-- keep:' . wp_json_encode( remove_action( 'wp_head', 'feed_links_extra', 3 ) ) . ' -->';
		},
		1
	);
}
if ( 'keep-fonts' === $state ) {
	add_filter(
		'wp_theme_json_data_theme',
		function () {
			$face = array(
				'fontFamily' => 'Keep',
				'fontWeight' => '400',
				'fontStyle'  => 'normal',
				'src'        => array( 'https://keep.test/keep.woff2' ),
			);
			$own  = array(
				'fontWeight' => '700',
				'src'        => array( 'file:./assets/keep.woff2' ),
			);
			$font = array(
				'name'       => 'Keep',
				'slug'       => 'keep',
				'fontFamily' => 'Keep, serif',
				'fontFace'   => array( $face, array_merge( $face, $own ) ),
			);
			$data = array(
				'version'  => 3,
				'settings' => array( 'typography' => array( 'fontFamilies' => array( $font ) ) ),
			);
			return new WP_Theme_JSON_Data( $data, 'theme' );
		}
	);
}
if ( 'keep-templates' === $state ) {
	add_filter(
		'get_block_templates',
		function ( $found, $query, $type ) {
			if ( 'wp_template' !== $type || ! isset( $query['slug__in'] ) ) {
				return $found;
			}
			$kept = function ( $slug, $theme ) use ( $query ) {
				$template                 = new WP_Block_Template();
				$asked                    = wp_json_encode( wp_json_encode( $query, JSON_UNESCAPED_SLASHES ), JSON_UNESCAPED_SLASHES );
				$template->type           = 'wp_template';
				$template->theme          = $theme;
				$template->slug           = $slug;
				$template->id             = "$theme//$slug";
				$template->title          = 'Kept';
				$template->content        = "<!-- wp:html --><!-- keep:$slug " . str_replace( array( '-', '<', '>' ), array( '_', '', '' ), $asked ) . ' --><!-- /wp:html --><!-- wp:post-title /-->';
				$template->source         = 'theme';
				$template->status         = 'publish';
				$template->has_theme_file = true;
				$template->is_custom      = false;
				return $template;
			};
			if ( in_array( 'single', $query['slug__in'], true ) ) {
				return array( $kept( 'single', 'twentytwentyfive' ) );
			}
			if ( in_array( 'category', $query['slug__in'], true ) ) {
				return array( $kept( 'category', 'hyscribe-keeps' ) );
			}
			return in_array( 'page', $query['slug__in'], true ) ? array() : $found;
		},
		10,
		3
	);
}
if ( 'keep-blocks' === $state ) {
	add_action(
		'wp_footer',
		function () {
			unset( $GLOBALS['post'] );
			$text = '<!-- wp:paragraph --><p>a &amp; b</p><!-- /wp:paragraph --><!-- wp:site-title {"level":0} /--><!-- wp:group {"layout":{"type":"constrained"}} --><div class="wp-block-group"><!-- wp:post-title /--><!-- wp:shortcode -->[no]<!-- /wp:shortcode --></div><!-- /wp:group -->';
			echo '<!-- keep:' . str_replace( "\n", ' ', do_blocks( $text ) ) . ' -->';
		}
	);
}
