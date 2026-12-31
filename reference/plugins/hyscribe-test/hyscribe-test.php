<?php
/**
 * Plugin Name: HyScribe Test
 * Plugin URI: https://hyscribe.com/plugins/hyscribe-test/
 * Description: Drives every call of the extension SDK for HyScribe's tests.
 * Version: 0.1.0
 * Author: HyScribe
 * Author URI: https://hyscribe.com/
 *
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * The PHP plugin the test extension stands in for
 * (crates/hyscribe-ext/guest/hyscribe.ext.toml): the same headers, and what
 * the extension does that PHP shows, so the oracle's Plugins screen, its
 * actions and its pages show what HyScribe shows with the extension:
 * - activation adds `ext_active`, and fails with a fatal error while the
 *   option `ext_hooks` is `trap` or `refuse`; deactivation deletes it
 * - `the_content` gains `<!-- ext -->` at priority 10, in a feed in the
 *   `context` state `<!-- ext-feed -->` too, and, while `ext_hooks`
 *   holds any other text than `trap` or `context`, at priority 9 takes `wptexturize` and
 *   `wpautop` off and adds a raw text between `<!--ext9-->` markers
 * - while the option `ext_admin` is set: dashboard widgets `ext_widget`,
 *   `ext_widget_side` (side, high) and `ext_widget_late` (low), admin bar
 *   items `ext-bar` and its child, `ext-bar-late` under the site name on
 *   the front end and `ext-bar-admin` in the admin, and a section with
 *   two fields on the Permalinks screen whose save keeps `ext_permalinks`
 * - while the option `ext_boxes` is set, meta boxes in the post and page
 *   editors (`ext_box_side` and `ext_box_normal` the extension's `init`
 *   adds, `ext_box_late`, `ext_box_adv`, `ext_box_normal_core` and, for
 *   pages, `ext_box_page_side` its `add_meta_boxes` callbacks add, and
 *   `ext_box_gone`, which it removes again), whose fields `save_post` keeps
 *   in the post's meta; in the `order` state the user's box order and closed
 *   boxes are set; while `ext_hooks` is `help`, its top page has help tabs
 *   and a help sidebar
 * - while the option `ext_classic` is set, the hooks of the classic editor's
 *   screen it names do what it says of each
 * - while `ext_hooks` is `posts`, activation inserts two `ext_item` posts,
 *   which its `wp_insert_post_data` and `save_post_ext_item` callbacks mark;
 *   while it is `edits`, activation writes `ext_note` posts and updates,
 *   trashes, untrashes and deletes them, as the extension's post writes do;
 *   while it is `user-options`, activation writes the acting user's options
 *   and keeps what they read back in `ext_locale`; while it is `dates`, it
 *   keeps what the date functions answer there; while it is `user-writes`,
 *   it writes the profile fields of `[users] write` and changes a sign in
 *   name as `[users] login_write` does, keeping the answers there;
 *   while it is `locale`, activation adds `ext_locale`, what the locale
 *   calls answer in an action, while it is `addresses`, the site's; while it is `hash`, activation signs with
 *   the plugin's own scheme, which stores the site's `secret_key`; while
 *   it is `usermeta-write`, activation writes user meta of its own
 * - while `ext_hooks` is `frame`, menus stand at fractional positions, menu
 *   entries are taken out, its pages print a header and take a stylesheet that
 *   needs core's, and the block editor's settings name the edited post
 * - while `ext_hooks` is `recurrence`, activation schedules one event of each
 *   recurrence `cron_schedules` adds (SDK 0.9, `[hooks] schedules`) and one
 *   of a recurrence nobody added, and keeps what `wp_get_schedules()` knows
 * - while `ext_hooks` holds any other text, `body_class` gains two classes
 *   and `admin_footer_text` a span, each counting the request's calls, and
 *   `body_class` a class for what `parse_request` read and one showing a
 *   form posted to the page; while it is `context`, `body_class` gains
 *   what the page context and the escaping functions answer instead (SDK 0.6)
 * - while it is `apifetch`, `wp_enqueue_scripts` enqueues core's
 *   `wp-api-fetch`, `wp-api-request` and `wp-data` (SDK 0.9)
 * - while it is `keep`, `keep-folder`, `keep-media`, `keep-parent` or
 *   `keep-forged`, `body_class` gains one class showing the files of the
 *   request kept in the uploads folder (SDK 0.9): `wp_handle_upload()`'s
 *   array, in a folder of the plugin's own, or `media_handle_upload()`'s
 *   attachment, or what PHP answers for a file the request does not have
 * - while it is `keep-media-stopped`, the same as `keep-media` with the request
 *   stopped before the image's sizes are made
 * - while it is `scripts`, `wp_enqueue_scripts` registers and enqueues its
 *   scripts, with inline code, data and translations, and core's
 *   `comment-reply` (SDK 0.6), and its stylesheets, then localizes a
 *   script, takes a script and a style back out and adds what
 *   `wp_script_is()` and `wp_style_is()` answer (SDK 0.8)
 * - while it is `modules`, `wp_enqueue_scripts` registers script modules
 *   with dependencies, fetch priorities and versions, a classic script
 *   naming some in `module_dependencies`, and enqueues them and one of
 *   core's (SDK 0.9)
 * - while it is `blockassets`, two block types from a `block.json` that names
 *   its files, one with an `.asset.php` beside each script, `enqueue_block_assets`, `wp_enqueue_scripts` and
 *   `pre_render_block` callbacks (block assets)
 * - `ext_ctx=names` prints what the conditional tags naming a post or a
 *   term answer, a line each
 * - the shortcode `[ext]` prints its attributes, content and tag as JSON
 * - while it is `head`, `title` or `remove`, the head hooks change the head;
 *   `remove` takes core's canonical link and title tags off, as Yoast SEO does;
 *   while it is `vars`, `wp_head` prints the query vars `s`, `cat` and `ext_n`
 * - while it is `values`, hooks whose values are arrays or objects (a block,
 *   a post, image attributes, a menu's arguments, items and each item's
 *   arguments, avatars) mark the page
 * - while it is `traced`, the filters of core's output a page runs
 *   (`get_archives_link`, `get_comment_date`, `get_comment_time`,
 *   `attachment_link`) mark what they answer with their arguments
 * - while it is `traced-more`, the filters of lists, widgets, embeds, resource
 *   hints, Additional CSS, theme JSON, attachments and authors note what they
 *   were handed in a comment at the end of the page, and a few answer with a mark
 * - while it is `traced-footer`, the footer's actions mark where they run
 *   and the SVG emoji's URL gains a fragment; while it is `scripts-tagged`,
 *   it is `scripts` and marks each script tag of its own
 * - while it is `cform`, the comment form's actions and filters each mark the
 *   form with an `<!--ext-cf:...-->` comment, and it gains a field of its own
 * - while it is `usermeta`, `body_class` and `admin_footer_text` show how
 *   many `_ext_bio` values users 1, 701 and 704 have
 * - while it is `sidebar`, `body_class` gains what `dynamic_sidebar( 'sidebar-1' )`
 *   prints, as hex
 * - the REST routes of the namespace `ext/v1` (SDK 0.5), each callback
 *   answering what the extension's answers, its queries, get_post() and
 *   wp_mail() among them
 * - the REST route `ext/v1/basics/<group>`, what the WordPress basics of
 *   SDK 0.8 answer, a group a request
 * - front end URLs of its own rewrite rules and query vars, answered on
 *   `parse_request` and `template_redirect`, with core's sitemaps off
 * - while `ext_hooks` is `table`, activation makes its own table with
 *   `dbDelta()` (SDK 0.7); while it is `rows`, it also writes three rows
 *   with `$wpdb`'s helpers and a prepared statement, and a post's meta
 * - while `ext_hooks` is `saves` as it loads, each save action of posts,
 *   terms, users, comments, meta and options with its arguments, as a row of
 *   its own table (reference/save-hooks)
 * - while `ext_hooks` is `headers`, `nocache`, `cookies`, `visit`, `public`
 *   or `vary`, `wp_headers` and `send_headers` send headers and cookies of
 *   its own, and `headers` adds names to the REST API's CORS headers
 * - while `ext_hooks` is `open-closed`, `open-kept`, `open-opened`,
 *   `open-early`, `open-one` or `open-many`, `comments_open`, `pings_open` and
 *   `get_comments_number` close or open posts (reference/discussion)
 * - while `ext_hooks` is `pass-asks`, `pass-early` or `pass-lifts`,
 *   `post_password_required` asks for a password or lifts it, and the actions
 *   of a refused comment append to `ext_ran` (reference/password-required)
 * - while `ext_hooks` is `kinds`, the hooks of a front end request append
 *   the conditional tags that are true to `ext_ran` (reference/query-kinds)
 * - while `ext_hooks` is `locale`, its top page, `wp_head` and the Ajax action
 *   `ext_locale` print `determine_locale()`, and while it is `page-fails` its
 *   Tools page and its settings page fail (reference/admin-callbacks)
 * - while `ext_hooks` is `rest-content`, `the_content` appends what it reads
 *   of its page (reference/rest-content)
 * - while `ext_hooks` is `cron`, activation schedules and clears `ext_event`
 *   events and keeps what clearing and `wp_next_scheduled()` answered in
 *   `ext_locale`; `ext_event` keeps its argument, or `none`, in `ext_ran`;
 *   while `ext_hooks` is `mail`, it also mails two messages and keeps what
 *   `wp_mail()` answered for each in `ext_ran` (the host's `mail-many`,
 *   `mail-big` and `mail-fault` probe its bounds, which PHP has none of);
 *   while it is `mail-hooks` or a variant (`reference/mail/hooks-golden.sh`), the
 *   event mails one message with every hook of `wp_mail()` logging its arguments
 *   while it is `cron-reads`, the event keeps what the functions a mail is made
 *   with answer (`reference/writes/golden.sh cron-extension-reads`)
 * - the query var `ext_file` sends a file of the uploads folder `ext_downloads`
 *   as a shop's download handler does (`reference/downloads/golden.sh`)
 * - while `ext_hooks` is `uploads`, activation copies `assets/placeholder.png`
 *   into the uploads folder with its attachment, marks `ext_locale`, and
 *   keeps two folders from the web, as WooCommerce's installer does
 * - while `ext_hooks` is `media` or `media-post`, `admin_enqueue_scripts`
 *   calls `wp_enqueue_media()` (for post 1 in `media-post`), as WooCommerce
 *   does on its product and category screens (SDK 0.9)
 * - while `ext_hooks` is `downloads`, `upload_dir` and `wp_unique_filename`
 *   move a file posted with `type=downloadable_product` into `ext_uploads`
 *   and name it with `-ext123`, as WooCommerce's filters do with
 *   `woocommerce_uploads` (`downloads-bad` aims outside the folder)
 * - `init` registers the post type the option `ext_types` names, as CPT UI
 *   registers the types it stores; while the option `ext_catalog` is set,
 *   it registers a shop's post types and taxonomies, as WooCommerce does, and
 *   `ext_ctx=types` prints their conditional tags and links; while the
 *   option `ext_templates` is set, it registers the block templates of
 *   `templates/`, as a shop registers its own, and while `ext_parts` is set
 *   its template parts of `parts/` through the filters a store plugin uses
 *   (`get_block_templates`, `pre_get_block_file_template`, and a render
 *   callback of `core/template-part` for its own theme)
 * - while the option `ext_init` is `taxonomies`, `init` registers a taxonomy
 *   for the transient `ext_cache`'s value and one for the `level` of each row
 *   of its own table, as WooCommerce registers its attribute taxonomies from
 *   a transient and the table behind it

 *   `ext_ctx=types` prints their conditional tags and links
 * - while `ext_endpoints` is set, `init` adds rewrite endpoints and tags, as
 *   WooCommerce adds its own, and `template_redirect` answers with the query
 *   vars of the endpoints that are set
 * - while `ext_hooks` is `shop`, activation adds its role holding core
 *   capabilities, gives its own capability to the administrator, creates
 *   two pages as a store plugin creates its own, and writes terms, term meta
 *   and an `ext_item` post's terms of its hierarchical taxonomy `ext_cat`,
 *   keeping what they answered in `ext_locale`
 * - while `ext_hooks` is `lists` and `ext_catalog` is set, it also registers
 *   a store's coupons, and its list screens change as a store's do: their
 *   columns and cells, sortable and primary columns, row and bulk actions,
 *   views, filters and Quick Edit and Bulk Edit fields
 * - while the option `ext_term_screens` is set, `init` also registers the
 *   taxonomies the term screens of an extension are shown for: `ext_brand`
 *   (flat, labels of its own, capabilities of its own, for products and
 *   gadgets), `ext_label` (hierarchical, for posts), `ext_private` (not
 *   public) and `ext_hidden` (without a screen)
 * - while the option `ext_media` is set, `init` also registers meta for
 *   attachments: a string, a list, an integer with a default and a protected
 *   key, all in REST
 * - while the option `ext_screens` is set, `init` also registers the post
 *   types the admin screens of an extension's own types are shown for:
 *   `ext_ticket` (capabilities of its own, which holders of
 *   `edit_others_posts` are given, revisions, comments, the editor's REST
 *   items and a taxonomy, `ext_ticket_kind`), `ext_lease` (a page's
 *   capabilities, no REST items) and `ext_closed` (public, without a screen);
 *   when the option is `rest`, `ext_lease` has REST items, a hierarchy and
 *   capabilities that map to no others, `ext_closed` REST items and core's
 *   categories, and no one is given the tickets' capabilities
 *   when it is `again`, tickets, leases and labels are registered twice, with
 *   the filters of the arguments of types and taxonomies and of their routes
 *   when it is `terms`, the tickets also have a hierarchical taxonomy with
 *   capabilities of its own (`ext_label`), one not in REST (`ext_hidden`)
 *   and meta in REST
 *   when it is `classic`, `ext_record` is a type of the classic editor (no
 *   REST items) with every box core prints and labels of its own
 * - comments of the type `ext_private` are left out of every comment query
 *   and comment feed, as WooCommerce leaves out its order notes (the
 *   manifest's `[comments] private_types`)
 * - while `ext_clients` is set, it registers the routes of `wc-test/v1` an
 *   API client reaches with a WooCommerce REST API key, which the host
 *   checks for an extension granted `[rest] api_keys`
 */

add_filter(
	'comments_clauses',
	function ( $clauses ) {
		$clauses['where'] .= ( $clauses['where'] ? ' AND ' : '' ) . " comment_type != 'ext_private' ";
		return $clauses;
	}
);

add_filter(
	'comment_feed_where',
	function ( $where ) {
		return $where . " AND comment_type != 'ext_private' ";
	}
);

add_action(
	'ext_event',
	function ( $ran = 'none' ) {
		if ( 0 === strpos( (string) get_option( 'ext_hooks' ), 'mail-hooks' ) ) {
			$ran = wp_mail( 'a@example.test', 'Hello', 'Hi there', 'Reply-To: r@example.test' ) ? 'Ok(true)' : 'Ok(false)';
		} elseif ( 'init' === get_option( 'ext_hooks' ) ) {
			$ran = 'init ' . did_action( 'init' );
		} elseif ( 'mail' === get_option( 'ext_hooks' ) ) {
			$sent = array();
			for ( $n = 0; $n < 2; $n++ ) {
				$sent[] = wp_mail( "n$n@example.test", "Event $n", "Body $n" ) ? 'Ok(true)' : 'Ok(false)';
			}
			$ran = implode( "\n", $sent );
		} elseif ( 'cron-reads' === get_option( 'ext_hooks' ) ) {
			$ran = implode(
				"\n",
				array(
					'cron ' . var_export( wp_doing_cron(), true ),
					'admin ' . var_export( is_admin(), true ),
					'rtl ' . var_export( is_rtl(), true ),
					'user ' . var_export( is_user_logged_in(), true ),
					'templates ' . var_export( current_theme_supports( 'block-templates' ), true ),
					'name ' . get_bloginfo( 'name' ),
					'language ' . get_bloginfo( 'language' ),
					'text ' . sanitize_text_field( " a <b>x</b>\n" ),
					'link ' . get_permalink( 1 ),
					'hash ' . strlen( wp_hash( 'a' ) ),
					'avatar ' . get_avatar_url( 'someone@example.com' ),
				)
			);
		}
		update_option( 'ext_ran', $ran );
	}
);

// While `ext_hooks` is `mail-hooks` or `mail-hooks-fail`, `-edit`, `-pre`, `-pre-false`,
// every hook of wp_mail() keeps its arguments, a line each, in `ext_mail_log`, as
// `hook<TAB>JSON of its arguments`, and answers its value but where the state says
// (`-edit` puts `(edited) ` before the subject and adds a recipient, `-pre` answers `pre_wp_mail`);
// PHPMailer sends through `/bin/true`, or `/bin/false` in `-fail`.
if ( 0 === strpos( (string) get_option( 'ext_hooks' ), 'mail-hooks' ) ) {
	foreach ( array( 'wp_mail', 'pre_wp_mail', 'wp_mail_from', 'wp_mail_from_name', 'wp_mail_content_type', 'wp_mail_charset', 'wp_mail_succeeded', 'wp_mail_failed' ) as $hyscribe_test_hook ) {
		add_filter(
			$hyscribe_test_hook,
			function ( ...$args ) use ( $hyscribe_test_hook ) {
				$state = (string) get_option( 'ext_hooks' );
				update_option( 'ext_mail_log', get_option( 'ext_mail_log', '' ) . $hyscribe_test_hook . "\t" . wp_json_encode( $args ) . "\n", false );
				$value = $args[0] ?? null;
				if ( 'wp_mail' === $hyscribe_test_hook && 'mail-hooks-edit' === $state ) {
					$value['subject'] = '(edited) ' . $value['subject'];
					$value['to']      = array_merge( (array) $value['to'], array( 'b@example.test' ) );
				}
				if ( 'pre_wp_mail' === $hyscribe_test_hook && 'mail-hooks-pre' === $state ) {
					return 'yes';
				}
				if ( 'pre_wp_mail' === $hyscribe_test_hook && 'mail-hooks-pre-false' === $state ) {
					return false;
				}
				return $value;
			},
			10,
			99
		);
	}
	add_action(
		'phpmailer_init',
		function ( $phpmailer ) {
			$phpmailer->isSendmail();
			$phpmailer->Sendmail = 'mail-hooks-fail' === get_option( 'ext_hooks' ) ? '/bin/false' : '/bin/true'; // phpcs:ignore WordPress.NamingConventions.ValidVariableName
		}
	);
}

add_action(
	'init',
	function () {
		$stored = get_option( 'ext_types' );
		if ( is_string( $stored ) ) {
			register_post_type( $stored );
		}
		if ( get_option( 'ext_catalog' ) ) {
			hyscribe_test_catalog_types();
		} elseif ( isset( $_GET['ext_reads'] ) ) {
			// The taxonomies the extension registers in its `init`, listed
			// by the reads (`ext_reads`) only, as other requests do not ask.
			register_taxonomy( 'ext_kind', 'ext_item' );
			register_taxonomy( 'ext_cat', 'ext_item', array( 'hierarchical' => true ) );
			register_taxonomy( 'ext_tally', 'ext_note', array( 'update_count_callback' => 'ext_tally_count' ) );
			register_taxonomy( 'ext_tally_set', 'ext_note', array( 'update_count_callback' => 'ext_tally_set' ) );
			register_taxonomy( 'ext_odd', 'ext_item', array( 'update_count_callback' => 'ext_none' ) );
		}
		if ( 'taxonomies' === get_option( 'ext_init' ) ) {
			hyscribe_test_init_taxonomies();
		}
		if ( get_option( 'ext_term_screens' ) ) {
			hyscribe_test_term_screens();
		}
		if ( get_option( 'ext_media' ) ) {
			$shown = array( 'single' => true, 'show_in_rest' => true );
			register_post_meta( 'attachment', 'ext_priority', array( 'type' => 'string' ) + $shown );
			register_post_meta( 'attachment', 'ext_labels', array( 'type' => 'string', 'single' => false ) + $shown );
			register_post_meta( 'attachment', 'ext_count', array( 'type' => 'integer', 'default' => 3 ) + $shown );
			register_post_meta( 'attachment', '_ext_secret', array( 'type' => 'string' ) + $shown );
		}
		if ( 'again' === get_option( 'ext_screens' ) ) {
			hyscribe_test_again_types();
		} elseif ( get_option( 'ext_screens' ) ) {
			hyscribe_test_screen_types();
		}
	}
);

// Types and taxonomies registered twice, with features changed in between, and
// the filters of what they are registered with and of their routes.
function hyscribe_test_again_types() {
	add_filter(
		'register_post_type_args',
		function ( $args, $name ) {
			if ( 'ext_closed' === $name ) {
				$args['show_in_rest'] = true;
				$args['rest_base']    = 'ext-shut';
			}
			return $args;
		},
		10,
		2
	);
	add_filter(
		'register_ext_closed_post_type_args',
		function ( $args ) {
			$args['description'] = 'Shut.';
			$args['taxonomies']  = array( 'category' );
			return $args;
		}
	);
	add_filter(
		'register_taxonomy_args',
		function ( $args, $name, $types ) {
			$args['description'] = $name . ' of ' . implode( ',', $types );
			return $args;
		},
		10,
		3
	);
	add_filter(
		'register_ext_hidden_taxonomy_args',
		function ( $args ) {
			$args['show_in_rest'] = true;
			return $args;
		}
	);
	$items = function ( $routes ) {
		return function ( $route, $registered ) use ( $routes ) {
			return $routes[ $registered->name ] ?? $route;
		};
	};
	add_filter( 'rest_route_for_post_type_items', $items( array( 'ext_closed' => '/ext/v1/shut', 'attachment' => '/ext/v1/files' ) ), 10, 2 );
	add_filter( 'rest_route_for_taxonomy_items', $items( array( 'ext_label' => '/ext/v1/labels', 'category' => '' ) ), 10, 2 );
	$shown = array( 'show_in_rest' => true );
	register_taxonomy( 'ext_ticket_kind', array( 'ext_ticket' ), $shown );
	register_taxonomy( 'ext_label', array( 'ext_lease' ), $shown );
	register_post_type(
		'ext_ticket',
		array(
			'public'       => true,
			'show_in_rest' => true,
			'rest_base'    => 'ext-tickets',
			'supports'     => array( 'title', 'excerpt', 'revisions' ),
			'taxonomies'   => array( 'post_tag', 'ext_ticket_kind', 'ext_hidden' ),
		)
	);
	remove_post_type_support( 'ext_ticket', 'excerpt' );
	add_post_type_support( 'ext_ticket', 'page-attributes' );
	register_post_type(
		'ext_lease',
		array(
			'public'       => true,
			'show_in_rest' => true,
			'taxonomies'   => array( 'ext_label', 'ext_ticket_kind' ),
		)
	);
	register_taxonomy( 'ext_hidden', array( 'ext_ticket' ) );
	register_post_type(
		'ext_closed',
		array(
			'public'   => true,
			'supports' => array( 'title' ),
		)
	);
	// Again: a type keeps its features and links, a taxonomy nothing.
	register_post_type(
		'ext_ticket',
		array(
			'public'       => true,
			'show_in_rest' => true,
			'rest_base'    => 'ext-tickets',
			'supports'     => array( 'author' ),
			'taxonomies'   => array( 'category' ),
			'hierarchical' => true,
		)
	);
	register_post_type(
		'ext_lease',
		array(
			'public'       => true,
			'show_in_rest' => true,
			'supports'     => false,
		)
	);
	register_taxonomy( 'ext_label', array( 'ext_ticket' ), $shown );
}

// Post types for the admin screens of an extension's own types.
function hyscribe_test_screen_types() {
	register_taxonomy(
		'ext_ticket_kind',
		array( 'ext_ticket' ),
		array(
			'labels'            => array(
				'name'          => 'Kinds',
				'singular_name' => 'Kind',
			),
			'show_in_rest'      => true,
			'show_in_menu'      => false,
			'show_admin_column' => true,
		)
	);
	register_post_type(
		'ext_ticket',
		array(
			'labels'          => array(
				'name'          => 'Tickets',
				'singular_name' => 'Ticket',
				'add_new_item'  => 'New ticket',
				'edit_item'     => 'Edit ticket',
			),
			'public'          => true,
			'show_in_rest'    => true,
			'rest_base'       => 'ext-tickets',
			'capability_type' => array( 'ticket', 'tickets' ),
			'map_meta_cap'    => true,
			'supports'        => array( 'title', 'editor', 'excerpt', 'author', 'custom-fields', 'revisions', 'comments' ),
			'menu_position'   => 57,
			'taxonomies'      => array( 'ext_ticket_kind' ),
		)
	);
	// The terms of its taxonomies in REST: a hierarchical one with capabilities
	// of its own under another base, and one not shown.
	if ( 'terms' === get_option( 'ext_screens' ) ) {
		register_taxonomy(
			'ext_label',
			array( 'ext_ticket' ),
			array(
				'hierarchical' => true,
				'show_in_rest' => true,
				'rest_base'    => 'ext-labels',
				'capabilities' => array(
					'edit_terms'   => 'edit_others_posts',
					'delete_terms' => 'manage_options',
				),
			)
		);
		register_taxonomy( 'ext_hidden', array( 'ext_ticket' ) );
		// The tickets' meta in REST: a string, a list, an integer with a
		// default, a protected key, and one not shown.
		foreach (
			array(
				'ext_priority' => array( 'type' => 'string', 'single' => true, 'show_in_rest' => true ),
				'ext_labels'   => array( 'type' => 'string', 'single' => false, 'show_in_rest' => true ),
				'ext_count'    => array( 'type' => 'integer', 'single' => true, 'default' => 3, 'show_in_rest' => true ),
				'_ext_secret'  => array( 'type' => 'string', 'single' => true, 'show_in_rest' => true ),
				'ext_unshown'  => array( 'type' => 'string', 'single' => true ),
			) as $key => $args
		) {
			register_post_meta( 'ext_ticket', $key, $args );
		}
	}
	if ( 'classic' === get_option( 'ext_screens' ) ) {
		register_post_type(
			'ext_record',
			array(
				'labels'       => array(
					'name'                  => 'Records',
					'singular_name'         => 'Record',
					'add_new_item'          => 'Add record',
					'edit_item'             => 'Edit record',
					'view_item'             => 'View record',
					'attributes'            => 'Record place',
					'parent_item_colon'     => 'Under:',
					'featured_image'        => 'Record cover',
					'set_featured_image'    => 'Set record cover',
					'remove_featured_image' => 'Remove record cover',
					'use_featured_image'    => 'Use as record cover',
					'insert_into_item'      => 'Insert into record',
					'uploaded_to_this_item' => 'Uploaded to this record',
				),
				'public'       => true,
				'hierarchical' => true,
				'supports'     => array( 'title', 'editor', 'author', 'thumbnail', 'excerpt', 'trackbacks', 'custom-fields', 'comments', 'revisions', 'page-attributes' ),
				'taxonomies'   => array( 'category', 'post_tag' ),
			)
		);
	}
	if ( in_array( get_option( 'ext_screens' ), array( 'rest', 'terms' ), true ) ) {
		register_post_type(
			'ext_lease',
			array(
				'labels'          => array(
					'name'          => 'Leases',
					'singular_name' => 'Lease',
				),
				'public'          => true,
				'show_in_rest'    => true,
				'rest_base'       => 'ext-leases',
				'capability_type' => 'lease',
				'hierarchical'    => true,
				'supports'        => array( 'title', 'editor', 'custom-fields', 'page-attributes', 'thumbnail', 'post-formats' ),
			)
		);
		register_post_type(
			'ext_closed',
			array(
				'public'       => true,
				'show_ui'      => false,
				'show_in_rest' => true,
				'supports'     => array( 'title' ),
				'taxonomies'   => array( 'category' ),
			)
		);
		return;
	}
	register_post_type(
		'ext_lease',
		array(
			'labels'          => array(
				'name'          => 'Leases',
				'singular_name' => 'Lease',
			),
			'public'          => false,
			'show_ui'         => true,
			'capability_type' => 'page',
			'hierarchical'    => true,
			'supports'        => array( 'title', 'page-attributes' ),
			'menu_position'   => 58,
		)
	);
	register_post_type(
		'ext_closed',
		array(
			'public'  => true,
			'show_ui' => false,
		)
	);
}

// Holders of `edit_others_posts` hold the capabilities of the tickets.
add_filter(
	'user_has_cap',
	function ( $allcaps ) {
		if ( in_array( get_option( 'ext_screens' ), array( false, 'rest', 'terms', 'again' ), true ) || empty( $allcaps['edit_others_posts'] ) ) {
			return $allcaps;
		}
		foreach ( array( 'edit_tickets', 'edit_others_tickets', 'delete_tickets', 'publish_tickets', 'read_private_tickets', 'delete_private_tickets', 'delete_published_tickets', 'delete_others_tickets', 'edit_private_tickets', 'edit_published_tickets' ) as $cap ) {
			$allcaps[ $cap ] = true;
		}
		return $allcaps;
	}
);

// Taxonomies for the term screens: labels, capabilities, hierarchy and menus.
function hyscribe_test_term_screens() {
	register_taxonomy(
		'ext_brand',
		array( 'ext_product', 'ext_gadget' ),
		array(
			'labels'       => array(
				'name'                   => 'Brands',
				'singular_name'          => 'Brand',
				'search_items'           => 'Search brands',
				'add_new_item'           => 'Add new brand',
				'edit_item'              => 'Edit brand',
				'view_item'              => 'View brand',
				'update_item'            => 'Update brand',
				'not_found'              => 'No brands here.',
				'back_to_items'          => '&larr; Back to brands',
				'name_field_description' => 'The brand as shoppers read it.',
			),
			'capabilities' => array(
				'manage_terms' => 'edit_posts',
				'edit_terms'   => 'edit_others_posts',
				'delete_terms' => 'manage_options',
			),
			'query_var'    => false,
			'rewrite'      => false,
		)
	);
	register_taxonomy(
		'ext_label',
		array( 'post' ),
		array(
			'hierarchical' => true,
			'rewrite'      => false,
		)
	);
	register_taxonomy(
		'ext_private',
		array( 'ext_product' ),
		array(
			'public'  => false,
			'show_ui' => true,
		)
	);
	register_taxonomy(
		'ext_hidden',
		array( 'ext_product' ),
		array(
			'show_ui' => false,
			'rewrite' => false,
		)
	);
}

// Taxonomies named by what the plugin stored: a transient and its table's rows.
function hyscribe_test_init_taxonomies() {
	global $wpdb;
	$names  = array();
	$cached = get_transient( 'ext_cache' );
	if ( is_string( $cached ) && '' !== $cached ) {
		$names[] = $cached;
	}
	$table = $wpdb->prefix . 'ext_log';
	foreach ( (array) $wpdb->get_col( "SELECT level FROM $table ORDER BY id" ) as $level ) {
		$names[] = $level;
	}
	foreach ( $names as $name ) {
		register_taxonomy( $name, array(), array( 'show_in_rest' => true ) );
	}
}

// While the option `ext_admin` is set: three dashboard widgets, four admin
// bar items and a section and two fields on the Permalinks screen, which
// the extension's `admin_surfaces` registers the same way.
if ( get_option( 'ext_admin' ) ) {
	add_action(
		'wp_dashboard_setup',
		function () {
			$body = function ( $post, $box ) {
				echo '<p class="ext-widget" id="' . esc_attr( $box['id'] ) . '-body">Widget ' . esc_html( $box['id'] ) . '</p>';
			};
			if ( current_user_can( 'edit_posts' ) ) {
				wp_add_dashboard_widget( 'ext_widget', 'Ext Widget', $body );
				wp_add_dashboard_widget( 'ext_widget_side', 'Ext <em>Side</em>', $body, null, null, 'side', 'high' );
			}
			if ( current_user_can( 'manage_options' ) ) {
				wp_add_dashboard_widget( 'ext_widget_late', 'Ext Late', $body, null, null, 'normal', 'low' );
			}
		}
	);
	$hyscribe_test_bar = function ( $id, $parent, $title, $cap, $priority, $screens ) {
		add_action(
			'admin_bar_menu',
			function ( $bar ) use ( $id, $parent, $title, $cap, $screens ) {
				if ( ( '' !== $cap && ! current_user_can( $cap ) ) || ( 'both' !== $screens && ( 'admin' === $screens ) !== is_admin() ) ) {
					return;
				}
				$bar->add_node(
					array(
						'id'     => $id,
						'parent' => $parent,
						'title'  => $title,
						'href'   => '/ext-bar/',
					)
				);
			},
			$priority
		);
	};
	$hyscribe_test_bar( 'ext-bar', '', 'Ext Bar', 'edit_posts', 90, 'both' );
	$hyscribe_test_bar( 'ext-bar-child', 'ext-bar', 'Ext Child', '', 90, 'both' );
	$hyscribe_test_bar( 'ext-bar-late', 'site-name', 'Ext Visit', '', 31, 'front' );
	$hyscribe_test_bar( 'ext-bar-admin', '', 'Ext Admin', 'manage_options', 5, 'admin' );
	add_action(
		'admin_init',
		function () {
			$field = function ( $args ) {
				$name = $args['name'];
				echo '<input name="' . esc_attr( $name ) . '" id="' . esc_attr( $name ) . '" type="text" value="' . esc_attr( (string) get_option( 'ext_permalinks', '' ) ) . '" class="regular-text" />';
			};
			add_settings_section(
				'ext_permalink',
				'Ext permalinks',
				function () {
					if ( 'probe' === get_option( 'ext_admin' ) ) {
						echo '<p class="ext-permalink-section">Ext permalink settings (' . did_action( 'load-options-permalink.php' ) . ')</p>';
					} else {
						echo '<p class="ext-permalink-section">Ext permalink settings</p>';
					}
				},
				'permalink'
			);
			add_settings_field( 'ext_permalink_base', 'Ext base', $field, 'permalink', 'optional', array( 'name' => 'ext_permalink_base' ) );
			add_settings_field( 'ext_permalink_tag', 'Ext tag', $field, 'permalink', 'ext_permalink', array( 'name' => 'ext_permalink_tag', 'label_for' => 'ext_permalink_tag' ) );
		}
	);
	add_action(
		'load-options-permalink.php',
		function () {
			if ( isset( $_POST['ext_permalink_base'] ) && current_user_can( 'manage_options' ) ) {
				update_option( 'ext_permalinks', wp_unslash( $_POST['ext_permalink_base'] ) );
			}
		}
	);
}

// What a meta box of the plugin prints: a field of the post's meta.
function hyscribe_test_box( $post, $box ) {
	$id    = $box['id'];
	$kept  = get_post_meta( $post->ID, '_' . $id, true );
	$nonce = wp_create_nonce( 'ext_box_' . $id );
	echo '<p>Box ' . $id . ' of post ' . $post->ID . '</p><input type="hidden" name="' . $id . '_nonce" value="' . $nonce . '" /><input type="text" name="' . $id . '" value="' . esc_attr( $kept ) . '" />';
}

// While the option `ext_classic` is set (SDK 0.10), a JSON object: the hooks
// of the classic editor's screen it names, each with what its callback does.
// Of a filter, an object sets members of an array (null takes one out), a
// list is added to a list, a text replaces the value, `%v` in it, and any
// other value is the answer; `%1` to `%3` in a text are the other arguments,
// an object's ID or name, an array's length. Of `media_buttons` the text is
// printed; of `dbx_post_advanced` and `do_meta_boxes` each `<context>
// <id> <where> <priority>` adds a meta box when `do_meta_boxes` is of the
// context (`-` of any), and the priority `gone` takes it out. `@supports`
// are features of the type `ext_record`, and `@taxonomy` the arguments of
// its taxonomy `ext_label`, whose own meta box `ext_label_box` prints. `@core`
// is a list of taxonomies: the name, its post types and its arguments.
function hyscribe_test_told( $arg ) {
	if ( is_object( $arg ) ) {
		return (string) ( $arg->ID ?? $arg->name );
	}
	if ( is_array( $arg ) ) {
		return (string) count( $arg );
	}
	return is_bool( $arg ) ? ( $arg ? 'yes' : 'no' ) : (string) $arg;
}
function hyscribe_test_classic( $hook, $spec, $args ) {
	$value = $args[0] ?? null;
	$told  = array( '%v' => is_scalar( $value ) ? (string) $value : '' );
	foreach ( array( 1, 2, 3 ) as $n ) {
		$told[ "%$n" ] = isset( $args[ $n ] ) ? hyscribe_test_told( $args[ $n ] ) : '';
	}
	if ( 'media_buttons' === $hook ) {
		echo str_replace( '%v', $value, $spec );
		return null;
	}
	if ( 'dbx_post_advanced' === $hook || 'do_meta_boxes' === $hook ) {
		$type = 'do_meta_boxes' === $hook ? $value : $value->post_type;
		foreach ( $spec as $box ) {
			list( $when, $id, $where, $priority ) = explode( ' ', $box );
			if ( '-' !== $when && $when !== $args[1] ) {
				continue;
			}
			if ( 'gone' === $priority ) {
				remove_meta_box( $id, $type, $where );
			} else {
				add_meta_box( $id, 'Ext ' . $id, 'hyscribe_test_box', $type, $where, $priority );
			}
		}
		return null;
	}
	if ( is_string( $spec ) ) {
		return strtr( $spec, $told );
	}
	if ( ! is_array( $spec ) || ! is_array( $value ) ) {
		return $spec;
	}
	if ( array_is_list( $spec ) ) {
		foreach ( $spec as $more ) {
			$value[] = is_string( $more ) ? strtr( $more, $told ) : $more;
		}
		return $value;
	}
	foreach ( $spec as $key => $more ) {
		if ( null === $more ) {
			unset( $value[ $key ] );
		} else {
			$value[ $key ] = is_string( $more ) ? strtr( $more, $told ) : $more;
		}
	}
	return $value;
}
function ext_label_box( $post, $box ) {
	echo '<p>' . esc_html( $box['title'] ) . ' of post ' . $post->ID . ': ' . $box['id'] . ' ' . $box['args']['taxonomy'] . '</p><input type="text" name="tax_input[ext_label]" value="" />';
}
foreach ( (array) json_decode( (string) get_option( 'ext_classic' ), true ) as $hyscribe_test_hook => $hyscribe_test_spec ) {
	if ( str_starts_with( $hyscribe_test_hook, '@' ) ) {
		add_action(
			'init',
			function () use ( $hyscribe_test_hook, $hyscribe_test_spec ) {
				if ( '@supports' === $hyscribe_test_hook ) {
					add_post_type_support( 'ext_record', $hyscribe_test_spec );
				} elseif ( '@core' === $hyscribe_test_hook ) {
					foreach ( $hyscribe_test_spec as $taxonomy ) {
						register_taxonomy( ...$taxonomy );
					}
				} else {
					register_taxonomy( 'ext_label', 'ext_record', $hyscribe_test_spec );
				}
			},
			11
		);
		continue;
	}
	add_filter(
		$hyscribe_test_hook,
		function ( ...$args ) use ( $hyscribe_test_hook, $hyscribe_test_spec ) {
			return hyscribe_test_classic( $hyscribe_test_hook, $hyscribe_test_spec, $args );
		},
		10,
		4
	);
}

// While the option `ext_boxes` is set (SDK 0.10): the meta boxes of the
// extension's `meta_boxes_init` and `add_meta_boxes` callbacks, in the post
// and page editors, and the `save_post` that keeps each box's field in the
// post's meta when its nonce and the user's capability check out. In the
// `order` state the user's order and closed boxes are set by filter.
if ( get_option( 'ext_boxes' ) ) {
	add_action(
		'admin_init',
		function () {
			if ( isset( $_POST['ext_box_side'] ) ) {
				update_option( 'ext_probe', wp_unslash( $_POST['ext_box_side'] ) );
			}
		}
	);
	// What its `init` adds, as the hook of its type is the first to run.
	add_action(
		'add_meta_boxes',
		function ( $type ) {
			if ( 'post' === $type ) {
				add_meta_box( 'ext_box_side', 'Ext <em>Side</em> Box', 'hyscribe_test_box', 'post', 'side', 'high' );
			}
			if ( in_array( $type, array( 'post', 'page', 'ext_record' ), true ) ) {
				add_meta_box( 'ext_box_normal', 'Ext Normal Box', 'hyscribe_test_box', $type, 'normal', '' );
			}
		},
		5
	);
	add_action(
		'add_meta_boxes',
		function ( $type ) {
			add_meta_box( 'ext_box_late', 'Ext Late Box', 'hyscribe_test_box', array( 'post', 'page', 'ext_record' ), 'advanced', 'low' );
			add_meta_box( 'ext_box_adv', 'Ext Advanced Box', 'hyscribe_test_box', array( 'post', 'page', 'ext_record' ), 'advanced', 'default' );
			add_meta_box( 'ext_box_gone', 'Gone', 'hyscribe_test_box', array( 'post', 'page', 'ext_record' ), 'normal', '' );
			remove_meta_box( 'ext_box_gone', array( 'post', 'page', 'ext_record' ), 'normal' );
			add_meta_box( 'ext_box_normal_core', 'Ext Core Box', 'hyscribe_test_box', $type, 'normal', 'core' );
		}
	);
	add_action(
		'add_meta_boxes_page',
		function () {
			add_meta_box( 'ext_box_page_side', 'Ext Page Box', 'hyscribe_test_box', 'page', 'side', 'low' );
		}
	);
	add_action(
		'save_post',
		function ( $id, $post ) {
			if ( 'revision' === $post->post_type || ! current_user_can( 'edit_post', $id ) ) {
				return;
			}
			foreach ( array( 'ext_box_side', 'ext_box_normal', 'ext_box_late', 'ext_box_adv', 'ext_box_normal_core', 'ext_box_page_side' ) as $name ) {
				if ( isset( $_POST[ $name . '_nonce' ], $_POST[ $name ] ) && wp_verify_nonce( wp_unslash( $_POST[ $name . '_nonce' ] ), 'ext_box_' . $name ) ) {
					// Post meta takes slashed data, as $_POST is.
					update_post_meta( $id, '_' . $name, $_POST[ $name ] );
				}
			}
		},
		10,
		2
	);
	if ( 'order' === get_option( 'ext_boxes' ) ) {
		foreach ( array( 'post', 'page' ) as $type ) {
			add_filter(
				'get_user_option_meta-box-order_' . $type,
				function () {
					return array(
						'side'     => 'ext_box_late,ext_box_side',
						'normal'   => 'ext_box_adv',
						'advanced' => 'ext_box_normal,submitdiv,ext_box_normal',
					);
				}
			);
			add_filter(
				'get_user_option_closedpostboxes_' . $type,
				function () {
					return array( 'ext_box_normal', 'ext_box_adv' );
				}
			);
		}
	}
}

// A shop's types: taxonomies first, as WooCommerce registers them.
function hyscribe_test_catalog_types() {
	register_taxonomy(
		'ext_product_cat',
		array( 'ext_product' ),
		array(
			'hierarchical' => true,
			'labels'       => array(
				'name'          => 'Product categories',
				'singular_name' => 'Category',
			),
			'rewrite'      => array(
				'slug'         => 'ext-product-category',
				'with_front'   => false,
				'hierarchical' => true,
			),
		)
	);
	register_taxonomy(
		'ext_product_tag',
		array( 'ext_product' ),
		array(
			'labels'  => array(
				'name'          => 'Product tags',
				'singular_name' => 'Tag',
			),
			'rewrite' => array(
				'slug'       => 'ext-product-tag',
				'with_front' => false,
			),
		)
	);
	// Paths of terms: the rewrite's own flag decides, not the taxonomy's.
	register_taxonomy(
		'ext_cat_plain',
		array( 'ext_product' ),
		array(
			'hierarchical' => true,
			'rewrite'      => array( 'slug' => 'ext-cat-plain' ),
		)
	);
	register_taxonomy(
		'ext_cat_off',
		array( 'ext_product' ),
		array(
			'hierarchical' => true,
			'rewrite'      => false,
		)
	);
	register_taxonomy(
		'ext_flat_path',
		array( 'ext_product' ),
		array(
			'rewrite' => array(
				'slug'         => 'ext-flat-path',
				'hierarchical' => true,
			),
		)
	);
	register_post_type(
		'ext_product',
		array(
			'public'      => true,
			'labels'      => array(
				'name'          => 'Products',
				'singular_name' => 'Product',
			),
			'has_archive' => 'ext-shop',
			'rewrite'     => array(
				'slug'       => 'ext-product',
				'with_front' => false,
				'feeds'      => true,
			),
			'supports'    => array( 'title', 'editor', 'excerpt', 'thumbnail', 'comments' ),
		)
	);
	register_post_type(
		'ext_gadget',
		array(
			'public'      => true,
			'has_archive' => true,
		)
	);
	register_post_type(
		'ext_doc',
		array(
			'public'       => true,
			'hierarchical' => true,
			'rewrite'      => array( 'slug' => 'ext-docs' ),
		)
	);
	if ( 'lists' === get_option( 'ext_hooks' ) ) {
		register_post_type(
			'ext_coupon',
			array(
				'labels'        => array(
					'name'                  => 'Coupons',
					'singular_name'         => 'Coupon',
					'add_new_item'          => 'Add coupon',
					'edit_item'             => 'Edit coupon',
					'search_items'          => 'Search coupons',
					'not_found'             => 'No coupons found',
					'not_found_in_trash'    => 'No coupons found in trash',
					'filter_items_list'     => 'Filter coupons',
					'items_list_navigation' => 'Coupons navigation',
					'items_list'            => 'Coupons list',
				),
				'public'        => false,
				'show_ui'       => true,
				'menu_position' => 56,
				'supports'      => array( 'title' ),
			)
		);
	}
}

// A store's list screens, as the extension changes them.
function hyscribe_test_lists() {
	return 'lists' === get_option( 'ext_hooks' );
}

add_filter(
	'manage_ext_product_posts_columns',
	function ( $columns ) {
		if ( ! hyscribe_test_lists() ) {
			return $columns;
		}
		return array(
			'cb'                       => '<input type="checkbox" />',
			'name'                     => 'Name',
			'sku'                      => 'SKU',
			'price'                    => 'Price',
			'taxonomy-ext_product_cat' => 'Categories',
			'date'                     => 'Date',
		);
	}
);

add_filter(
	'manage_ext_coupon_posts_columns',
	function ( $columns ) {
		if ( ! hyscribe_test_lists() ) {
			return $columns;
		}
		return array(
			'cb'          => '<input type="checkbox" />',
			'coupon_code' => 'Code',
			'type'        => 'Coupon type',
			'amount'      => 'Coupon amount',
			'description' => 'Description',
		);
	}
);

function hyscribe_test_edit_title( $id ) {
	return '<strong><a class="row-title" href="' . esc_url( admin_url( 'post.php?post=' . $id . '&action=edit' ) ) . '">' . esc_html( get_post( $id )->post_title ) . '</a></strong>';
}

add_action(
	'manage_ext_product_posts_custom_column',
	function ( $column, $id ) {
		if ( ! hyscribe_test_lists() ) {
			return;
		}
		if ( 'name' === $column ) {
			echo hyscribe_test_edit_title( $id );
		} elseif ( 'sku' === $column ) {
			echo esc_html( get_post_meta( $id, '_ext_sku', true ) );
		} elseif ( 'price' === $column ) {
			echo '<span class="price">' . esc_html( get_post_meta( $id, '_ext_price', true ) ) . '</span>';
		}
	},
	10,
	2
);

add_action(
	'manage_ext_coupon_posts_custom_column',
	function ( $column, $id ) {
		if ( ! hyscribe_test_lists() ) {
			return;
		}
		if ( 'coupon_code' === $column ) {
			echo hyscribe_test_edit_title( $id );
		} elseif ( 'type' === $column ) {
			echo esc_html( get_post_meta( $id, '_ext_kind', true ) );
		} elseif ( 'amount' === $column ) {
			echo esc_html( get_post_meta( $id, '_ext_amount', true ) );
		} elseif ( 'description' === $column ) {
			echo esc_html( get_post( $id )->post_excerpt );
		}
	},
	10,
	2
);

add_filter(
	'manage_edit-ext_product_sortable_columns',
	function ( $columns ) {
		if ( ! hyscribe_test_lists() ) {
			return $columns;
		}
		$columns['name']  = 'title';
		$columns['sku']   = array( 'sku', false, 'SKU', 'Table ordered by SKU.' );
		$columns['price'] = 'price';
		return $columns;
	}
);

add_filter(
	'list_table_primary_column',
	function ( $column, $screen ) {
		if ( hyscribe_test_lists() && 'edit-ext_product' === $screen ) {
			return 'name';
		}
		if ( hyscribe_test_lists() && 'edit-ext_coupon' === $screen ) {
			return 'coupon_code';
		}
		return $column;
	},
	10,
	2
);

add_filter(
	'post_row_actions',
	function ( $actions, $post ) {
		if ( ! hyscribe_test_lists() || 'ext_product' !== $post->post_type ) {
			return $actions;
		}
		return array_merge( array( 'id' => 'ID: ' . $post->ID ), $actions );
	},
	10,
	2
);

add_filter(
	'bulk_actions-edit-ext_product',
	function ( $actions ) {
		if ( hyscribe_test_lists() ) {
			$actions['ext_mark'] = 'Mark featured';
		}
		return $actions;
	}
);

add_filter(
	'views_edit-ext_product',
	function ( $views ) {
		if ( hyscribe_test_lists() ) {
			$views['byorder'] = '<a href="edit.php?post_type=ext_product&amp;orderby=menu_order+title&amp;order=ASC">Sorting</a>';
		}
		return $views;
	}
);

add_action(
	'restrict_manage_posts',
	function ( $post_type ) {
		if ( hyscribe_test_lists() && 'ext_product' === $post_type ) {
			echo '<select name="ext_type" id="dropdown_ext_type"><option value="">Filter by product type</option></select>' . "\n";
		}
	}
);

// Coupons by their kind, as WooCommerce's list filters them: the choice, and
// the query it changes. Products under a tag, by a taxonomy clause.
add_action(
	'restrict_manage_posts',
	function ( $post_type ) {
		if ( hyscribe_test_lists() && 'ext_coupon' === $post_type ) {
			$kind = $_GET['ext_kind'] ?? '';
			echo '<select name="ext_kind" id="dropdown_ext_kind"><option value="">Show all kinds</option><option value="percent"' . ( 'percent' === $kind ? ' selected="selected"' : '' ) . '>Percent</option></select><i>' . esc_html( $GLOBALS['hyscribe_test_listed'] ?? '' ) . "</i>\n";
		}
	}
);

add_action(
	'pre_get_posts',
	function ( $query ) {
		if ( ! hyscribe_test_lists() || ! is_admin() || ! $query->is_main_query() ) {
			return;
		}
		$got = array();
		foreach ( array( 'post_type', 'post_status', 'orderby', 'order', 'posts_per_page', 'paged', 's' ) as $name ) {
			$got[] = $name . '=' . $query->get( $name );
		}
		foreach ( array( 'is_home', 'is_archive', 'is_post_type_archive', 'is_tax', 'is_search', 'is_paged' ) as $tag ) {
			$got[] = $tag . '=' . ( $query->$tag() ? '1' : '0' );
		}
		$GLOBALS['hyscribe_test_listed'] = implode( ' ', $got );
		if ( 'ext_coupon' === $query->get( 'post_type' ) && ! empty( $_GET['ext_kind'] ) ) {
			$query->set(
				'meta_query',
				array(
					array(
						'key'   => '_ext_kind',
						'value' => $_GET['ext_kind'],
					),
				)
			);
		}
		// A search of the products answered by their code, as WooCommerce's list
		// finds products by SKU: the search leaves the query.
		if ( 'ext_product' === $query->get( 'post_type' ) && '' !== $query->get( 's' ) ) {
			global $wpdb;
			$ids = $wpdb->get_col( $wpdb->prepare( "SELECT post_id FROM {$wpdb->postmeta} WHERE meta_key = '_ext_sku' AND meta_value LIKE %s", '%' . $wpdb->esc_like( $query->get( 's' ) ) . '%' ) );
			$query->set( 'post__in', array_merge( array_map( 'intval', $ids ), array( 0 ) ) );
			$query->set( 's', '' );
		}
		if ( 'ext_product' === $query->get( 'post_type' ) && ! empty( $_GET['ext_under'] ) ) {
			$query->set(
				'tax_query',
				array(
					array(
						'taxonomy'         => 'ext_product_tag',
						'field'            => 'slug',
						'terms'            => $_GET['ext_under'],
						'include_children' => false,
					),
				)
			);
		}
	}
);

add_filter(
	'get_search_query',
	function ( $words ) {
		$own = hyscribe_test_lists() && 'ext_product' === ( $_GET['post_type'] ?? '' ) && ! isset( $_GET['ext_plain'] );
		return $own ? wp_unslash( $_GET['s'] ?? '' ) : $words;
	}
);

add_filter(
	'default_hidden_columns',
	function ( $hidden, $screen ) {
		return hyscribe_test_lists() && 'edit-ext_product' === $screen->id ? array( 'sku' ) : $hidden;
	},
	10,
	2
);

// The products with the code asked for, their own or a published gadget's
// under them, as WooCommerce's list finds products by a variation's stock.
add_filter(
	'posts_where',
	function ( $where ) {
		if ( hyscribe_test_lists() && is_admin() && ! empty( $_GET['ext_sku'] ) ) {
			global $wpdb;
			$where .= $wpdb->prepare(
				" AND {$wpdb->posts}.ID IN (
					SELECT CASE WHEN held.post_type = 'ext_gadget' THEN held.post_parent ELSE held.ID END
					FROM {$wpdb->postmeta} code
					INNER JOIN {$wpdb->posts} held ON held.ID = code.post_id
					WHERE code.meta_key = '_ext_sku' AND code.meta_value = %s
					AND ( held.post_type != 'ext_gadget' OR held.post_status = 'publish' )
				)",
				wp_unslash( $_GET['ext_sku'] )
			);
		}
		return $where;
	}
);

add_filter(
	'disable_months_dropdown',
	function ( $disabled, $post_type ) {
		return hyscribe_test_lists() && 'ext_product' === $post_type ? true : $disabled;
	},
	10,
	2
);

function hyscribe_test_price_box( $column, $post_type, $field ) {
	if ( hyscribe_test_lists() && 'price' === $column && 'ext_product' === $post_type ) {
		echo '<fieldset class="inline-edit-col-left"><div class="inline-edit-col"><label><span class="title">Price</span><input type="text" name="_ext_price" class="ext-' . $field . '" /></label></div></fieldset>' . "\n";
	}
}

add_action(
	'quick_edit_custom_box',
	function ( $column, $post_type ) {
		hyscribe_test_price_box( $column, $post_type, 'quick' );
	},
	10,
	2
);

add_action(
	'bulk_edit_custom_box',
	function ( $column, $post_type ) {
		hyscribe_test_price_box( $column, $post_type, 'bulk' );
	},
	10,
	2
);

register_activation_hook(
	__FILE__,
	function () {
		if ( 'trap' === get_option( 'ext_hooks' ) ) {
			throw new Error( 'HyScribe Test does not activate.' );
		}
		// Refused with its reason, as a plugin refuses when its requirements are not met.
		if ( 'refuse' === get_option( 'ext_hooks' ) ) {
			wp_die( esc_html( 'HyScribe Test refuses: <b>no</b> & stop.' ) );
		}
		add_option( 'ext_active', true );
		if ( 'posts' === get_option( 'ext_hooks' ) ) {
			// The post type the extension registers in its `init`.
			register_post_type( 'ext_item', array( 'public' => true ) );
			$first = wp_insert_post(
				array(
					'post_type'    => 'ext_item',
					'post_status'  => 'publish',
					'post_title'   => 'Contact form 1',
					'post_content' => '<p onclick="x()">It\\\'s [text* your-name]</p>',
					'meta_input'   => array( '_ext' => 'form' ),
				)
			);
			add_post_meta( $first, '_ext_time', current_time( 'mysql' ) );
			add_post_meta( $first, '_ext_unix', current_time( 'timestamp', true ) );
			wp_insert_post( array( 'post_type' => 'ext_item' ) );
		}
		if ( 'edits' === get_option( 'ext_hooks' ) ) {
			// The post type the extension registers in its `init`.
			register_post_type( 'ext_note', array( 'supports' => array( 'title', 'editor', 'revisions' ) ) );
			hyscribe_test_edit_posts();
		}
		if ( 'user-options' === get_option( 'ext_hooks' ) ) {
			update_user_option( get_current_user_id(), 'ext', 'site' );
			update_user_option( get_current_user_id(), 'ext_title', 'global', true );
			$read = array( get_user_option( 'ext' ), get_user_option( 'ext_title' ), get_user_option( 'ext_locale' ) );
			add_option( 'ext_locale', hyscribe_test_shown( $read ) );
		}
		if ( 'dates' === get_option( 'ext_hooks' ) ) {
			add_option( 'ext_locale', hyscribe_test_shown( hyscribe_test_dates() ) );
		}
		if ( 'user-writes' === get_option( 'ext_hooks' ) ) {
			add_option( 'ext_locale', hyscribe_test_shown( hyscribe_test_user_writes() ) );
		}
		if ( 'locale' === get_option( 'ext_hooks' ) ) {
			add_option( 'ext_locale', hyscribe_test_locales() );
		}
		if ( 'addresses' === get_option( 'ext_hooks' ) ) {
			add_option( 'ext_locale', hyscribe_test_addresses() );
		}
		if ( 'hash' === get_option( 'ext_hooks' ) ) {
			wp_hash( 'admin1', 'ext_scheme' );
		}
		// User meta of its own, as Yoast SEO keeps it for every user (SDK 0.8).
		if ( 'usermeta-write' === get_option( 'ext_hooks' ) ) {
			update_user_meta( 1, '_ext_note', 'Updated' );
			add_user_meta( 1, '_ext_bio', 'One' );
			add_user_meta( 1, '_ext_bio', 'Two' );
			add_user_meta( 1, '_ext_bio', 'Three', true );
			delete_user_meta( 1, '_ext_bio', 'One' );
		}
		// Its role made from a base role of its own, given its own
		// capabilities and those core lets it, then brought in line with the
		// administrator's (SDK 0.8). A core role's capabilities are not ones
		// a manifest names.
		if ( 'roles' === get_option( 'ext_hooks' ) ) {
			add_role( 'ext_base', 'Ext Base', array( 'read' => true, 'ext_cap' => true ) );
			add_role( 'ext_manager', 'Ext Manager', get_role( 'ext_base' )->capabilities );
			add_role( 'ext_manager', 'Again', get_role( 'ext_base' )->capabilities );
			get_role( 'administrator' )->add_cap( 'ext_cap' );
			$role = get_role( 'ext_manager' );
			$role->add_cap( 'ext_cap', false );
			$role->add_cap( 'view_site_health_checks' );
			$role->add_cap( 'read' );
			$from = get_role( 'administrator' );
			foreach ( $role->capabilities as $cap => $grant ) {
				if ( isset( $from->capabilities[ $cap ] ) ) {
					$role->add_cap( $cap, $from->capabilities[ $cap ] );
				}
			}
			get_role( 'editor' )->add_cap( 'ext_cap' );
			get_role( 'editor' )->remove_cap( 'ext_cap' );
		}
		// A placeholder image copied from the package and its attachment, and
		// two folders kept from the web, as WC_Install's
		// create_placeholder_image() and create_files() make them (SDK 0.8).
		if ( 'uploads' === get_option( 'ext_hooks' ) ) {
			$upload_dir = wp_upload_dir();
			$filename   = $upload_dir['basedir'] . '/ext-placeholder.png';
			if ( ! file_exists( $filename ) ) {
				copy( __DIR__ . '/assets/placeholder.png', $filename );
			}
			$filetype   = wp_check_filetype( basename( $filename ), null );
			$attachment = array(
				'guid'           => $upload_dir['url'] . '/' . basename( $filename ),
				'post_mime_type' => $filetype['type'],
				'post_title'     => preg_replace( '/\.[^.]+$/', '', basename( $filename ) ),
				'post_content'   => '',
				'post_status'    => 'inherit',
			);
			$attach_id  = wp_insert_attachment( $attachment, $filename );
			update_option( 'ext_locale', $attach_id > 0 ? 'placed' : 'failed' );
			require_once ABSPATH . 'wp-admin/includes/image.php';
			wp_update_attachment_metadata( $attach_id, wp_generate_attachment_metadata( $attach_id, $filename ) );
			$folders = array(
				'ext_uploads' => 'deny from all',
				'ext-logs'    => 'Options -Indexes',
			);
			foreach ( $folders as $folder => $htaccess ) {
				$base = $upload_dir['basedir'] . '/' . $folder;
				foreach ( array( 'index.html' => '', '.htaccess' => $htaccess ) as $file => $content ) {
					if ( wp_mkdir_p( $base ) && ! file_exists( trailingslashit( $base ) . $file ) ) {
						file_put_contents( trailingslashit( $base ) . $file, $content );
					}
				}
			}
		}
		if ( 'images' === get_option( 'ext_hooks' ) ) {
			hyscribe_test_edit_images();
		}
		if ( 'cron' === get_option( 'ext_hooks' ) ) {
			wp_schedule_event( 4102444800, 'daily', 'ext_event', array( 'x' ) );
			wp_schedule_single_event( 4102444900, 'ext_event' );
			wp_schedule_single_event( 4102445000, 'ext_event' );
			wp_schedule_single_event( 4102448400, 'ext_event', array( 2 ) );
			$cleared = wp_clear_scheduled_hook( 'ext_event', array( 2 ) );
			add_option( 'ext_locale', $cleared . ' ' . wp_next_scheduled( 'ext_event', array( 'x' ) ) );
		}
		if ( 'recurrence' === get_option( 'ext_hooks' ) ) {
			wp_schedule_event( 4102444800, 'ext_minute', 'ext_event' );
			wp_schedule_event( 4102444860, 'ext_week', 'ext_event', array( 'x' ) );
			$missing = wp_schedule_event( 4102444920, 'ext_missing', 'ext_event' );
			$known   = array();
			foreach ( wp_get_schedules() as $name => $schedule ) {
				if ( 0 === strpos( $name, 'ext_' ) ) {
					$known[] = $name . '=' . $schedule['interval'];
				}
			}
			sort( $known );
			add_option( 'ext_locale', ( $missing ? 'scheduled' : 'refused' ) . ' ' . implode( ' ', $known ) );
		}
		if ( 'shop' === get_option( 'ext_hooks' ) ) {
			hyscribe_test_open_shop();
		}
		if ( 'reviews' === get_option( 'ext_hooks' ) ) {
			hyscribe_test_open_reviews();
		}
		if ( 'counts' === get_option( 'ext_hooks' ) ) {
			hyscribe_test_count_terms();
		}
		if ( 'statuses' === get_option( 'ext_hooks' ) ) {
			hyscribe_test_hold_note();
		}
		// A page of the trash taken out again, as an installer reuses the page it made.
		if ( 'untrash' === get_option( 'ext_hooks' ) ) {
			add_option( 'ext_locale', wp_untrash_post( (int) get_option( 'ext_probe' ) ) ? 'true' : 'false' );
		}
		// The fresh site flag left as it is: core's callback off both publish hooks.
		if ( 'fresh' === get_option( 'ext_hooks' ) ) {
			remove_action( 'publish_post', '_delete_option_fresh_site', 0 );
			remove_action( 'publish_page', '_delete_option_fresh_site', 0 );
			wp_insert_post(
				array(
					'post_status'    => 'publish',
					'post_type'      => 'page',
					'post_author'    => 1,
					'post_name'      => 'shop',
					'post_title'     => 'Shop',
					'post_content'   => '',
					'post_parent'    => 0,
					'comment_status' => 'closed',
				)
			);
		}
		if ( in_array( get_option( 'ext_hooks' ), array( 'table', 'rows' ), true ) ) {
			hyscribe_test_log_table();
		}
		if ( 'rows' === get_option( 'ext_hooks' ) ) {
			hyscribe_test_log_rows();
		}
	}
);

// The `shop` state's writes, as the extension makes them: a role with the
// core capabilities a store's manager holds, pages as a store plugin
// creates them, and terms of its own taxonomy.
function hyscribe_test_open_shop() {
	// The post type and taxonomy the extension registers in its `init`.
	register_post_type( 'ext_item', array( 'public' => true ) );
	register_taxonomy( 'ext_cat', 'ext_item', array( 'hierarchical' => true ) );
	$caps = array();
	foreach ( array(
		'level_9', 'level_8', 'level_7', 'level_6', 'level_5', 'level_4', 'level_3', 'level_2', 'level_1',
		'level_0', 'read', 'read_private_pages', 'read_private_posts', 'edit_posts', 'edit_pages',
		'edit_published_posts', 'edit_published_pages', 'edit_private_pages', 'edit_private_posts',
		'edit_others_posts', 'edit_others_pages', 'publish_posts', 'publish_pages', 'delete_posts',
		'delete_pages', 'delete_private_pages', 'delete_private_posts', 'delete_published_pages',
		'delete_published_posts', 'delete_others_posts', 'delete_others_pages', 'manage_categories',
		'manage_links', 'moderate_comments', 'upload_files', 'export', 'import', 'list_users',
		'edit_theme_options',
	) as $cap ) {
		$caps[ $cap ] = true;
	}
	add_role( 'ext_shop', 'Shop manager', $caps );
	get_role( 'ext_shop' )->add_cap( 'ext_manage' );
	get_role( 'administrator' )->add_cap( 'ext_manage' );
	$page = function ( $slug, $title, $content ) {
		return wp_insert_post(
			array(
				'post_status'    => 'publish',
				'post_type'      => 'page',
				'post_author'    => 1,
				'post_name'      => $slug,
				'post_title'     => $title,
				'post_content'   => $content,
				'post_parent'    => 0,
				'comment_status' => 'closed',
			)
		);
	};
	$shop     = $page( 'shop', 'Shop', '' );
	$cart     = $page( 'cart', 'Cart', '<!-- wp:shortcode -->[ext]<!-- /wp:shortcode -->' );
	$clothing = wp_insert_term( 'Clothing', 'ext_cat' );
	$shirts   = wp_insert_term(
		'Shirts',
		'ext_cat',
		array(
			'parent'      => $clothing['term_id'],
			'description' => 'Tops \\o/',
		)
	);
	$renamed  = wp_update_term(
		$shirts['term_id'],
		'ext_cat',
		array(
			'name' => 'T-shirts',
			'slug' => 't-shirts',
		)
	);
	$old      = wp_insert_term( 'Old', 'ext_cat' );
	$again    = wp_insert_term( 'Clothing', 'ext_cat' );
	add_term_meta( $clothing['term_id'], '_ext_order', '1' );
	$deleted = wp_delete_term( $old['term_id'], 'ext_cat' );
	$item    = wp_insert_post(
		array(
			'post_type'   => 'ext_item',
			'post_status' => 'publish',
			'post_title'  => 'Shirt',
			'tax_input'   => array( 'ext_cat' => array( $shirts['term_id'] ) ),
		)
	);
	$set     = wp_set_object_terms( $item, array( $clothing['term_id'] ), 'ext_cat', true );
	// What each call answered, by the IDs it answered rather than their values.
	$same    = function ( $a, $b ) {
		return (int) $a === (int) $b ? 'true' : 'false';
	};
	$kept    = function ( $written, $term ) use ( $same ) {
		return is_wp_error( $written )
			? $written->get_error_code() . ' ' . $same( $written->get_error_data(), $term )
			: $same( $written['term_id'], $term );
	};
	$set     = array( (int) $clothing['term_taxonomy_id'] ) === array_map( 'intval', $set ) ? 'true' : 'false';
	$deleted = $deleted ? 'true' : 'false';
	$cart   -= $shop;
	add_option( 'ext_locale', "$cart {$kept( $renamed, $shirts['term_id'] )} {$kept( $again, $clothing['term_id'] )} $deleted $set" );
}

// The `reviews` state's writes, as the extension makes them: a comment of its
// own type inserted as it is, one through `wp_new_comment()`, and the same
// again, which PHP refuses as a duplicate.
function hyscribe_test_open_reviews() {
	$review = function ( $author, $content ) {
		return wp_slash(
			array(
				'comment_post_ID'      => 1,
				'comment_type'         => 'review',
				'comment_author'       => $author,
				'comment_author_email' => "$author@example.com",
				'comment_author_url'   => '',
				'comment_content'      => $content,
				'comment_author_IP'    => '127.0.0.1',
				'comment_agent'        => 'HyScribe Test',
			)
		);
	};
	$raw   = wp_insert_comment( $review( 'ann', 'Raw <script>x</script> text' ) );
	$new   = wp_new_comment( $review( 'bob', 'Great <b>stuff</b>' ), true );
	$again = wp_new_comment( $review( 'bob', 'Great <b>stuff</b>' ), true );
	add_option(
		'ext_locale',
		( $raw > 0 ? 'true' : 'false' ) . ' ' . ( is_wp_error( $new ) ? 'false' : 'true' ) . ' ' . ( is_wp_error( $again ) ? $again->get_error_code() : 'false' )
	);
}

// While `ext_hooks` is `reviews`, as a shop makes a comment posted on a
// product a review: its type, and the rating posted with the form as meta.
add_filter(
	'preprocess_comment',
	function ( $data ) {
		if ( 'reviews' === get_option( 'ext_hooks' ) && 'comment' === $data['comment_type'] ) {
			$data['comment_type'] = 'review';
		}
		return $data;
	},
	1
);
add_action(
	'comment_post',
	function ( $id ) {
		if ( 'reviews' !== get_option( 'ext_hooks' ) || ! isset( $_POST['rating'] ) ) {
			return;
		}
		$rating = (int) $_POST['rating'];
		if ( $rating >= 1 && $rating <= 5 ) {
			add_comment_meta( $id, '_ext_rating', $rating, true );
		}
	},
	1
);

// While `ext_hooks` is `commenter`: each comment hook, the user it runs for
// and whether they may edit posts, appended to `ext_ran`.
foreach ( array( 'pre_comment_on_post', 'preprocess_comment', 'wp_insert_comment', 'comment_post' ) as $hook ) {
	add_filter(
		$hook,
		function ( $given ) use ( $hook ) {
			if ( 'commenter' === get_option( 'ext_hooks' ) ) {
				$ran = sprintf( '%s %d %d;', $hook, get_current_user_id(), current_user_can( 'edit_posts' ) );
				update_option( 'ext_ran', get_option( 'ext_ran', '' ) . $ran );
			}
			return $given;
		}
	);
}

// What a count callback ran for, appended to `ext_ran`.
function hyscribe_test_ran( $taxonomy, $terms ) {
	update_option( 'ext_ran', get_option( 'ext_ran', '' ) . $taxonomy . ':' . count( $terms ) . ';' );
}

// `ext_tally`'s `update_count_callback`: core's count of the posts.
function ext_tally_count( $terms, $taxonomy ) {
	_update_post_term_count( $terms, $taxonomy );
	hyscribe_test_ran( 'ext_tally', $terms );
}

// `ext_tally_set`'s `update_count_callback`: a count of its own.
function ext_tally_set( $terms, $taxonomy ) {
	global $wpdb;
	foreach ( $terms as $term ) {
		$wpdb->update( $wpdb->term_taxonomy, array( 'count' => 7 ), array( 'term_taxonomy_id' => $term ) );
	}
	hyscribe_test_ran( 'ext_tally_set', $terms );
}

// The `counts` state's writes: terms set on a post of taxonomies whose counts
// the callbacks above make.
function hyscribe_test_count_terms() {
	register_post_type( 'ext_note', array( 'supports' => array( 'title', 'editor', 'revisions' ) ) );
	register_taxonomy( 'ext_tally', 'ext_note', array( 'update_count_callback' => 'ext_tally_count' ) );
	register_taxonomy( 'ext_tally_set', 'ext_note', array( 'update_count_callback' => 'ext_tally_set' ) );
	$note = wp_insert_post(
		array(
			'post_type'   => 'ext_note',
			'post_status' => 'publish',
			'post_title'  => 'Counted',
			'tax_input'   => array(
				'ext_tally'     => array( 'Red' ),
				'ext_tally_set' => array( 'Blue' ),
			),
		)
	);
	wp_set_object_terms( $note, array( 'Green' ), 'ext_tally', true );
	wp_set_object_terms( $note, array(), 'ext_tally_set', false );
	$gone = wp_insert_term( 'Gone', 'ext_tally' );
	wp_delete_term( $gone['term_id'], 'ext_tally' );
}

// The post statuses the plugin registers.
function hyscribe_test_statuses() {
	register_post_status(
		'ext_hold',
		array(
			'label'                     => 'Held',
			'public'                    => false,
			'exclude_from_search'       => true,
			'show_in_admin_all_list'    => false,
			'show_in_admin_status_list' => false,
			'label_count'               => array( 'Held (%s)', 'Held (%s)' ),
		)
	);
	register_post_status( 'ext_closed', array( 'label' => 'Closed' ) );
}

// The `statuses` state's writes: a post of a status of its own, moved to
// another, to the trash and out of it.
function hyscribe_test_hold_note() {
	register_post_type( 'ext_note', array( 'supports' => array( 'title', 'editor', 'revisions' ) ) );
	hyscribe_test_statuses();
	$note = wp_insert_post(
		array(
			'post_type'   => 'ext_note',
			'post_status' => 'ext_hold',
			'post_title'  => 'Held',
		)
	);
	wp_update_post(
		array(
			'ID'          => $note,
			'post_status' => 'ext_closed',
		)
	);
	wp_trash_post( $note );
	add_option( 'ext_locale', wp_untrash_post( $note ) ? 'true' : 'false' );
}

// The posts activation writes and edits in the `edits` state, as the
// extension writes them: revisions, slugs, the trash and deletes.
function hyscribe_test_edit_posts() {
	$first = wp_insert_post(
		array(
			'post_type'    => 'ext_note',
			'post_status'  => 'publish',
			'post_title'   => 'First note',
			'post_content' => 'One',
			'meta_input'   => array( '_ext' => 'a' ),
		)
	);
	wp_update_post(
		array(
			'ID'         => $first,
			'post_title' => 'First note, edited',
			'post_name'  => '',
			'meta_input' => array( '_ext' => 'b' ),
		)
	);
	wp_update_post(
		array(
			'ID'           => $first,
			'post_content' => 'Two',
		)
	);
	wp_update_post( array( 'ID' => $first ) );
	$second = wp_insert_post(
		array(
			'post_type'  => 'ext_note',
			'post_title' => 'Second note',
		)
	);
	wp_update_post(
		array(
			'ID'          => $second,
			'post_status' => 'publish',
		)
	);
	wp_trash_post( $second );
	wp_untrash_post( $second );
	wp_delete_post( $second, true );
	$third = wp_insert_post(
		array(
			'post_type'   => 'ext_note',
			'post_status' => 'publish',
			'post_title'  => 'Third note',
		)
	);
	wp_update_post(
		array(
			'ID'           => $third,
			'post_content' => 'Edited',
		)
	);
	wp_delete_post( $third );
	wp_trash_post( $first );
}

// Values joined by `|`, `false` printed as such.
function hyscribe_test_shown( $values ) {
	return implode( '|', array_map( fn( $value ) => false === $value ? 'false' : strval( $value ), $values ) );
}

// The user `$id`'s login changed to `$login` as the extension's `[users]
// login_write` changes it: the Change Username plugin's checks and its three
// updates, which move the nicename and display name only where they were the
// old login (the login itself, which HyScribe sanitizes as wp_insert_user()
// does), then the user cache cleared, `profile_update` and the user's
// sessions ended. The ID, or a WP_Error of the check it failed.
function hyscribe_test_update_login( $id, $login ) {
	global $wpdb;
	$before = get_userdata( $id );
	if ( ! $before ) {
		return new WP_Error( 'invalid_user_id' );
	}
	$old = $before->user_login;
	if ( $old === $login ) {
		return $id;
	}
	if ( mb_strlen( $login ) < 3 ) {
		return new WP_Error( 'user_login_too_short' );
	}
	if ( mb_strlen( $login ) > 60 ) {
		return new WP_Error( 'user_login_too_long' );
	}
	$illegal = array_map( 'strtolower', (array) apply_filters( 'illegal_user_logins', array() ) );
	if ( ! validate_username( $login ) || in_array( strtolower( $login ), $illegal, true ) ) {
		return new WP_Error( 'invalid_username' );
	}
	if ( username_exists( $login ) ) {
		return new WP_Error( 'existing_user_login' );
	}
	foreach ( array( 'user_login', 'user_nicename', 'display_name' ) as $column ) {
		$wpdb->query( $wpdb->prepare( "UPDATE $wpdb->users SET $column = %s WHERE ID = %d AND $column = %s", $login, $id, $old ) );
	}
	clean_user_cache( $before );
	do_action(
		'profile_update',
		$id,
		$before,
		array(
			'ID'         => $id,
			'user_login' => $login,
		)
	);
	WP_Session_Tokens::get_instance( $id )->destroy_all();
	return $id;
}

// The profile fields and logins the extension writes while `ext_hooks` is
// `user-writes`: its refusals, then the fields of user 1, then its login,
// which the display name follows and the changed nicename does not.
function hyscribe_test_user_writes() {
	$answer = fn( $done ) => is_wp_error( $done ) ? $done->get_error_code() : $done;
	$fields = array(
		'ID'            => 1,
		'user_nicename' => 'Ann Admin',
		'user_url'      => 'example.test/ann',
		'first_name'    => 'Ann\\\'s',
		'last_name'     => '<b>Admin</b>',
		'nickname'      => 'annie',
		'description'   => 'Bio <script>x()</script> <em>kept</em>',
	);
	return array(
		$answer( wp_update_user( array( 'ID' => 999, 'nickname' => 'none' ) ) ),
		$answer( hyscribe_test_update_login( 999, 'nobody' ) ),
		$answer( hyscribe_test_update_login( 1, 'ab' ) ),
		$answer( hyscribe_test_update_login( 1, str_repeat( 'a', 61 ) ) ),
		$answer( hyscribe_test_update_login( 1, 'Ann Admin!' ) ),
		$answer( hyscribe_test_update_login( 1, 'ADMIN' ) ),
		$answer( hyscribe_test_update_login( 1, 'admin' ) ),
		$answer( wp_update_user( $fields ) ),
		$answer( hyscribe_test_update_login( 1, 'oracle-admin' ) ),
	);
}

// What the date functions answer in the site's zone, as the extension asks them.
function hyscribe_test_dates() {
	$winter = 1798761600;
	$summer = 1783002600;
	return array(
		wp_date( 'Y-m-d H:i:s T e P I', $winter ),
		wp_date( 'D, d M Y g:i a l F jS', $summer ),
		date_i18n( 'Y-m-d H:i:s T', $winter ),
		date_i18n( 'U', $winter, true ),
		get_date_from_gmt( '2027-01-01 00:00:00' ),
		get_date_from_gmt( '2026-07-02 12:30:00', 'D, d M Y H:i' ),
		get_gmt_from_date( '2027-01-01 00:00:00' ),
		get_gmt_from_date( '2026-07-02T12:30:00+02:00' ),
		get_gmt_from_date( '2026-11-01 01:30:00' ),
		get_gmt_from_date( '2026-03-08 02:30:00' ),
		mysql2date( 'Y-m-d g:i A', '2026-07-02 12:30:00' ),
		mysql2date( 'U', '2026-07-02 12:30:00' ),
		mysql2date( 'G', '2027-01-01 00:00:00' ),
		mysql2date( 'Y', '' ),
		mysql2date( 'Y-m-d', '0000-00-00 00:00:00', false ),
	);
}

// The plugin's own table, made as plugins make theirs: dbDelta()'s answer.
function hyscribe_test_log_table() {
	global $wpdb;
	require_once ABSPATH . 'wp-admin/includes/upgrade.php';
	$charset_collate = $wpdb->get_charset_collate();
	return dbDelta(
		"CREATE TABLE {$wpdb->prefix}ext_log (
  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',
  level varchar(20) NOT NULL DEFAULT 'info',
  message longtext NOT NULL,
  PRIMARY KEY  (id),
  KEY level (level)
) $charset_collate;"
	);
}

// The rows activation writes in the `rows` state, as the extension writes
// them: to its own table, and a post's meta.
function hyscribe_test_log_rows() {
	global $wpdb;
	$table = $wpdb->prefix . 'ext_log';
	$wpdb->insert(
		$table,
		array(
			'created' => '2026-12-01 10:00:00',
			'level'   => 'info',
			'message' => 'from insert',
		)
	);
	$wpdb->query( $wpdb->prepare( "INSERT INTO $table (created, level, message) VALUES (%s, %s, %s)", '2026-12-01 10:00:01', 'debug', 'from query' ) );
	$wpdb->replace(
		$table,
		array(
			'id'      => 3,
			'created' => '2026-12-01 10:00:02',
			'level'   => 'info',
			'message' => 'from replace',
		),
		array( '%d', '%s', '%s', '%s' )
	);
	$wpdb->update( $table, array( 'level' => 'warn' ), array( 'message' => 'from insert' ) );
	$wpdb->insert(
		$wpdb->postmeta,
		array(
			'post_id'    => 1,
			'meta_key'   => '_ext_sql',
			'meta_value' => 'from sql',
		)
	);
}

// The site's addresses, those of the admin and the login screen apart, as
// their paths are not PHP's.
function hyscribe_test_addresses() {
	return implode(
		' ',
		array(
			home_url(),
			home_url( '/shop/', 'relative' ),
			site_url( 'x', 'https' ),
			includes_url( 'js/a.js' ),
			content_url( 'a' ),
			plugins_url( 'a.js', __FILE__ ),
			plugin_dir_url( __FILE__ ),
			rest_url( 'ext/v1/a' ),
		)
	);
}

// `determine_locale()`, then what switching to it, to a language that is
// not installed and back twice answer.
function hyscribe_test_locales() {
	$locale   = determine_locale();
	$answered = array(
		switch_to_locale( $locale ),
		switch_to_locale( 'tlh' ),
		restore_previous_locale(),
		restore_previous_locale(),
	);
	$answered = array_map(
		function ( $answer ) {
			return is_string( $answer ) ? $answer : ( $answer ? 'true' : 'false' );
		},
		$answered
	);
	return implode( ' ', $answered ) . ' ' . $locale;
}

// `$_SERVER[ $name ]`, `unset` when it is not set.
function hyscribe_test_server( $name ) {
	return isset( $_SERVER[ $name ] ) ? wp_unslash( $_SERVER[ $name ] ) : 'unset';
}

add_filter(
	'wp_insert_post_data',
	function ( $data ) {
		if ( 'ext_item' === $data['post_type'] ) {
			$data['post_excerpt'] = 'Filtered';
		}
		return $data;
	}
);

add_action(
	'save_post_ext_item',
	function ( $post_id, $post, $update ) {
		add_post_meta( $post_id, '_ext_saved', $post->post_status . ( $update ? ' update' : ' new' ) );
	},
	10,
	3
);

register_deactivation_hook(
	__FILE__,
	function () {
		delete_option( 'ext_active' );
	}
);

// The count of the page hooks' calls in this request, when they are on: the
// extension traps instead while `ext_hooks` is `trap`, changing nothing.
$hyscribe_test_calls = function () {
	static $calls = 0;
	$on = get_option( 'ext_hooks' );
	return is_string( $on ) && 'trap' !== $on ? ++$calls : 0;
};

// What the request's superglobals hold, as the extension reads them:
// $_POST, $_FILES with the tmp_name of each file that arrived as "TMP:"
// and its bytes, and the client's address, user agent and referer.
function hyscribe_test_tmp( $tmp ) {
	if ( is_array( $tmp ) ) {
		return array_map( 'hyscribe_test_tmp', $tmp );
	}
	return '' === $tmp ? '' : 'TMP:' . file_get_contents( $tmp );
}

function hyscribe_test_form() {
	$files = $_FILES;
	foreach ( $files as &$file ) {
		$file['tmp_name'] = hyscribe_test_tmp( $file['tmp_name'] );
	}
	unset( $file );
	$server = array();
	foreach ( array( 'REMOTE_ADDR', 'HTTP_USER_AGENT', 'HTTP_REFERER' ) as $name ) {
		$server[ $name ] = isset( $_SERVER[ $name ] ) ? wp_unslash( $_SERVER[ $name ] ) : null;
	}
	return json_encode(
		array(
			'post'   => wp_unslash( $_POST ),
			'files'  => $files,
			'server' => $server,
		)
	);
}

// The request's lifecycle hooks, for a request with `ext_life` set: the
// option `ext_life` gains a line for each of wp_loaded, rest_api_init, wp and
// shutdown it hears, with how many times each hook of the request had fired by then; the
// value `loaded` or `wp` ends the request there with a redirect, as a form
// handler's does.
//
// The value `send-<hook>[-<part>...]` sends from the hook (`loaded`, `wp`,
// `shutdown`, or `shutdown0` for shutdown at priority 0) the parts `cookie`,
// `nocache` (nocache_headers()) and `header`, all three when none is named,
// then `public` (a Cache-Control that opens the answer to every cache) and
// `core` (cookies of WordPress's own names) where asked; `redirect` ends the
// request there. Nothing is logged then.
function hyscribe_test_send( $where, $flags ) {
	$all   = ! array_intersect( array( 'cookie', 'nocache', 'header' ), $flags );
	$sends = function ( $part ) use ( $all, $flags ) {
		return $all || in_array( $part, $flags, true );
	};
	if ( $sends( 'cookie' ) ) {
		hyscribe_test_cookie( 'ext_pref', $where, 0, true );
	}
	if ( $sends( 'nocache' ) ) {
		nocache_headers();
	}
	if ( $sends( 'header' ) ) {
		header( 'X-Ext-Sent: ' . $where );
	}
	if ( in_array( 'public', $flags, true ) ) {
		header( 'Cache-Control: public, max-age=600' );
	}
	if ( in_array( 'core', $flags, true ) ) {
		foreach ( array( 'wordpress_x', 'wp-settings-1', 'comment_author_x' ) as $name ) {
			hyscribe_test_cookie( $name, '1', 0, true );
		}
	}
	if ( in_array( 'redirect', $flags, true ) ) {
		wp_safe_redirect( '/ext-life-moved', 302, 'HyScribe Test' );
		exit;
	}
}

foreach ( array(
	array( 'wp_loaded', 10, 'loaded' ),
	array( 'rest_api_init', 10, 'rest' ),
	array( 'wp', 10, 'wp' ),
	array( 'shutdown', 10, 'shutdown' ),
	array( 'shutdown', 0, 'shutdown0' ),
) as $hyscribe_test_hook ) {
	add_action(
		$hyscribe_test_hook[0],
		function () use ( $hyscribe_test_hook ) {
			$mode = isset( $_GET['ext_life'] ) && is_string( $_GET['ext_life'] ) ? wp_unslash( $_GET['ext_life'] ) : '';
			if ( '' === $mode ) {
				return;
			}
			if ( str_starts_with( $mode, 'send-' ) ) {
				$flags = explode( '-', substr( $mode, 5 ) );
				if ( array_shift( $flags ) === $hyscribe_test_hook[2] ) {
					hyscribe_test_send( $hyscribe_test_hook[2], $flags );
				}
				return;
			}
			if ( 0 === $hyscribe_test_hook[1] ) {
				return;
			}
			$hyscribe_test_hook = $hyscribe_test_hook[0];
			$seen = array();
			foreach ( array( 'init', 'wp_loaded', 'rest_api_init', 'parse_request', 'send_headers', 'wp', 'template_redirect', 'shutdown' ) as $name ) {
				$seen[] = did_action( $name );
			}
			update_option( 'ext_life', get_option( 'ext_life', '' ) . $hyscribe_test_hook . ' ' . implode( ',', $seen ) . "\n", false );
			if ( ( 'loaded' === $mode && 'wp_loaded' === $hyscribe_test_hook ) || ( 'wp' === $mode && 'wp' === $hyscribe_test_hook ) ) {
				wp_safe_redirect( '/ext-life-moved', 302, 'HyScribe Test' );
				exit;
			}
		},
		$hyscribe_test_hook[1]
	);
}

// Where a plugin handles a form posted to the front end: the length of
// $_POST's JSON and one is what it read.
$hyscribe_test_parsed = 0;
add_action(
	'parse_request',
	function () use ( &$hyscribe_test_parsed ) {
		$hyscribe_test_parsed = strlen( json_encode( wp_unslash( $_POST ) ) ) + 1;
	},
	20,
	0
);

// What the page context and the escaping functions answer on this page, as
// the extension adds them: `ext-<tag>` for each conditional tag that is
// true, then `ext-<name>-<hex of the answer>` for each value.
$hyscribe_test_context = function () {
	$tags    = array(
		'is_front_page'    => is_front_page(),
		'is_home'          => is_home(),
		'is_singular'      => is_singular(),
		'is_singular_page' => is_singular( array( 'page' ) ),
		'is_single'        => is_single(),
		'is_page'          => is_page(),
		'is_archive'       => is_archive(),
		'is_category'      => is_category(),
		'is_tag'           => is_tag(),
		'is_author'        => is_author(),
		'is_search'        => is_search(),
		'is_404'           => is_404(),
		'is_paged'         => is_paged(),
		'is_rtl'           => is_rtl(),
		'in_the_loop'      => in_the_loop(),
		'is_feed'          => is_feed(),
		'is_attachment'    => is_attachment(),
		'is_date'          => is_date(),
		'is_day'           => is_day(),
		'is_month'         => is_month(),
		'is_year'          => is_year(),
		'is_time'          => is_time(),
		'is_embed'         => is_embed(),
		'is_preview'       => is_preview(),
		'is_privacy'       => is_privacy_policy(),
		'is_tax'           => is_tax(),
		'is_page_template' => is_page_template(),
		'is_admin'         => is_admin(),
		'doing_ajax'       => wp_doing_ajax(),
		'logged_in'        => is_user_logged_in(),
		'is_ssl'           => is_ssl(),
		'supports_html5'           => current_theme_supports( 'html5' ),
		'supports_html5_script'    => current_theme_supports( 'html5', 'script' ),
		'supports_html5_nope'      => current_theme_supports( 'html5', 'nope' ),
		'supports_title_tag'       => current_theme_supports( 'title-tag' ),
		'supports_thumbnails_post' => current_theme_supports( 'post-thumbnails', 'post' ),
		'supports_formats_aside'   => current_theme_supports( 'post-formats', 'aside' ),
		'supports_formats_nope'    => current_theme_supports( 'post-formats', 'nope' ),
		'supports_templates_x'     => current_theme_supports( 'block-templates', 'x' ),
		'supports_header_uploads'  => current_theme_supports( 'custom-header-uploads' ),
	);
	$classes = array();
	foreach ( $tags as $name => $is ) {
		if ( $is ) {
			$classes[] = "ext-$name";
		}
	}
	$object = get_queried_object();
	if ( $object instanceof WP_Post ) {
		$queried = wp_json_encode( array( 'ID' => $object->ID, 'post_type' => $object->post_type ) );
	} elseif ( $object instanceof WP_Term ) {
		$queried = wp_json_encode( array( 'term_id' => $object->term_id, 'taxonomy' => $object->taxonomy ) );
	} elseif ( $object instanceof WP_User ) {
		$queried = wp_json_encode( array( 'ID' => $object->ID ) );
	} else {
		$queried = 'null';
	}
	$id     = get_the_ID();
	$html   = '<a href="x">\'&amp;&#39;&</a>';
	$values = array(
		'queried'        => $queried,
		'queried_id'     => (string) get_queried_object_id(),
		'the_id'         => false === $id ? 'false' : (string) $id,
		'uri'            => $_SERVER['REQUEST_URI'],
		'home'           => home_url( '/path?x=1' ),
		'rest'           => get_rest_url( null, 'wp/v2/posts' ),
		'locale'         => get_locale(),
		'esc_html'       => esc_html( $html ),
		'esc_attr'       => esc_attr( $html ),
		'esc_url'        => esc_url( "example.com/a b?x=1&y='2'" ),
		'esc_url_script' => esc_url( 'javascript:alert(1)' ),
		'esc_url_ftp'    => esc_url( 'ftp://example.com/x', array( 'http', 'https' ) ),
		'esc_url_own'    => esc_url( 'ftp://example.com/x', array( 'ftp' ) ),
		'esc_url_raw'    => esc_url_raw( "example.com/a b?x=1&y='2'" ),
		'esc_url_raw_own' => esc_url_raw( 'ftp://example.com/x?a=1&b=2', array( 'ftp' ) ),
		'strip'          => wp_strip_all_tags( "<p>a</p>\n<script>x</script><b>b</b>  c", true ),
		'strip_kept'     => wp_strip_all_tags( "<p>a</p>\n<b>b</b>", false ),
		'shortcodes'     => strip_shortcodes( 'a[gallery ids="1"]b[[caption]x[/caption]]c[unknown]d' ),
		'excerpt'        => get_the_excerpt( 1 ),
		'hash'           => wp_hash( 'admin1' ),
		'avatar'         => get_avatar_url( 1, array( 'size' => 96 ) ),
		'avatar_email'   => get_avatar_url( 'Someone@Example.com' ),
		'hash_scheme'    => wp_hash( 'admin1', 'ext_scheme' ),
		'server_name'    => hyscribe_test_server( 'SERVER_NAME' ),
		'http_host'      => hyscribe_test_server( 'HTTP_HOST' ),
		'https'          => hyscribe_test_server( 'HTTPS' ),
		'locales'        => hyscribe_test_locales(),
	);
	foreach ( $values as $name => $value ) {
		$classes[] = "ext-$name-" . bin2hex( $value );
	}
	return $classes;
};

// What a callback that renders content reads of its page, a part each, while
// `ext_hooks` is `rest-content` (reference/rest-content).
function hyscribe_test_rest_content() {
	$parts = array();
	foreach ( array( 'is_home', 'is_front_page', 'is_singular', 'is_single', 'is_page', 'is_archive', 'is_search', 'is_404', 'is_paged', 'is_feed', 'is_robots', 'in_the_loop' ) as $tag ) {
		if ( $tag() ) {
			$parts[] = $tag;
		}
	}
	$parts[] = 'id=' . ( get_the_ID() ? get_the_ID() : 'none' );
	$parts[] = 'queried=' . get_queried_object_id() . ( null === get_queried_object() ? '' : ' object' );
	$parts[] = 'posts=' . ( have_posts() ? 'yes' : 'no' );
	rewind_posts();
	wp_reset_postdata();
	$parts[] = 'after=' . ( get_the_ID() ? get_the_ID() : 'none' );
	$parts[] = 'locale=' . determine_locale();
	$parts[] = 'uri=' . $_SERVER['REQUEST_URI'];
	wp_enqueue_script_module( 'ext/live' );
	wp_interactivity_config( 'hyscribe-test/cart', array( 'open' => true ) );
	$parts[] = 'state=' . wp_json_encode( wp_interactivity_state( 'hyscribe-test/cart', array( 'count' => 2 ) ), JSON_UNESCAPED_SLASHES );
	return '<!-- ext ' . bin2hex( implode( ' ', $parts ) ) . ' -->';
}

// Its own `the_content` callbacks by priority, which its rendering of a
// post's content leaves out, as the host leaves out the caller's own.
$GLOBALS['hyscribe_test_own_content'] = array(
	10 => function ( $content ) {
		if ( 'rest-content' === get_option( 'ext_hooks' ) ) {
			return $content . hyscribe_test_rest_content();
		}
		$feed = 'context' === get_option( 'ext_hooks' ) && is_feed();
		return $content . '<!-- ext -->' . ( $feed ? '<!-- ext-feed -->' : '' );
	},
	9  => function ( $content ) {
		$on = get_option( 'ext_hooks' );
		if ( ! is_string( $on ) || in_array( $on, array( 'trap', 'context', 'rest-content' ), true ) ) {
			return $content;
		}
		remove_filter( 'the_content', 'wptexturize' );
		remove_filter( 'the_content', 'wpautop' );
		return $content . "<!--ext9-->\"ext9\" -- raw\n\nline<!--/ext9-->";
	},
);
foreach ( $GLOBALS['hyscribe_test_own_content'] as $priority => $callback ) {
	add_filter( 'the_content', $callback, $priority );
}

// What the attachment `$id` reads as: its URL, read back too, its sizes
// (a list as text, `false` for none), metadata and images.
function hyscribe_test_attachment( $id ) {
	$src = function ( $size ) use ( $id ) {
		$found = wp_get_attachment_image_src( $id, $size );
		if ( ! $found ) {
			return false;
		}
		return implode( ' ', array( $found[0], $found[1], $found[2], $found[3] ? 'true' : 'false' ) );
	};
	$url = wp_get_attachment_url( $id );
	return array(
		'url'          => $url,
		'link'         => get_permalink( $id ),
		'back'         => attachment_url_to_postid( (string) $url ),
		'thumbnail'    => $src( 'thumbnail' ),
		'medium'       => $src( 'medium' ),
		'medium_large' => $src( 'medium_large' ),
		'large'        => $src( 'large' ),
		'full'         => $src( 'full' ),
		'unknown'      => $src( 'unknown' ),
		'box'          => $src( array( 100, 100 ) ),
		'wide'         => $src( array( 600, 0 ) ),
		'metadata'     => wp_get_attachment_metadata( $id ),
		'image'        => wp_get_attachment_image( $id ),
		'image_large'  => wp_get_attachment_image(
			$id,
			'large',
			false,
			array(
				'class'   => 'x y',
				'loading' => '',
			)
		),
		'image_box'    => wp_get_attachment_image( $id, array( 300, 300 ) ),
	);
}

// `apply_filters( 'the_content', $post->post_content )` of post `$id`, the
// global post for the call and put back after, without its own callbacks.
function hyscribe_test_the_content( $id ) {
	$found = get_post( $id );
	if ( ! $found ) {
		return null;
	}
	$own = $GLOBALS['hyscribe_test_own_content'];
	foreach ( $own as $priority => $callback ) {
		remove_filter( 'the_content', $callback, $priority );
	}
	$before          = isset( $GLOBALS['post'] ) ? $GLOBALS['post'] : null;
	$GLOBALS['post'] = $found;
	setup_postdata( $found );
	$content         = apply_filters( 'the_content', $found->post_content );
	$GLOBALS['post'] = $before;
	if ( $before ) {
		setup_postdata( $before );
	}
	foreach ( $own as $priority => $callback ) {
		add_filter( 'the_content', $callback, $priority );
	}
	return $content;
}

// While `ext_hooks` is `usermeta`: how many `_ext_bio` values users 1, 701
// and 704 have.
function hyscribe_test_bios() {
	$count = function ( $id ) {
		return count( get_user_meta( $id, '_ext_bio' ) );
	};
	return sprintf( '1-%d-701-%d-704-%d', $count( 1 ), $count( 701 ), $count( 704 ) );
}

// While `ext_hooks` is `keep`, `keep-folder`, `keep-media`, `keep-parent` or
// `keep-forged` (or `keep-sideload` and `keep-sideload-filtered`, which
// sideload each file's bytes into `ext_uploads` with `wp_handle_sideload()`,
// the second with a prefilter that refuses names starting `bad` and renames
// those starting `old`): the files of the request kept in the uploads folder, as the
// extension keeps them through the SDK's `uploads::handle_upload()` and
// `media_handle_upload()`: `wp_handle_upload()`'s array (its `file` within
// the uploads folder) as JSON, in the folder `ext_uploads` in `keep-folder`,
// or `media_handle_upload()`'s attachment, its URL and its metadata, PHP's
// error where it gives one; `keep-twice` and `keep-media-twice` keep each
// file twice, and a field of several files gives each of them; the uploads URL as %base% and the year and month
// folder as %ym%/.
function hyscribe_test_keep( $mode ) {
	$dir    = wp_upload_dir();
	$files  = array();
	$twice  = '-twice' === substr( $mode, -6 );
	$add    = function ( $name, $file ) use ( &$add, &$files, $twice ) {
		if ( is_array( $file['tmp_name'] ) ) {
			foreach ( array_keys( $file['tmp_name'] ) as $key ) {
				$add( $name . '-' . $key, array_combine( array_keys( $file ), array_column( $file, $key ) ) );
			}
		} elseif ( '' !== $file['tmp_name'] ) {
			$files[ $name ] = $file;
			if ( $twice ) {
				$files[ $name . '-again' ] = $file;
			}
		}
	};
	foreach ( $_FILES as $name => $file ) {
		$add( $name, $file );
	}
	if ( 'keep-forged' === $mode ) {
		$forged = array( 'name' => 'x', 'type' => '', 'size' => 1, 'error' => 0 );
		$files  = array(
			'forged-1' => array_merge( $forged, array( 'tmp_name' => '/etc/passwd' ) ),
			'forged-2' => array_merge( $forged, array( 'tmp_name' => 'hyscribe-upload-9' ) ),
		);
	}
	$sideload = in_array( $mode, array( 'keep-sideload', 'keep-sideload-filtered' ), true );
	if ( 'keep-folder' === $mode || $sideload ) {
		$move = function ( $dirs ) {
			$dirs['subdir'] = '/ext_uploads';
			$dirs['path']   = $dirs['basedir'] . '/ext_uploads';
			$dirs['url']    = $dirs['baseurl'] . '/ext_uploads';
			return $dirs;
		};
		add_filter( 'upload_dir', $move );
	}
	// `keep-sideload-filtered`: a name starting `bad` is refused and one
	// starting `old` renamed, as the extension's prefilter does.
	$prefilter = function ( $file ) {
		if ( 0 === strpos( $file['name'], 'bad' ) ) {
			$file['error'] = 'Refused by the prefilter.';
		} elseif ( 0 === strpos( $file['name'], 'old' ) ) {
			$file['name'] = 'new-' . $file['name'];
		}
		return $file;
	};
	if ( 'keep-sideload-filtered' === $mode ) {
		add_filter( 'wp_handle_sideload_prefilter', $prefilter );
	}
	require_once ABSPATH . 'wp-admin/includes/file.php';
	require_once ABSPATH . 'wp-admin/includes/image.php';
	require_once ABSPATH . 'wp-admin/includes/media.php';
	// `get_post( 0 )` is the global post, whose date `media_handle_upload()`
	// then files an upload under; the extension's attachment is dated now.
	$page = isset( $GLOBALS['post'] ) ? $GLOBALS['post'] : null;
	unset( $GLOBALS['post'] );
	$shown = array();
	foreach ( $files as $name => $file ) {
		if ( in_array( $mode, array( 'keep-media', 'keep-parent', 'keep-media-twice', 'keep-media-stopped' ), true ) ) {
			$_FILES[ $name ] = $file;
			$id              = 0;
			$stop            = function ( $sizes, $meta, $attachment ) use ( &$id ) {
				$id = $attachment;
				throw new Exception( 'stopped' );
			};
			if ( 'keep-media-stopped' === $mode ) {
				add_filter( 'intermediate_image_sizes_advanced', $stop, 10, 3 );
			}
			try {
				$id = media_handle_upload( $name, 'keep-parent' === $mode ? 1 : 0 );
			} catch ( Exception $stopped ) {
				remove_filter( 'intermediate_image_sizes_advanced', $stop );
			}
			if ( is_wp_error( $id ) ) {
				$shown[] = 'error ' . $id->get_error_message();
				continue;
			}
			$meta    = wp_get_attachment_metadata( $id );
			$shown[] = 'media ' . (string) wp_get_attachment_url( $id ) . ' ' . ( false === $meta ? '' : wp_json_encode( $meta, JSON_UNESCAPED_SLASHES ) );
			continue;
		}
		if ( $sideload ) {
			// The bytes as the extension holds them, in a file of their own.
			$tmp = wp_tempnam( $file['name'] );
			copy( $file['tmp_name'], $tmp );
			$file['tmp_name'] = $tmp;
			$result           = wp_handle_sideload( $file, array( 'test_form' => false ) );
		} else {
			$result = wp_handle_upload( $file, array( 'test_form' => false ) );
		}
		if ( isset( $result['error'] ) ) {
			$shown[] = 'error ' . $result['error'];
			continue;
		}
		$result['file'] = substr( $result['file'], strlen( $dir['basedir'] ) + 1 );
		$shown[]        = wp_json_encode( $result, JSON_UNESCAPED_SLASHES );
	}
	if ( null !== $page ) {
		$GLOBALS['post'] = $page;
	}
	if ( 'keep-folder' === $mode || $sideload ) {
		remove_filter( 'upload_dir', $move );
	}
	remove_filter( 'wp_handle_sideload_prefilter', $prefilter );
	$text = str_replace( $dir['baseurl'], '%base%', implode( ' ; ', $shown ) );
	return preg_replace( '#(?<=[/"])[0-9]{4}/[0-9]{2}/#', '%ym%/', $text );
}

add_filter(
	'body_class',
	function ( $classes ) use ( $hyscribe_test_calls, $hyscribe_test_context, &$hyscribe_test_parsed ) {
		if ( 'context' === get_option( 'ext_hooks' ) ) {
			return array_merge( $classes, $hyscribe_test_context() );
		}
		if ( in_array( get_option( 'ext_hooks' ), array( 'keep', 'keep-folder', 'keep-media', 'keep-parent', 'keep-forged', 'keep-sideload', 'keep-sideload-filtered', 'keep-twice', 'keep-media-twice', 'keep-media-stopped' ), true ) ) {
			$classes[] = 'ext-kept-' . hyscribe_test_keep( get_option( 'ext_hooks' ) );
			return $classes;
		}
		if ( in_array( get_option( 'ext_hooks' ), array( 'headers', 'nocache', 'public', 'vary', 'referrer', 'range' ), true ) ) {
			return $classes;
		}
		if ( 'usermeta' === get_option( 'ext_hooks' ) ) {
			$classes[] = 'ext-bios-' . hyscribe_test_bios();
			return $classes;
		}
		if ( 'sidebar' === get_option( 'ext_hooks' ) ) {
			ob_start();
			dynamic_sidebar( 'sidebar-1' );
			$classes[] = 'ext-sidebar-' . bin2hex( ob_get_clean() );
			return $classes;
		}
		$calls = $hyscribe_test_calls();
		if ( ! $calls ) {
			return $classes;
		}
		$classes = array_merge( $classes, array( 'ext-body', "ext-n$calls" ) );
		if ( $hyscribe_test_parsed ) {
			$classes[] = "ext-parsed-$hyscribe_test_parsed";
		}
		if ( $_POST || $_FILES ) {
			$classes[] = 'ext-form-' . hyscribe_test_form();
		}
		return $classes;
	}
);

// While `ext_hooks` is `scripts`: its scripts, as the extension registers
// them, Elementor's way of a config printed before its script among them.
add_action(
	'wp_enqueue_scripts',
	function () {
		if ( 'modules' === get_option( 'ext_hooks' ) ) {
			hyscribe_test_modules();
			return;
		}
		// While it is `apifetch`: core's packages that carry the viewer's
		// nonce and user, enqueued as WooCommerce's blocks enqueue them.
		if ( 'apifetch' === get_option( 'ext_hooks' ) ) {
			foreach ( array( 'wp-api-fetch', 'wp-api-request', 'wp-data' ) as $handle ) {
				wp_enqueue_script( $handle );
			}
			return;
		}
		if ( in_array( get_option( 'ext_hooks' ), array( 'interactivity', 'interactivity-visitor' ), true ) ) {
			hyscribe_test_interactivity();
			return;
		}
		if ( ! in_array( get_option( 'ext_hooks' ), array( 'scripts', 'scripts-tagged' ), true ) ) {
			return;
		}
		$js = plugins_url( 'js/', __FILE__ );
		wp_register_script( 'ext-lib', $js . 'lib.js', array( 'jquery' ), '1.0' );
		wp_add_inline_script( 'ext-lib', 'var extConfig = {"a":1};', 'before' );
		wp_register_script( 'ext-app', $js . 'app.js', array( 'ext-lib' ), '2.0', array( 'in_footer' => true, 'strategy' => 'defer' ) );
		wp_add_inline_script( 'ext-app', 'extApp();' );
		wp_set_script_translations( 'ext-app', 'hyscribe-test' );
		wp_register_script( 'ext-async', $js . 'async.js', array(), false, array( 'strategy' => 'async', 'fetchpriority' => 'high' ) );
		wp_register_script( 'ext-all', false, array( 'ext-async' ), false, true );
		foreach ( array( 'ext-app', 'ext-all', 'comment-reply' ) as $handle ) {
			wp_enqueue_script( $handle );
		}
		// Contact Form 7's way: a stylesheet with an RTL one that needs it,
		// registered, and the first enqueued.
		$css = plugins_url( 'css/', __FILE__ );
		wp_register_style( 'ext-style', $css . 'style.css', array(), '3.0' );
		wp_register_style( 'ext-style-rtl', $css . 'style-rtl.css', array( 'ext-style' ), '3.0' );
		wp_register_style( 'ext-print', $css . 'print.css', array(), false, 'print' );
		wp_enqueue_style( 'ext-style' );
		wp_enqueue_style( 'ext-print' );
		// A style with no source is only its inline code.
		wp_register_style( 'ext-inline', false );
		wp_add_inline_style( 'ext-inline', '.ext-inline{color:red}' );
		wp_enqueue_style( 'ext-inline' );
		// SDK 0.8's helpers: data for a script, a script and a style taken
		// back out, and what wp_script_is() and wp_style_is() answer.
		$data = array(
			'url'  => home_url( '/' ),
			'n'    => 3,
			'on'   => true,
			'html' => '&amp; <b>',
			'list' => array( 1, 2 ),
		);
		wp_localize_script( 'ext-app', 'extData', $data );
		wp_register_script( 'ext-gone', $js . 'gone.js', array(), '1.0' );
		wp_enqueue_script( 'ext-gone' );
		wp_dequeue_script( 'ext-gone' );
		wp_deregister_script( 'ext-gone' );
		wp_dequeue_style( 'ext-print' );
		$is = array(
			wp_script_is( 'ext-app' ),
			wp_script_is( 'ext-lib' ),
			wp_script_is( 'jquery-core' ),
			wp_script_is( 'ext-gone', 'registered' ),
			wp_script_is( 'ext-app', 'registered' ),
			wp_script_is( 'ext-app', 'done' ),
			wp_style_is( 'ext-style' ),
			wp_style_is( 'ext-print' ),
			wp_style_is( 'ext-style-rtl', 'registered' ),
		);
		wp_add_inline_script( 'ext-app', 'var extIs = "' . implode( '', array_map( 'intval', $is ) ) . '";' );
	}
);

// While `ext_hooks` is `blockassets`: a block type whose files `block.json`
// names, a stylesheet and a script of `enqueue_block_assets` (the stylesheet
// small enough to inline, as `wp_maybe_inline_styles()` does), one of
// `wp_enqueue_scripts`, and `pre_render_block` answering for a block.
if ( 'blockassets' === get_option( 'ext_hooks' ) ) {
	$hyscribe_test_register_assets = function () {
		register_block_type( __DIR__ . '/blocks/assets' );
		register_block_type( __DIR__ . '/blocks/data' );
	};
	if ( did_action( 'init' ) ) {
		$hyscribe_test_register_assets();
	} else {
		add_action( 'init', $hyscribe_test_register_assets );
	}
	add_filter(
		'pre_render_block',
		function ( $pre, $parsed_block, $parent_block ) {
			$replaced = 'hyscribe-test/assets' === $parsed_block['blockName'] && 'replaced' === ( $parsed_block['attrs']['label'] ?? '' );
			if ( ! $replaced ) {
				return $pre;
			}
			return '<p class="ext-pre">replaced in ' . ( $parent_block ? $parent_block->name : 'none' ) . '</p>';
		},
		10,
		3
	);
	add_action(
		'enqueue_block_assets',
		function () {
			$css = plugins_url( 'css/', __FILE__ );
			wp_register_style( 'ext-ba-common', $css . 'ba-common.css', array(), '1.0' );
			wp_enqueue_style( 'ext-ba-common' );
			wp_register_style( 'ext-ba-small', $css . 'ba-small.css', array(), '1.0' );
			wp_style_add_data( 'ext-ba-small', 'path', __DIR__ . '/css/ba-small.css' );
			wp_enqueue_style( 'ext-ba-small' );
			wp_register_script( 'ext-ba', plugins_url( 'js/ba.js', __FILE__ ), array(), '1.0', array( 'in_footer' => true ) );
			wp_enqueue_script( 'ext-ba' );
		}
	);
	add_action(
		'wp_enqueue_scripts',
		function () {
			wp_register_style( 'ext-ba-late', plugins_url( 'css/ba-late.css', __FILE__ ), array(), '1.0' );
			wp_enqueue_style( 'ext-ba-late' );
		}
	);
}

// While `ext_hooks` is `renderstyles`: stylesheets enqueued as the page's
// template renders, one of them again on `wp_enqueue_scripts`, and one for a
// block that renders nothing.
if ( 'renderstyles' === get_option( 'ext_hooks' ) ) {
	function hyscribe_test_render_style( $handle, $deps = array() ) {
		wp_enqueue_style( $handle, plugins_url( "css/$handle.css", __FILE__ ), $deps, '1.0' );
	}
	add_filter(
		'render_block_data',
		function ( $block ) {
			if ( 'core/post-title' === $block['blockName'] ) {
				hyscribe_test_render_style( 'ext-rs-data' );
			}
			return $block;
		}
	);
	add_filter(
		'render_block',
		function ( $content, $block ) {
			wp_register_style( 'ext-rs-base', plugins_url( 'css/ext-rs-base.css', __FILE__ ), array(), '1.0' );
			switch ( $block['blockName'] ) {
				case 'core/post-title':
					hyscribe_test_render_style( 'ext-rs-title', array( 'ext-rs-base' ) );
					break;
				case 'core/post-content':
					hyscribe_test_render_style( 'ext-rs-after', array( 'ext-rs-base' ) );
					break;
				case 'core/post-featured-image':
					hyscribe_test_render_style( 'ext-rs-empty' );
					break;
			}
			return $content;
		},
		10,
		2
	);
	add_filter(
		'the_content',
		function ( $content ) {
			hyscribe_test_render_style( 'ext-rs-content' );
			return $content;
		}
	);
	add_action(
		'wp_enqueue_scripts',
		function () {
			hyscribe_test_render_style( 'ext-rs-head', array( 'ext-rs-content' ) );
			hyscribe_test_render_style( 'ext-rs-title', array( 'ext-rs-base' ) );
		}
	);
}

// `[ext]`: its attributes, content and tag as JSON; with `ctx`, the
// global post and loop where it renders, and the request's URI.
add_shortcode(
	'ext',
	function ( $atts, $content, $tag ) {
		if ( isset( $atts['ctx'] ) ) {
			$id = get_the_ID();
			return '<i class="ext-ctx">in_the_loop=' . var_export( in_the_loop(), true ) . ';get_the_ID=' . var_export( $id, true )
				. ';is_singular=' . var_export( is_singular(), true ) . ';REQUEST_URI=' . esc_html( wp_unslash( $_SERVER['REQUEST_URI'] ) ) . '</i>';
		}
		// Its content expanded by `do_shortcode()`, the shortcodes inside it too.
		if ( isset( $atts['nest'] ) ) {
			return '<u>' . do_shortcode( $content ) . '</u>';
		}
		// An attachment's image, made where the shortcode runs.
		if ( isset( $atts['img'] ) ) {
			return wp_get_attachment_image( (int) $atts['img'], 'full' );
		}
		return '<b class="ext-code">' . wp_json_encode( $atts ) . '|' . wp_json_encode( $content ) . '|' . wp_json_encode( $tag ) . '</b>';
	}
);

// While `ext_hooks` is `head`, `title` or `remove`: meta tags on `wp_head`,
// the title's filters, and robots directives before and after core's.
$hyscribe_test_head = function () {
	$on = get_option( 'ext_hooks' );
	return in_array( $on, array( 'head', 'title', 'remove' ), true ) ? $on : '';
};

foreach ( array( 0, 1, 10 ) as $hyscribe_test_priority ) {
	add_action(
		'wp_head',
		function () use ( $hyscribe_test_head, $hyscribe_test_priority ) {
			$on = $hyscribe_test_head();
			if ( 'remove' === $on && 0 === $hyscribe_test_priority ) {
				remove_action( 'wp_head', 'rel_canonical' );
				remove_action( 'wp_head', '_wp_render_title_tag', 1 );
				remove_action( 'wp_head', '_block_template_render_title_tag', 1 );
				// As Rank Math takes it off, which WordPress no longer adds.
				$adjacent = remove_action( 'wp_head', 'adjacent_posts_rel_link_wp_head' );
				echo '<meta name="ext-adjacent" content="' . var_export( $adjacent, true ) . "\" />\n";
			}
			if ( $on ) {
				echo "<meta name=\"ext-head\" content=\"$hyscribe_test_priority\" />\n";
			}
			// While `ext_hooks` is `vars`: the query vars a head reads.
			if ( 10 === $hyscribe_test_priority && 'vars' === get_option( 'ext_hooks' ) ) {
				$vars = array();
				foreach ( array( 's', 'cat', 'ext_n' ) as $name ) {
					$vars[] = $name . '=' . get_query_var( $name );
				}
				echo '<meta name="ext-vars" content="' . esc_attr( implode( ';', $vars ) ) . "\" />\n";
			}
		},
		$hyscribe_test_priority
	);
}

add_filter(
	'pre_get_document_title',
	function ( $title ) use ( $hyscribe_test_head ) {
		return 'title' === $hyscribe_test_head() ? 'Ext & <i>Raw</i>' : $title;
	}
);

add_filter(
	'document_title_separator',
	function ( $sep ) use ( $hyscribe_test_head ) {
		return $hyscribe_test_head() ? '|' : $sep;
	}
);

add_filter(
	'document_title_parts',
	function ( $parts ) use ( $hyscribe_test_head ) {
		if ( $hyscribe_test_head() ) {
			$parts['ext']  = 'A & B';
			$parts['none'] = '0';
		}
		return $parts;
	}
);

add_filter(
	'document_title',
	function ( $title ) use ( $hyscribe_test_head ) {
		return $hyscribe_test_head() ? $title . ' "Wordpress"' : $title;
	},
	9
);

add_filter(
	'wp_robots',
	function ( $robots ) use ( $hyscribe_test_head ) {
		if ( $hyscribe_test_head() ) {
			$robots['max-image-preview'] = 'none';
			$robots['ext-first']         = true;
		}
		return $robots;
	},
	5
);

add_filter(
	'wp_robots',
	function ( $robots ) use ( $hyscribe_test_head ) {
		if ( $hyscribe_test_head() ) {
			$robots['ext-last'] = 'yes';
			$robots['ext-off']  = false;
		}
		return $robots;
	},
	20
);

// While `ext_hooks` is `template`: the hooks of the templates' tags and of
// what a page prints around its content, each marking what it was handed.
$hyscribe_test_template = function () {
	return 'template' === get_option( 'ext_hooks' );
};

add_filter(
	'excerpt_length',
	function ( $length ) use ( $hyscribe_test_template ) {
		return $hyscribe_test_template() ? 7 : $length;
	}
);
add_filter(
	'excerpt_more',
	function ( $more ) use ( $hyscribe_test_template ) {
		return $hyscribe_test_template() ? ' ext-more' : $more;
	}
);
// While `ext_hooks` is `restglobal`: an excerpt of three words ending with
// the ID, title and link of the post it is made for.
add_filter(
	'excerpt_length',
	function ( $length ) {
		return 'restglobal' === get_option( 'ext_hooks' ) ? 3 : $length;
	}
);
add_filter(
	'excerpt_more',
	function ( $more ) {
		if ( 'restglobal' !== get_option( 'ext_hooks' ) ) {
			return $more;
		}
		$id = get_the_ID();
		return ' [more:' . $id . '|' . get_post_field( 'post_title', $id ) . '|' . get_permalink() . ']';
	}
);
add_filter(
	'the_content_more_link',
	function ( $link, $text ) use ( $hyscribe_test_template ) {
		return $hyscribe_test_template() ? $link . '<!--ext-more-link:' . wp_json_encode( $text ) . '-->' : $link;
	},
	10,
	2
);
add_filter(
	'get_calendar',
	function ( $calendar, $args ) use ( $hyscribe_test_template ) {
		return $hyscribe_test_template() ? $calendar . '<!--ext-calendar:' . wp_json_encode( $args ) . '-->' : $calendar;
	},
	10,
	2
);
add_filter(
	'get_the_archive_title',
	function ( $title, $original, $prefix ) use ( $hyscribe_test_template ) {
		return $hyscribe_test_template() ? $title . '<!--ext-title:' . wp_json_encode( $original ) . '|' . wp_json_encode( $prefix ) . '-->' : $title;
	},
	10,
	3
);
add_filter(
	'get_the_archive_title_prefix',
	function ( $prefix ) use ( $hyscribe_test_template ) {
		return $hyscribe_test_template() && '' !== $prefix ? $prefix . '!' : $prefix;
	}
);
// While `ext_hooks` is `areas`: two template part areas, one without a tag.
add_filter(
	'default_wp_template_part_areas',
	function ( $areas ) {
		if ( 'areas' === get_option( 'ext_hooks' ) ) {
			$areas[] = array(
				'area'        => 'ext-aside',
				'label'       => 'Ext aside',
				'description' => 'Beside the content.',
				'icon'        => 'sidebar',
				'area_tag'    => 'aside',
			);
			$areas[] = array(
				'area'        => 'ext-plain',
				'label'       => 'Ext plain',
				'description' => '',
				'icon'        => 'layout',
			);
		}
		return $areas;
	}
);
foreach (
	array(
		'wp_body_open' => 'body-open',
		'wp_footer'    => 'footer',
		'login_head'   => 'login-head',
		'login_footer' => 'login-footer',
	) as $hyscribe_test_hook => $hyscribe_test_name
) {
	add_action(
		$hyscribe_test_hook,
		function () use ( $hyscribe_test_template, $hyscribe_test_name ) {
			if ( $hyscribe_test_template() ) {
				echo '<!--ext-' . $hyscribe_test_name . "-->\n";
			}
		}
	);
}

// While `ext_hooks` is `values`: hooks whose values are arrays or objects,
// each marking the page with what it was handed as JSON.
$hyscribe_test_values = function () {
	return 'values' === get_option( 'ext_hooks' );
};

add_filter(
	'render_block',
	function ( $content, $block ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() && 'core/post-title' === $block['blockName'] ) {
			$content .= '<!--ext-block:' . wp_json_encode( $block ) . '-->';
		}
		return $content;
	},
	10,
	2
);

add_filter(
	'render_block_core/site-title',
	function ( $content ) use ( $hyscribe_test_values ) {
		return $hyscribe_test_values() ? $content . '<!--ext-site-title-->' : $content;
	}
);

add_filter(
	'the_password_form',
	function ( $output, $post, $invalid ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			$output .= '<!--ext-password:' . $post->ID . wp_json_encode( $post->post_title ) . wp_json_encode( $invalid ) . '-->';
		}
		return $output;
	},
	10,
	3
);

add_filter(
	'wp_get_attachment_image_attributes',
	function ( $attr, $attachment, $size ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			$attr['class']   .= ' ext';
			$attr['data-ext'] = wp_json_encode( $size ) . wp_json_encode( $attachment->post_mime_type );
			$attr['width']    = '640';
		}
		return $attr;
	},
	10,
	3
);

add_filter(
	'wp_nav_menu_args',
	function ( $args ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			$args['menu_class'] .= ' ext-menu';
		}
		return $args;
	}
);

add_filter(
	'nav_menu_css_class',
	function ( $classes, $menu_item, $args, $depth ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			return array( "ext-$depth", $menu_item->type, $args->menu_class );
		}
		return $classes;
	},
	10,
	4
);

add_filter(
	'nav_menu_item_id',
	function ( $id ) use ( $hyscribe_test_values ) {
		return $hyscribe_test_values() ? "ext-$id" : $id;
	}
);

add_filter(
	'nav_menu_item_title',
	function ( $title, $menu_item ) use ( $hyscribe_test_values ) {
		return $hyscribe_test_values() ? $title . wp_json_encode( $menu_item->type_label ) : $title;
	},
	10,
	2
);

add_filter(
	'nav_menu_link_attributes',
	function ( $atts, $menu_item ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			$atts['data-ext'] = wp_json_encode( $menu_item->object_id ) . wp_json_encode( $menu_item->url ) . wp_json_encode( $menu_item->current ) . wp_json_encode( $menu_item->ext_obj );
		}
		return $atts;
	},
	10,
	2
);

add_filter(
	'walker_nav_menu_start_el',
	function ( $output, $menu_item, $depth, $args ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			$output .= "<!--ext-start:$depth" . wp_json_encode( $menu_item->menu_order ) . wp_json_encode( $args->menu ) . '-->';
		}
		return $output;
	},
	10,
	4
);

add_filter(
	'nav_menu_submenu_css_class',
	function ( $classes, $args, $depth ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			$classes[] = "ext-sub-$depth";
		}
		return $classes;
	},
	10,
	3
);

// Each item's arguments, which it is printed with: a mark after its link of
// its depth and order, on a copy of the menu's.
add_filter(
	'nav_menu_item_args',
	function ( $args, $menu_item, $depth ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			$args              = clone $args;
			$args->link_after .= '<!--ext-args:' . $depth . wp_json_encode( $menu_item->menu_order ) . '-->';
		}
		return $args;
	},
	10,
	3
);

// Avatars (SDK 0.9): what an extension is told of `$id_or_email` is a user's
// ID or the address's hash, never the address, so the callbacks read it
// through this, which PHP needs to see what the host hands over.
$hyscribe_test_who = function ( $who ) {
	if ( is_object( $who ) && isset( $who->comment_ID ) ) {
		$who = get_comment( $who );
	}
	if ( $who instanceof WP_User ) {
		return (int) $who->ID;
	}
	if ( $who instanceof WP_Post ) {
		return (int) $who->post_author;
	}
	if ( $who instanceof WP_Comment ) {
		if ( ! empty( $who->user_id ) && get_user_by( 'id', (int) $who->user_id ) ) {
			return (int) $who->user_id;
		}
		$who = $who->comment_author_email;
	}
	if ( is_numeric( $who ) ) {
		return (int) $who;
	}
	if ( is_string( $who ) && '' !== $who && false === strpos( $who, '@sha256.gravatar.com' ) ) {
		return hash( 'sha256', strtolower( trim( $who ) ) ) . '@sha256.gravatar.com';
	}
	return $who;
};

// User 1's avatar is an image of the callback's own.
add_filter(
	'pre_get_avatar',
	function ( $avatar, $who, $args ) use ( $hyscribe_test_values, $hyscribe_test_who ) {
		$who = $hyscribe_test_who( $who );
		if ( $hyscribe_test_values() && 1 === $who ) {
			return '<img class="ext-pre" alt="" data-ext="' . $args['size'] . ':' . $who . '"/>';
		}
		return $avatar;
	},
	10,
	3
);

add_filter(
	'pre_get_avatar_data',
	function ( $args, $who ) use ( $hyscribe_test_values, $hyscribe_test_who ) {
		if ( $hyscribe_test_values() ) {
			$args['extra_attr'] = trim( $args['extra_attr'] . " data-pre='" . wp_json_encode( $hyscribe_test_who( $who ) ) . "'" );
		}
		return $args;
	},
	10,
	2
);

add_filter(
	'get_avatar_data',
	function ( $args, $who ) use ( $hyscribe_test_values, $hyscribe_test_who ) {
		if ( $hyscribe_test_values() ) {
			$args['class'] = trim( ( is_string( $args['class'] ) ? $args['class'] : '' ) . ' ext-data' );
			$args['alt']   = ( $args['alt'] ?? '' ) . ( $args['found_avatar'] ? ' found' : ' unknown' );
		}
		return $args;
	},
	10,
	2
);

add_filter(
	'get_avatar_url',
	function ( $url, $who, $args ) use ( $hyscribe_test_values, $hyscribe_test_who ) {
		return $hyscribe_test_values() ? $url . '&ext=' . rawurlencode( wp_json_encode( $hyscribe_test_who( $who ) ) ) . '&s2=' . $args['size'] : $url;
	},
	10,
	3
);

add_filter(
	'get_avatar',
	function ( $avatar, $who, $size ) use ( $hyscribe_test_values, $hyscribe_test_who ) {
		return $hyscribe_test_values() ? $avatar . '<!--ext-avatar:' . wp_json_encode( $hyscribe_test_who( $who ) ) . ':' . $size . '-->' : $avatar;
	},
	10,
	3
);

// Each item opens in a new window and carries a property of its own, which
// nav_menu_link_attributes reads.
add_filter(
	'wp_nav_menu_objects',
	function ( $items, $args ) use ( $hyscribe_test_values ) {
		if ( $hyscribe_test_values() ) {
			foreach ( $items as $item ) {
				if ( '' === $item->target ) {
					$item->target = '_blank';
				}
				$item->ext_obj = 'o' . $args->depth;
			}
		}
		return $items;
	},
	10,
	2
);

add_filter(
	'wp_nav_menu_items',
	function ( $items, $args ) use ( $hyscribe_test_values ) {
		return $hyscribe_test_values() ? $items . '<li>' . wp_json_encode( $args->depth ) . '</li>' : $items;
	},
	10,
	2
);

add_filter(
	'wp_nav_menu',
	function ( $nav_menu ) use ( $hyscribe_test_values ) {
		return $hyscribe_test_values() ? $nav_menu . '<!--ext-menu-->' : $nav_menu;
	}
);

// While `ext_hooks` is `traced`: the filters of core's output a page runs
// mark what they answer with the arguments after the value, a comment as its
// ID (an address is never handed over): an archive link a comment after it,
// a comment's date and time text after them, and an attachment's link a
// fragment.
$hyscribe_test_traced = function () {
	return 'traced' === get_option( 'ext_hooks' );
};
$hyscribe_test_shown  = function ( $args ) {
	$shown = array();
	foreach ( $args as $arg ) {
		if ( $arg instanceof WP_Comment ) {
			$arg = (int) $arg->comment_ID;
		}
		$shown[] = true === $arg ? 'true' : ( false === $arg ? 'false' : (string) $arg );
	}
	return implode( ',', $shown );
};

add_filter(
	'get_archives_link',
	function ( $link, ...$args ) use ( $hyscribe_test_traced, $hyscribe_test_shown ) {
		return $hyscribe_test_traced() ? $link . '<!--ext-arch:' . $hyscribe_test_shown( $args ) . '-->' : $link;
	},
	10,
	7
);

add_filter(
	'get_comment_date',
	function ( $date, ...$args ) use ( $hyscribe_test_traced, $hyscribe_test_shown ) {
		return $hyscribe_test_traced() ? $date . '[cd:' . $hyscribe_test_shown( $args ) . ']' : $date;
	},
	10,
	3
);

add_filter(
	'get_comment_time',
	function ( $time, ...$args ) use ( $hyscribe_test_traced, $hyscribe_test_shown ) {
		return $hyscribe_test_traced() ? $time . '[ct:' . $hyscribe_test_shown( $args ) . ']' : $time;
	},
	10,
	5
);

add_filter(
	'attachment_link',
	function ( $link, $id ) use ( $hyscribe_test_traced ) {
		return $hyscribe_test_traced() ? $link . '#ext:' . $id : $link;
	},
	10,
	2
);

// While `ext_hooks` is `traced-footer`: the footer's actions each mark the page
// where they run, `wp_footer` at 19 and 21 around core's footer scripts at 20
// and `wp_print_footer_scripts` at 5 and 11 around core's at 10, and the URL of
// the SVG emoji gains a fragment. While it is `scripts-tagged`, the scripts
// of the plugin (handles that start with `ext-`) are marked after their tags.
$hyscribe_test_footer = function () {
	return 'traced-footer' === get_option( 'ext_hooks' );
};
foreach ( array( 'wp_footer' => array( 19, 21 ), 'wp_print_footer_scripts' => array( 5, 11 ) ) as $hyscribe_test_hook => $hyscribe_test_priorities ) {
	foreach ( $hyscribe_test_priorities as $hyscribe_test_priority ) {
		add_action(
			$hyscribe_test_hook,
			function () use ( $hyscribe_test_footer, $hyscribe_test_hook, $hyscribe_test_priority ) {
				if ( $hyscribe_test_footer() ) {
					echo '<!--ext-' . $hyscribe_test_hook . ':' . $hyscribe_test_priority . '-->';
				}
			},
			$hyscribe_test_priority
		);
	}
}

add_filter(
	'emoji_svg_url',
	function ( $url ) use ( $hyscribe_test_footer ) {
		return $hyscribe_test_footer() ? $url . '#ext' : $url;
	}
);

add_filter(
	'script_loader_tag',
	function ( $tag, $handle, $src ) {
		if ( 'scripts-tagged' === get_option( 'ext_hooks' ) && str_starts_with( $handle, 'ext-' ) ) {
			return $tag . '<!--ext-tag:' . $handle . '|' . $src . '-->';
		}
		return $tag;
	},
	10,
	3
);

// While `ext_hooks` is `traced-more`: the filters of lists, widgets, embeds,
// resource hints, Additional CSS, theme JSON, attachments and authors that
// a page runs each note what they were handed, as `hook:JSON|JSON...`, in a
// comment `<!--ext-hk:...-->` printed at the end of the page (`wp_footer` at
// 98), sorted by hook name (a hook's own notes keep their order), and a few change
// what they answer so that the page shows it. A hook that hands over an
// object is told as its data, as the host hands it.
$hyscribe_test_more  = function () {
	return 'traced-more' === get_option( 'ext_hooks' );
};
$hyscribe_test_notes = array();
$hyscribe_test_note  = function ( $hook, $args ) use ( &$hyscribe_test_notes ) {
	$shown = array();
	foreach ( $args as $arg ) {
		$shown[] = wp_json_encode( $arg );
	}
	$hyscribe_test_notes[] = '<!--ext-hk:' . $hook . ':' . implode( '|', $shown ) . '-->';
};

foreach ( array(
	'wp_list_categories'           => 2,
	'widget_tag_cloud_args'        => 2,
	'embed_defaults'               => 2,
	'wp_resource_hints'            => 2,
	'wp_get_attachment_metadata'   => 2,
	'frontpage_template'           => 3,
	'get_the_author_display_name'  => 3,
	'get_the_author_description'   => 3,
	'get_the_author_user_description' => 3,
) as $hyscribe_test_hook => $hyscribe_test_accepted ) {
	add_filter(
		$hyscribe_test_hook,
		function ( $value, ...$args ) use ( $hyscribe_test_more, $hyscribe_test_note, $hyscribe_test_hook ) {
			if ( $hyscribe_test_more() ) {
				$hyscribe_test_note( $hyscribe_test_hook, array_merge( array( $value ), $args ) );
			}
			return $value;
		},
		10,
		$hyscribe_test_accepted
	);
}

add_filter(
	'widget_custom_html_content',
	function ( $content, $instance, $widget ) use ( $hyscribe_test_more, $hyscribe_test_note ) {
		if ( $hyscribe_test_more() ) {
			$hyscribe_test_note(
				'widget_custom_html_content',
				array( $content, $instance, array( 'id_base' => $widget->id_base, 'number' => $widget->number ) )
			);
		}
		return $content;
	},
	10,
	3
);

// A resource hint of its own and a stylesheet's addition, which show in the head.
add_filter(
	'wp_resource_hints',
	function ( $urls, $relation_type ) use ( $hyscribe_test_more ) {
		if ( $hyscribe_test_more() && 'preconnect' === $relation_type ) {
			$urls[] = array(
				'href'        => 'https://cdn.test/',
				'crossorigin' => 'anonymous',
			);
		}
		return $urls;
	},
	11,
	2
);

add_filter(
	'wp_get_custom_css',
	function ( $css, $stylesheet ) use ( $hyscribe_test_more, $hyscribe_test_note ) {
		if ( $hyscribe_test_more() ) {
			$hyscribe_test_note( 'wp_get_custom_css', array( $css, $stylesheet ) );
			$css .= '/*ext-css:' . $stylesheet . '*/';
		}
		return $css;
	},
	10,
	2
);

// Theme JSON: the theme's and the user's data each gain a comment in their
// `styles.css`, which prints with the global styles.
foreach ( array(
	'wp_theme_json_data_theme' => 'extt',
	'wp_theme_json_data_user'  => 'extu',
) as $hyscribe_test_hook => $hyscribe_test_mark ) {
	add_filter(
		$hyscribe_test_hook,
		function ( $data ) use ( $hyscribe_test_more, $hyscribe_test_note, $hyscribe_test_hook, $hyscribe_test_mark ) {
			if ( ! $hyscribe_test_more() ) {
				return $data;
			}
			$hyscribe_test_note( $hyscribe_test_hook, array() );
			$new = $data->get_data();
			$new['styles']['css'] = ( $new['styles']['css'] ?? '' ) . '/*' . $hyscribe_test_mark . '*/';
			return $data->update_with( $new );
		}
	);
}

add_action(
	'wp_footer',
	function () use ( $hyscribe_test_more, &$hyscribe_test_notes ) {
		if ( $hyscribe_test_more() ) {
			// By hook, each hook's own notes in the order they came: the host
			// resolves the theme JSON when it loads the request, where core
			// does when the template first needs it.
			usort(
				$hyscribe_test_notes,
				fn( $a, $b ) => strcmp( strstr( substr( $a, 11 ), ':', true ), strstr( substr( $b, 11 ), ':', true ) )
			);
			echo implode( '', $hyscribe_test_notes );
			$hyscribe_test_notes = array();
		}
	},
	98
);

// The login screens' hooks print a mark where they run.
add_action(
	'login_enqueue_scripts',
	function () use ( $hyscribe_test_more ) {
		if ( $hyscribe_test_more() ) {
			echo '<!--ext-login_enqueue_scripts-->';
		}
	}
);

add_action(
	'register_form',
	function () use ( $hyscribe_test_more ) {
		if ( $hyscribe_test_more() ) {
			echo '<!--ext-register_form-->';
		}
	}
);

// A check of the login, lost password and comment forms: a field the
// forms print and a refusal of a missing or wrong answer (SDK 0.10).
$hyscribe_test_checks = function () {
	return 'checks' === get_option( 'ext_hooks' );
};

$hyscribe_test_check_error = function () {
	// phpcs:ignore WordPress.Security.NonceVerification.Missing
	$answer = isset( $_POST['ext_check'] ) ? wp_unslash( $_POST['ext_check'] ) : null;
	if ( null === $answer ) {
		return 'The check is missing.';
	}
	return 'ok' === $answer ? '' : 'The check failed.';
};

foreach ( array( 'login_form', 'lostpassword_form', 'comment_form' ) as $hyscribe_test_hook ) {
	add_action(
		$hyscribe_test_hook,
		function () use ( $hyscribe_test_checks ) {
			if ( $hyscribe_test_checks() ) {
				echo '<p class="ext-check"><input type="text" name="ext_check" value="" /></p>' . "\n";
			}
		}
	);
}

foreach ( array( 'top', 'middle', 'bottom' ) as $hyscribe_test_part ) {
	add_filter(
		'login_form_' . $hyscribe_test_part,
		function ( $content ) use ( $hyscribe_test_checks, $hyscribe_test_part ) {
			return $hyscribe_test_checks() ? $content . '<!--ext-login_form_' . $hyscribe_test_part . '-->' : $content;
		}
	);
}

add_filter(
	'authenticate',
	function ( $user, $username ) use ( $hyscribe_test_checks, $hyscribe_test_check_error ) {
		if ( ! $hyscribe_test_checks() || is_wp_error( $user ) || '' === $username ) {
			return $user;
		}
		$why = $hyscribe_test_check_error();
		return '' === $why ? $user : new WP_Error( 'ext_check', '<strong>Error:</strong> ' . $why );
	},
	30,
	2
);

add_filter(
	'lostpassword_errors',
	function ( $errors ) use ( $hyscribe_test_checks, $hyscribe_test_check_error ) {
		$why = $hyscribe_test_check_error();
		if ( $hyscribe_test_checks() && '' !== $why && ! $errors->has_errors() ) {
			$errors->add( 'ext_check', '<strong>Error:</strong> ' . $why );
		}
		return $errors;
	}
);

add_action(
	'pre_comment_on_post',
	function () use ( $hyscribe_test_checks, $hyscribe_test_check_error ) {
		$why = $hyscribe_test_check_error();
		if ( $hyscribe_test_checks() && '' !== $why ) {
			wp_die( $why, 'Comment Submission Failure', array( 'response' => 403, 'back_link' => true ) );
		}
	}
);

// The hooks inside core's own check of a sign in, and those of the login
// screen's errors and reset form, in the checks-user state.
$hyscribe_test_held = function () {
	return 'checks-user' === get_option( 'ext_hooks' );
};
$hyscribe_test_failed = '';

add_filter(
	'wp_authenticate_user',
	function ( $user ) use ( $hyscribe_test_held, $hyscribe_test_check_error ) {
		$why = $hyscribe_test_check_error();
		if ( ! $hyscribe_test_held() || is_wp_error( $user ) || '' === $why ) {
			return $user;
		}
		return new WP_Error( 'extension_check', $why . ' ' . $user->ID . ' ' . $user->user_login );
	}
);

add_action(
	'wp_login_failed',
	function ( $username, $error ) use ( &$hyscribe_test_failed ) {
		$hyscribe_test_failed = '<span class="ext-failed">' . esc_html( $username ) . ' ' . implode( ' ', $error->get_error_codes() ) . '</span>';
	},
	10,
	2
);

add_filter(
	'login_errors',
	function ( $errors ) use ( $hyscribe_test_held, &$hyscribe_test_failed ) {
		return $hyscribe_test_held() ? $errors . $hyscribe_test_failed . '<script>ext</script>' : $errors;
	}
);

add_action(
	'resetpass_form',
	function ( $user ) use ( $hyscribe_test_held ) {
		if ( $hyscribe_test_held() ) {
			echo '<!--ext-resetpass_form ' . $user->ID . ' ' . $user->user_login . '-->';
		}
	}
);

// The embed shortcode fetches nothing.
add_filter(
	'pre_http_request',
	function ( $pre ) use ( $hyscribe_test_more ) {
		return $hyscribe_test_more() ? new WP_Error( 'http_request_failed', 'No network.' ) : $pre;
	}
);

// The add-on registers after the top level page, regardless of plugin load order.
add_action(
	'admin_menu',
	function () {
		if ( 'addon' !== get_option( 'ext_hooks' ) ) {
			return;
		}
		add_submenu_page(
			'hyscribe-test-top',
			'Add-on',
			'Add-on',
			'manage_options',
			'ext-addon.php',
			function () {
				echo '<p>Child ' . esc_html( get_current_screen()->id ) . '</p>';
				settings_errors();
			}
		);
	},
	20
);

// The admin pages and the settings page the extension adds (SDK 0.4): a
// top level page with a Tools page under it, a settings page under
// Settings saving `ext_title`, kept to letters, digits and spaces, and a
// top level page for administrators, where the extension prints `true`
// when the host refuses it another's settings group.
add_action(
	'admin_menu',
	function () {
		add_menu_page(
			'HyScribe Test',
			'HyScribe Test',
			'read',
			'hyscribe-test-top',
			function () {
				echo '<div class="wrap"><h1>HyScribe Test</h1><p id="ext-top">ext-top</p>';
				wp_nonce_field( 'hyscribe_test-options' );
				if ( 'forms' === get_option( 'ext_hooks' ) ) {
					hyscribe_test_forms_page();
				}
				if ( 'locale' === get_option( 'ext_hooks' ) ) {
					hyscribe_test_locale();
				}
				echo '</div>';
			}
		);
		add_submenu_page(
			'hyscribe-test-top',
			'HyScribe Test Tools',
			'Tools',
			'manage_options',
			'hyscribe-test-sub',
			function () {
				if ( 'page-fails' === get_option( 'ext_hooks' ) ) {
					throw new Error( 'The page failed.' );
				}
				echo '<div class="wrap"><h1>HyScribe Test Tools</h1><p id="ext-sub">ext-sub</p></div>';
			}
		);
		add_options_page(
			'HyScribe Test Settings',
			'HyScribe Test',
			'manage_options',
			'hyscribe-test',
			function () {
				if ( 'page-fails' === get_option( 'ext_hooks' ) ) {
					throw new Error( 'The page failed.' );
				}
				echo '<div class="wrap"><h1>HyScribe Test Settings</h1><form action="options.php" method="post">';
				settings_fields( 'hyscribe_test' );
				do_settings_sections( 'hyscribe-test' );
				submit_button();
				echo '</form></div>';
			}
		);
		add_menu_page(
			'HyScribe Test Admin',
			'HyScribe Test Admin',
			'manage_options',
			'hyscribe-test-admin',
			function () {
				echo '<div class="wrap"><h1>HyScribe Test Admin</h1><p id="ext-admin">true</p></div>';
			}
		);
		// While `ext_screens` is set: a page under the menu of the tickets.
		if ( get_option( 'ext_screens' ) ) {
			add_submenu_page(
				'edit.php?post_type=ext_ticket',
				'HyScribe Test Reports',
				'Reports',
				'edit_tickets',
				'hyscribe-test-reports',
				function () {
					echo '<div class="wrap"><h1>HyScribe Test Reports</h1><p id="ext-reports">ext-reports</p></div>';
				}
			);
		}
		// While `ext_hooks` is `frame`: menus at fractional positions, and
		// entries of its own menu and of core's taken out.
		if ( 'frame' === get_option( 'ext_hooks' ) ) {
			$frame = function () {
				echo '<div class="wrap"><h1>Ext Frame</h1><p id="ext-frame">ext-frame</p></div>';
			};
			add_menu_page( 'Ext Frame', 'Ext Frame', 'read', 'ext-frame', $frame, '', 58.5 );
			add_menu_page( 'Ext Frame Two', 'Ext Frame Two', 'read', 'ext-frame-two', $frame, '', 58.25 );
			add_submenu_page( 'ext-frame', 'Ext Frame Tools', 'Frame Tools', 'manage_options', 'ext-frame-tools', $frame );
			add_submenu_page( 'ext-frame', 'Ext Frame More', 'Frame More', 'read', 'ext-frame-more', $frame );
			foreach ( array( 'ext-frame', 'ext-frame-more', 'ext-frame-none' ) as $item ) {
				remove_submenu_page( 'ext-frame', $item );
			}
			remove_submenu_page( 'options-general.php', 'options-writing.php' );
		}
		// While `ext_hooks` is `file`: a top level page whose slug is a file
		// name, with a submenu page, for the capability its user has.
		if ( 'file' === get_option( 'ext_hooks' ) ) {
			$file = current_user_can( 'hyscribe_none' ) ? 'hyscribe_none' : 'manage_options';
			add_menu_page(
				'HyScribe Test File',
				'HyScribe Test File',
				$file,
				'hyscribe-test-file.php',
				function () {
					echo '<div class="wrap"><h1>HyScribe Test File</h1><p id="ext-file">ext-file</p></div>';
				}
			);
			add_submenu_page(
				'hyscribe-test-file.php',
				'HyScribe Test File',
				'File Tools',
				'manage_options',
				'hyscribe-test-file-sub.php',
				function () {
					echo '<div class="wrap"><h1>HyScribe Test Tools</h1><p id="ext-sub">ext-sub</p></div>';
				}
			);
		}
	}
);

// The file page's load action, while `ext_hooks` is `file`: `ext_export` in
// the query is answered with a CSV download, as a plugin's export is.
if ( 'file' === get_option( 'ext_hooks' ) ) {
	add_action(
		'load-toplevel_page_hyscribe-test-file',
		function () {
			if ( isset( $_GET['ext_export'] ) ) {
				header( 'Content-Type: text/csv; charset=UTF-8' );
				header( 'Content-Disposition: attachment; filename="ext.csv"' );
				echo "id,name\n1,Ext\n";
				exit;
			}
		}
	);
}

// The top page's form posted while `ext_hooks` is `forms` (SDK 0.9), in its
// load action: its own nonce and capability checked, a note saved with a
// settings notice, and back to the page with a redirect unless the form says
// to stay.
function hyscribe_test_forms_load() {
	if ( ! isset( $_POST['ext_form'] ) ) {
		return;
	}
	$nonce = isset( $_POST['_wpnonce'] ) ? wp_unslash( $_POST['_wpnonce'] ) : '';
	if ( ! wp_verify_nonce( $nonce, 'ext-form' ) ) {
		wp_die( '<p>The link you followed has expired.</p>', 'Link Expired', array( 'response' => 403 ) );
	}
	if ( ! current_user_can( 'manage_options' ) ) {
		wp_die( '<p>Sorry, you are not allowed to do that.</p>', '', array( 'response' => 403 ) );
	}
	if ( isset( $_POST['ext_pages'] ) ) {
		// The shop page made where the option holds none that is published, as
		// WooCommerce's wc_create_page() makes the pages a shop misses.
		$held = get_post( (int) get_option( 'ext_shop_page' ) );
		if ( ! get_option( 'ext_shop_page' ) || ! $held || 'publish' !== $held->post_status ) {
			$id = wp_insert_post(
				array(
					'post_status'    => 'publish',
					'post_type'      => 'page',
					'post_author'    => 1,
					'post_name'      => 'shop',
					'post_title'     => 'Shop',
					'post_content'   => '<!-- wp:paragraph --><p>Shop</p><!-- /wp:paragraph -->',
					'post_parent'    => 0,
					'comment_status' => 'closed',
				)
			);
			update_option( 'ext_shop_page', $id );
		}
	}
	update_option( 'ext_form_note', isset( $_POST['ext_note'] ) ? wp_unslash( $_POST['ext_note'] ) : '' );
	add_settings_error( 'ext_form_note', 'ext_saved', 'Note saved.', 'success' );
	if ( ! isset( $_POST['ext_stay'] ) ) {
		wp_safe_redirect( admin_url( 'admin.php?page=hyscribe-test-top&saved=1' ) );
		exit;
	}
}

// What the top page prints while `ext_hooks` is `forms`: the notices, the
// note, the request's $_GET, $_POST and $_FILES, and a form posting to it.
function hyscribe_test_forms_page() {
	settings_errors( 'ext_form_note' );
	$note  = get_option( 'ext_form_note' );
	$files = $_FILES;
	foreach ( $files as &$file ) {
		$file['tmp_name'] = hyscribe_test_tmp( $file['tmp_name'] );
	}
	unset( $file );
	$request = json_encode(
		array(
			'get'   => wp_unslash( $_GET ),
			'post'  => wp_unslash( $_POST ),
			'files' => $files,
		)
	);
	printf(
		'<p id="ext-note">%s</p><pre id="ext-request">%s</pre><form method="post" enctype="multipart/form-data"><input type="hidden" name="_wpnonce" value="%s" /></form>',
		esc_html( is_string( $note ) ? $note : '' ),
		esc_html( $request ),
		wp_create_nonce( 'ext-form' )
	);
}

/**
 * The folder the files its `files` state keeps lie in (SDK 0.9), kept from
 * the web as the host keeps it.
 *
 * @return string The folder's path, with a slash.
 */
function hyscribe_test_kept() {
	$uploads = wp_get_upload_dir();
	$dir     = $uploads['basedir'] . '/ext_uploads/';
	wp_mkdir_p( $dir );
	if ( ! file_exists( $dir . 'index.html' ) ) {
		file_put_contents( $dir . 'index.html', '' );
	}
	if ( ! file_exists( $dir . '.htaccess' ) ) {
		file_put_contents( $dir . '.htaccess', 'deny from all' );
	}
	return $dir;
}

// The top page's load action while `ext_hooks` is `files`: a kept file's
// download and the upload of one, each after its nonce and capability.
function hyscribe_test_files_load() {
	$action = isset( $_GET['ext_files'] ) ? wp_unslash( $_GET['ext_files'] ) : '';
	if ( '' === $action && ! isset( $_POST['ext_upload'] ) ) {
		return;
	}
	$nonce = isset( $_GET['_wpnonce'] ) ? wp_unslash( $_GET['_wpnonce'] ) : ( isset( $_POST['_wpnonce'] ) ? wp_unslash( $_POST['_wpnonce'] ) : '' );
	if ( ! wp_verify_nonce( $nonce, 'ext-files' ) ) {
		wp_die( '<p>The link you followed has expired.</p>', 'Link Expired', array( 'response' => 403 ) );
	}
	if ( ! current_user_can( 'manage_options' ) ) {
		wp_die( '<p>Sorry, you are not allowed to do that.</p>', '', array( 'response' => 403 ) );
	}
	$dir = hyscribe_test_kept();
	if ( 'download' === $action && isset( $_GET['name'] ) ) {
		$name = wp_unslash( $_GET['name'] );
		$file = $dir . $name;
		if ( ! is_file( $file ) ) {
			wp_die( 'File not found', 'Error', array( 'response' => 404 ) );
		}
		$check = wp_check_filetype( $name );
		nocache_headers();
		header( 'X-Robots-Tag: noindex, nofollow' );
		header( 'Content-Description: File Transfer' );
		header( 'Content-Type: ' . ( $check['type'] ? $check['type'] : 'application/force-download' ) );
		header( 'Content-Disposition: attachment; filename="' . str_replace( array( '"', '\\' ), '_', $name ) . '";' );
		header( 'Content-Transfer-Encoding: binary' );
		header( 'Content-Length: ' . filesize( $file ) );
		readfile( $file ); // phpcs:ignore WordPress.WP.AlternativeFunctions
		exit;
	}
	$name = isset( $_POST['name'] ) ? wp_unslash( $_POST['name'] ) : '';
	$size = 0;
	if ( isset( $_FILES['ext_csv'] ) && '' !== $name && ! file_exists( $dir . $name ) && move_uploaded_file( $_FILES['ext_csv']['tmp_name'], $dir . $name ) ) { // phpcs:ignore
		$size = filesize( $dir . $name );
	}
	wp_safe_redirect( admin_url( 'admin.php?page=hyscribe-test-top&kept=' . $size ) );
	exit;
}

// Its Ajax action over the files it keeps (SDK 0.9): append, read, list and
// remove, after its nonce and capability.
add_action(
	'wp_ajax_ext_files',
	function () {
		if ( ! wp_verify_nonce( isset( $_REQUEST['security'] ) ? wp_unslash( $_REQUEST['security'] ) : '', 'ext-files' ) ) {
			wp_die( '-1', '', 403 );
		}
		if ( ! current_user_can( 'manage_options' ) ) {
			wp_die( '-2', '', 403 );
		}
		$dir  = hyscribe_test_kept();
		$name = isset( $_REQUEST['name'] ) ? wp_unslash( $_REQUEST['name'] ) : '';
		$file = $dir . $name;
		$said = '';
		switch ( isset( $_REQUEST['step'] ) ? $_REQUEST['step'] : '' ) {
			case 'append':
				$put  = file_put_contents( $file, isset( $_REQUEST['data'] ) ? wp_unslash( $_REQUEST['data'] ) : '', isset( $_REQUEST['restart'] ) && '1' === $_REQUEST['restart'] ? 0 : FILE_APPEND );
				$said = false === $put ? 'refused' : 'size=' . filesize( $file );
				break;
			case 'read':
				if ( ! is_file( $file ) ) {
					$said = 'missing';
					break;
				}
				$handle = fopen( $file, 'rb' );
				fseek( $handle, (int) $_REQUEST['offset'] );
				$limit = (int) $_REQUEST['limit'];
				$bytes = $limit > 0 ? (string) fread( $handle, $limit ) : '';
				fclose( $handle );
				$said = 'len=' . strlen( $bytes ) . "\n" . $bytes;
				break;
			case 'list':
				$names = array();
				foreach ( scandir( $dir ) as $entry ) {
					if ( is_file( $dir . $entry ) && '.' !== $entry[0] && 'index.html' !== $entry ) {
						$names[] = $entry;
					}
				}
				foreach ( $names as $entry ) {
					$said .= $entry . ' ' . filesize( $dir . $entry ) . "\n";
				}
				break;
			case 'remove':
				$said = 'removed=' . ( is_file( $file ) && unlink( $file ) ? '1' : '0' );
				break;
		}
		wp_die( $said, '', 200 );
	}
);

// Its top level page's load action (SDK 0.8): wp_die() or
// wp_safe_redirect() while `ext_hooks` asks for one.
add_action(
	'load-toplevel_page_hyscribe-test-top',
	function () {
		switch ( get_option( 'ext_hooks' ) ) {
			case 'die':
				wp_die( '<p>Not <em>now</em>.</p>', 'Stopped', array( 'response' => 403 ) );
				break;
			case 'die-plain':
				wp_die( 'Plain.' );
				break;
			case 'redirect':
				wp_safe_redirect( admin_url( 'options-general.php?page=hyscribe-test' ) );
				exit;
			case 'away':
				wp_safe_redirect( 'https://evil.test/x', 301 );
				exit;
			case 'forms':
				hyscribe_test_forms_load();
				break;
			case 'files':
				hyscribe_test_files_load();
				break;
			case 'help':
				hyscribe_test_help_load();
				break;
		}
	}
);

// Its help tabs and sidebar in the `help` state of `ext_hooks` (SDK 0.10),
// as the extension's `help_round` adds them.
function hyscribe_test_help_load() {
	$screen = get_current_screen();
	$tab    = function ( $id, $title, $text, $priority ) use ( $screen ) {
		$screen->add_help_tab(
			array(
				'id'       => $id,
				'title'    => $title,
				'content'  => "<p>$text</p>",
				'priority' => $priority,
			)
		);
	};
	$tab( 'ext-late', 'Late <b>Tab</b>', 'Late', 20 );
	$tab( 'ext-overview', 'Overview', 'First overview', 10 );
	$tab( 'ext-early', 'Early', 'Early', 5 );
	$tab( 'ext overview!', 'Stripped id', 'Stripped', 1 );
	$tab( 'ext-overview', 'Overview', 'Second overview', 10 );
	$tab( 'ext-untitled', '', 'Untitled', 1 );
	$tab( 'ext-same', 'Same priority', 'Same', 20 );
	$screen->set_help_sidebar( '<p>Replaced</p>' );
	$screen->set_help_sidebar( '<p><strong>For more information:</strong></p><p>Ext sidebar</p>' );
}

add_action(
	'admin_init',
	function () {
		if ( 'addon' === get_option( 'ext_hooks' ) ) {
			register_setting( 'addon_group', 'ext_form_note' );
		}
		register_setting(
			'hyscribe_test',
			'ext_title',
			array(
				'type'              => 'string',
				'sanitize_callback' => function ( $value ) {
					return is_string( $value ) ? preg_replace( '/[^A-Za-z0-9 ]/', '', $value ) : '';
				},
			)
		);
		// Each added twice: the second takes the first one's place.
		foreach ( array( 1, 2 ) as $time ) {
			add_settings_section(
				'hyscribe_test_main',
				'Main',
				function () {
					echo '<p id="ext-section">ext-section</p>';
				},
				'hyscribe-test'
			);
			add_settings_field(
				'ext_title',
				'Title',
				function () {
					$value = get_option( 'ext_title' );
					printf(
						'<input name="ext_title" type="text" id="ext_title" value="%s" class="regular-text" />',
						esc_attr( is_string( $value ) ? $value : '' )
					);
				},
				'hyscribe-test',
				'hyscribe_test_main',
				array( 'label_for' => 'ext_title' )
			);
		}
		add_settings_section( 'hyscribe_test_more', '', null, 'hyscribe-test' );
		add_settings_field(
			'ext_more',
			'More',
			function () {
				echo '<span id="ext-more">ext-more</span>';
			},
			'hyscribe-test',
			'hyscribe_test_more',
			array( 'class' => 'ext-row' )
		);
		add_settings_section( 'hyscribe_test_empty', 'Empty', null, 'hyscribe-test' );
	}
);

add_filter(
	'admin_footer_text',
	function ( $text ) use ( $hyscribe_test_calls ) {
		if ( 'usermeta' === get_option( 'ext_hooks' ) ) {
			return $text . '<span id="ext-bios">' . hyscribe_test_bios() . '</span>';
		}
		$calls = $hyscribe_test_calls();
		return $calls ? $text . "<span id=\"ext-footer\">ext-n$calls</span>" : $text;
	}
);

// The REST routes the extension registers (SDK 0.5), in its order. A
// request is answered as the extension sees it: its method, route,
// parameters, content type and body.
$hyscribe_test_echo = function ( WP_REST_Request $request ) {
	return array(
		'got' => array(
			'method'       => $request->get_method(),
			'route'        => $request->get_route(),
			'params'       => $request->get_params(),
			'content_type' => $request->get_header( 'content_type' ),
			'body'         => $request->get_body(),
		),
	);
};

add_action(
	'rest_api_init',
	function () use ( $hyscribe_test_echo ) {
		register_rest_route(
			'ext/v1',
			'/items',
			array(
				'methods'             => array( 'GET', 'POST' ),
				'callback'            => $hyscribe_test_echo,
				'permission_callback' => '__return_true',
				'args'                => array(
					'count' => array(
						'type'    => 'integer',
						'minimum' => 1,
						'maximum' => 10,
						'default' => 3,
					),
					'kind'  => array(
						'type' => 'string',
						'enum' => array( 'a', 'b' ),
					),
					'flag'  => array( 'type' => 'boolean' ),
				),
			)
		);
		$id = array( 'id' => array( 'type' => 'integer' ) );
		register_rest_route(
			'ext/v1',
			'/items/(?P<id>\\d+)',
			array(
				array(
					'methods'             => 'GET',
					'callback'            => $hyscribe_test_echo,
					'permission_callback' => '__return_true',
					'args'                => $id,
				),
				array(
					'methods'             => 'DELETE',
					'callback'            => $hyscribe_test_echo,
					'permission_callback' => function () {
						return current_user_can( 'edit_posts' );
					},
					'args'                => $id,
				),
			)
		);
		register_rest_route(
			'ext/v1',
			'/need',
			array(
				'methods'             => 'POST',
				'callback'            => $hyscribe_test_echo,
				'permission_callback' => '__return_true',
				'args'                => array(
					'name'  => array(
						'type'     => 'string',
						'required' => true,
					),
					'title' => array(
						'type'              => 'string',
						'sanitize_callback' => function ( $value ) {
							return strtoupper( (string) $value );
						},
					),
					'code'  => array(
						'validate_callback' => function ( $value ) {
							if ( 'ok' === $value ) {
								return true;
							}
							if ( 'no' === $value ) {
								return false;
							}
							return new WP_Error( 'ext_code', 'The code is not ok.', array( 'status' => 400 ) );
						},
					),
				),
			)
		);
		register_rest_route(
			'ext/v1',
			'/closed',
			array(
				'methods'             => 'GET',
				'callback'            => $hyscribe_test_echo,
				'permission_callback' => '__return_false',
			)
		);
		register_rest_route(
			'ext/v1',
			'/denied',
			array(
				'methods'             => 'GET',
				'callback'            => $hyscribe_test_echo,
				'permission_callback' => function () {
					return new WP_Error( 'ext_denied', 'Not for you.', array( 'status' => 403 ) );
				},
			)
		);
		register_rest_route(
			'ext/v1',
			'/fail',
			array(
				'methods'             => 'GET',
				'callback'            => function () {
					return new WP_Error( 'ext_failed', 'It failed.', array( 'status' => 409 ) );
				},
				'permission_callback' => '__return_true',
			)
		);
		// Saves `ext` through the options API and answers it as saved, with a
		// status and headers of its own.
		register_rest_route(
			'ext/v1',
			'/made',
			array(
				'methods'             => 'POST',
				'callback'            => function ( WP_REST_Request $request ) {
					update_option( 'ext', $request['value'] );
					$response = new WP_REST_Response( array( 'saved' => get_option( 'ext' ) ), 201 );
					$response->header( 'Location', 'http://example.test/made' );
					$response->header( 'X-WP-Total', '2' );
					return $response;
				},
				'permission_callback' => '__return_true',
				'args'                => array( 'value' => array( 'type' => 'string' ) ),
			)
		);
		// The extension traps here: a fatal error.
		register_rest_route(
			'ext/v1',
			'/trap',
			array(
				'methods'             => array( 'GET', 'POST' ),
				'callback'            => function () {
					hyscribe_no_such_function();
				},
				'permission_callback' => '__return_true',
			)
		);
		// A case's WP_Query (the extension's are the same JSON), get_post()
		// and wp_mail(), each answering what the extension answers.
		$queries = array(
			'empty'       => '{}',
			'default'     => '{"post_type":"post"}',
			'any-page'    => '{"post_type":"page","post_status":"any","posts_per_page":1,"offset":0,"orderby":"ID","order":"ASC"}',
			'paged'       => '{"post_type":["post","page"],"post_status":"publish,draft","posts_per_page":2,"paged":2,"orderby":"title","order":"ASC"}',
			'all'         => '{"post_type":"page","posts_per_page":-1,"orderby":"menu_order title"}',
			'title'       => '{"post_type":"page","post_status":"any","title":" privacy policy "}',
			'regexp'      => '{"post_status":"any","meta_query":[{"key":"_ext_hash","compare":"REGEXP","value":"^ab"}]}',
			'meta-or'     => '{"post_type":["post","page"],"post_status":"any","orderby":"ID","order":"ASC","meta_query":{"relation":"or","a":{"key":"_ext_hash","value":"xyz"},"b":{"key":"_ext_note","compare":"like","value":"_b%"}}}',
			'meta-not'    => '{"post_status":"any","meta_query":[{"key":"_ext_hash","compare":"NOT REGEXP","value":"^abc"},{"key":"_ext_hash","compare":"!=","value":"zzz"}]}',
			'meta-exists' => '{"post_status":"any","meta_query":[{"key":"_ext_note","compare":"EXISTS"}],"no_found_rows":true}',
			'meta-like'   => '{"post_status":"any","meta_query":[{"key":"_ext_note","compare":"NOT LIKE","value":"world"}]}',
			'trash'       => '{"post_type":"page","post_status":"trash"}',
			'bogus'       => '{"post_status":"bogus","posts_per_page":"2"}',
			'nopaging'    => '{"nopaging":true,"posts_per_page":1,"post_status":["publish","PRIVATE"]}',
			'cat'         => '{"cat":"1,x","post_status":"any","orderby":"ID","order":"ASC"}',
			'tag'         => '{"tag_id":"7"}',
			'held'              => '{"post_type":"ext_item","post_status":"ext_hold"}',
			'closed'            => '{"post_type":"ext_item","post_status":["ext_closed"]}',
			'held-or-published' => '{"post_type":"ext_item","post_status":"ext_hold,publish","orderby":"ID","order":"ASC"}',
			'any-item'          => '{"post_type":"ext_item","post_status":"any"}',
			'any-or-held'       => '{"post_type":"ext_item","post_status":["any","ext_hold"],"orderby":"ID","order":"ASC"}',
		);
		$post    = function ( $post ) {
			return array( $post->ID, $post->post_type, $post->post_status, (int) $post->post_author, $post->post_parent, $post->menu_order, $post->post_name, $post->post_title, $post->post_content, $post->post_excerpt, $post->post_date_gmt, $post->post_modified_gmt );
		};
		register_rest_route(
			'ext/v1',
			'/query/(?P<case>[a-z-]+)',
			array(
				'methods'             => 'GET',
				'callback'            => function ( WP_REST_Request $request ) use ( $queries, $post ) {
					if ( ! isset( $queries[ $request['case'] ] ) ) {
						return new WP_Error( 'ext_case', 'No such case.', array( 'status' => 404 ) );
					}
					hyscribe_test_statuses();
					$query = new WP_Query( json_decode( $queries[ $request['case'] ], true ) );
					return array(
						'posts' => array_map( $post, $query->posts ?? array() ),
						'total' => $query->found_posts,
						'max'   => $query->max_num_pages,
					);
				},
				'permission_callback' => '__return_true',
			)
		);
		register_rest_route(
			'ext/v1',
			'/post/(?P<id>\\d+)',
			array(
				'methods'             => 'GET',
				'callback'            => function ( WP_REST_Request $request ) use ( $post ) {
					$found = get_post( (int) $request['id'] );
					return array( 'post' => $found ? $post( $found ) : null );
				},
				'permission_callback' => '__return_true',
			)
		);
		register_rest_route(
			'ext/v1',
			'/mail',
			array(
				'methods'             => 'POST',
				'callback'            => function () {
					$to      = array( 'a@example.test', 'Bee <b@example.test>' );
					$headers = array( 'Cc: c@example.test', 'Reply-To: r@example.test' );
					return array( 'sent' => wp_mail( $to, 'Hello', 'Hi there', $headers ) );
				},
				'permission_callback' => '__return_true',
			)
		);
		// A form's route: the request, and its superglobals.
		register_rest_route(
			'ext/v1',
			'/form',
			array(
				'methods'             => 'POST',
				'callback'            => function ( WP_REST_Request $request ) use ( $hyscribe_test_echo ) {
					$answer         = $hyscribe_test_echo( $request );
					$answer['form'] = json_decode( hyscribe_test_form() );
					return $answer;
				},
				'permission_callback' => '__return_true',
			)
		);
		// The context in a REST request: a hash under the plugin's scheme,
		// the locale, a theme feature and the site's address.
		register_rest_route(
			'ext/v1',
			'/context',
			array(
				'methods'             => 'GET',
				'callback'            => function () {
					return array(
						'hash'        => wp_hash( 'admin1', 'ext_scheme' ),
						'locales'     => hyscribe_test_locales(),
						'supports'    => current_theme_supports( 'html5', 'script' ),
						'server_name' => hyscribe_test_server( 'SERVER_NAME' ),
						'http_host'   => hyscribe_test_server( 'HTTP_HOST' ),
						'https'       => hyscribe_test_server( 'HTTPS' ),
					);
				},
				'permission_callback' => '__return_true',
			)
		);
		// What SDK 0.8's WordPress basics answer, a group a request.
		register_rest_route(
			'ext/v1',
			'/basics/(?P<part>[a-z]+)',
			array(
				'methods'             => array( 'GET', 'POST' ),
				'callback'            => function ( WP_REST_Request $request ) {
					return hyscribe_test_basics( $request['part'] );
				},
				'permission_callback' => '__return_true',
			)
		);
		// A user's `_ext_bio` values, as the `meta` interface reads them.
		register_rest_route(
			'ext/v1',
			'/user-meta/(?P<id>\\d+)',
			array(
				'methods'             => 'GET',
				'callback'            => function ( WP_REST_Request $request ) {
					return array( 'values' => get_user_meta( (int) $request['id'], '_ext_bio' ) );
				},
				'permission_callback' => '__return_true',
			)
		);
		// A route that answers null, which WordPress sends as an empty body.
		register_rest_route(
			'ext/v1',
			'/nothing',
			array(
				'methods'             => 'GET',
				'callback'            => '__return_null',
				'permission_callback' => '__return_true',
			)
		);
		// A route that answers 204 with data, which WordPress sends with no body.
		register_rest_route(
			'ext/v1',
			'/gone',
			array(
				'methods'             => 'GET',
				'callback'            => function () {
					return new WP_REST_Response( array( 'kept' => 'data' ), 204 );
				},
				'permission_callback' => '__return_true',
			)
		);
		// Its store's routes, where its own nonce keeps the logged in user.
		register_rest_route(
			'ext/store',
			'/whoami',
			array(
				'methods'             => array( 'GET', 'POST' ),
				'callback'            => function ( WP_REST_Request $request ) {
					$verified = wp_verify_nonce( (string) $request->get_header( 'Nonce' ), 'ext_store' );
					return array(
						'user'  => get_current_user_id(),
						'nonce' => $verified,
					);
				},
				'permission_callback' => '__return_true',
			)
		);
		register_rest_route(
			'ext/store',
			'/tokens',
			array(
				'methods'             => 'GET',
				'callback'            => function ( WP_REST_Request $request ) {
					global $hyscribe_test_guest;
					$before              = wp_create_nonce( 'ext_guest_cart' );
					$plain               = wp_create_nonce( 'ext_store' );
					$hyscribe_test_guest = (string) $request['subject'];
					$after               = wp_create_nonce( 'ext_guest_cart' );
					$signed              = hash_hmac( 'sha256', 'header.payload', '@' . wp_salt(), true );
					return array(
						'user'     => (string) get_current_user_id(),
						'changed'  => $before !== $after ? 'true' : 'false',
						'verified' => (string) (int) wp_verify_nonce( $after, 'ext_guest_cart' ),
						'kept'     => wp_create_nonce( 'ext_store' ) === $plain ? 'true' : 'false',
						'signed'   => (string) strlen( $signed ),
					);
				},
				'permission_callback' => '__return_true',
			)
		);
		register_rest_route(
			'ext/store',
			'/nonce',
			array(
				'methods'             => 'GET',
				'callback'            => function () {
					return wp_create_nonce( 'ext_store' );
				},
				'permission_callback' => '__return_true',
			)
		);
		// Routes `/batch/v1` serves, and one it does not (SDK 0.9): each
		// request of a batch is checked by its route's own permission
		// callback.
		$batched = array(
			'callback'    => function ( WP_REST_Request $request ) {
				return array(
					'name'         => (string) $request->get_param( 'name' ),
					'nonce'        => (string) $request->get_header( 'nonce' ),
					'content_type' => (string) $request->get_header( 'content_type' ),
				);
			},
			'allow_batch' => array( 'v1' => true ),
		);
		$args    = array(
			'name'  => array( 'type' => 'string' ),
			'count' => array(
				'type'    => 'integer',
				'minimum' => 1,
				'maximum' => 10,
				'default' => 3,
			),
		);
		register_rest_route(
			'ext-batch/v1',
			'/items',
			array_merge(
				$batched,
				array(
					'methods'             => 'POST',
					'permission_callback' => '__return_true',
					'args'                => $args,
				)
			)
		);
		register_rest_route(
			'ext-batch/v1',
			'/items/(?P<id>\\d+)',
			array_merge(
				$batched,
				array(
					'methods'             => 'DELETE',
					'permission_callback' => function () {
						return current_user_can( 'edit_posts' );
					},
					'args'                => array( 'id' => array( 'type' => 'integer' ) ),
				)
			)
		);
		register_rest_route(
			'ext-batch/v1',
			'/closed',
			array_merge(
				$batched,
				array(
					'methods'             => array( 'GET', 'POST' ),
					'permission_callback' => '__return_false',
				)
			)
		);
		register_rest_route(
			'ext-batch/v1',
			'/plain',
			array(
				'methods'             => 'POST',
				'callback'            => $batched['callback'],
				'permission_callback' => '__return_true',
			)
		);
		register_rest_route(
			'ext-batch/v1',
			'/count',
			array(
				'methods'             => 'POST',
				'callback'            => function () {
					$count = (int) get_option( 'ext' ) + 1;
					update_option( 'ext', (string) $count );
					return array( 'count' => $count );
				},
				'permission_callback' => function () {
					return current_user_can( 'edit_posts' );
				},
				'allow_batch'         => array( 'v1' => true ),
			)
		);
	}
);

// The block templates the extension registers while `ext_templates` is set
// (the SDK's block_templates): a product, its catalog and its categories,
// a cart page, a custom template and one of a slug the theme has.
add_action(
	'init',
	function () {
		if ( ! get_option( 'ext_templates' ) ) {
			return;
		}
		$templates = array(
			'single-ext_product'       => array( 'Single Product', 'Displays a single product.', array() ),
			'archive-ext_product'      => array( 'Product Catalog', 'Displays the products.', array() ),
			'taxonomy-ext_product_cat' => array( 'Products by Category', 'Displays the products of a category.', array() ),
			'page-ext-cart'            => array( 'Page: Cart', 'The cart.', array( 'page' ) ),
			'404'                      => array( 'Shop 404', 'Not shown: the theme has its own.', array() ),
			'ext-landing'              => array( 'Landing', 'A landing page.', array( 'page', 'ext_product' ) ),
		);
		foreach ( $templates as $slug => list( $title, $description, $post_types ) ) {
			register_block_template(
				'hyscribe-test//' . $slug,
				array(
					'title'       => $title,
					'description' => $description,
					'content'     => file_get_contents( __DIR__ . '/templates/' . $slug . '.html' ),
					'post_types'  => $post_types,
				)
			);
		}
	}
);

// The template parts the extension registers while `ext_parts` is set (the
// SDK's block_templates::register_part), put in as a store plugin puts in
// its own: WordPress has no call for them, so the plugin answers
// `pre_get_block_file_template` for its own theme `hyscribe-test/hyscribe-test`
// (a plugin's `folder/file`), adds its parts to `get_block_templates` where
// the theme has none of the slug, and renders `core/template-part` of its
// theme itself, in a `div` unless the block names a tag.
function hyscribe_test_parts() {
	return array(
		'checkout-header' => array( 'Checkout Header', 'The checkout page\'s header.', 'header' ),
		'mini-cart'       => array( 'Mini Cart', 'The cart in the header.', 'uncategorized' ),
		'footer-note'     => array( 'Footer Note', 'A note in the footer.', 'footer' ),
		'nested-part'     => array( 'Nested Part', 'A part that holds another.', 'uncategorized' ),
		'loop-part'       => array( 'Loop Part', 'A part that holds itself.', 'uncategorized' ),
		'site-part'       => array( 'Site Part', 'A part the site saves its own of.', 'uncategorized' ),
	);
}

function hyscribe_test_part( $slug ) {
	$parts    = hyscribe_test_parts();
	$content  = file_get_contents( __DIR__ . '/parts/' . $slug . '.html' );
	$template = new WP_Block_Template();

	$template->id             = 'hyscribe-test/hyscribe-test//' . $slug;
	$template->theme          = 'hyscribe-test/hyscribe-test';
	$template->content        = traverse_and_serialize_blocks( parse_blocks( $content ), '_inject_theme_attribute_in_template_part_block' );
	$template->source         = 'plugin';
	$template->slug           = $slug;
	$template->type           = 'wp_template_part';
	$template->title          = $parts[ $slug ][0];
	$template->description    = $parts[ $slug ][1];
	$template->status         = 'publish';
	$template->has_theme_file = true;
	$template->origin         = 'plugin';
	$template->is_custom      = false;
	$template->post_types     = array();
	$template->area           = $parts[ $slug ][2];
	return $template;
}

function hyscribe_test_render_part( $attributes ) {
	static $seen = array();
	if ( isset( $attributes['theme'], $attributes['slug'] ) && 'hyscribe-test/hyscribe-test' === $attributes['theme'] ) {
		$id = $attributes['theme'] . '//' . $attributes['slug'];
		if ( isset( $seen[ $id ] ) ) {
			return '';
		}
		$part = get_block_template( $id, 'wp_template_part' );
		if ( $part && ! empty( $part->content ) ) {
			$seen[ $id ] = true;
			$content     = do_blocks( $part->content );
			unset( $seen[ $id ] );
			if ( empty( $attributes['tagName'] ) || tag_escape( $attributes['tagName'] ) !== $attributes['tagName'] ) {
				$html_tag = 'div';
			} else {
				$html_tag = esc_attr( $attributes['tagName'] );
			}
			$wrapper_attributes = get_block_wrapper_attributes();
			return "<$html_tag $wrapper_attributes>" . str_replace( ']]>', ']]&gt;', $content ) . "</$html_tag>";
		}
	}
	return render_block_core_template_part( $attributes );
}

if ( get_option( 'ext_parts' ) ) {
	add_filter(
		'pre_get_block_file_template',
		function ( $template, $id, $type ) {
			$names = explode( '//', $id );
			if ( 'wp_template_part' !== $type || count( $names ) < 2 || 'hyscribe-test/hyscribe-test' !== $names[0] || ! isset( hyscribe_test_parts()[ $names[1] ] ) ) {
				return $template;
			}
			return hyscribe_test_part( $names[1] );
		},
		10,
		3
	);
	add_filter(
		'get_block_templates',
		function ( $result, $query, $type ) {
			if ( 'wp_template_part' !== $type ) {
				return $result;
			}
			foreach ( array_keys( hyscribe_test_parts() ) as $slug ) {
				$fits_slug = ! isset( $query['slug__in'] ) || in_array( $slug, $query['slug__in'], true );
				$fits_area = ! isset( $query['area'] ) || hyscribe_test_parts()[ $slug ][2] === $query['area'];
				if ( $fits_slug && $fits_area && ! in_array( $slug, wp_list_pluck( $result, 'slug' ), true ) ) {
					$result[] = hyscribe_test_part( $slug );
				}
			}
			return $result;
		},
		10,
		3
	);
	add_filter(
		'block_type_metadata_settings',
		function ( $settings, $metadata ) {
			if ( isset( $metadata['name'], $settings['render_callback'] ) && 'core/template-part' === $metadata['name'] && 'render_block_core_template_part' === $settings['render_callback'] ) {
				$settings['render_callback'] = 'hyscribe_test_render_part';
			}
			return $settings;
		},
		10,
		2
	);
}

// Its store's own nonce, as WooCommerce's Store API keeps the logged in
// user on its own: on the store's routes the user is the cookie's while its
// nonce, sent as Nonce, or core's verifies, and a visitor otherwise, core's
// check skipped.
add_filter(
	'rest_authentication_errors',
	function ( $result ) {
		$route = $GLOBALS['wp']->query_vars['rest_route'] ?? '';
		if ( null !== $result || ! preg_match( '#^/ext/store/(whoami|tokens|nonce)$#', $route ) ) {
			return $result;
		}
		$own  = wp_verify_nonce( $_SERVER['HTTP_NONCE'] ?? '', 'ext_store' );
		$core = isset( $_SERVER['HTTP_X_WP_NONCE'] ) && wp_verify_nonce( $_SERVER['HTTP_X_WP_NONCE'], 'wp_rest' );
		if ( ! $own && ! $core ) {
			wp_set_current_user( 0 );
		}
		return true;
	}
);

// A visitor's session its nonces are made for, once its store names one.
add_filter(
	'nonce_user_logged_out',
	function ( $uid, $action ) {
		global $hyscribe_test_guest;
		return isset( $hyscribe_test_guest ) && str_starts_with( (string) $action, 'ext_guest' ) ? $hyscribe_test_guest : $uid;
	},
	10,
	2
);

// The routes an API client reaches with a key, while the option
// `ext_clients` is set: one with a schema, one registered again with
// `$override` over its first endpoints, and a collection whose `per_page`
// an embed sets to its maximum.
add_action(
	'rest_api_init',
	function () use ( $hyscribe_test_echo ) {
		if ( ! get_option( 'ext_clients' ) ) {
			return;
		}
		$schema = function () {
			return array(
				'$schema'    => 'http://json-schema.org/draft-04/schema#',
				'title'      => 'ext_client',
				'type'       => 'object',
				'properties' => array(
					'user' => array(
						'type'    => 'integer',
						'context' => array( 'view' ),
					),
				),
			);
		};
		$client = function ( WP_REST_Request $request ) use ( $hyscribe_test_echo ) {
			$response = rest_ensure_response( array( 'user' => get_current_user_id() ) + $hyscribe_test_echo( $request ) );
			$response->add_link( 'self', home_url( '/?rest_route=/wc-test/v1/items' ) );
			$response->add_link( 'https://api.w.org/items', home_url( '/?rest_route=/wc-test/v1/list' ), array( 'embeddable' => true ) );
			return $response;
		};
		// The schema is a route's option beside its endpoints.
		register_rest_route(
			'wc-test/v1',
			'/items',
			array(
				array(
					'methods'             => array( 'GET', 'POST' ),
					'callback'            => $client,
					'permission_callback' => function () {
						return current_user_can( 'read' );
					},
				),
				'schema' => $schema,
			)
		);
		register_rest_route(
			'wc-test/v1',
			'/items/(?P<id>\\d+)',
			array(
				'methods'             => 'GET',
				'callback'            => function () {
					return new WP_Error( 'ext_failed', 'It failed.', array( 'status' => 409 ) );
				},
				'permission_callback' => '__return_true',
			)
		);
		register_rest_route(
			'wc-test/v1',
			'/items/(?P<id>\\d+)',
			array(
				array(
					'methods'             => 'GET',
					'callback'            => $client,
					'permission_callback' => '__return_true',
				),
				'schema' => $schema,
			),
			true
		);
		register_rest_route(
			'wc-test/v1',
			'/list',
			array(
				'methods'             => 'GET',
				'callback'            => $hyscribe_test_echo,
				'permission_callback' => '__return_true',
				'args'                => array(
					'per_page' => array(
						'type'    => 'integer',
						'maximum' => 5,
						'default' => 2,
					),
				),
			)
		);
	}
);

// The image sizes the extension adds (the SDK's image_sizes).
add_action(
	'init',
	function () {
		add_image_size( 'ext_wide', 600, 0, false );
		add_image_size( 'ext_crop', 200, 200, true );
		add_image_size( 'ext_corner', 100, 100, array( 'left', 'top' ) );
	}
);

// The widget the extension registers (the SDK's widgets::register): its
// wrappers and its instance as JSON, between marks.
class Hyscribe_Test_Widget extends WP_Widget {
	public function __construct() {
		parent::__construct(
			'ext_widget',
			'Ext Widget',
			array(
				'classname'   => 'widget_ext',
				'description' => 'A widget of the test extension',
			)
		);
	}

	public function widget( $args, $instance ) {
		$keys = array_flip( array( 'before_widget', 'after_widget', 'before_title', 'after_title', 'widget_id', 'widget_name' ) );
		echo '<b class="ext-widget">' . wp_json_encode( array_intersect_key( $args, $keys ) ) . '|' . wp_json_encode( $instance ) . '</b>';
	}

	// Its form (widgets::register_form): a title, which `update()` keeps as
	// text beside the one before; `refuse` keeps the instance as it was.
	public function form( $instance ) {
		$title = $instance['title'] ?? '';
		echo '<p><label for="' . esc_attr( $this->get_field_id( 'title' ) ) . '">Title:</label> <input class="widefat" id="' . esc_attr( $this->get_field_id( 'title' ) ) . '" name="' . esc_attr( $this->get_field_name( 'title' ) ) . '" type="text" value="' . esc_attr( $title ) . '"></p>';
	}

	public function update( $new_instance, $old_instance ) {
		$title = $new_instance['title'] ?? '';
		if ( 'refuse' === $title ) {
			return false;
		}
		return array(
			'title' => wp_strip_all_tags( $title ),
			'was'   => $old_instance['title'] ?? '',
		);
	}
}

add_action(
	'widgets_init',
	function () {
		register_widget( 'Hyscribe_Test_Widget' );
	}
);

// The page template the extension adds (the SDK's plugin_templates): the
// template of the requests of its own post types and taxonomies, and of the
// page its option ext_shop_page holds (the page of a shop, as WooCommerce's
// woocommerce_shop_page_id holds it), when the option ext_template names it.
// The option must hold exactly the page's ID. The file is the package's own.
add_filter(
	'template_include',
	function ( $template ) {
		$name = get_option( 'ext_template' );
		if ( 'templates/ext-archive.php' !== $name ) {
			return $template;
		}
		$own = is_singular( 'ext_product' ) || is_post_type_archive( 'ext_product' ) || is_tax( 'ext_product_cat' ) || is_tax( 'ext_product_tag' );
		$held = get_option( 'ext_shop_page' );
		$own  = $own || ( is_page() && is_string( $held ) && get_queried_object_id() > 0 && (string) get_queried_object_id() === $held );
		return $own ? __DIR__ . '/templates/ext-archive.php' : $template;
	}
);

// The front end URLs the extension answers (the SDK's rewrite): its rules,
// core's own coming first, and query vars on init, answered on
// parse_request and template_redirect as the extension answers, with core's
// sitemaps off, as Yoast SEO turns them off.
add_action(
	'init',
	function () {
		add_rewrite_rule( 'ext-([a-z]+?)([0-9]+)?\.xml$', 'index.php?ext_map=$matches[1]&ext_n=$matches[2]', 'top' );
		add_rewrite_rule( 'ext\.css$', 'index.php?ext_style=1', 'top' );
		add_rewrite_rule( 'ext-late/?$', 'index.php?ext_late=1', 'top' );
		add_rewrite_rule( 'ext-early$', 'index.php?ext_early=1', 'top' );
		add_rewrite_rule( 'wp-sitemap\.xml$', 'index.php?ext_map=core', 'top' );
		add_rewrite_rule( '([^/]+)-ext$', 'index.php?ext_map=$matches[1]' );
		if ( get_option( 'ext_endpoints' ) ) {
			hyscribe_test_endpoints();
		}
	}
);

// Endpoints and rewrite tags, as WooCommerce adds its own: one added again
// keeps its first place, a tag of core's or of a taxonomy takes the new
// regex, and one not between % changes nothing.
function hyscribe_test_endpoints() {
	add_rewrite_endpoint( 'ext-api', EP_ALL );
	add_rewrite_endpoint( 'ext/file/x', EP_ALL );
	add_rewrite_endpoint( 'ext-orders', EP_PAGES );
	add_rewrite_endpoint( 'ext-pay', EP_PAGES | EP_ROOT, 'ext_pay' );
	add_rewrite_endpoint( 'ext-none', EP_ROOT | EP_PERMALINK, false );
	add_rewrite_endpoint( 'ext-year', EP_YEAR | EP_SEARCH | EP_AUTHORS | EP_COMMENTS );
	add_rewrite_endpoint( 'ext-orders', EP_PAGES | EP_ATTACHMENT );
	add_rewrite_tag( '%ext_code%', '([a-z]{2})', 'ext_code=' );
	add_rewrite_tag( '%ext_num%', '([0-9]+)' );
	add_rewrite_tag( '%post_id%', '([0-9]{1,9})', 'p=' );
	add_rewrite_tag( '%author%', '([a-z0-9-]+)', 'author_name=' );
	add_rewrite_tag( '%ext_product_tag%', '([a-z-]+)' );
	add_rewrite_tag( 'ext_bad', '.*' );
}

// The endpoints' query vars that are set, a line each, before anything
// else answers.
add_action(
	'template_redirect',
	function () {
		global $wp_query;
		$lines = '';
		foreach ( array( 'ext-api', 'ext/file/x', 'ext-orders', 'ext_pay', 'ext-year', 'ext_code', 'ext_num' ) as $name ) {
			if ( isset( $wp_query->query_vars[ $name ] ) ) {
				$lines .= $name . '=' . $wp_query->query_vars[ $name ] . "\n";
			}
		}
		if ( '' !== $lines ) {
			header( 'Content-Type: text/plain; charset=UTF-8' );
			echo $lines;
			exit;
		}
	},
	0
);

add_filter(
	'query_vars',
	function ( $vars ) {
		return array_merge( $vars, array( 'ext_map', 'ext_n', 'ext_style', 'ext_late', 'ext_early', 'ext_ctx', 'ext_file' ) );
	}
);

add_filter( 'wp_sitemaps_enabled', '__return_false' );

add_action(
	'parse_request',
	function ( $wp ) {
		if ( isset( $wp->query_vars['ext_early'] ) ) {
			header( 'Content-Type: text/plain; charset=UTF-8' );
			echo 'early ' . $wp->query_vars['ext_early'];
			exit;
		}
	}
);

/**
 * A file of the uploads folder `ext_downloads` sent as WooCommerce's download
 * handler sends it (its headers, one Range, 206 and 416), the `ext_file`
 * cases of the host's guest: what refuses a call is printed as text.
 *
 * @param string $which The case.
 */
function hyscribe_test_download( $which ) {
	$uploads = wp_get_upload_dir();
	$dir     = $uploads['basedir'] . '/ext_downloads/';
	$cases   = array(
		'plain'  => array( 'a.pdf', 'a.pdf', '', false ),
		'inline' => array( 'a.pdf', 'a.pdf', '', true ),
		'typed'  => array( 'a.pdf', 'a.pdf', 'application/x-ext', false ),
		'page'   => array( 'a.pdf', 'a.html', 'text/html', true ),
		'quote'  => array( 'a.pdf', 'a"b\\c.pdf', '', false ),
		'deep'   => array( '2026/12/deep.txt', 'deep.txt', '', false ),
		'empty'  => array( 'empty.txt', 'empty.txt', '', false ),
		'unknown' => array( 'a.unknown', 'a.unknown', '', false ),
		'big'    => array( 'big.bin', 'big.bin', '', false ),
		'gone'   => array( 'gone.pdf', 'gone.pdf', '', false ),
	);
	if ( ! isset( $cases[ $which ] ) ) {
		return;
	}
	list( $path, $name, $type, $inline ) = $cases[ $which ];
	$file = $dir . $path;
	if ( ! is_file( $file ) ) {
		wp_die( 'File not found', 'Error', array( 'response' => 404 ) );
	}
	if ( '' === $type ) {
		$check = wp_check_filetype( $path );
		$type  = $check['type'] ? $check['type'] : 'application/force-download';
	}
	if ( $inline && preg_match( '#^(text/html|application/xhtml\+xml|image/svg\+xml|text/xml|application/xml)#i', $type ) ) {
		$inline = false;
	}
	$name = str_replace( array( '"', '\\' ), '_', $name );
	nocache_headers();
	header( 'X-Robots-Tag: noindex, nofollow' );
	header( 'Content-Description: File Transfer' );
	header( 'Content-Type: ' . $type );
	header( 'Content-Disposition: ' . ( $inline ? 'inline' : 'attachment' ) . '; filename="' . $name . '";' );
	header( 'Content-Transfer-Encoding: binary' );
	$size  = filesize( $file );
	$start = 0;
	$len   = $size;
	if ( $size > 0 && isset( $_SERVER['HTTP_RANGE'] ) ) {
		$parts = explode( '=', $_SERVER['HTTP_RANGE'], 2 );
		$range = isset( $parts[1] ) ? $parts[1] : '';
		$ok    = false === strpos( $range, ',' );
		$end   = $size - 1;
		if ( $ok && 0 === strpos( $range, '-' ) ) {
			$n     = (int) substr( $range, 1 );
			$start = max( 0, $size - $n );
			$last  = $end;
			$ok    = is_numeric( substr( $range, 1 ) ) && $n > 0;
		} elseif ( $ok ) {
			$pair  = explode( '-', $range );
			$start = isset( $pair[0] ) && is_numeric( trim( $pair[0] ) ) ? (int) $pair[0] : 0;
			$last  = isset( $pair[1] ) && is_numeric( trim( $pair[1] ) ) ? (int) $pair[1] : $size;
			$last  = min( $last, $end );
			$ok    = $start <= $last && $start <= $end;
		}
		if ( ! $ok ) {
			status_header( 416 );
			header( 'Content-Range: bytes 0-' . $end . '/' . $size );
			exit;
		}
		status_header( 206 );
		$len = $last - $start + 1;
		header( 'Accept-Ranges: 0-' . $size );
		header( 'Content-Range: bytes ' . $start . '-' . $last . '/' . $size );
	}
	if ( $size > 0 ) {
		header( 'Content-Length: ' . $len );
	}
	$handle = fopen( $file, 'rb' );
	fseek( $handle, $start );
	if ( $len > 0 ) {
		echo fread( $handle, $len ); // phpcs:ignore WordPress.Security.EscapeOutput
	}
	exit;
}

// Before redirect_canonical(): the stylesheet, a map of ext_n entries, a 301
// for page 1, a 410, a redirect off the site, core's rule's stand-in, and the
// 404 page for any other map.
add_action(
	'template_redirect',
	function () {
		global $wp_query;
		if ( get_query_var( 'ext_style' ) ) {
			header( 'X-Robots-Tag: noindex, follow' );
			header( 'Content-Type: text/css; charset=UTF-8' );
			header( 'Pragma: public' );
			header( 'Cache-Control: max-age=2592000' );
			echo "body{color:#000}\n";
			exit;
		}
		$file = get_query_var( 'ext_file' );
		if ( '' !== $file ) {
			hyscribe_test_download( $file );
			return;
		}
		$map = get_query_var( 'ext_map' );
		$n   = get_query_var( 'ext_n' );
		if ( '' === $map ) {
			return;
		}
		if ( '1' === $n ) {
			wp_safe_redirect( "/ext-$map.xml", 301, 'HyScribe Test' );
			exit;
		}
		switch ( $map ) {
			case 'list':
				header( 'X-Robots-Tag: noindex, follow' );
				header( 'Content-Type: text/xml; charset=UTF-8' );
				echo '<?xml version="1.0" encoding="UTF-8"?><list n="' . (int) $n . '"/>' . "\n";
				exit;
			case 'gone':
				status_header( 410 );
				exit;
			case 'away':
				wp_safe_redirect( 'http://example.test/away', 302 );
				exit;
			// The `redirect-` maps: where the extension's `[http] redirect_hosts`
			// approve the location, `wp_redirect()` sends it, else the safe one.
			case 'redirect-pay':
				wp_redirect( 'https://pay.example.com/x?a=1', 302 );
				exit;
			case 'redirect-pattern':
				wp_redirect( 'https://x.auth.example.org/p', 302 );
				exit;
			case 'redirect-http':
				wp_safe_redirect( 'http://pay.example.com/x', 302 );
				exit;
			case 'redirect-port':
				wp_safe_redirect( 'https://pay.example.com:8443/x', 302 );
				exit;
			case 'redirect-other':
				wp_safe_redirect( 'https://evil.example.net/x', 302 );
				exit;
			case 'redirect-space':
				wp_safe_redirect( 'https://pay.example.com/a b', 302 );
				exit;
			case 'redirect-user':
				wp_safe_redirect( 'https://pay.example.com@evil.example.net/x', 302 );
				exit;
			case 'core':
				echo 'core';
				exit;
			case 'keep':
				status_header( 200 );
				echo 'keep';
				exit;
		}
		$wp_query->set_404();
		status_header( 404 );
	},
	1
);

// The request's context on template_redirect, before the template, as
// maintenance mode and sitemap plugins read it: `ext_ctx` is `maint` for a
// visitor's maintenance page, `map` for a sitemap, anything else for the
// context, a line each.
add_action(
	'template_redirect',
	function () {
		$ctx = get_query_var( 'ext_ctx' );
		if ( '' === $ctx ) {
			return;
		}
		$uri = wp_unslash( $_SERVER['REQUEST_URI'] );
		if ( 'maint' === $ctx ) {
			if ( is_user_logged_in() ) {
				return;
			}
			status_header( 503 );
			header( 'Content-Type: text/html; charset=UTF-8' );
			echo '<h1>Under maintenance</h1><p>' . esc_html( $uri ) . "</p>\n";
			exit;
		}
		status_header( 200 );
		if ( 'map' === $ctx ) {
			header( 'Content-Type: text/xml; charset=UTF-8' );
			echo '<?xml version="1.0" encoding="UTF-8"?><urlset lang="' . get_locale() . '"><url><loc>' . home_url( '/' ) . "</loc></url></urlset>\n";
			exit;
		}
		header( 'Content-Type: text/plain; charset=UTF-8' );
		if ( 'types' === $ctx ) {
			echo hyscribe_test_types();
			exit;
		}
		if ( 'names' === $ctx ) {
			echo hyscribe_test_names();
			exit;
		}
		$lines = array( "REQUEST_URI=$uri", 'get_locale=' . get_locale() );
		foreach ( array( 'is_front_page', 'is_home', 'is_singular', 'is_single', 'is_page', 'is_archive', 'is_category', 'is_search', 'is_404', 'is_feed', 'is_embed', 'in_the_loop' ) as $tag ) {
			$lines[] = $tag . '=' . var_export( $tag(), true );
		}
		$lines[] = 'get_the_ID=' . var_export( get_the_ID(), true );
		$lines[] = 'get_queried_object_id=' . get_queried_object_id();
		echo implode( "\n", $lines ) . "\n";
		exit;
	},
	1
);

// While `ext_hooks` is `modules`: script modules registered and enqueued, a
// classic script naming some in `module_dependencies`, and a module of core's.
function hyscribe_test_modules() {
	$js = plugins_url( 'js/', __FILE__ );
	wp_register_script_module( 'ext/base', $js . 'base.js', array(), '1.0' );
	wp_register_script_module( 'ext/base', $js . 'other.js', array(), '9.0' );
	wp_register_script_module(
		'ext/view',
		$js . 'view.js',
		array( 'ext/base', array( 'id' => 'ext/lazy', 'import' => 'dynamic' ), '@wordpress/interactivity' ),
		'2.0',
		array( 'fetchpriority' => 'high' )
	);
	wp_register_script_module( 'ext/lazy', $js . 'lazy.js', array(), false );
	wp_register_script_module( 'ext/bare', $js . 'bare.js', array(), null );
	wp_register_script_module(
		'ext/footer',
		$js . 'footer.js',
		array( 'ext/bare' ),
		'3.0',
		array(
			'in_footer'     => true,
			'fetchpriority' => 'low',
		)
	);
	wp_register_script_module( 'ext/broken', $js . 'broken.js', array( 'ext/nowhere' ) );
	wp_register_script_module( 'ext/alias', '' );
	wp_register_script( 'ext-classic', $js . 'classic.js', array(), '1.0' );
	wp_script_add_data( 'ext-classic', 'module_dependencies', array( 'ext/lazy', array( 'id' => 'ext/bare' ), 'ext/missing', 7 ) );
	wp_enqueue_script( 'ext-classic' );
	foreach ( array( 'ext/view', 'ext/footer', 'ext/broken', 'ext/alias', 'ext/unknown', '@wordpress/a11y' ) as $id ) {
		wp_enqueue_script_module( $id );
	}
}

// While `ext_hooks` is `interactivity`: a module importing the Interactivity
// API, enqueued, a configuration seeded and a filter on the module's data. The
// `hyscribe-test/live` block seeds the state and prints directives.
function hyscribe_test_interactivity() {
	wp_register_script_module( 'ext/live', plugins_url( 'js/', __FILE__ ) . 'live.js', array( '@wordpress/interactivity' ), '1.0' );
	wp_enqueue_script_module( 'ext/live' );
	wp_interactivity_config( 'hyscribe-test/cart', array( 'url' => '/cart/', 'labels' => array( 'empty' => 'None', 'full' => 'Some' ) ) );
	wp_interactivity_config( 'hyscribe-test/cart', array( 'labels' => array( 'full' => 'Many' ) ) );
	if ( 'interactivity-visitor' === get_option( 'ext_hooks' ) ) {
		wp_interactivity_state( 'hyscribe-test/visitor', array( 'who' => isset( $_COOKIE['ext_pref'] ) ? $_COOKIE['ext_pref'] : 'guest' ) );
	}
}

add_filter(
	'script_module_data_ext/live',
	function ( $data ) {
		$data['who'] = 'everyone';
		return $data;
	}
);

// The conditional tags naming a post or a term, a line each: a number, a
// text or a list (`a|b`) names them.
function hyscribe_test_names() {
	$tags  = array(
		array( 'is_single', array( 951 ) ),
		array( 'is_single', array( '951' ) ),
		array( 'is_single', array( 'blue-shirt' ) ),
		array( 'is_single', array( 'Blue Shirt' ) ),
		array( 'is_single', array( 952 ) ),
		array( 'is_single', array( array( 'red-hat', 'blue-shirt' ) ) ),
		array( 'is_single', array( array() ) ),
		array( 'is_single', array( '0' ) ),
		array( 'is_page', array( 958 ) ),
		array( 'is_page', array( 'ext-shop' ) ),
		array( 'is_page', array( 'Shop' ) ),
		array( 'is_page', array( 959 ) ),
		array( 'is_page', array( array( 'about', 'Shop' ) ) ),
		array( 'is_category', array( 1 ) ),
		array( 'is_category', array( 'uncategorized' ) ),
		array( 'is_category', array( 'Uncategorized' ) ),
		array( 'is_category', array( 2 ) ),
		array( 'is_category', array( array( 'news', 'uncategorized' ) ) ),
		array( 'is_tax', array( 'ext_product_cat', 'shirts' ) ),
		array( 'is_tax', array( 'ext_product_cat', 'Shirts' ) ),
		array( 'is_tax', array( 'ext_product_cat', 952 ) ),
		array( 'is_tax', array( 'ext_product_cat', 951 ) ),
		array( 'is_tax', array( 'ext_product_cat', 'clothing' ) ),
		array( 'is_tax', array( 'ext_product_cat', array( 'clothing', 'shirts' ) ) ),
		array( 'is_tax', array( 'ext_product_cat', '0' ) ),
		array( 'is_tax', array( 'ext_product_tag', 'blue' ) ),
		array( 'is_tax', array( 'ext_product_tag', 'Blue' ) ),
		array( 'is_tax', array( 'ext_product_cat', 'blue' ) ),
		array( 'is_tax', array( array( 'ext_product_cat', 'ext_product_tag' ), 'blue' ) ),
		array( 'is_tax', array( 'post_format', 'post-format-aside' ) ),
		array( 'is_tax', array( 'post_format', 960 ) ),
		array( 'is_tax', array( 'post_format', 'post-format-gallery' ) ),
		array( 'is_page', array( 'ext-shop/' ) ),
		array( 'is_page', array( 'ext-shop/x' ) ),
		array( 'is_page', array( array( 'x', 'ext-shop/' ) ) ),
		array( 'is_single', array( 'guide/intro' ) ),
		array( 'is_single', array( 'intro/' ) ),
		array( 'is_single', array( 'guide/wip' ) ),
		array( 'is_single', array( 'other/intro' ) ),
	);
	$lines = array();
	foreach ( $tags as $tag ) {
		$shown   = array_map(
			function ( $arg ) {
				return is_array( $arg ) ? '[' . implode( '|', $arg ) . ']' : $arg;
			},
			$tag[1]
		);
		$lines[] = $tag[0] . '(' . implode( ',', $shown ) . ')=' . var_export( call_user_func_array( $tag[0], $tag[1] ), true );
	}
	return implode( "\n", $lines ) . "\n";
}

// The conditional tags and links of the shop's types, a line each.
function hyscribe_test_types() {
	$tags = array(
		array( 'is_singular', array() ),
		array( 'is_singular', array( 'ext_product' ) ),
		array( 'is_singular', array( 'post' ) ),
		array( 'is_single', array() ),
		array( 'is_page', array() ),
		array( 'is_archive', array() ),
		array( 'is_home', array() ),
		array( 'is_404', array() ),
		array( 'is_feed', array() ),
		array( 'is_post_type_archive', array() ),
		array( 'is_post_type_archive', array( 'ext_product' ) ),
		array( 'is_post_type_archive', array( 'ext_gadget' ) ),
		array( 'is_tax', array() ),
		array( 'is_tax', array( 'ext_product_cat' ) ),
		array( 'is_tax', array( 'ext_product_tag' ) ),
		array( 'is_tax', array( 'post_format' ) ),
		array( 'is_tax', array( 'category' ) ),
		array( 'is_category', array() ),
	);
	// A term named of the post format archive, which the names variant covers too.
	if ( is_tax( 'post_format' ) ) {
		$tags[] = array( 'is_tax', array( 'post_format', 'post-format-aside' ) );
	}
	$lines = array();
	foreach ( $tags as $tag ) {
		$lines[] = $tag[0] . '(' . implode( ',', $tag[1] ) . ')=' . var_export( call_user_func_array( $tag[0], $tag[1] ), true );
	}
	$lines[] = 'get_queried_object_id=' . get_queried_object_id();
	$link    = function ( $link ) {
		return is_string( $link ) ? $link : 'false';
	};
	foreach ( array( 951, 952, 953, 960, 962, 1 ) as $id ) {
		$lines[] = "get_permalink($id)=" . $link( get_permalink( $id ) );
	}
	foreach ( array( array( 951, 'ext_product_cat' ), array( 952, 'ext_product_cat' ), array( 953, 'ext_product_tag' ) ) as $term ) {
		$lines[] = "get_term_link($term[0],$term[1])=" . $link( get_term_link( $term[0], $term[1] ) );
	}
	foreach ( array( 'ext_product', 'ext_gadget', 'ext_none' ) as $type ) {
		$lines[] = "get_post_type_archive_link($type)=" . $link( get_post_type_archive_link( $type ) );
	}
	return implode( "\n", $lines ) . "\n";
}

// After redirect_canonical(): ext_late, but for the values answered at 99,
// at 100, before core's random redirect WP::main() adds at 100, and at 101.
foreach ( array( 20 => 'late', 99 => '99', 100 => '100', 101 => '101' ) as $priority => $body ) {
	add_action(
		'template_redirect',
		function () use ( $priority, $body ) {
			$late = (string) get_query_var( 'ext_late' );
			$at   = in_array( $late, array( '99', '100', '101' ), true ) ? $late === $body : 20 === $priority;
			if ( $late && $at ) {
				header( 'Content-Type: text/plain; charset=UTF-8' );
				echo $body;
				exit;
			}
		},
		$priority
	);
}

// The links and the reads of posts, terms and users the extension answers
// (SDK 0.6), a line each, over reference/reads/content.sql: `ext_reads`
// names the group. A WP_Error prints as false, as the host answers it; a
// term or a user prints the fields the host reads.
add_filter(
	'query_vars',
	function ( $vars ) {
		$vars[] = 'ext_reads';
		return $vars;
	}
);

function hyscribe_test_terms( $terms ) {
	if ( ! is_array( $terms ) ) {
		return false;
	}
	return array_map(
		function ( $term ) {
			if ( ! $term instanceof WP_Term ) {
				return $term;
			}
			return array(
				'term_id'     => $term->term_id,
				'name'        => $term->name,
				'slug'        => $term->slug,
				'taxonomy'    => $term->taxonomy,
				'description' => $term->description,
				'parent'      => $term->parent,
				'count'       => $term->count,
			);
		},
		$terms
	);
}

function hyscribe_test_users( $args ) {
	return array_map(
		function ( $user ) {
			return array(
				'ID'            => $user->ID,
				'display_name'  => $user->display_name,
				'user_nicename' => $user->user_nicename,
				'user_url'      => $user->user_url,
			);
		},
		get_users( $args )
	);
}

function hyscribe_test_ids( $args ) {
	$query = new WP_Query( $args + array( 'fields' => 'ids' ) );
	return $query->posts;
}

/**
 * The arguments of a `get_terms()` call of the `terms` group: the categories
 * (or the taxonomy given), empty ones too, at most ten, with `more`.
 */
function hyscribe_test_term_args( $more ) {
	return array_merge(
		array(
			'taxonomy'   => 'category',
			'hide_empty' => false,
			'number'     => 10,
		),
		$more
	);
}

/**
 * The IDs of the posts of a query as full posts: a single post's status is
 * checked after the posts are read, which `fields` of `ids` skips.
 */
function hyscribe_test_found( $args ) {
	$query = new WP_Query( $args );
	return wp_list_pluck( $query->posts, 'ID' );
}

function hyscribe_test_reads( $group ) {
	$term_link = function ( $id, $taxonomy ) {
		$link = get_term_link( $id, $taxonomy );
		return is_wp_error( $link ) ? false : $link;
	};
	$term      = function ( $id, $taxonomy ) {
		$term = get_term( $id, $taxonomy );
		return $term instanceof WP_Term ? hyscribe_test_terms( array( $term ) )[0] : null;
	};
	$listed    = function ( $args ) {
		return hyscribe_test_terms( get_terms( $args ) );
	};
	if ( preg_match( '/^content-(\d+)$/', $group, $matches ) ) {
		return array( 'content' => hyscribe_test_the_content( (int) $matches[1] ) );
	}
	if ( preg_match( '/^url-(\d+)$/', $group, $matches ) ) {
		return array( 'url' => url_to_postid( get_permalink( (int) $matches[1] ) ) );
	}
	if ( preg_match( '/^attachment-(\d+)$/', $group, $matches ) ) {
		return hyscribe_test_attachment( (int) $matches[1] );
	}
	if ( preg_match( '/^thumbnail-(\d+)$/', $group, $matches ) ) {
		return array( 'thumbnail' => (int) get_post_thumbnail_id( (int) $matches[1] ) );
	}
	if ( 'attachment-urls' === $group ) {
		$uploads = 'http://127.0.0.1:8081/wp-content/uploads/2026/11/';
		$urls    = array(
			'full'    => $uploads . 'photo.jpg',
			'https'   => str_replace( 'http:', 'https:', $uploads ) . 'photo.jpg',
			'sized'   => $uploads . 'photo-300x200.jpg',
			'path'    => '2026/11/PHOTO.JPG',
			'exact'   => '2026/11/photo.jpg',
			'pdf'     => $uploads . 'paper.pdf',
			'elsewhere' => 'http://other.test/wp-content/uploads/2026/11/photo.jpg',
			'empty'   => '',
		);
		return array_map( 'attachment_url_to_postid', $urls );
	}
	if ( preg_match( '/^post-(\d+)$/', $group, $matches ) ) {
		$id = (int) $matches[1];
		return array(
			'title_attribute' => the_title_attribute(
				array(
					'post' => $id,
					'echo' => false,
				)
			),
			'title'           => get_post_field( 'post_title', $id ),
			'excerpt'         => get_post_field( 'post_excerpt', $id ),
			'name'            => get_post_field( 'post_name', $id ),
			'mime_type'       => get_post_field( 'post_mime_type', $id ),
			'date'            => get_post_field( 'post_date', $id ),
			'date_gmt'        => get_post_field( 'post_date_gmt', $id ),
			'modified'        => get_post_field( 'post_modified', $id ),
			'modified_gmt'    => get_post_field( 'post_modified_gmt', $id ),
		);
	}
	if ( 'balance' === $group ) {
		return array(
			'open'    => force_balance_tags( '<div><p>a<b>b' ),
			'stray'   => force_balance_tags( 'a</p>b</div>' ),
			'nested'  => force_balance_tags( '<ul><li>a<li>b</ul>' ),
			'single'  => force_balance_tags( '<p>a<br>b<img src="x">' ),
			'comment' => force_balance_tags( '< !-- x --><b>1 < 2' ),
		);
	}
	if ( 'sidebars' === $group ) {
		$keys = array( 'name', 'id', 'class', 'before_widget', 'after_widget', 'before_title', 'after_title', 'before_sidebar', 'after_sidebar' );
		$all  = array();
		foreach ( $GLOBALS['wp_registered_sidebars'] as $id => $sidebar ) {
			foreach ( $keys as $key ) {
				$all[ $id ][ $key ] = $sidebar[ $key ];
			}
		}
		return array( 'sidebars' => $all );
	}
	if ( 'urls' === $group ) {
		$urls = array(
			'p'             => 'http://127.0.0.1:8081/?p=1',
			'page_id'       => 'http://127.0.0.1:8081/?page_id=2',
			'no_post'       => 'http://127.0.0.1:8081/?p=999',
			'attachment_id' => 'http://127.0.0.1:8081/?x=1&attachment_id=5',
			'zero'          => 'http://127.0.0.1:8081/?p=0',
			'name'          => 'http://127.0.0.1:8081/hello-world/',
			'unslashed'     => 'http://127.0.0.1:8081/hello-world',
			'www'           => 'http://www.127.0.0.1:8081/hello-world/',
			'https'         => 'https://127.0.0.1:8081/hello-world/#comments',
			'relative'      => '/hello-world/',
			'other_host'    => 'http://other.test/hello-world/',
			'page'          => 'http://127.0.0.1:8081/sample-page/',
			'index'         => 'http://127.0.0.1:8081/index.php/hello-world/',
			'feed'          => 'http://127.0.0.1:8081/hello-world/feed/',
			'paged'         => 'http://127.0.0.1:8081/hello-world/2/',
			'embed'         => 'http://127.0.0.1:8081/hello-world/embed/',
			'category'      => 'http://127.0.0.1:8081/category/uncategorized/',
			'draft_page'    => 'http://127.0.0.1:8081/privacy-policy/',
			'classic'       => 'http://127.0.0.1:8081/classic/?replytocom=1',
			'private'       => 'http://127.0.0.1:8081/hidden/',
			'parent'        => 'http://127.0.0.1:8081/above-page/',
			'child'         => 'http://127.0.0.1:8081/above-page/below-page/',
			'child_alone'   => 'http://127.0.0.1:8081/below-page/',
			'missing'       => 'http://127.0.0.1:8081/nope/',
			'month'         => 'http://127.0.0.1:8081/2026/11/',
			'home'          => 'http://127.0.0.1:8081/',
			'search'        => 'http://127.0.0.1:8081/?s=hello',
			'attachment'    => 'http://127.0.0.1:8081/classic/photo/',
			'hidden_image'  => 'http://127.0.0.1:8081/hidden/hidden-image/',
		);
		return array_map( 'url_to_postid', $urls );
	}
	// The taxonomies the extension's manifest reads, as the host lists them.
	$readable = function ( $taxonomies ) {
		$own = array( 'ext_kind', 'ext_kind_named_far_too_long_for_wp', 'ext_product_cat', 'ext_product_tag', 'ext_cat_plain', 'ext_cat_off', 'ext_flat_path', 'ext_cat', 'ext_tally', 'ext_tally_set', 'ext_odd' );
		return array_intersect_key( $taxonomies, array_flip( array_merge( array( 'category', 'post_tag' ), $own ) ) );
	};
	$taxonomy = function ( $taxonomy ) {
		return $taxonomy instanceof WP_Taxonomy ? array(
			'name'               => $taxonomy->name,
			'label'              => $taxonomy->label,
			'singular_name'      => $taxonomy->labels->singular_name,
			'object_type'        => $taxonomy->object_type,
			'hierarchical'       => $taxonomy->hierarchical,
			'publicly_queryable' => $taxonomy->publicly_queryable,
			'_builtin'           => $taxonomy->_builtin,
		) : false;
	};
	$object = function ( $type ) {
		return $type instanceof WP_Post_Type ? array(
			'name'                => $type->name,
			'label'               => $type->label,
			'public'              => $type->public,
			'publicly_queryable'  => $type->publicly_queryable,
			'hierarchical'        => $type->hierarchical,
			'exclude_from_search' => $type->exclude_from_search,
			'_builtin'            => $type->_builtin,
		) : false;
	};
	$by = function ( $field, $value, $taxonomy ) {
		$term = get_term_by( $field, $value, $taxonomy );
		return $term instanceof WP_Term ? hyscribe_test_terms( array( $term ) )[0] : false;
	};
	switch ( $group ) {
		case 'taxonomies':
			return array(
				'exists'       => taxonomy_exists( 'category' ),
				'tag'          => $taxonomy( get_taxonomy( 'post_tag' ) ),
				'all'          => $readable( get_taxonomies() ),
				'hierarchical' => $readable( get_taxonomies( array( 'hierarchical' => true ) ) ),
				'builtin'      => array_map(
					$taxonomy,
					$readable(
						get_taxonomies(
							array(
								'_builtin'    => true,
								'object_type' => array( 'post' ),
							),
							'objects'
						)
					)
				),
				'own'          => $taxonomy( get_taxonomy( 'ext_product_cat' ) ),
				'own_exists'   => taxonomy_exists( 'ext_product_tag' ),
				'own_by_slug'  => $by( 'slug', 'child', 'ext_product_cat' ),
				'of_post'      => array_values( array_intersect( get_object_taxonomies( 'post' ), array( 'category', 'post_tag' ) ) ),
				'of_page'      => array_values( array_intersect( get_object_taxonomies( 'page' ), array( 'category', 'post_tag' ) ) ),
				'of_product'   => array_values( array_intersect( get_object_taxonomies( 'ext_product' ), array( 'ext_product_cat', 'ext_product_tag', 'ext_cat_plain', 'ext_cat_off', 'ext_flat_path' ) ) ),
				'by_slug'      => $by( 'slug', 'child', 'category' ),
				'by_slug_up'   => $by( 'slug', 'CHILD', 'category' ),
				'by_slug_pad'  => $by( 'slug', 'Child ', 'category' ),
				'by_slug_none' => $by( 'slug', '', 'category' ),
				'by_name'      => $by( 'name', 'Child', 'category' ),
				'by_name_low'  => $by( 'name', 'child', 'category' ),
				'by_name_up'   => $by( 'name', 'ALPHA', 'post_tag' ),
				'by_name_spc'  => $by( 'name', 'Nope', 'category' ),
				'by_name_kind' => $by( 'name', 'alpha', 'category' ),
				'by_name_none' => $by( 'name', '', 'category' ),
				'by_id'        => $by( 'id', 821, 'post_tag' ),
				'by_id_up'     => $by( 'ID', 821, 'post_tag' ),
				'by_term_id'   => $by( 'term_id', 812, 'category' ),
				'unknown'      => $by( 'nope', 812, 'category' ),
				'field_case'   => $by( 'Slug', 'child', 'category' ),
				'field_case_id' => $by( 'Id', 812, 'category' ),
				'other_kind'   => $by( 'id', 821, 'category' ),
				'no_term'      => $by( 'slug', 'nope', 'category' ),
				'included'     => $listed(
					array(
						'taxonomy'   => 'post_tag',
						'hide_empty' => false,
						'number'     => 10,
						'include'    => array( 822, 821 ),
						'orderby'    => 'include',
					)
				),
			);
		// What the manifest does not let it read: the host refuses each of
		// these, a taxonomy that is none as one that is not named, so that
		// no answer shows which taxonomies a site has.
		case 'taxonomies-private':
			return array(
				'exists'        => taxonomy_exists( 'nav_menu' ),
				'object'        => $taxonomy( get_taxonomy( 'nav_menu' ) ),
				'by_slug'       => $by( 'slug', 'a', 'nav_menu' ),
				'terms'         => $listed( array( 'taxonomy' => 'nav_menu' ) ),
				'none_exists'   => taxonomy_exists( 'nope' ),
				'none_object'   => $taxonomy( get_taxonomy( 'nope' ) ),
				'none_by_slug'  => $by( 'slug', 'child', 'nope' ),
			);
		// The post types the manifest reads, as the host lists them.
		case 'types':
			// The two types the extension registers in `init` outside the catalog state.
			if ( ! get_option( 'ext_catalog' ) ) {
				register_post_type( 'ext_item', array( 'public' => true ) );
				register_post_type( 'ext_note', array( 'supports' => array( 'title', 'editor', 'revisions' ) ) );
			}
			$types  = function ( $types ) {
				$own = array( 'ext_item', 'ext_note', 'ext_item_named_too_long', 'ext_stored', 'ext_limited', 'ext_product', 'ext_gadget', 'ext_doc', 'ext_coupon' );
				return array_intersect_key( $types, array_flip( array_merge( array( 'post', 'page', 'attachment' ), $own ) ) );
			};
			return array(
				'all'          => $types( get_post_types() ),
				'public'       => $types( get_post_types( array( 'public' => true ) ) ),
				'hierarchical' => $types( get_post_types( array( 'hierarchical' => true ) ) ),
				'builtin'      => $types( get_post_types( array( '_builtin' => true, 'public' => true ) ) ),
				'own'          => $types( get_post_types( array( '_builtin' => false ) ) ),
				'searchable'   => $types( get_post_types( array( 'exclude_from_search' => false ) ) ),
				'queryable'    => $types( get_post_types( array( 'publicly_queryable' => true, '_builtin' => false ) ) ),
				'objects'      => array_map( $object, $types( get_post_types( array( '_builtin' => true ), 'objects' ) ) ),
				'own_objects'  => array_map( $object, $types( get_post_types( array( '_builtin' => false ), 'objects' ) ) ),
				'post'         => $object( get_post_type_object( 'post' ) ),
				'page'         => $object( get_post_type_object( 'page' ) ),
				'attachment'   => $object( get_post_type_object( 'attachment' ) ),
				'product'      => $object( get_post_type_object( 'ext_product' ) ),
				'gadget'       => $object( get_post_type_object( 'ext_gadget' ) ),
				'doc'          => $object( get_post_type_object( 'ext_doc' ) ),
				'item'         => $object( get_post_type_object( 'ext_item' ) ),
				'note'         => $object( get_post_type_object( 'ext_note' ) ),
				'none_match'   => $types( get_post_types( array( 'public' => false, 'hierarchical' => true ) ) ),
			);
		// What the manifest does not let it read, told as nothing.
		case 'types-private':
			return array(
				'nav'  => $object( get_post_type_object( 'nav_menu_item' ) ),
				'none' => $object( get_post_type_object( 'nope' ) ),
			);
		case 'capabilities':
			return array(
				'admin'          => user_can( 1, 'manage_options' ),
				'administrator'  => user_can( 1, 'administrator' ),
				'upper'          => user_can( 1, 'MANAGE_OPTIONS' ),
				'author'         => user_can( 801, 'manage_options' ),
				'writes'         => user_can( 801, 'edit_posts' ),
				'reader'         => user_can( 802, 'edit_posts' ),
				'reads'          => user_can( 802, 'read' ),
				'editor'         => user_can( 803, 'manage_options' ),
				'editor_others'  => user_can( 803, 'edit_others_posts' ),
				'no_user'        => user_can( 999, 'read' ),
				'user_zero'      => user_can( 0, 'read' ),
				'own_post'       => user_can( 801, 'edit_post', 831 ),
				'others_post'    => user_can( 802, 'edit_post', 831 ),
				'admin_post'     => user_can( 1, 'delete_post', 831 ),
				'editor_edit'    => user_can( 803, 'edit_post', 831 ),
				'editor_delete'  => user_can( 803, 'delete_post', 831 ),
				'editor_publish' => user_can( 803, 'publish_post', 831 ),
				'editor_page'    => user_can( 803, 'edit_page', 834 ),
				'author_page'    => user_can( 801, 'edit_page', 834 ),
				'author_delete'  => user_can( 801, 'delete_post', 831 ),
				'author_admins'  => user_can( 801, 'edit_post', 832 ),
				'reader_read'    => user_can( 802, 'read_post', 831 ),
				'reader_delete'  => user_can( 802, 'delete_post', 831 ),
				'no_user_post'   => user_can( 999, 'edit_post', 831 ),
				'no_post'        => user_can( 1, 'edit_post', 999 ),
				'no_post_delete' => user_can( 1, 'delete_post', 999 ),
				'no_post_read'   => user_can( 802, 'read_post', 999 ),
				'edit_user'      => user_can( 1, 'edit_user', 801 ),
				'edit_self'      => user_can( 801, 'edit_user', 801 ),
				'edit_other'     => user_can( 801, 'edit_user', 802 ),
				'editor_user'    => user_can( 803, 'edit_user', 802 ),
				'delete_user'    => user_can( 1, 'delete_user', 802 ),
				'delete_self'    => user_can( 801, 'delete_user', 801 ),
				'promote_user'   => user_can( 1, 'promote_user', 802 ),
				'promote_author' => user_can( 801, 'promote_user', 802 ),
				'edit_no_user'   => user_can( 1, 'edit_user', 999 ),
			);
		// What PHP answers true and the host does not tell an extension: a
		// post a visitor does not see, and the user's own words for it.
		case 'capabilities-hidden':
			return array(
				'draft'     => user_can( 1, 'edit_post', 3 ),
				'private'   => user_can( 1, 'read_post', 833 ),
				'own_secret' => user_can( 801, 'edit_post', 833 ),
			);
		case 'links':
			return array(
				'post'       => get_permalink( 1 ),
				'page'       => get_permalink( 2 ),
				'draft'      => get_permalink( 3 ),
				'written'    => get_permalink( 831 ),
				'protected'  => get_permalink( 832 ),
				'private'    => get_permalink( 833 ),
				'parent'     => get_permalink( 834 ),
				'child'      => get_permalink( 835 ),
				'no_post'    => get_permalink( 999 ),
				'category'   => $term_link( 1, 'category' ),
				'nested'     => $term_link( 812, 'category' ),
				'tag'        => $term_link( 821, 'post_tag' ),
				'other_kind' => $term_link( 821, 'category' ),
				'no_term'    => $term_link( 999, 'category' ),
				'author'     => get_author_posts_url( 1 ),
				'writer'     => get_author_posts_url( 801 ),
				'reader'     => get_author_posts_url( 802 ),
				'search'     => get_search_link( 'hello world' ),
				'search_raw' => get_search_link( 'a b/c & d' ),
			);
		case 'posts':
			return array(
				'status_post'  => get_post_field( 'comment_status', 1 ),
				'count_post'   => get_post_field( 'comment_count', 1 ),
				'status_page'  => get_post_field( 'comment_status', 2 ),
				'count_page'   => get_post_field( 'comment_count', 2 ),
				'count_more'   => get_post_field( 'comment_count', 831 ),
				'status_none'  => get_post_field( 'comment_status', 999 ),
				'count_none'   => get_post_field( 'comment_count', 999 ),
				'protected'    => hyscribe_test_ids( array( 'has_password' => true ) ),
				'open'         => hyscribe_test_ids( array( 'has_password' => false ) ),
				'either'       => hyscribe_test_ids( array( 'has_password' => null ) ),
				'pages_locked' => hyscribe_test_ids(
					array(
						'has_password' => 1,
						'post_type'    => 'page',
					)
				),
				'in'           => hyscribe_test_ids( array( 'post__in' => array( 831, 1, 832, 999 ) ) ),
				'in_ordered'   => hyscribe_test_ids(
					array(
						'post__in' => array( 832, 1, 831 ),
						'orderby'  => 'post__in',
					)
				),
				'not_in'       => hyscribe_test_ids( array( 'post__not_in' => array( 831, 1 ) ) ),
				'parent'       => hyscribe_test_ids(
					array(
						'post_type'   => 'page',
						'post_parent' => 834,
					)
				),
				'top'          => hyscribe_test_ids(
					array(
						'post_type'   => 'page',
						'post_parent' => '0',
					)
				),
				'parent_in'    => hyscribe_test_ids(
					array(
						'post_type'       => 'page',
						'post_parent__in' => array( 834, 0 ),
					)
				),
				'parent_out'   => hyscribe_test_ids(
					array(
						'post_type'           => 'page',
						'post_parent__not_in' => array( 834 ),
					)
				),
				'author_in'    => hyscribe_test_ids( array( 'author__in' => array( 801, 1 ) ) ),
				'author_out'   => hyscribe_test_ids( array( 'author__not_in' => array( 801 ) ) ),
				'names'        => hyscribe_test_ids( array( 'post_name__in' => array( 'written', 'protected', 'nothing' ) ) ),
				'cat_in'       => hyscribe_test_ids( array( 'category__in' => array( 811, 812 ) ) ),
				'cat_out'      => hyscribe_test_ids( array( 'category__not_in' => array( 811 ) ) ),
				'tag_in'       => hyscribe_test_ids( array( 'tag__in' => array( 821, 822 ) ) ),
				'tag_out'      => hyscribe_test_ids( array( 'tag__not_in' => array( 821 ) ) ),
				'tax_children' => hyscribe_test_ids(
					array(
						'tax_query' => array(
							array(
								'taxonomy' => 'category',
								'terms'    => array( 811 ),
							),
						),
					)
				),
				'tax_flat'     => hyscribe_test_ids(
					array(
						'tax_query' => array(
							array(
								'taxonomy'         => 'category',
								'terms'            => array( 811 ),
								'include_children' => false,
							),
						),
					)
				),
				'tax_both'     => hyscribe_test_ids(
					array(
						'tax_query' => array(
							'relation' => 'AND',
							'a'        => array(
								'taxonomy' => 'category',
								'terms'    => array( 812 ),
							),
							'b'        => array(
								'taxonomy' => 'post_tag',
								'terms'    => array( 821 ),
								'operator' => 'NOT IN',
							),
						),
					)
				),
				'single'         => hyscribe_test_found( array( 'p' => 831 ) ),
				'single_text'    => hyscribe_test_found( array( 'p' => '831' ) ),
				'single_page'    => hyscribe_test_found( array( 'p' => 834 ) ),
				'single_typed'   => hyscribe_test_found(
					array(
						'p'         => 834,
						'post_type' => 'page',
					)
				),
				'single_locked'  => hyscribe_test_found( array( 'p' => 832 ) ),
				'single_private' => hyscribe_test_found( array( 'p' => 833 ) ),
				'single_asked'   => hyscribe_test_found(
					array(
						'p'           => 833,
						'post_status' => 'private',
					)
				),
				'single_paged'   => hyscribe_test_found(
					array(
						'p'              => 831,
						'posts_per_page' => 1,
						'nopaging'       => false,
					)
				),
				'single_none'    => hyscribe_test_found( array( 'p' => 999 ) ),
				'single_zero'    => hyscribe_test_found( array( 'p' => 0 ) ),
				'single_minus'   => hyscribe_test_found( array( 'p' => -4 ) ),
				'single_float'   => hyscribe_test_found( array( 'p' => 831.9 ) ),
				'single_list'    => hyscribe_test_found( array( 'p' => array( 831 ) ) ),
				'search_words'   => hyscribe_test_ids(
					array(
						'post_type' => 'post',
						's'         => 'words',
					)
				),
				'search_locked'  => hyscribe_test_ids(
					array(
						'post_type' => 'post',
						's'         => 'protected',
					)
				),
				'search_pages'   => hyscribe_test_ids(
					array(
						'post_type' => 'page',
						's'         => 'below',
					)
				),
				'search_one'     => hyscribe_test_ids(
					array(
						'post_type' => array( 'post', 'page' ),
						's'         => 'o',
					)
				),
				'search_one_asc' => hyscribe_test_ids(
					array(
						'post_type' => array( 'post', 'page' ),
						's'         => 'o',
						'order'     => 'ASC',
					)
				),
				'search_title'   => hyscribe_test_ids(
					array(
						'post_type' => array( 'post', 'page' ),
						's'         => 'o',
						'orderby'   => 'title',
					)
				),
				'search_by_rank' => hyscribe_test_ids(
					array(
						'post_type' => array( 'post', 'page' ),
						's'         => 'o',
						'orderby'   => 'relevance',
						'order'     => 'ASC',
					)
				),
				'search_two'     => hyscribe_test_ids(
					array(
						'post_type' => 'post',
						's'         => 'hello world',
					)
				),
				'search_left'    => hyscribe_test_ids(
					array(
						'post_type' => 'post',
						's'         => 'welcome -words',
					)
				),
				'search_quoted'  => hyscribe_test_ids(
					array(
						'post_type' => 'post',
						's'         => '"hello world"',
					)
				),
				'search_many'    => hyscribe_test_ids(
					array(
						'post_type' => array( 'post', 'page' ),
						's'         => 'hello world welcome above below',
					)
				),
				'search_empty'   => hyscribe_test_ids(
					array(
						'post_type' => 'post',
						's'         => '',
					)
				),
				'search_zero'    => hyscribe_test_ids(
					array(
						'post_type' => 'post',
						's'         => '0',
					)
				),
				'search_list'    => hyscribe_test_ids(
					array(
						'post_type' => 'post',
						's'         => array( 'words' ),
					)
				),
				'search_paged'   => hyscribe_test_ids(
					array(
						'post_type'      => array( 'post', 'page' ),
						's'              => 'o',
						'posts_per_page' => 2,
						'paged'          => 2,
					)
				),
				'date_month'     => hyscribe_test_ids(
					array(
						'post_type'  => array( 'post', 'page' ),
						'date_query' => array(
							'year'  => 2026,
							'month' => 11,
						),
					)
				),
				'date_day'       => hyscribe_test_ids(
					array(
						'date_query' => array(
							'year'  => '2026',
							'month' => 11,
							'day'   => 3,
						),
					)
				),
				'date_hour'      => hyscribe_test_ids(
					array(
						'post_type'  => array( 'post', 'page' ),
						'date_query' => array( 'hour' => 11 ),
					)
				),
				'date_clock'     => hyscribe_test_ids(
					array(
						'post_type'  => array( 'post', 'page' ),
						'date_query' => array(
							'hour'   => 10,
							'minute' => 0,
						),
					)
				),
				'date_second'    => hyscribe_test_ids(
					array(
						'post_type'  => array( 'post', 'page' ),
						'date_query' => array(
							'minute' => 0,
							'second' => 0,
						),
					)
				),
				'date_list'      => hyscribe_test_ids(
					array(
						'post_type'  => array( 'post', 'page' ),
						'date_query' => array(
							array( 'month' => 11 ),
							array( 'day' => 2 ),
						),
					)
				),
				'date_apart'     => hyscribe_test_ids(
					array(
						'post_type'  => array( 'post', 'page' ),
						'date_query' => array(
							array( 'day' => 2 ),
							array( 'day' => 3 ),
						),
					)
				),
				'date_week'      => hyscribe_test_ids(
					array(
						'post_type'  => array( 'post', 'page' ),
						'date_query' => array( 'week' => 45 ),
					)
				),
				'date_zero'      => hyscribe_test_ids(
					array(
						'date_query' => array( 'year' => 0 ),
					)
				),
				'date_leap'      => hyscribe_test_ids(
					array(
						'date_query' => array(
							'month' => 2,
							'day'   => 29,
						),
					)
				),
				'date_none'      => hyscribe_test_ids(
					array(
						'date_query' => array( 'year' => 2025 ),
					)
				),
			);
		case 'queries':
			$found = function ( $args ) {
				return hyscribe_test_ids( json_decode( $args, true ) );
			};
			return array(
				'tax_any' => $found( '{"tax_query":{"relation":"OR","0":{"taxonomy":"category","terms":[812]},"1":{"taxonomy":"post_tag","terms":[822]}}}' ),
				'tax_any_low' => $found( '{"tax_query":{"relation":"or","0":{"taxonomy":"category","terms":[1]},"1":{"taxonomy":"post_tag","terms":[821]}}}' ),
				'tax_nested' => $found( '{"tax_query":[{"taxonomy":"category","terms":[811]},{"relation":"OR","0":{"taxonomy":"post_tag","terms":[821]},"1":{"taxonomy":"post_tag","terms":[822]}}]}' ),
				'tax_nested_out' => $found( '{"tax_query":{"relation":"OR","0":{"taxonomy":"category","terms":[1]},"1":[{"taxonomy":"category","terms":[811]},{"taxonomy":"post_tag","terms":[821],"operator":"NOT IN"}]}}' ),
				'tax_nested_one' => $found( '{"tax_query":[[{"taxonomy":"category","terms":[811]}]]}' ),
				'tax_slug' => $found( '{"tax_query":[{"taxonomy":"category","field":"slug","terms":"uncategorized"}]}' ),
				'tax_slugs' => $found( '{"tax_query":[{"taxonomy":"category","field":"slug","terms":["uncategorized","nope"]}]}' ),
				'tax_slug_none' => $found( '{"tax_query":[{"taxonomy":"category","field":"slug","terms":["nope"]}]}' ),
				'tax_slug_out' => $found( '{"tax_query":[{"taxonomy":"category","field":"slug","terms":["nope"],"operator":"NOT IN"}]}' ),
				'tax_slug_out_any' => $found( '{"tax_query":{"relation":"OR","0":{"taxonomy":"category","field":"slug","terms":["nope"],"operator":"NOT IN"},"1":{"taxonomy":"post_tag","terms":[821]}}}' ),
				'tax_name' => $found( '{"tax_query":[{"taxonomy":"category","field":"name","terms":"Uncategorized"}]}' ),
				'tax_tt' => $found( '{"tax_query":[{"taxonomy":"post_tag","field":"term_taxonomy_id","terms":[821,822]}]}' ),
				'tax_and' => $found( '{"tax_query":[{"taxonomy":"post_tag","terms":[821,822],"operator":"AND"}]}' ),
				'tax_and_one' => $found( '{"tax_query":[{"taxonomy":"post_tag","terms":[821],"operator":"AND"}]}' ),
				'tax_and_none' => $found( '{"tax_query":[{"taxonomy":"post_tag","terms":[821,999],"operator":"AND"}]}' ),
				'tax_and_tree' => $found( '{"tax_query":[{"taxonomy":"category","terms":[811],"operator":"AND"}]}' ),
				'tax_and_flat' => $found( '{"tax_query":[{"taxonomy":"category","terms":[811],"operator":"AND","include_children":false}]}' ),
				'tax_exists' => $found( '{"tax_query":[{"taxonomy":"post_tag","operator":"EXISTS"}]}' ),
				'tax_missing' => $found( '{"tax_query":[{"taxonomy":"post_tag","operator":"NOT EXISTS"}]}' ),
				'tax_exists_any' => $found( '{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","operator":"EXISTS"},"1":{"taxonomy":"category","terms":[1]}}}' ),
				'tax_empty' => $found( '{"tax_query":[{"taxonomy":"post_tag","terms":[]}]}' ),
				'tax_empty_out' => $found( '{"tax_query":[{"taxonomy":"post_tag","terms":[],"operator":"NOT IN"}]}' ),
				'tax_empty_and' => $found( '{"tax_query":[{"taxonomy":"post_tag","terms":[],"operator":"AND"}]}' ),
				'tax_empty_any' => $found( '{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","terms":[],"operator":"NOT IN"},"1":{"taxonomy":"post_tag","terms":[821]}}}' ),
				'tax_zero' => $found( '{"tax_query":[{"taxonomy":"post_tag","terms":[0]}]}' ),
				'tax_negative' => $found( '{"tax_query":[{"taxonomy":"post_tag","terms":[-821]}]}' ),
				'tax_out_missing' => $found( '{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","terms":[999],"operator":"NOT IN"},"1":{"taxonomy":"post_tag","terms":[821]}}}' ),
				'tax_own' => $found( '{"tax_query":[{"taxonomy":"ext_kind","terms":[1],"operator":"NOT IN"}],"post_type":"post"}' ),
				'tax_own_missing' => $found( '{"tax_query":[{"taxonomy":"ext_cat","operator":"NOT EXISTS"}],"post_type":"post"}' ),
				'tax_or_cat' => $found( '{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","terms":[821]}},"cat":1}' ),
				'tax_or_lists' => $found( '{"tax_query":{"relation":"OR","0":{"taxonomy":"post_tag","terms":[821]}},"category__not_in":[811]}' ),
				'date_after' => $found( '{"post_type":["post","page"],"date_query":{"after":"2026-11-02"}}' ),
				'date_after_in' => $found( '{"post_type":["post","page"],"date_query":{"after":"2026-11-02","inclusive":true}}' ),
				'date_before' => $found( '{"post_type":["post","page"],"date_query":{"before":"2026-11-04"}}' ),
				'date_before_in' => $found( '{"post_type":["post","page"],"date_query":{"before":"2026-11-04","inclusive":true}}' ),
				'date_between' => $found( '{"post_type":["post","page"],"date_query":{"after":"2026-11-02 10:00:00","before":"2026-11-02 12:00:00","inclusive":true}}' ),
				'date_after_time' => $found( '{"post_type":["post","page"],"date_query":{"after":"2026-11-02 10:30"}}' ),
				'date_after_month' => $found( '{"post_type":["post","page"],"date_query":{"after":"2026-10"}}' ),
				'date_after_year' => $found( '{"post_type":["post","page"],"date_query":{"after":2025}}' ),
				'date_before_month' => $found( '{"post_type":["post","page"],"date_query":{"before":"2026-11","inclusive":true}}' ),
				'date_after_list' => $found( '{"post_type":["post","page"],"date_query":{"after":{"year":2026,"month":11,"day":2}}}' ),
				'date_before_list' => $found( '{"post_type":["post","page"],"date_query":{"before":{"year":2026,"month":11,"day":2,"hour":11},"inclusive":true}}' ),
				'date_any' => $found( '{"post_type":["post","page"],"date_query":{"relation":"OR","0":{"day":2},"1":{"day":4}}}' ),
				'date_nested' => $found( '{"post_type":["post","page"],"date_query":[{"month":11},{"relation":"OR","0":{"hour":11},"1":{"hour":12}}]}' ),
				'date_inherits' => $found( '{"post_type":["post","page"],"date_query":{"relation":"OR","0":{"day":2},"1":[{"hour":10},{"minute":0}]}}' ),
				'date_more' => $found( '{"post_type":["post","page"],"date_query":{"day":2,"compare":">"}}' ),
				'date_not' => $found( '{"post_type":["post","page"],"date_query":{"day":2,"compare":"!="}}' ),
				'date_least' => $found( '{"post_type":["post","page"],"date_query":{"compare":">=","0":{"hour":11}}}' ),
				'date_in' => $found( '{"post_type":["post","page"],"date_query":{"day":[2,4],"compare":"IN"}}' ),
				'date_not_in' => $found( '{"post_type":["post","page"],"date_query":{"day":[2,4],"compare":"NOT IN"}}' ),
				'date_range' => $found( '{"post_type":["post","page"],"date_query":{"hour":[9,11],"compare":"BETWEEN"}}' ),
				'date_not_range' => $found( '{"post_type":["post","page"],"date_query":{"hour":[9,11],"compare":"NOT BETWEEN"}}' ),
				'date_clock' => $found( '{"post_type":["post","page"],"date_query":{"hour":10,"minute":30,"compare":">"}}' ),
				'date_clock_under' => $found( '{"post_type":["post","page"],"date_query":{"hour":11,"minute":0,"second":0,"compare":"<="}}' ),
				'date_clock_in' => $found( '{"post_type":["post","page"],"date_query":{"hour":[10,11],"minute":[0],"compare":"IN"}}' ),
				'date_weekday' => $found( '{"post_type":["post","page"],"date_query":{"dayofweek":2}}' ),
				'date_weekday_iso' => $found( '{"post_type":["post","page"],"date_query":{"dayofweek_iso":[1,2],"compare":"IN"}}' ),
				'date_yearday' => $found( '{"post_type":["post","page"],"date_query":{"dayofyear":[300,307],"compare":"BETWEEN"}}' ),
				'date_monthnum' => $found( '{"post_type":["post","page"],"date_query":{"monthnum":11,"day":2}}' ),
				'date_w' => $found( '{"post_type":["post","page"],"date_query":{"w":45,"compare":"<"}}' ),
				'date_column' => $found( '{"post_type":["post","page"],"date_query":{"column":"post_modified","after":"2026-11-02"}}' ),
				'date_columns' => $found( '{"post_type":["post","page"],"date_query":{"column":"post_date_gmt","0":{"day":2},"1":{"column":"post_modified_gmt","hour":10}}}' ),
				'date_never' => $found( '{"post_type":["post","page"],"date_query":{"hour":10,"second":5}}' ),
				'search_types' => $found( '{"s":"words"}' ),
				'search_none' => $found( '{"s":"nothing to find"}' ),
				'search_dated' => $found( '{"s":"words","date_query":{"after":"2026-11-02 10:30"}}' ),
			);
		case 'users':
			return array(
				'name'        => get_the_author_meta( 'display_name', 1 ),
				'url'         => get_the_author_meta( 'user_url', 1 ),
				'nicename'    => get_the_author_meta( 'user_nicename', 801 ),
				'writer_name' => get_the_author_meta( 'display_name', 801 ),
				'writer_url'  => get_the_author_meta( 'user_url', 801 ),
				'login'       => get_the_author_meta( 'user_login', 801 ),
				'reader_name' => get_the_author_meta( 'display_name', 802 ),
				'joined'      => get_the_author_meta( 'user_registered', 1 ),
				'writer_since' => get_the_author_meta( 'user_registered', 801 ),
				'short_since' => get_the_author_meta( 'registered', 801 ),
				'reader_since' => get_the_author_meta( 'user_registered', 802 ),
				'no_since'    => get_the_author_meta( 'user_registered', 999 ),
				'no_user'     => get_the_author_meta( 'display_name', 999 ),
				'posts'       => count_user_posts( 1, array( 'post' ), true ),
				'both'        => count_user_posts( 801, array( 'post', 'page' ), true ),
				'pages'       => count_user_posts( 801, 'page', true ),
				'none'        => count_user_posts( 802, array( 'post', 'page' ), true ),
				'authors'     => hyscribe_test_users(
					array(
						'has_published_posts' => true,
						'number'              => 10,
					)
				),
				'of_pages'    => hyscribe_test_users(
					array(
						'has_published_posts' => array( 'page' ),
						'number'              => 10,
					)
				),
				'by_id'       => hyscribe_test_users(
					array(
						'has_published_posts' => true,
						'number'              => 1,
						'orderby'             => 'ID',
						'order'               => 'DESC',
					)
				),
				'by_name'     => hyscribe_test_users(
					array(
						'has_published_posts' => true,
						'number'              => 1,
						'offset'              => 1,
						'orderby'             => 'display_name',
					)
				),
			);
		case 'profiles':
			return array(
				'bio'         => get_the_author_meta( 'description', 801 ),
				'facebook'    => get_the_author_meta( 'facebook', 801 ),
				'twitter'     => get_user_meta( 801, 'twitter', true ),
				'none'        => get_the_author_meta( 'instagram', 801 ),
				'title'       => get_the_author_meta( 'ext_title', 801 ),
				'list'        => get_user_meta( 801, 'ext_note_list', true ),
				'broken'      => get_user_meta( 801, 'ext_note_broken', true ),
				'admin_bio'   => get_the_author_meta( 'description', 1 ),
				'reader_bio'  => get_the_author_meta( 'description', 802 ),
				'reader_note' => get_user_meta( 802, 'ext_note_a', true ),
				'no_user'     => get_user_meta( 999, 'description', true ),
				'no_author'   => get_the_author_meta( 'ext_title', 999 ),
			);
		case 'authors':
			$printed = function ( $field, $user ) {
				ob_start();
				the_author_meta( $field, $user );
				return ob_get_clean();
			};
			return array(
				'bio'        => $printed( 'description', 801 ),
				'got'        => get_the_author_meta( 'description', 801 ),
				'since'      => $printed( 'registered', 801 ),
				'since_long' => $printed( 'user_registered', 801 ),
				'name'       => $printed( 'display_name', 801 ),
				'login'      => $printed( 'login', 801 ),
				'title'      => $printed( 'ext_title', 801 ),
				'none'       => $printed( 'description', 999 ),
			);
		case 'terms':
			return array(
				'of_post'    => hyscribe_test_terms( get_the_terms( 1, 'category' ) ),
				'of_written' => hyscribe_test_terms( get_the_terms( 831, 'category' ) ),
				'tags'       => hyscribe_test_terms( get_the_terms( 831, 'post_tag' ) ),
				'no_tags'    => hyscribe_test_terms( get_the_terms( 1, 'post_tag' ) ),
				'no_post'    => hyscribe_test_terms( get_the_terms( 999, 'category' ) ),
				'term'       => $term( 812, 'category' ),
				'other_kind' => $term( 812, 'post_tag' ),
				'no_term'    => $term( 999, 'category' ),
				'used'       => $listed(
					array(
						'taxonomy' => 'category',
						'number'   => 10,
					)
				),
				'all'        => $listed(
					array(
						'taxonomy'   => 'category',
						'hide_empty' => false,
						'number'     => 2,
						'offset'     => 1,
					)
				),
				'ids'        => $listed(
					array(
						'taxonomy'   => array( 'category' ),
						'hide_empty' => false,
						'number'     => 10,
						'fields'     => 'ids',
						'orderby'    => 'id',
						'order'      => 'DESC',
					)
				),
				'used_tags'  => $listed(
					array(
						'taxonomy' => 'post_tag',
						'number'   => 10,
					)
				),
				'all_tags'   => $listed(
					array(
						'taxonomy'   => 'post_tag',
						'hide_empty' => 0,
						'number'     => 1,
						'offset'     => 1,
						'fields'     => 'ids',
					)
				),
				'children'   => $listed(
					array(
						'taxonomy' => 'category',
						'parent'   => 811,
						'number'   => 1,
						'fields'   => 'ids',
					)
				),
				'top'        => $listed(
					array(
						'taxonomy'   => 'category',
						'parent'     => 0,
						'hide_empty' => false,
						'number'     => 10,
						'fields'     => 'ids',
					)
				),
				// The arguments that find terms by their text and by their place
				// in the tree (SDK 0.9).
				'search'          => $listed( hyscribe_test_term_args( array( 'search' => 'ar' ) ) ),
				'search_slug'     => $listed( hyscribe_test_term_args( array( 'search' => 'hil' ) ) ),
				'search_like'     => $listed( hyscribe_test_term_args( array( 'search' => '%' ) ) ),
				'search_none'     => $listed( hyscribe_test_term_args( array( 'search' => 'zzz' ) ) ),
				'search_zero'     => $listed( hyscribe_test_term_args( array( 'search' => '0' ) ) ),
				'search_empty'    => $listed( hyscribe_test_term_args( array( 'search' => '' ) ) ),
				'slug'            => $listed( hyscribe_test_term_args( array( 'slug' => 'child' ) ) ),
				'slug_case'       => $listed( hyscribe_test_term_args( array( 'slug' => 'Child ' ) ) ),
				'slugs'           => $listed( hyscribe_test_term_args( array( 'slug' => array( 'Parent', 'child', 'nope' ) ) ) ),
				'slug_none'       => $listed( hyscribe_test_term_args( array( 'slug' => '!!!' ) ) ),
				'slug_empty'      => $listed( hyscribe_test_term_args( array( 'slug' => array() ) ) ),
				'name'            => $listed( hyscribe_test_term_args( array( 'name' => 'Child' ) ) ),
				'name_case'       => $listed( hyscribe_test_term_args( array( 'name' => 'PARENT' ) ) ),
				'names'           => $listed( hyscribe_test_term_args( array( 'name' => array( 'parent', 'EMPTY', 'nope' ) ) ) ),
				'name_tag'        => $listed( hyscribe_test_term_args( array( 'name' => 'Alpha', 'taxonomy' => 'post_tag' ) ) ),
				'name_other'      => $listed( hyscribe_test_term_args( array( 'name' => 'Child', 'taxonomy' => 'post_tag' ) ) ),
				'name_slug'       => $listed( hyscribe_test_term_args( array( 'name' => 'Child', 'slug' => 'parent' ) ) ),
				'child_of'        => $listed( hyscribe_test_term_args( array( 'child_of' => 811, 'fields' => 'ids' ) ) ),
				'child_of_used'   => $listed( hyscribe_test_term_args( array( 'child_of' => 811, 'hide_empty' => true, 'fields' => 'ids' ) ) ),
				'child_of_leaf'   => $listed( hyscribe_test_term_args( array( 'child_of' => 812, 'fields' => 'ids' ) ) ),
				'child_of_none'   => $listed( hyscribe_test_term_args( array( 'child_of' => 999, 'fields' => 'ids' ) ) ),
				'child_of_neg'    => $listed( hyscribe_test_term_args( array( 'child_of' => -811, 'fields' => 'ids' ) ) ),
				'child_of_tag'    => $listed( hyscribe_test_term_args( array( 'child_of' => 821, 'taxonomy' => 'post_tag', 'fields' => 'ids' ) ) ),
				'child_of_all'    => $listed( hyscribe_test_term_args( array( 'child_of' => 811 ) ) ),
				'child_of_search' => $listed( hyscribe_test_term_args( array( 'child_of' => 811, 'search' => 'chi', 'fields' => 'ids' ) ) ),
				'child_of_miss'   => $listed( hyscribe_test_term_args( array( 'child_of' => 811, 'search' => 'zzz', 'fields' => 'ids' ) ) ),
				'child_of_parent' => $listed( hyscribe_test_term_args( array( 'child_of' => 811, 'parent' => 0, 'fields' => 'ids' ) ) ),
				'children_of'     => get_term_children( 811, 'category' ),
				'children_leaf'   => get_term_children( 812, 'category' ),
				'children_none'   => get_term_children( 999, 'category' ),
				'children_zero'   => get_term_children( 0, 'category' ),
				'children_tag'    => get_term_children( 821, 'post_tag' ),
			);
	}
	return array();
}

// In the group `authors`, each filter of an author's field marks the value
// with what it was handed.
foreach ( array( 'get_the_author_description', 'the_author_description', 'get_the_author_user_registered', 'the_author_registered', 'the_author_user_registered', 'get_the_author_user_login', 'the_author_login', 'the_author_ext_title' ) as $hyscribe_test_hook ) {
	add_filter(
		$hyscribe_test_hook,
		function ( $value, ...$args ) use ( $hyscribe_test_hook ) {
			if ( 'authors' !== get_query_var( 'ext_reads' ) ) {
				return $value;
			}
			return $value . "[$hyscribe_test_hook:" . implode( ',', $args ) . ']';
		},
		10,
		3
	);
}

add_action(
	'template_redirect',
	function () {
		$group = get_query_var( 'ext_reads' );
		if ( '' === $group ) {
			return;
		}
		header( 'Content-Type: text/plain; charset=UTF-8' );
		foreach ( hyscribe_test_reads( $group ) as $name => $answer ) {
			echo $name, '=', is_string( $answer ) ? $answer : wp_json_encode( $answer ), "\n";
		}
		exit;
	},
	1
);

// While `ext_hooks` is `cform`: the comment form's hooks, each marking the
// form with what it was handed.
$hyscribe_test_cform = function () {
	return 'cform' === get_option( 'ext_hooks' );
};

foreach ( array( 'comment_form_before', 'comment_form_top', 'comment_form_before_fields', 'comment_form_after_fields', 'comment_form_after', 'comment_form_must_log_in_after', 'comment_form_comments_closed' ) as $hyscribe_test_hook ) {
	add_action(
		$hyscribe_test_hook,
		function () use ( $hyscribe_test_hook, $hyscribe_test_cform ) {
			if ( $hyscribe_test_cform() ) {
				echo "<!--ext-cf:$hyscribe_test_hook-->";
			}
		}
	);
}

add_action(
	'comment_form',
	function ( $post_id ) use ( $hyscribe_test_cform ) {
		if ( $hyscribe_test_cform() ) {
			echo "<!--ext-cf:comment_form:$post_id-->";
		}
	}
);

add_action(
	'comment_form_logged_in_after',
	function ( $commenter, $identity ) use ( $hyscribe_test_cform ) {
		if ( $hyscribe_test_cform() ) {
			echo '<!--ext-cf:logged_in_after:' . wp_json_encode( $commenter ) . wp_json_encode( $identity ) . '-->';
		}
	},
	10,
	2
);

add_filter(
	'comment_form_default_fields',
	function ( $fields ) use ( $hyscribe_test_cform ) {
		if ( $hyscribe_test_cform() ) {
			$fields['ext'] = '<p class="comment-form-ext">Ext</p>';
		}
		return $fields;
	}
);

add_filter(
	'comment_form_defaults',
	function ( $defaults ) use ( $hyscribe_test_cform ) {
		if ( $hyscribe_test_cform() ) {
			$defaults['title_reply']          = 'Say it';
			$defaults['label_submit']         = 'Send';
			$defaults['class_submit']         = 'submit ext-submit';
			$defaults['comment_notes_before'] .= '<!--ext-cf:defaults-->';
		}
		return $defaults;
	}
);

add_filter(
	'comment_form_fields',
	function ( $fields ) use ( $hyscribe_test_cform ) {
		if ( $hyscribe_test_cform() ) {
			$fields['comment'] .= '<!--ext-cf:fields-->';
		}
		return $fields;
	}
);

foreach ( array( 'comment', 'author', 'ext' ) as $hyscribe_test_name ) {
	add_filter(
		"comment_form_field_$hyscribe_test_name",
		function ( $field ) use ( $hyscribe_test_name, $hyscribe_test_cform ) {
			return $hyscribe_test_cform() ? $field . "<!--ext-cf:field-$hyscribe_test_name-->" : $field;
		}
	);
}

add_filter(
	'comment_form_logged_in',
	function ( $html, $commenter, $identity ) use ( $hyscribe_test_cform ) {
		return $hyscribe_test_cform() ? $html . '<!--ext-cf:logged_in:' . wp_json_encode( $identity ) . '-->' : $html;
	},
	10,
	3
);

add_filter(
	'comment_form_submit_button',
	function ( $button, $args ) use ( $hyscribe_test_cform ) {
		return $hyscribe_test_cform() ? $button . '<!--ext-cf:button:' . $args['name_submit'] . $args['id_form'] . '-->' : $button;
	},
	10,
	2
);

add_filter(
	'comment_form_submit_field',
	function ( $field, $args ) use ( $hyscribe_test_cform ) {
		return $hyscribe_test_cform() ? $field . '<!--ext-cf:submit-field:' . wp_json_encode( $args['format'] ) . '-->' : $field;
	},
	10,
	2
);

add_filter(
	'comment_id_fields',
	function ( $fields, $post_id, $reply_to ) use ( $hyscribe_test_cform ) {
		return $hyscribe_test_cform() ? $fields . "<!--ext-cf:ids:$post_id:$reply_to-->" : $fields;
	},
	10,
	3
);

add_filter(
	'cancel_comment_reply_link',
	function ( $html, $url, $text ) use ( $hyscribe_test_cform ) {
		return $hyscribe_test_cform() ? $html . "<!--ext-cf:cancel:$url:$text-->" : $html;
	},
	10,
	3
);

// What kind of request the main query is, appended to `ext_ran` by each hook.
foreach ( array(
	array( 'send_headers', 5, 'headers' ),
	array( 'wp', 5, 'wp' ),
	array( 'template_redirect', 2, 'early' ),
	array( 'template_redirect', 30, 'late' ),
	array( 'wp_head', 5, 'head' ),
) as $hyscribe_test_hook ) {
	add_action(
		$hyscribe_test_hook[0],
		function () use ( $hyscribe_test_hook ) {
			if ( 'kinds' !== get_option( 'ext_hooks' ) ) {
				return;
			}
			$tags = array( 'is_robots', 'is_favicon', 'is_trackback', 'is_home', 'is_front_page', 'is_404', 'is_feed', 'is_singular', 'is_category' );
			$true = implode( ',', array_filter( $tags, fn( $tag ) => $tag() ) );
			update_option( 'ext_ran', get_option( 'ext_ran' ) . "$hyscribe_test_hook[2]:$true;" );
		},
		$hyscribe_test_hook[1],
		0
	);
}

// Whether posts take comments and pings, while `ext_hooks` is an `open-`
// state: `closed` and `kept` close all but page 2, `closed` with no count, `opened`
// opens every post with what PHP takes for true, `early` does before core
// closes old posts, and `one` and `many` answer the count as an integer.
foreach ( array( 'comments_open', 'pings_open' ) as $hyscribe_test_hook ) {
	add_filter(
		$hyscribe_test_hook,
		function ( $open, $post_id ) {
			switch ( get_option( 'ext_hooks' ) ) {
				case 'open-closed':
				case 'open-kept':
					return 2 === $post_id ? $open : false;
				case 'open-opened':
					return 'yes';
			}
			return $open;
		},
		20,
		2
	);
	add_filter(
		$hyscribe_test_hook,
		function ( $open ) {
			return 'open-early' === get_option( 'ext_hooks' ) ? true : $open;
		},
		5
	);
}
add_filter(
	'get_comments_number',
	function ( $count, $post_id ) {
		switch ( get_option( 'ext_hooks' ) ) {
			case 'open-closed':
				return 2 === $post_id ? $count : '0';
			case 'open-one':
				return 1;
			case 'open-many':
				return 1234;
		}
		return $count;
	},
	20,
	2
);

// Whether posts ask for their password, while `ext_hooks` is a `pass-` state:
// `asks` at 20 and `early` at 10 have every post but page 2 ask, and `lifts`
// lets each go without. A refused comment's action is kept with its post.
foreach ( array( 10 => 'pass-early', 20 => 'pass-asks' ) as $hyscribe_test_at => $hyscribe_test_state ) {
	add_filter(
		'post_password_required',
		function ( $required, $post ) use ( $hyscribe_test_state ) {
			$state = get_option( 'ext_hooks' );
			if ( $state === $hyscribe_test_state && 2 !== $post->ID ) {
				return 'yes';
			}
			return 'pass-lifts' === $state ? '' : $required;
		},
		$hyscribe_test_at,
		2
	);
}
foreach ( array( 'comment_closed', 'comment_on_trash', 'comment_on_draft', 'comment_on_password_protected' ) as $hyscribe_test_hook ) {
	add_action(
		$hyscribe_test_hook,
		function ( $post_id ) {
			if ( 0 === strpos( (string) get_option( 'ext_hooks' ), 'pass-' ) ) {
				update_option( 'ext_ran', get_option( 'ext_ran' ) . current_action() . ':' . $post_id . ';' );
			}
		}
	);
}

// The admin hooks while `ext_hooks` is `admin` (SDK 0.8): its own stylesheet
// and footer script, marks in the head, the notices and the footer, a
// settings link among its actions and a docs link among its row's meta.
$hyscribe_test_admin = function () {
	return 'admin' === get_option( 'ext_hooks' );
};
add_action(
	'admin_enqueue_scripts',
	function () use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			wp_register_style( 'ext-admin', plugins_url( 'css/admin.css', __FILE__ ), array(), '1.0', 'all' );
			wp_enqueue_style( 'ext-admin' );
			wp_register_script( 'ext-admin', plugins_url( 'js/admin.js', __FILE__ ), array( 'jquery' ), '1.0', true );
			wp_enqueue_script( 'ext-admin' );
		}
	}
);
// While `ext_hooks` is `frame` (SDK 0.10): a stylesheet that needs one of
// core's, output at the top of every screen, and the block editor's settings
// with the post as the template tags and the context have it.
add_action(
	'init',
	function () {
		if ( 'frame' !== get_option( 'ext_hooks' ) ) {
			return;
		}
		add_action(
			'admin_enqueue_scripts',
			function () {
				wp_enqueue_style( 'ext-admin', plugins_url( 'css/admin.css', __FILE__ ), array( 'wp-components' ), '1.0', 'all' );
			}
		);
		add_action(
			'in_admin_header',
			function () {
				echo '<div id="ext-header">ext-header</div>';
			}
		);
		add_filter(
			'block_editor_settings_all',
			function ( $settings, $context ) {
				$own = array(
					'extFrame'        => $context->name . ' ' . (int) get_the_ID() . ' ' . ( get_the_ID() === $context->post->ID ? 'true' : 'false' ),
					'bodyPlaceholder' => 'Ext',
				);
				return $own + $settings;
			},
			10,
			2
		);
	}
);
// Settings of its own with a default that the REST API shows (SDK 0.10).
add_action(
	'init',
	function () {
		register_setting(
			'hyscribe_rest',
			'ext_shown',
			array(
				'type'         => 'integer',
				'label'        => 'Shown',
				'description'  => 'How many.',
				'default'      => 7,
				'show_in_rest' => true,
			)
		);
		register_setting(
			'hyscribe_rest',
			'ext_layout',
			array(
				'type'         => 'object',
				'default'      => array( 'cols' => 2 ),
				'show_in_rest' => array(
					'name'   => 'ext_layout_rest',
					'schema' => array(
						'properties' => array(
							'cols' => array(
								'type'    => 'integer',
								'minimum' => 1,
							),
							'wide' => array( 'type' => 'boolean' ),
						),
					),
				),
			)
		);
		register_setting( 'hyscribe_rest', 'ext_unshown', array( 'default' => 'unshown' ) );
	}
);
// The block editors' assets of its own (SDK 0.9), enqueued in
// enqueue_block_editor_assets before the screen's admin_enqueue_scripts.
add_action(
	'enqueue_block_editor_assets',
	function () use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			wp_register_style( 'ext-editor', plugins_url( 'css/editor.css', __FILE__ ), array(), '1.0', 'all' );
			wp_enqueue_style( 'ext-editor' );
			wp_register_script( 'ext-editor', plugins_url( 'js/editor.js', __FILE__ ), array(), '1.0', true );
			wp_enqueue_script( 'ext-editor' );
		}
	}
);
add_action(
	'admin_enqueue_scripts',
	function () {
		$on = get_option( 'ext_hooks' );
		if ( 'media' === $on ) {
			wp_enqueue_media();
		} elseif ( 'media-post' === $on ) {
			wp_enqueue_media( array( 'post' => 1 ) );
		}
	}
);
$hyscribe_test_downloading = function () {
	// phpcs:ignore WordPress.Security.NonceVerification.Missing
	return in_array( get_option( 'ext_hooks' ), array( 'downloads', 'downloads-bad' ), true ) && isset( $_POST['type'] ) && 'downloadable_product' === $_POST['type'];
};
add_filter(
	'upload_dir',
	function ( $pathdata ) use ( $hyscribe_test_downloading ) {
		if ( ! $hyscribe_test_downloading() ) {
			return $pathdata;
		}
		$folder = 'downloads-bad' === get_option( 'ext_hooks' ) ? '/ext_other' : '/ext_uploads';
		if ( empty( $pathdata['subdir'] ) ) {
			$pathdata['path']   = $pathdata['path'] . $folder;
			$pathdata['url']    = $pathdata['url'] . $folder;
			$pathdata['subdir'] = $folder;
		} else {
			$new_subdir         = $folder . $pathdata['subdir'];
			$pathdata['path']   = str_replace( $pathdata['subdir'], $new_subdir, $pathdata['path'] );
			$pathdata['url']    = str_replace( $pathdata['subdir'], $new_subdir, $pathdata['url'] );
			$pathdata['subdir'] = str_replace( $pathdata['subdir'], $new_subdir, $pathdata['subdir'] );
		}
		return $pathdata;
	}
);
add_filter(
	'wp_handle_upload',
	function ( $upload ) {
		if ( 'handled' !== get_option( 'ext_hooks' ) ) {
			return $upload;
		}
		$contents = file_get_contents( $upload['file'] );
		if ( str_starts_with( $contents, 'infected' ) ) {
			unlink( $upload['file'] );
			return array( 'error' => 'This file is infected.' );
		}
		$name = 'size-' . strlen( $contents ) . '.txt';
		$file = dirname( $upload['file'] ) . '/' . $name;
		rename( $upload['file'], $file );
		return array(
			'file' => $file,
			'url'  => dirname( $upload['url'] ) . '/' . $name,
			'type' => $upload['type'],
		);
	}
);
add_filter(
	'wp_unique_filename',
	function ( $full_filename, $ext, $dir ) use ( $hyscribe_test_downloading ) {
		if ( ! $hyscribe_test_downloading() || ! strpos( $dir, 'ext_uploads' ) ) {
			return $full_filename;
		}
		$filename = $full_filename;
		if ( strlen( $ext ) > 0 ) {
			$filename = substr( $filename, 0, strlen( $filename ) - strlen( $ext ) );
		}
		return str_replace( $filename, "$filename-ext123", $full_filename );
	},
	10,
	3
);
add_action(
	'admin_head',
	function () use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			echo '<meta name="ext-admin-head" content="' . did_action( 'admin_enqueue_scripts' ) . '">' . "\n";
		}
	}
);
add_action(
	'admin_notices',
	function () use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			echo '<div class="notice notice-info"><p>HyScribe Test notice, admin ' . ( is_admin() ? 'true' : 'false' ) . '.</p></div>' . "\n";
		}
	}
);
add_action(
	'all_admin_notices',
	function () use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			echo '<div class="notice"><p>HyScribe Test, all notices.</p></div>' . "\n";
		}
	}
);
// The page's own hooks of the header and the footer, and the Plugins
// screen's: each marks itself with how many of the hooks it follows have run.
$hyscribe_test_page = 'toplevel_page_hyscribe-test-top';
foreach (
	array(
		"admin_print_styles-$hyscribe_test_page"         => array( 'page-styles', 'admin_enqueue_scripts' ),
		"admin_print_scripts-$hyscribe_test_page"        => array( 'page-scripts', "admin_print_styles-$hyscribe_test_page" ),
		"admin_head-$hyscribe_test_page"                 => array( 'page-head', "admin_print_scripts-$hyscribe_test_page" ),
		"admin_print_footer_scripts-$hyscribe_test_page" => array( 'page-footer-scripts', 'admin_footer' ),
		"admin_footer-$hyscribe_test_page"               => array( 'page-footer', "admin_print_footer_scripts-$hyscribe_test_page" ),
		'admin_head-plugins.php'                         => array( 'core-head', 'admin_enqueue_scripts' ),
		'admin_footer-plugins.php'                       => array( 'core-footer', 'admin_footer' ),
	) as $hyscribe_test_hook => $hyscribe_test_mark
) {
	add_action(
		$hyscribe_test_hook,
		function () use ( $hyscribe_test_admin, $hyscribe_test_mark ) {
			if ( $hyscribe_test_admin() ) {
				echo '<!--ext-' . $hyscribe_test_mark[0] . ':' . did_action( $hyscribe_test_mark[1] ) . "-->\n";
			}
		}
	);
}
add_action(
	'admin_footer',
	function () use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			echo '<div id="ext-admin-footer">' . did_action( 'admin_init' ) . '</div>' . "\n";
		}
	}
);
add_filter(
	'plugin_action_links_hyscribe-test/hyscribe-test.php',
	function ( $links ) use ( $hyscribe_test_admin ) {
		if ( ! $hyscribe_test_admin() ) {
			return $links;
		}
		$settings = '<a href="' . esc_url( admin_url( 'options-general.php?page=hyscribe-test' ) ) . '">Settings</a>';
		return array_merge( array( 'settings' => $settings ), $links );
	}
);
add_filter(
	'plugin_row_meta',
	function ( $meta, $file ) use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() && plugin_basename( __FILE__ ) === $file ) {
			$meta[] = '<a href="https://hyscribe.com/docs/">Docs</a>';
		}
		return $meta;
	},
	10,
	2
);

// The Users screen's hooks while `ext_hooks` is `admin`: a mark among the
// controls above and below the table, a view of its own, a row without its
// View posts action, with its Edit link reworded and one of its own added.
add_action(
	'restrict_manage_users',
	function ( $which ) use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			echo '<span class="ext-users">ext ' . $which . '</span>';
		}
	}
);
add_filter(
	'views_users',
	function ( $views ) use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			$views['ext'] = '<a href="' . esc_url( admin_url( 'users.php?ext=1' ) ) . '">Ext</a>';
		}
		return $views;
	}
);
add_filter(
	'user_row_actions',
	function ( $actions, $user ) use ( $hyscribe_test_admin ) {
		if ( $hyscribe_test_admin() ) {
			unset( $actions['view'] );
			if ( isset( $actions['edit'] ) ) {
				$actions['edit'] = str_replace( '>Edit<', '>Edit (ext)<', $actions['edit'] );
			}
			$actions['ext'] = '<a href="' . esc_url( admin_url( 'users.php?ext=' . $user->ID ) ) . '">Ext</a>';
		}
		return $actions;
	},
	10,
	2
);
// A login of its own made illegal while `ext_hooks` is `illegal`.
add_filter(
	'illegal_user_logins',
	function ( $logins ) {
		if ( 'illegal' === get_option( 'ext_hooks' ) ) {
			$logins[] = 'Blocked';
		}
		return $logins;
	}
);

// Its admin-ajax.php actions (SDK 0.8): an answer of its own as JSON, a
// refusal to visitors, what a handler prints, a nonce checked and wp_die().
add_action(
	'wp_ajax_ext_ping',
	function () {
		wp_send_json_success(
			array(
				'post'  => wp_unslash( $_POST ),
				'user'  => get_current_user_id(),
				'ajax'  => wp_doing_ajax(),
				'admin' => is_admin(),
			)
		);
	}
);
$hyscribe_test_hooks_ajax = function () {
	wp_send_json_success( hyscribe_test_hooks_seen() );
};
// The locale, while `ext_hooks` is `locale`.
function hyscribe_test_locale() {
	if ( 'locale' === get_option( 'ext_hooks' ) ) {
		echo '<i class="ext-locale">' . esc_html( determine_locale() ) . '</i>';
	}
}
add_action( 'wp_head', 'hyscribe_test_locale', 5 );
add_action( 'wp_ajax_ext_locale', 'hyscribe_test_locale' );
add_action( 'wp_ajax_nopriv_ext_locale', 'hyscribe_test_locale' );
add_action( 'wp_ajax_ext_hooks', $hyscribe_test_hooks_ajax );
add_action( 'wp_ajax_nopriv_ext_hooks', $hyscribe_test_hooks_ajax );
add_action(
	'wp_ajax_nopriv_ext_ping',
	function () {
		wp_send_json_error( array( 'login' => wp_login_url() ), 401 );
	}
);
$hyscribe_test_echo_ajax = function () {
	echo 'pong';
};
add_action( 'wp_ajax_ext_echo', $hyscribe_test_echo_ajax );
add_action( 'wp_ajax_nopriv_ext_echo', $hyscribe_test_echo_ajax );
add_action(
	'wp_ajax_ext_nonce',
	function () {
		check_ajax_referer( 'wp_rest' );
		wp_send_json( array( 'ok' => 1 ) );
	}
);
$hyscribe_test_die_ajax = function () {
	wp_die( 'Nope', '', 403 );
};
add_action( 'wp_ajax_ext_die', $hyscribe_test_die_ajax );
// A core action, which core answers first.
add_action( 'wp_ajax_heartbeat', $hyscribe_test_die_ajax );

// Its own capabilities mapped to core's, as Contact Form 7 maps its own
// (SDK 0.8).
add_filter(
	'map_meta_cap',
	function ( $caps, $cap ) {
		$meta_caps = array(
			'ext_edit'   => 'edit_posts',
			'ext_manage' => 'manage_options',
		);
		$caps      = array_diff( $caps, array_keys( $meta_caps ) );
		if ( isset( $meta_caps[ $cap ] ) ) {
			$caps[] = $meta_caps[ $cap ];
		}
		return $caps;
	},
	10,
	2
);

/**
 * What `get_user_by()` shows of a user found: the public profile.
 */
function hyscribe_test_profile( $user ) {
	return array(
		'ID'            => $user->ID,
		'display_name'  => $user->display_name,
		'user_nicename' => $user->user_nicename,
		'user_url'      => $user->user_url,
	);
}

/**
 * What the WordPress basics of SDK 0.8 answer, by group: `urls`, `request`,
 * `context`, `site`, `users`, `caps`, `uploads`.
 * Its own file is where the plugin is installed, as the extension's is,
 * though the REST goldens load it as a must-use plugin.
 */
// How many times `init` and `admin_init` have run.
function hyscribe_test_hooks_seen() {
	return array(
		'init'       => did_action( 'init' ),
		'admin_init' => did_action( 'admin_init' ),
	);
}

function hyscribe_test_basics( $part ) {
	$file = WP_PLUGIN_DIR . '/hyscribe-test/hyscribe-test.php';
	switch ( $part ) {
		case 'urls':
			return array(
				'site'          => site_url(),
				'site_path'     => site_url( 'x.php?a=1' ),
				'site_relative' => site_url( '/x/', 'relative' ),
				'site_https'    => site_url( 'x', 'https' ),
				'home_relative' => home_url( '/a/', 'relative' ),
				'home_zero'     => home_url( '0' ),
				'admin'         => admin_url(),
				'admin_page'    => admin_url( 'options-general.php?page=hyscribe-test' ),
				'admin_ajax'    => admin_url( 'admin-ajax.php', 'relative' ),
				'network_admin' => network_admin_url( 'edit.php' ),
				'self_admin'    => self_admin_url( '/profile.php' ),
				'network_site'  => network_site_url( 'x.php' ),
				'network_home'  => network_home_url(),
				'includes'      => includes_url( 'js/jquery/jquery.js' ),
				'content'       => content_url(),
				'content_path'  => content_url( '/uploads/x.png' ),
				'rest'          => rest_url( 'ext/v1/basics' ),
				'plugins'       => plugins_url( 'js/a.js', $file ),
				'plugins_bare'  => plugins_url( '', $file ),
				'plugin_dir'    => plugin_dir_url( $file ),
				'basename'      => plugin_basename( $file ),
				'login'         => wp_login_url(),
				'login_back'    => wp_login_url( 'http://127.0.0.1:8081/?p=1&x=a b', true ),
				'register'      => wp_registration_url(),
				'lost'          => wp_lostpassword_url( '/back/' ),
			);
		case 'request':
			return array(
				'get'     => wp_unslash( $_GET ),
				'post'    => wp_unslash( $_POST ),
				'request' => wp_unslash( $_REQUEST ),
				'pref'    => isset( $_COOKIE['ext_pref'] ) ? wp_unslash( $_COOKIE['ext_pref'] ) : null,
				'c_1'     => isset( $_COOKIE['ext_c_1'] ) ? wp_unslash( $_COOKIE['ext_c_1'] ) : null,
				'is_ssl'  => is_ssl(),
			);
		case 'context':
			return array(
				'is_admin'       => is_admin(),
				'is_blog_admin'  => is_blog_admin(),
				'network_admin'  => is_network_admin(),
				'multisite'      => is_multisite(),
				'doing_ajax'     => wp_doing_ajax(),
				'doing_cron'     => wp_doing_cron(),
				'logged_in'      => is_user_logged_in(),
				'user'           => get_current_user_id(),
				'edit_posts'     => current_user_can( 'edit_posts' ),
				'manage_options' => current_user_can( 'manage_options' ),
				'edit_post_1'    => current_user_can( 'edit_post', 1 ),
				'is_ssl'         => is_ssl(),
			);
		case 'site':
			require_once ABSPATH . 'wp-admin/includes/plugin.php';
			$theme = wp_get_theme();
			$info  = array();
			foreach ( array( 'name', 'description', 'wpurl', 'url', 'charset', 'html_type', 'language', 'text_direction', 'rss2_url', 'atom_url', 'comments_rss2_url', 'pingback_url', 'stylesheet_url', 'stylesheet_directory', 'template_url' ) as $show ) {
				$info[ $show ] = get_bloginfo( $show );
			}
			return array(
				'info'         => $info,
				'name_display' => get_bloginfo( 'name', 'display' ),
				'active'       => is_plugin_active( 'akismet/akismet.php' ),
				'inactive'     => is_plugin_inactive( 'akismet/akismet.php' ),
				'theme'        => array(
					'Name'       => $theme->get( 'Name' ),
					'Version'    => $theme->get( 'Version' ),
					'TextDomain' => $theme->get( 'TextDomain' ),
					'Template'   => $theme->get_template(),
					'Stylesheet' => $theme->get_stylesheet(),
					'Author'      => $theme->get( 'Author' ),
					'AuthorURI'   => $theme->get( 'AuthorURI' ),
					'ThemeURI'    => $theme->get( 'ThemeURI' ),
					'Description' => $theme->get( 'Description' ),
				),
				'locale'       => get_locale(),
				'determined'   => determine_locale(),
				'per_page'     => get_option( 'posts_per_page' ),
				'on_front'     => get_option( 'show_on_front' ),
				'structure'    => get_option( 'permalink_structure' ),
			);
		case 'users':
			$user    = wp_get_current_user();
			$current = array(
				'ID'    => $user->ID,
				'roles' => array_values( $user->roles ),
			);
			if ( $user->ID ) {
				$current += array(
					'display_name'  => $user->display_name,
					'user_nicename' => $user->user_nicename,
					'user_url'      => $user->user_url,
					'user_login'    => $user->user_login,
				);
			}
			$by    = get_user_by( 'id', 1 );
			$drawn = wp_rand( 1, 3 );
			return array(
				'current'   => $current,
				'id'        => get_current_user_id(),
				'by_id'     => hyscribe_test_profile( $by ),
				'by_none'   => get_user_by( 'id', 99999 ),
				'by_slug'   => hyscribe_test_profile( get_user_by( 'slug', ' admin ' ) ),
				'by_login'  => hyscribe_test_profile( get_user_by( 'login', '<b>admin</b>' ) ),
				'by_nobody' => get_user_by( 'slug', 'nobody' ),
				'rand'      => wp_rand( 5, 5 ),
				'drawn'     => $drawn >= 1 && $drawn <= 3,
			);
		case 'caps':
			return array(
				'ext_edit'   => current_user_can( 'ext_edit' ),
				'ext_manage' => current_user_can( 'ext_manage' ),
				'ext_cap'    => current_user_can( 'ext_cap' ),
				'ext_edit_1' => current_user_can( 'ext_edit', 1 ),
				'edit_posts' => current_user_can( 'edit_posts' ),
			);
		case 'uploads':
			return array( 'month' => wp_upload_dir( '2026/05' ) );
		case 'headers':
			return hyscribe_test_headers_route();
		case 'hooks':
			return hyscribe_test_hooks_seen();
		case 'write':
			return hyscribe_test_write();
		case 'more':
			return hyscribe_test_more();
	}
	return new WP_Error( 'ext_part', 'No such part.', array( 'status' => 404 ) );
}

// The basics route's part `write`: posts of the extension's own type written
// in the REST request as the user it runs for, each step read back.
function hyscribe_test_write() {
	if ( ! post_type_exists( 'ext_item' ) ) {
		register_post_type( 'ext_item', array( 'public' => true ) );
	}
	$row  = static function ( $id ) {
		$post = get_post( $id );
		if ( ! $post ) {
			return null;
		}
		return array(
			'status'  => $post->post_status,
			'title'   => $post->post_title,
			'name'    => $post->post_name,
			'author'  => (int) $post->post_author,
			'content' => $post->post_content,
		);
	};
	$then = static function ( $id, $done ) use ( $row ) {
		return array(
			'done' => (bool) $done,
			'row'  => $row( $id ),
		);
	};
	$a = wp_insert_post(
		array(
			'post_type'    => 'ext_item',
			'post_title'   => 'A <b>bold</b>',
			'post_content' => '<p onclick="x()">Hi</p><script>y()</script>',
			'post_status'  => 'draft',
			'post_name'    => 'given',
		)
	);
	$b = wp_insert_post(
		array(
			'post_type'  => 'ext_item',
			'post_title' => 'B',
			'post_status' => 'publish',
			'meta_input' => array( '_ext' => 'v' ),
		)
	);
	$out = array(
		'draft'     => $row( $a ),
		'published' => $row( $b ),
		'meta'      => get_post_meta( $b, '_ext', true ),
	);
	$id  = wp_update_post(
		array(
			'ID'          => $b,
			'post_title'  => 'C',
			'post_status' => 'draft',
		)
	);
	$out['updated']         = $then( $b, $id === $b );
	$out['trashed']         = $then( $b, wp_trash_post( $b ) );
	$out['untrashed']       = $then( $b, wp_untrash_post( $b ) );
	$out['deleted']         = $then( $b, wp_delete_post( $b, true ) );
	$out['deleted_draft']   = $then( $a, wp_delete_post( $a, false ) );
	return $out;
}

// The basics route's part `more`: a comment of its own type inserted in the
// REST request and deleted where the user may edit it, the user's address,
// no user for ID 0, and a text's quotes and dashes.
function hyscribe_test_more() {
	$id     = wp_insert_comment(
		array(
			'comment_post_ID'  => 1,
			'comment_type'     => 'ext_review',
			'comment_author'   => 'Shop',
			'comment_content'  => 'Paid',
			'comment_approved' => 1,
		)
	);
	$may    = current_user_can( 'edit_comment', $id );
	$delete = fn( $force ) => $may ? wp_delete_comment( $id, $force ) : 'denied';
	$out    = array(
		'inserted' => $id > 0,
		'trashed'  => $delete( false ),
		'deleted'  => $delete( false ),
	);
	if ( $may ) {
		$out['missing'] = $delete( true );
	}
	$user = wp_get_current_user();
	return $out + array(
		'address'    => $user->ID ? $user->user_email : null,
		'nobody'     => get_user_by( 'id', 0 ),
		'texturized' => wptexturize( '"Paid" -- it\'s 2 x 4...' ),
	);
}

// The image editor (the SDK's images): $steps as the test extension writes
// them, made on an editor of $file: it, or the first WP_Error.
function hyscribe_test_editor( $file, $steps ) {
	$editor = wp_get_image_editor( $file );
	foreach ( explode( ';', $steps ) as $step ) {
		if ( is_wp_error( $editor ) ) {
			return $editor;
		}
		$words = explode( ' ', $step );
		$name  = array_shift( $words );
		switch ( $name ) {
			case 'resize':
				$crop = str_contains( $words[2], ',' ) ? explode( ',', $words[2] ) : '1' === $words[2];
				$done = $editor->resize( (int) $words[0] ? (int) $words[0] : null, (int) $words[1] ? (int) $words[1] : null, $crop );
				break;
			case 'crop':
				$words = array_map( 'intval', $words );
				$done  = $editor->crop( $words[0], $words[1], $words[2], $words[3], $words[4] ? $words[4] : null, $words[5] ? $words[5] : null );
				break;
			case 'rotate':
				$done = $editor->rotate( (float) $words[0] );
				break;
			case 'flip':
				$done = $editor->flip( '1' === $words[0], '1' === $words[1] );
				break;
			case 'quality':
				$done = $editor->set_quality( (int) $words[0] );
				break;
			default:
				$done = $editor->maybe_exif_rotate();
		}
		if ( is_wp_error( $done ) ) {
			return $done;
		}
	}
	return $editor;
}

// While `ext_hooks` is `images`: edits of the placeholder's attachment and
// of a sideways photo, saved in a folder of its own and what each answered
// kept, then two saved in the uploads folder of the month as attachments.
function hyscribe_test_edit_images() {
	require_once ABSPATH . 'wp-admin/includes/image.php';
	$dir         = wp_upload_dir();
	$placeholder = $dir['basedir'] . '/ext-placeholder.png';
	copy( __DIR__ . '/assets/placeholder.png', $placeholder );
	$id     = wp_insert_attachment(
		array(
			'guid'           => $dir['url'] . '/ext-placeholder.png',
			'post_mime_type' => 'image/png',
			'post_title'     => 'ext-placeholder',
			'post_content'   => '',
			'post_status'    => 'inherit',
		),
		$placeholder
	);
	$folder = $dir['basedir'] . '/ext_uploads';
	wp_mkdir_p( $folder );
	file_put_contents( "$folder/index.html", '' );
	file_put_contents( "$folder/.htaccess", 'deny from all' );
	copy( __DIR__ . '/assets/side.jpg', "$folder/side.jpg" );
	$files = array(
		'png' => get_attached_file( $id ),
		'jpg' => "$folder/side.jpg",
	);
	$edits = array(
		array( 'png', 'resize 300 200 0' ),
		array( 'png', 'resize 300 200 1' ),
		array( 'png', 'resize 300 0 left,top' ),
		array( 'png', 'resize 2000 2000 0' ),
		array( 'png', 'resize 2000 300 1' ),
		array( 'png', 'crop 100 50 400 300 200 0' ),
		array( 'png', 'crop 1000 700 400 300 0 0' ),
		array( 'png', 'crop 1200 0 50 50 0 0' ),
		array( 'png', 'rotate 90;flip 1 0;resize 100 100 0' ),
		array( 'png', 'rotate 30' ),
		array( 'png', 'quality 101' ),
		array( 'jpg', 'rotate 0' ),
		array( 'jpg', 'exif;resize 100 100 1' ),
		array( 'jpg', 'crop 0 0 100 50 0 0;quality 0' ),
	);
	$kept  = '';
	foreach ( $edits as $at => $edit ) {
		$saved = hyscribe_test_editor( $files[ $edit[0] ], $edit[1] );
		if ( ! is_wp_error( $saved ) ) {
			$saved = $saved->save( "$folder/edit-$at.{$edit[0]}" );
		}
		if ( is_wp_error( $saved ) ) {
			$kept .= "$edit[1]: " . $saved->get_error_code() . "\n";
		} else {
			unset( $saved['path'], $saved['filesize'] );
			$kept .= "$edit[1]: " . trim( wp_json_encode( $saved ), '{}' ) . "\n";
		}
	}
	update_option( 'ext_locale', $kept );
	$attachments = array(
		array(
			'png',
			'resize 400 300 1;rotate 90;quality 70',
			null,
			array(
				'post_title'   => 'Edited',
				'post_excerpt' => 'A caption',
			),
		),
		array( 'jpg', 'crop 0 0 200 100 0 0', 'ext side.jpg', array() ),
	);
	foreach ( $attachments as $edit ) {
		$editor = hyscribe_test_editor( $files[ $edit[0] ], $edit[1] );
		$name   = $edit[2] ?? wp_basename( $editor->generate_filename() );
		$saved  = $editor->save( $dir['path'] . '/' . wp_unique_filename( $dir['path'], $name ) );
		$made   = wp_insert_attachment(
			$edit[3] + array(
				'guid'           => $dir['url'] . '/' . $saved['file'],
				'post_mime_type' => $saved['mime-type'],
				'post_title'     => pathinfo( $saved['file'], PATHINFO_FILENAME ),
				'post_content'   => '',
				'post_status'    => 'inherit',
			),
			$saved['path']
		);
		wp_update_attachment_metadata( $made, wp_generate_attachment_metadata( $made, $saved['path'] ) );
	}
}

// Cookies and headers (the SDK's headers). A cookie as the host sends an
// extension's: on the site's path, SameSite, and HttpOnly unless scripts read it.
function hyscribe_test_cookie( $name, $value, $expires, $http_only ) {
	setcookie(
		$name,
		$value,
		array(
			'expires'  => $expires,
			'path'     => COOKIEPATH ? COOKIEPATH : '/',
			'secure'   => is_ssl(),
			'httponly' => $http_only,
			'samesite' => 'Lax',
		)
	);
}

// The basics route's part `headers`: two request headers read and sent back.
function hyscribe_test_headers_route() {
	$token = $_SERVER['HTTP_CART_TOKEN'] ?? null;
	$nonce = $_SERVER['HTTP_NONCE'] ?? null;
	hyscribe_test_cookie( 'ext_c_1', $token ?? 'none', 0, false );
	header( 'X-Ext-Sent: rest' );
	return new WP_REST_Response(
		array(
			'nonce' => $nonce,
			'token' => $token,
		),
		201,
		array(
			'Cart-Token'  => $token ?? 'none',
			'Nonce'       => 'n2',
			'X-Ext-Route' => '1',
		)
	);
}

// While `ext_hooks` is `headers`: headers of its own on a page and names of
// its own in the REST API's CORS headers.
add_filter(
	'wp_headers',
	function ( $headers ) {
		if ( 'headers' === get_option( 'ext_hooks' ) ) {
			// The names core gives, but `X-Pingback`, which HyScribe never sends.
			$given = array( 'Cache-Control', 'Content-Type', 'ETag', 'Expires', 'Last-Modified' );
			$given = array_filter( $given, fn( $name ) => isset( $headers[ $name ] ) );

			$headers['X-Ext-Given']  = implode( ' ', $given );
			$headers['X-Robots-Tag'] = 'noindex, nofollow';
			$headers['X-Ext-Count']  = 7;
			$headers['X-Ext-Page']   = is_singular() ? 'singular' : 'list';
		}
		return $headers;
	}
);
foreach ( array( 'rest_exposed_cors_headers', 'rest_allowed_cors_headers' ) as $hyscribe_test_hook ) {
	add_filter(
		$hyscribe_test_hook,
		function ( $names ) {
			$own = 'headers' === get_option( 'ext_hooks' ) ? array( 'Cart-Token', 'Nonce' ) : array();
			return array_merge( $names, $own );
		}
	);
}

// What it sends once WordPress sent its headers, as `ext_hooks` says.
add_action(
	'send_headers',
	function () {
		switch ( get_option( 'ext_hooks' ) ) {
			case 'headers':
				header( 'X-Ext-Sent: yes' );
				break;
			case 'nocache':
				nocache_headers();
				break;
			case 'cookies':
				hyscribe_test_cookie( 'ext_pref', 'dark blue;=é', 2000000000, true );
				hyscribe_test_cookie( 'ext_c_1', '1', 0, false );
				hyscribe_test_cookie( 'ext_c_2', '', 0, false );
				break;
			case 'visit':
				if ( isset( $_COOKIE['ext_pref'] ) ) {
					header( 'X-Ext-Visit: ' . wp_unslash( $_COOKIE['ext_pref'] ) );
				} else {
					hyscribe_test_cookie( 'ext_pref', 'new', 0, true );
				}
				break;
			case 'public':
				header( 'Cache-Control: public, max-age=600' );
				break;
			case 'vary':
				header( 'Vary: Cookie' );
				break;
			case 'referrer':
				header( 'Referrer-Policy: no-referrer' );
				break;
			case 'range':
				if ( isset( $_SERVER['HTTP_RANGE'] ) ) {
					header( 'X-Ext-Range: ' . wp_unslash( $_SERVER['HTTP_RANGE'] ) );
				}
				break;
		}
	}
);

// An Ajax answer with a cookie and a header.
$hyscribe_test_cookie_ajax = function () {
	hyscribe_test_cookie( 'ext_c_1', 'ajax', 0, false );
	header( 'X-Ext-Sent: ajax' );
	wp_send_json( array( 'ok' => 1 ) );
};
add_action( 'wp_ajax_ext_cookie', $hyscribe_test_cookie_ajax );
add_action( 'wp_ajax_nopriv_ext_cookie', $hyscribe_test_cookie_ajax );

// What an Ajax action reads of its request and signs, or with `to` a
// redirect with a cookie, as a form sent without scripts is answered.
$hyscribe_test_context_ajax = function () use ( $hyscribe_test_context ) {
	global $hyscribe_test_guest, $hyscribe_test_init_ajax;
	if ( isset( $_POST['to'] ) ) {
		hyscribe_test_cookie( 'ext_c_1', 'moved', 0, false );
		wp_safe_redirect( wp_unslash( $_POST['to'] ), isset( $_POST['status'] ) ? (int) $_POST['status'] : 302, 'HyScribe Test' );
		exit;
	}
	$before              = wp_create_nonce( 'ext_guest_cart' );
	$hyscribe_test_guest = 't_ajax';
	$after               = wp_create_nonce( 'ext_guest_cart' );
	wp_send_json(
		array(
			'init'     => $hyscribe_test_init_ajax,
			'date'     => date_i18n( 'l j F Y', 0 ),
			'wp_date'  => wp_date( 'D, d M Y', 0 ),
			'changed'  => $before !== $after,
			'verified' => wp_verify_nonce( $after, 'ext_guest_cart' ),
			'signed'   => bin2hex( hash_hmac( 'sha256', 'header.payload', '@' . wp_salt(), true ) ),
			'context'  => $hyscribe_test_context(),
		)
	);
};
add_action( 'wp_ajax_ext_context', $hyscribe_test_context_ajax );
add_action( 'wp_ajax_nopriv_ext_context', $hyscribe_test_context_ajax );
add_action(
	'init',
	function () {
		$GLOBALS['hyscribe_test_init_ajax'] = wp_doing_ajax();
	}
);

// A new account from the form posted, as wc_create_new_customer() makes it:
// without a password one is drawn, which the user is asked to change.
function hyscribe_test_create_account() {
	$data = array( 'role' => 'ext_customer' );
	foreach ( array( 'user_login', 'user_pass', 'user_email', 'first_name', 'last_name', 'display_name' ) as $field ) {
		if ( isset( $_POST[ $field ] ) ) {
			$data[ $field ] = $_POST[ $field ];
		}
	}
	$drawn = empty( $data['user_pass'] );
	if ( $drawn ) {
		$data['user_pass'] = wp_generate_password();
	}
	$id = wp_insert_user( $data );
	if ( $drawn && ! is_wp_error( $id ) ) {
		update_user_option( $id, 'default_password_nag', true, true );
	}
	return $id;
}

// The current user's account changed by the form posted, as WooCommerce's
// save_account_details() changes it: a new password needs the current one.
function hyscribe_test_change_account() {
	$user = wp_get_current_user();
	$data = array( 'ID' => $user->ID );
	foreach ( array( 'user_pass', 'user_email', 'first_name', 'last_name', 'display_name' ) as $field ) {
		if ( isset( $_POST[ $field ] ) ) {
			$data[ $field ] = $_POST[ $field ];
		}
	}
	if ( ! empty( $data['user_pass'] ) ) {
		if ( empty( $_POST['current'] ) ) {
			return new WP_Error( 'empty_password' );
		}
		if ( ! wp_check_password( $_POST['current'], $user->user_pass, $user->ID ) ) {
			return new WP_Error( 'incorrect_password' );
		}
	}
	return wp_update_user( $data );
}

// The Ajax action ext_account: what a shop does of a visitor's account.
$hyscribe_test_account_ajax = function () {
	$done = fn( $id ) => is_wp_error( $id ) ? implode( ',', $id->get_error_codes() ) : 'done';
	switch ( $_POST['op'] ) {
		case 'role':
			add_role( 'ext_customer', 'Customer', array( 'read' => true ) );
			$answer = 'done';
			break;
		case 'create':
			$answer = $done( hyscribe_test_create_account() );
			break;
		case 'join':
			$id     = hyscribe_test_create_account();
			$answer = $done( $id );
			if ( ! is_wp_error( $id ) ) {
				wp_set_current_user( $id );
				wp_set_auth_cookie( $id, true );
				$answer .= get_current_user_id() === $id ? ' true' : ' false';
			}
			break;
		case 'again':
			wp_set_auth_cookie( get_current_user_id(), isset( $_POST['remember'] ) );
			$answer = 'done';
			break;
		case 'signon':
			$user   = wp_signon(
				array(
					'user_login'    => wp_unslash( $_POST['log'] ),
					'user_password' => $_POST['pwd'],
					'remember'      => isset( $_POST['remember'] ),
				),
				is_ssl()
			);
			$answer = is_wp_error( $user ) ? $done( $user ) : 'done ' . get_current_user_id();
			break;
		case 'own':
			$answer = $done( hyscribe_test_change_account() );
			break;
		case 'logout':
			wp_logout();
			$answer = 'done ' . get_current_user_id();
			break;
		default:
			$answer = is_user_logged_in() ? wp_get_current_user()->user_login : 'nobody';
	}
	wp_send_json( array( 'answer' => $answer ) );
};
add_action( 'wp_ajax_ext_account', $hyscribe_test_account_ajax );
add_action( 'wp_ajax_nopriv_ext_account', $hyscribe_test_account_ajax );

// What `op` does of the term `$id` of `ext_topic`, or of a new one.
function hyscribe_test_change_term( $id, $op ) {
	$name = $_POST['name'] ?? '';
	switch ( $op ) {
		case 'term-insert':
			$done = wp_insert_term( $name, 'ext_topic', array( 'parent' => $id ) );
			break;
		case 'term-update':
			$done = wp_update_term( $id, 'ext_topic', array( 'name' => $name ) );
			break;
		default:
			$done = wp_delete_term( $id, 'ext_topic' );
	}
	return is_wp_error( $done ) ? $done->get_error_code() : ( $done ? 'done' : 'none' );
}

// The Ajax action ext_duplicate: what a duplicator does of a post for the
// person using it, with the checks the host makes for the extension.
$hyscribe_test_duplicate_ajax = function () {
	$id = absint( $_POST['id'] ?? 0 );
	if ( str_starts_with( $_POST['op'] ?? '', 'term-' ) ) {
		wp_send_json( array( 'answer' => hyscribe_test_change_term( $id, $_POST['op'] ) ) );
	}
	if ( isset( $_POST['op'] ) ) {
		wp_send_json( array( 'answer' => hyscribe_test_change( $id, $_POST['op'] ) ) );
	}
	$answer = hyscribe_test_duplicate( $id, $_POST['status'] ?? 'draft', isset( $_POST['author'] ) ? absint( $_POST['author'] ) : null );
	wp_send_json( array( 'answer' => $answer ) );
};
add_action( 'wp_ajax_ext_duplicate', $hyscribe_test_duplicate_ajax );
add_action( 'wp_ajax_nopriv_ext_duplicate', $hyscribe_test_duplicate_ajax );

// While `ext_inside` is set, the title or name the site answers inside the
// hooks of a save, added to the option.
if ( get_option( 'ext_inside' ) ) {
	add_action(
		'save_post',
		function ( $id ) {
			if ( 1 === $id ) {
				update_option( 'ext_inside', get_option( 'ext_inside' ) . '|' . get_post_field( 'post_title', $id ) );
			}
		}
	);
	add_action(
		'edited_term',
		function ( $id, $tt_id, $taxonomy ) {
			if ( 1 === $id ) {
				update_option( 'ext_inside', get_option( 'ext_inside' ) . '|' . get_term( $id, $taxonomy )->name );
			}
		},
		10,
		3
	);
}

// The admin action ext_copy: the copy a list's row link asks for, after the
// link's own nonce and the right to edit the post; and ext_quiet, which does
// nothing.
add_action(
	'admin_action_ext_copy',
	function () {
		$id = absint( $_REQUEST['post'] ?? 0 );
		if ( 0 === $id ) {
			wp_die( 'No post to copy has been supplied!' );
		}
		if ( ! wp_verify_nonce( $_REQUEST['_wpnonce'] ?? '', "ext-copy_$id" ) ) {
			wp_die( 'The link you followed has expired.', '', 403 );
		}
		if ( ! current_user_can( 'edit_post', $id ) ) {
			wp_die( 'Sorry, you are not allowed to copy this post.', '', 403 );
		}
		$answer = hyscribe_test_duplicate( $id, 'draft', null );
		wp_safe_redirect( admin_url( "edit.php?ext_copied=$answer" ) );
		exit;
	}
);
add_action( 'admin_action_ext_quiet', '__return_null' );

// The shop's admin in the states of `ext_hooks` that start with `store`, over
// the types of `ext_catalog`: a type with no screens, a reviews page under
// the products' menu whose bulk action its load action answers and which
// enqueues while it prints, assets versioned by the post being edited, and
// an admin_init that sends the user out or stops.
if ( 0 === strpos( (string) get_option( 'ext_hooks' ), 'store' ) ) {
	add_action(
		'init',
		function () {
			register_post_type(
				'ext_closed',
				array(
					'public'  => true,
					'show_ui' => false,
				)
			);
		}
	);
	add_action(
		'admin_menu',
		function () {
			add_submenu_page( 'edit.php?post_type=ext_product', 'Reviews', 'Reviews', 'moderate_comments', 'hyscribe-test-reviews', 'hyscribe_test_store_page' );
		}
	);
	add_action(
		'load-ext_product_page_hyscribe-test-reviews',
		function () {
			if ( ! isset( $_REQUEST['action'] ) ) {
				return;
			}
			if ( ! wp_verify_nonce( $_REQUEST['_wpnonce'] ?? '', 'bulk-reviews' ) ) {
				wp_die( 'The link you followed has expired.', '', 403 );
			}
			wp_safe_redirect( admin_url( 'edit.php?post_type=ext_product&page=hyscribe-test-reviews&done=' . $_REQUEST['action'] ) );
			exit;
		}
	);
	add_action(
		'admin_init',
		function () {
			$on = get_option( 'ext_hooks' );
			if ( 'store-all' === $on || ( 'store-out' === $on && ! current_user_can( 'edit_posts' ) ) ) {
				wp_safe_redirect( home_url( '/?ext-account' ) );
				exit;
			}
			if ( 'store-away' === $on ) {
				wp_safe_redirect( 'https://evil.test/x' );
				exit;
			}
			if ( 'store-die' === $on ) {
				wp_die( '<p>Closed.</p>', 'Closed', 403 );
			}
		}
	);
	add_action(
		'admin_enqueue_scripts',
		function () {
			$version = 'p' . (int) get_the_ID();
			$url     = plugins_url( 'css/admin.css', __FILE__ );
			wp_register_style( 'ext-base', $url, array(), $version, 'all' );
			wp_register_style( 'ext-early', $url, array( 'ext-base' ), $version, 'print' );
			wp_enqueue_style( 'ext-early' );
			wp_register_script( 'ext-early', $url, array(), $version, true );
			wp_enqueue_script( 'ext-early' );
		}
	);
}

// The states `store-screen*`: the current screen and some assets' status at
// each hook, printed in the footer, or a core screen ended as it loads.
if ( 0 === strpos( (string) get_option( 'ext_hooks' ), 'store-screen' ) ) {
	$hyscribe_test_seen   = new ArrayObject();
	$hyscribe_test_screen = function () use ( $hyscribe_test_seen ) {
		$hook = current_filter();
		$way  = get_option( 'ext_hooks' );
		if ( 0 === strpos( $hook, 'load-' ) ) {
			if ( 'store-screen-die' === $way ) {
				wp_die( '<p>Shut.</p>', 'Shut', 403 );
			}
			if ( 'store-screen-out' === $way && 'load-profile.php' !== $hook ) {
				wp_safe_redirect( admin_url( 'profile.php' ) );
				exit;
			}
		}
		$screen = get_current_screen();
		$seen   = $screen
			? implode( '/', array( $screen->id, $screen->base, $screen->action, $screen->post_type, $screen->taxonomy, (int) $screen->is_block_editor ) )
			: 'none';
		foreach ( array( 'common', 'utils', 'jquery', 'ext-early', 'wp-api-fetch', 'none' ) as $handle ) {
			$seen .= ' ';
			foreach ( array( 'registered', 'enqueued', 'to_do', 'done' ) as $status ) {
				$seen .= (int) wp_script_is( $handle, $status );
			}
		}
		foreach ( array( 'admin-bar', 'colors', 'ext-early', 'wp-components', 'none' ) as $handle ) {
			$seen .= ' ';
			foreach ( array( 'registered', 'enqueued', 'to_do', 'done' ) as $status ) {
				$seen .= (int) wp_style_is( $handle, $status );
			}
		}
		$hyscribe_test_seen->append( "<p class=\"ext-screen\" title=\"$hook $seen\"></p>\n" );
		if ( 'admin_footer' === $hook ) {
			echo implode( '', $hyscribe_test_seen->getArrayCopy() );
		}
	};
	foreach ( array( 'index', 'edit', 'post', 'page', 'post-new', 'page-new', 'edit-tags', 'categories', 'term', 'upload', 'media-new', 'edit-comments', 'users', 'user-new', 'profile', 'tools', 'options-general', 'options', 'options-permalink', 'plugins' ) as $hyscribe_test_file ) {
		add_action( "load-$hyscribe_test_file.php", $hyscribe_test_screen );
	}
	add_action( 'admin_init', $hyscribe_test_screen, 11 );
	add_action( 'admin_enqueue_scripts', $hyscribe_test_screen, 11 );
	add_action( 'admin_footer', $hyscribe_test_screen );
}

function hyscribe_test_store_page() {
	$url = plugins_url( 'css/admin.css', __FILE__ );
	wp_register_style( 'ext-late', $url, array(), '1.0', 'screen and (min-width:9px)' );
	wp_enqueue_style( 'ext-late' );
	wp_register_script( 'ext-late', $url, array(), '1.0', false );
	wp_enqueue_script( 'ext-late' );
	if ( isset( $_GET['media'] ) ) {
		wp_enqueue_media();
	}
	echo '<div class="wrap"><h1>Reviews</h1>';
	wp_nonce_field( 'bulk-reviews' );
	foreach ( array( 'hirt', 'S', '%', '', 'none' ) as $name ) {
		$terms = get_terms(
			array(
				'taxonomy'   => 'ext_product_cat',
				'hide_empty' => false,
				'fields'     => 'ids',
				'name__like' => $name,
			)
		);
		echo '<p class="ext-found" title=\'' . wp_json_encode( $terms ) . '\'></p>';
	}
	echo '<i id="max">' . (int) wp_max_upload_size() . '</i></div>';
}

// The Ajax action ext_staff: what a shop's staff does of a review, with the
// checks the host makes for the extension.
$hyscribe_test_staff_ajax = function () {
	$id = absint( $_POST['id'] ?? 0 );
	switch ( $_POST['op'] ?? '' ) {
		case 'who':
			$answer = is_user_logged_in() ? wp_get_current_user()->user_login : 'nobody';
			break;
		case 'nonce':
			$answer = wp_create_nonce( 'ext_staff' );
			break;
		case 'update':
			$answer = hyscribe_test_update_customer( $id );
			break;
		case 'delete':
			$answer = hyscribe_test_delete_customer( $id );
			break;
		default:
			$answer = hyscribe_test_mark( $id, $_POST['op'] ?? '' );
	}
	wp_send_json( array( 'answer' => $answer ) );
};
add_action( 'wp_ajax_ext_staff', $hyscribe_test_staff_ajax );
add_action( 'wp_ajax_nopriv_ext_staff', $hyscribe_test_staff_ajax );

// Whether the person who sent the form may change the account of $id with
// $cap: null for no such user, else whether their one role is a customer's,
// which gives nothing but read.
function hyscribe_test_staff_may( $id, $cap ) {
	if ( ! is_user_logged_in() || ! wp_verify_nonce( $_POST['nonce'] ?? '', 'ext_staff' ) || get_current_user_id() === $id || ! current_user_can( $cap, $id ) ) {
		return false;
	}
	$user = get_userdata( $id );
	if ( ! $user ) {
		return null;
	}
	return array( 'ext_customer' => true ) === $user->caps && array( 'read' => true ) === array_filter( get_role( 'ext_customer' )->capabilities );
}

function hyscribe_test_update_customer( $id ) {
	$may = hyscribe_test_staff_may( $id, 'edit_user' );
	if ( false === $may ) {
		return 'denied';
	}
	$data = array( 'ID' => $id );
	foreach ( array( 'user_email', 'user_pass' ) as $field ) {
		if ( isset( $_POST[ $field ] ) ) {
			$data[ $field ] = $_POST[ $field ];
		}
	}
	$done = wp_update_user( $data );
	return is_wp_error( $done ) ? $done->get_error_code() : 'done';
}

function hyscribe_test_delete_customer( $id ) {
	require_once ABSPATH . 'wp-admin/includes/user.php';
	$may = hyscribe_test_staff_may( $id, 'delete_user' );
	$heir = isset( $_POST['heir'] ) ? absint( $_POST['heir'] ) : null;
	if ( false === $may || ( $may && null !== $heir && ( $heir === $id || ! get_userdata( $heir ) ) ) ) {
		return 'denied';
	}
	return wp_delete_user( $id, $heir ) ? 'done' : 'none';
}

function hyscribe_test_mark( $id, $op ) {
	if ( ! is_user_logged_in() ) {
		return 'denied';
	}
	$comment = get_comment( $id );
	if ( ! $comment ) {
		return 'none';
	}
	if ( ! in_array( $comment->comment_type, array( 'review', 'ext_review' ), true ) || ! current_user_can( 'edit_comment', $id ) ) {
		return 'denied';
	}
	switch ( $op ) {
		case 'spam':
			$done = wp_spam_comment( $id );
			break;
		case 'unspam':
			$done = wp_unspam_comment( $id );
			break;
		case 'trash':
			$done = wp_trash_comment( $id );
			break;
		default:
			$done = wp_untrash_comment( $id );
	}
	return $done ? 'done' : 'none';
}

// The Ajax action ext_may: what the person may do with a post and with the
// comment of the same ID, a post read only where they may edit it, as the
// host reads it to the extension.
$hyscribe_test_may_ajax = function () {
	$id  = absint( $_POST['id'] ?? 0 );
	$may = array();
	if ( isset( $_POST['caps'] ) ) {
		foreach ( explode( ',', $_POST['caps'] ) as $cap ) {
			$may[ $cap ] = current_user_can( $cap, $id );
		}
		wp_send_json( $may );
	}
	foreach ( array( 'edit_post', 'read_post', 'delete_post' ) as $cap ) {
		$may[ $cap ] = current_user_can( $cap, $id );
	}
	$may['get_post']   = current_user_can( 'edit_post', $id );
	$may['set_status'] = current_user_can( 'edit_comment', $id );
	if ( $may['set_status'] ) {
		wp_set_comment_status( $id, 'hold' );
	}
	wp_send_json( $may );
};
add_action( 'wp_ajax_ext_may', $hyscribe_test_may_ajax );
add_action( 'wp_ajax_nopriv_ext_may', $hyscribe_test_may_ajax );

function hyscribe_test_duplicate( $id, $status, $author ) {
	$source = get_post( $id );
	// A post the person may not edit answers as no post does.
	if ( ! $source || ! in_array( $source->post_type, array( 'post', 'page', 'ext_product' ), true ) || ! current_user_can( 'edit_post', $id ) ) {
		return 'none';
	}
	$type = get_post_type_object( $source->post_type );
	if ( ! current_user_can( $type->cap->create_posts ) ) {
		return 'denied';
	}
	if ( in_array( $status, array( 'publish', 'future', 'private' ), true ) && ! current_user_can( $type->cap->publish_posts ) ) {
		return 'denied';
	}
	if ( null !== $author && get_current_user_id() !== $author ) {
		if ( ! current_user_can( $type->cap->edit_others_posts ) || ! user_can( $author, $type->cap->edit_posts ) ) {
			return 'denied';
		}
	}
	if ( $source->post_parent && ! current_user_can( 'read_post', $source->post_parent ) ) {
		return 'denied';
	}
	$meta = array();
	foreach ( (array) get_post_custom_keys( $id ) as $key ) {
		if ( ! is_protected_meta( $key, 'post' ) ) {
			$meta[ $key ] = get_post_meta( $id, $key, true );
		}
	}
	$thumbnail = get_post_meta( $id, '_thumbnail_id', true );
	if ( '' !== $thumbnail ) {
		$meta['_thumbnail_id'] = $thumbnail;
	}
	$arr = array(
		'post_type'      => $source->post_type,
		'post_title'     => $source->post_title,
		'post_content'   => $source->post_content,
		'post_excerpt'   => $source->post_excerpt,
		'post_status'    => $status,
		'comment_status' => $source->comment_status,
		'ping_status'    => $source->ping_status,
		'post_parent'    => $source->post_parent,
		'menu_order'     => $source->menu_order,
		'meta_input'     => $meta,
	);
	if ( null !== $author ) {
		$arr['post_author'] = $author;
	}
	if ( 'post' === $source->post_type ) {
		$arr['tax_input'] = array(
			'category' => wp_get_post_categories( $id ),
			'post_tag' => wp_get_post_tags( $id, array( 'fields' => 'names' ) ),
		);
	} elseif ( 'ext_product' === $source->post_type ) {
		$arr['tax_input'] = array(
			'ext_product_cat' => wp_get_object_terms( $id, 'ext_product_cat', array( 'fields' => 'ids' ) ),
			'ext_product_tag' => wp_get_object_terms( $id, 'ext_product_tag', array( 'fields' => 'names' ) ),
		);
	}
	$new = wp_insert_post( wp_slash( $arr ), true );
	return is_wp_error( $new ) ? implode( ',', $new->get_error_codes() ) : 'done';
}

// A post changed for the person using the plugin, with the checks the host
// makes for the extension: what that person may not edit answers as no post
// does.
function hyscribe_test_change( $id, $op ) {
	$post = get_post( $id );
	if ( ! $post ) {
		return 'none';
	}
	if ( ! is_user_logged_in() || ! in_array( $post->post_type, array( 'post', 'page', 'ext_product' ), true ) ) {
		return 'denied';
	}
	$edits = current_user_can( 'edit_post', $id );
	if ( 'update' !== $op ) {
		if ( ! current_user_can( 'delete_post', $id ) ) {
			return $edits ? 'denied' : 'none';
		}
		switch ( $op ) {
			case 'trash':
				$done = wp_trash_post( $id );
				break;
			case 'untrash':
				$done = wp_untrash_post( $id );
				break;
			default:
				$done = wp_delete_post( $id, 'destroy' === $op );
		}
		return $done ? 'done' : 'none';
	}
	if ( ! $edits ) {
		return 'none';
	}
	if ( 'trash' === $post->post_status ) {
		return 'invalid';
	}
	$type    = get_post_type_object( $post->post_type );
	$publish = current_user_can( $type->cap->publish_posts );
	$status  = $_POST['status'] ?? $post->post_status;
	if ( $status !== $post->post_status && in_array( $status, array( 'publish', 'future', 'private' ), true ) && ! $publish ) {
		return 'denied';
	}
	if ( ( isset( $_POST['date'] ) || isset( $_POST['password'] ) ) && ! $publish ) {
		return 'denied';
	}
	if ( isset( $_POST['author'] ) && get_current_user_id() !== absint( $_POST['author'] ) ) {
		if ( ! current_user_can( $type->cap->edit_others_posts ) || ! user_can( absint( $_POST['author'] ), $type->cap->edit_posts ) ) {
			return 'denied';
		}
	}
	if ( ! empty( $_POST['parent'] ) && ! current_user_can( 'read_post', absint( $_POST['parent'] ) ) ) {
		return 'denied';
	}
	$arr = array( 'ID' => $id );
	foreach ( array(
		'title'    => 'post_title',
		'content'  => 'post_content',
		'status'   => 'post_status',
		'password' => 'post_password',
		'date'     => 'post_date',
	) as $field => $key ) {
		if ( isset( $_POST[ $field ] ) ) {
			$arr[ $key ] = $_POST[ $field ];
		}
	}
	foreach ( array(
		'author' => 'post_author',
		'parent' => 'post_parent',
	) as $field => $key ) {
		if ( isset( $_POST[ $field ] ) ) {
			$arr[ $key ] = absint( $_POST[ $field ] );
		}
	}
	if ( isset( $_POST['color'] ) ) {
		$arr['meta_input'] = array( 'color' => $_POST['color'] );
	}
	$product = isset( $_POST['product'] );
	if ( isset( $_POST['cats'] ) ) {
		$arr['tax_input'][ $product ? 'ext_product_cat' : 'category' ] = wp_parse_id_list( $_POST['cats'] );
	}
	if ( isset( $_POST['tags'] ) ) {
		$arr['tax_input'][ $product ? 'ext_product_tag' : 'post_tag' ] = $_POST['tags'];
	}
	$updated = wp_update_post( $arr, true );
	return is_wp_error( $updated ) ? implode( ',', $updated->get_error_codes() ) : 'done';
}

// The save actions of posts, terms, users, comments, meta and options, with
// the post types, statuses and taxonomies their dynamic names take.
function hyscribe_test_save_actions() {
	static $names = null;
	if ( null !== $names ) {
		return $names;
	}
	$names    = array_fill_keys(
		array(
			'save_post',
			'wp_insert_post',
			'wp_after_insert_post',
			'post_updated',
			'transition_post_status',
			'pre_post_insert',
			'pre_post_update',
			'post_stuck',
			'post_unstuck',
			'edit_post',
			'before_delete_post',
			'delete_post',
			'deleted_post',
			'wp_trash_post',
			'trashed_post',
			'untrash_post',
			'untrashed_post',
			'pre_untrash_post',
			'wp_untrash_post_status',
			'wp_insert_attachment_data',
			'clean_post_cache',
			'create_term',
			'created_term',
			'edit_term',
			'edited_term',
			'saved_term',
			'pre_delete_term',
			'edit_term_taxonomies',
			'edited_term_taxonomies',
			'delete_term_taxonomy',
			'deleted_term_taxonomy',
			'add_term_relationship',
			'added_term_relationship',
			'delete_term_relationships',
			'deleted_term_relationships',
			'delete_term',
			'edit_terms',
			'edited_terms',
			'edit_term_taxonomy',
			'edited_term_taxonomy',
			'update_term_count',
			'update_post_term_count_statuses',
			'set_object_terms',
			'user_register',
			'profile_update',
			'delete_user',
			'deleted_user',
			'wp_insert_comment',
			'edit_comment',
			'transition_comment_status',
			'comment_post',
			'preprocess_comment',
			'wp_set_comment_status',
			'trash_comment',
			'trashed_comment',
			'untrash_comment',
			'untrashed_comment',
			'spam_comment',
			'spammed_comment',
			'unspam_comment',
			'unspammed_comment',
			'delete_comment',
			'deleted_comment',
			'updated_option',
			'added_option',
			'deleted_option',
			'wp_create_nav_menu',
			'wp_update_nav_menu',
			'wp_delete_nav_menu',
			'wp_add_nav_menu_item',
			'wp_update_nav_menu_item',
		),
		true
	);
	$types    = array( 'post', 'page', 'attachment', 'revision', 'wp_block', 'wp_navigation', 'wp_template', 'wp_template_part', 'wp_global_styles', 'user_request', 'nav_menu_item', 'ext_item' );
	$statuses = array( 'new', 'publish', 'future', 'draft', 'pending', 'private', 'trash', 'auto-draft', 'inherit', 'request-pending', 'request-confirmed', 'request-completed', 'request-failed' );
	foreach ( array( 'post', 'term', 'user', 'comment' ) as $kind ) {
		foreach ( array( 'added', 'updated', 'deleted' ) as $done ) {
			$names[ "{$done}_{$kind}_meta" ] = true;
		}
	}
	foreach ( $types as $type ) {
		$names[ "save_post_$type" ] = true;
		$names[ "edit_post_$type" ] = true;
		foreach ( $statuses as $status ) {
			$names[ "{$status}_$type" ] = true;
		}
	}
	foreach ( $statuses as $old ) {
		foreach ( $statuses as $new ) {
			$names[ "{$old}_to_$new" ] = true;
		}
	}
	foreach ( array( 'category', 'post_tag', 'post_format', 'nav_menu', 'link_category', 'wp_theme', 'wp_template_part_area', 'wp_pattern_category' ) as $taxonomy ) {
		foreach ( array( 'create', 'created', 'edit', 'edited', 'saved', 'delete' ) as $done ) {
			$names[ "{$done}_$taxonomy" ] = true;
		}
	}
	return $names;
}

// The before actions of meta, the older post and comment actions and the
// transients' actions, recorded for the cases of `hooks-` only (the global is
// set by reference/save-hooks/run.php), so that the cases before them record
// what they did.
function hyscribe_test_more_save_actions() {
	$names = array();
	if ( empty( $GLOBALS['hyscribe_test_more_hooks'] ) ) {
		return $names;
	}
	foreach ( array( 'post', 'term', 'user', 'comment' ) as $kind ) {
		foreach ( array( 'add', 'update', 'delete' ) as $before ) {
			$names[ "{$before}_{$kind}_meta" ] = true;
		}
	}
	foreach ( array( 'update', 'updated', 'delete', 'deleted' ) as $old ) {
		$names[ "{$old}_postmeta" ]    = true;
		$names[ "{$old}_commentmeta" ] = true;
	}
	foreach ( array( 'set_transient', 'deleted_transient', 'set_site_transient', 'deleted_site_transient', 'set_transient_ext_t', 'delete_transient_ext_t', 'set_site_transient_ext_t', 'delete_site_transient_ext_t' ) as $name ) {
		$names[ $name ] = true;
	}
	return $names;
}

// While `ext_hooks` is `saves` as the plugin loads: each save action fired,
// as a row of its own table, its message the action and its arguments as JSON.
if ( 'saves' === get_option( 'ext_hooks' ) ) {
	add_action(
		'all',
		function ( $hook, ...$args ) {
			global $wpdb;
			static $busy = false;
			$filters = array( 'preprocess_comment', 'update_post_term_count_statuses', 'pre_untrash_post', 'wp_untrash_post_status', 'wp_insert_attachment_data' );
			// An action has been counted by now; a filter of the same name has not.
			if ( $busy || ( ! did_action( $hook ) && ! in_array( $hook, $filters, true ) ) || ( ! isset( hyscribe_test_save_actions()[ $hook ] ) && ! isset( hyscribe_test_more_save_actions()[ $hook ] ) ) ) {
				return;
			}
			$busy = true;
			foreach ( $args as $n => $arg ) {
				// What an extension is given of a taxonomy.
				if ( $arg instanceof WP_Taxonomy ) {
					$args[ $n ] = array(
						'name'         => $arg->name,
						'object_type'  => $arg->object_type,
						'hierarchical' => $arg->hierarchical,
					);
				}
			}
			$wpdb->insert(
				$wpdb->prefix . 'ext_log',
				array(
					'created' => current_time( 'mysql' ),
					'level'   => 'save',
					'message' => $hook . "\t" . wp_json_encode( $args ),
				)
			);
			$busy = false;
		},
		10,
		99
	);
}

// The catalogue's changes to the main query, as WooCommerce's WC_Query makes
// them, over reference/main-query/content.sql: `ext_catalog` names the state.
// The extension makes the same changes through typed calls (ADR 0033).
function hyscribe_test_catalog_state( $query ) {
	// A state `sticky-<name>` is `<name>` with a sticky post; see main-query/golden.sh.
	$state = (string) get_option( 'ext_catalog' );
	return $query->is_main_query() ? preg_replace( '/^sticky-/', '', $state ) : '';
}

add_action(
	'pre_get_posts',
	function ( $query ) {
		if ( 'only' === get_option( 'ext_catalog' ) && $query->is_main_query() ) {
			$query->set( 'post__in', array( 851 ) );
			return;
		}
		$state = hyscribe_test_catalog_state( $query );
		switch ( $state ) {
			case 'vars':
				// What `get()` answers and which conditional tags hold, in a header.
				$names = array( 'paged', 'posts_per_page', 'orderby', 'order', 's', 'cat', 'p', 'page_id', 'year', 'monthnum', 'm', 'post_type', 'post_status', 'nopaging', 'offset', 'meta_key', 'author', 'name', 'tag', 'category_name', 'feed', 'ignore_sticky_posts', 'no_found_rows', 'unset_var', 'day', 'w', 'hour', 'minute', 'second', 'menu_order', 'attachment_id', 'post_parent', 'fields', 'error', 'preview', 'embed', 'tag_id', 'author_name', 'category__in', 'post__in', 'tag__in', 'author__in', 'post__not_in' );
				$got   = array();
				foreach ( $names as $name ) {
					$got[ $name ] = $query->get( $name );
				}
				foreach ( array( 'ext_product', 'ext_product_tag', 'ext_ctx' ) as $name ) {
					if ( '' !== $query->get( $name ) ) {
						$got[ $name ] = $query->get( $name );
					}
				}
				$tags = array( 'is_home', 'is_front_page', 'is_archive', 'is_search', 'is_feed', 'is_paged', 'is_category', 'is_tag', 'is_tax', 'is_author', 'is_date', 'is_year', 'is_month', 'is_day', 'is_post_type_archive', 'is_singular', 'is_single', 'is_page', 'is_attachment', 'is_404' );
				$held  = array();
				foreach ( $tags as $tag ) {
					if ( $query->$tag() ) {
						$held[] = $tag;
					}
				}
				// The same tags and three values as functions, which answer before the page.
				$global = array( 'uri=' . $_SERVER['REQUEST_URI'], 'rtl=' . (int) is_rtl(), 'hash=' . strlen( wp_hash( 'a' ) ) );
				foreach ( $tags as $tag ) {
					if ( $tag() ) {
						$global[] = $tag;
					}
				}
				header( 'X-Mq-Vars: ' . wp_json_encode( array( 'vars' => $got, 'flags' => $held, 'global' => $global ) ) );
				break;
			case 'price':
			case 'price-desc':
			case 'popularity':
			case 'rating':
			case 'filter':
				$query->set( 'orderby', explode( '-', $state )[0] );
				$query->set( 'order', 'price-desc' === $state ? 'DESC' : 'ASC' );
				$query->set( 'meta_key', '' );
				$query->set( 'wc_query', 'product_query' );
				$query->set( 'post__in', array() );
				break;
			case 'hide':
				$hidden = array(
					array(
						'taxonomy' => 'post_tag',
						'field'    => 'term_taxonomy_id',
						'terms'    => array( 861 ),
						'operator' => 'NOT IN',
					),
				);
				$query->set( 'tax_query', $hidden );
				$query->set( 'posts_per_page', 2 );
				$query->set( 'orderby', 'title' );
				$query->set( 'order', 'ASC' );
				break;
			case 'any':
				$query->set(
					'tax_query',
					array(
						'relation' => 'OR',
						array(
							'taxonomy' => 'post_tag',
							'terms'    => array( 860 ),
						),
						array(
							'relation' => 'AND',
							array(
								'taxonomy' => 'category',
								'field'    => 'name',
								'terms'    => 'Uncategorized',
							),
							array(
								'taxonomy' => 'post_tag',
								'operator' => 'NOT EXISTS',
							),
						),
					)
				);
				$query->set(
					'meta_query',
					array(
						'relation' => 'OR',
						array(
							'key'   => '_ext',
							'value' => 'x',
						),
						array(
							'key'     => '_ext',
							'compare' => 'NOT EXISTS',
						),
					)
				);
				break;
			case 'any-tag':
				$query->set(
					'tax_query',
					array(
						'relation' => 'OR',
						array(
							'taxonomy' => 'post_tag',
							'terms'    => array( 860 ),
						),
					)
				);
				break;
			case 'terms':
				$terms = array(
					array(
						'taxonomy' => 'category',
						'field'    => 'slug',
						'terms'    => array( 'uncategorized' ),
					),
					array(
						'taxonomy' => 'post_tag',
						'terms'    => array( 860 ),
						'operator' => 'NOT IN',
					),
				);
				$query->set( 'tax_query', $terms );
				$query->set(
					'meta_query',
					array(
						array(
							'key'   => '_ext',
							'value' => 'x',
						),
					)
				);
				$query->set( 'post__in', array( 851, 853, 858 ) );
				$query->set( 'order', 'ASC' );
				break;
			case 'per-page':
				$query->set( 'posts_per_page', 3 );
				$query->set( 'orderby', 'menu_order title' );
				$query->set( 'order', 'ASC' );
				break;
		}
	}
);

function hyscribe_test_lookup_join() {
	global $wpdb;
	return " LEFT JOIN {$wpdb->prefix}ext_lookup lookup ON {$wpdb->posts}.ID = lookup.product_id ";
}

add_filter(
	'posts_where',
	function ( $where, $query ) {
		global $wpdb;
		$state = hyscribe_test_catalog_state( $query );
		// A join that never comes: the query fails and finds nothing.
		if ( 'dangling' === $state ) {
			$where .= ' AND gone.x = 1';
		}
		if ( 'filter' === $state ) {
			$where .= $wpdb->prepare( ' AND lookup.min_price <= %f AND lookup.max_price >= %d', 20.0, 10 );
		}
		return $where;
	},
	10,
	2
);

add_filter(
	'posts_join',
	function ( $join, $query ) {
		if ( 'filter' === hyscribe_test_catalog_state( $query ) ) {
			$join .= hyscribe_test_lookup_join();
		}
		return $join;
	},
	10,
	2
);

add_filter(
	'posts_clauses',
	function ( $clauses, $query ) {
		if ( 'empty' === get_option( 'ext_catalog' ) && $query->is_singular() ) {
			global $wpdb;
			$clauses['where'] .= $wpdb->prepare( " AND {$wpdb->posts}.ID = %d", 0 );
		}
		$orders = array(
			'price'      => 'lookup.min_price ASC, lookup.product_id ASC',
			'price-desc' => 'lookup.max_price DESC, lookup.product_id DESC',
			'popularity' => 'lookup.total_sales DESC, lookup.product_id DESC',
			'rating'     => 'lookup.average_rating DESC, lookup.rating_count DESC, lookup.product_id DESC',
		);
		$state = hyscribe_test_catalog_state( $query );
		if ( isset( $orders[ $state ] ) ) {
			$clauses['join']   .= hyscribe_test_lookup_join();
			$clauses['orderby'] = $orders[ $state ];
		}
		return $clauses;
	},
	10,
	2
);

// While `ext_hooks` is `interactivity`: a block that seeds state and prints
// the directives the host processes.
if ( 'interactivity' === get_option( 'ext_hooks' ) ) {
	$hyscribe_test_live = function ( $attributes ) {
		wp_interactivity_state(
			'hyscribe-test/cart',
			array(
				'count' => 2,
				'label' => 'Cart',
				'items' => array(
					array( 'id' => 7, 'name' => 'Hat' ),
					array( 'id' => 8, 'name' => 'Mug & Cup' ),
				),
			)
		);
		wp_interactivity_state( 'hyscribe-test/cart', array( 'count' => 3, 'items' => array( 1 => array( 'name' => 'Cup' ) ), 'color' => 'red' ) );
		if ( ! empty( $attributes['derived'] ) ) {
			// Derived state, a closure for each element that names it.
			wp_interactivity_state(
				'hyscribe-test/cart',
				array(
					'tag'     => function () {
						return wp_interactivity_get_element()['attributes']['id'];
					},
					'isCup'   => function () {
						$context = wp_interactivity_get_context();
						return isset( $context['item'] ) && 'Cup' === $context['item']['name'];
					},
					'heading' => function () {
						$state = wp_interactivity_state();
						return $state['label'] . ' (' . $state['count'] . ')';
					},
					'fails'   => function () {
						throw new Exception( 'No answer' );
					},
					'far'     => function () {
						return wp_interactivity_get_context( 'hyscribe-test/other' )['n'];
					},
					'names'   => function () {
						return array( 'One', 'Two' );
					},
					'unread'  => function () {
						return 1;
					},
					'sum'     => array(
						'kept'  => 'k',
						'total' => function () {
							return array( 'value' => 5, 'list' => array( 1, 2 ) );
						},
					),
					'box'     => new stdClass(),
					'none'    => array(),
				)
			);
			$context = wp_interactivity_data_wp_context( array( 'open' => false ), 'hyscribe-test/cart' );
			return '<section class="ext-live" data-wp-interactive="hyscribe-test/cart" ' . $context . ' data-wp-context---other="hyscribe-test/other::{&quot;n&quot;:&quot;far&quot;}">'
				. '<p id="first" data-wp-text="state.tag">x</p>'
				. '<p id="second" data-wp-text="state.tag" data-wp-class--cup="state.isCup">x</p>'
				. '<h2 data-wp-text="state.heading">x</h2>'
				. '<b data-wp-bind--hidden="!state.fails" data-wp-bind--title="state.fails">x</b>'
				. '<b data-wp-bind--hidden="!state.box" data-wp-bind--title="state.box">x</b>'
				. '<b data-wp-bind--hidden="!state.none">x</b>'
				. '<i data-wp-text="state.sum.total.value">x</i><i data-wp-text="state.sum.total.list.length">x</i><i data-wp-text="state.sum.kept">x</i>'
				. '<i data-wp-text="state.far">x</i>'
				. '<ul><template data-wp-each--item="state.items"><li data-wp-text="context.item.name" data-wp-class--cup="state.isCup">n</li></template></ul>'
				. '<ol><template data-wp-each="state.names"><li data-wp-text="context.item">n</li></template></ol>'
				. '</section>';
		}
		$context = wp_interactivity_data_wp_context( array( 'open' => false, 'note' => 'a"b\'c<d&e' ), 'hyscribe-test/cart' );
		return '<section class="ext-live" data-wp-interactive="hyscribe-test/cart" ' . $context . '>'
			. '<span data-wp-text="state.label">x</span>'
			. '<b data-wp-bind--hidden="!context.open" data-wp-bind--title="state.label">y</b>'
			. '<i data-wp-class--on="state.count" data-wp-style--color="state.color">z</i>'
			. '<ul><template data-wp-each--item="state.items"><li data-wp-text="context.item.name">n</li></template></ul>'
			. '</section>';
	};
	$hyscribe_test_register_live = function () use ( $hyscribe_test_live ) {
		register_block_type( __DIR__ . '/blocks/live', array( 'render_callback' => $hyscribe_test_live ) );
	};
	if ( did_action( 'init' ) ) {
		$hyscribe_test_register_live();
	} else {
		add_action( 'init', $hyscribe_test_register_live );
	}
}

// While `ext_hooks` is `blocks`: three block types registered from block.json
// (a card that provides context, one hooked into `core/post-title` and
// `core/post-content`, and one that allows a single instance, hooked last in
// `core/post-content`), and the filters of the Block Hooks algorithm and of
// `render_block_context`. Each block prints what it was handed.
if ( 'blocks' === get_option( 'ext_hooks' ) ) {
	$hyscribe_test_card = function ( $attributes, $content, $block ) {
		$context = $block->context;
		$count   = function ( $blocks ) use ( &$count ) {
			$n = 0;
			foreach ( $blocks as $inner ) {
				$n += 1 + $count( $inner['innerBlocks'] );
			}
			return $n;
		};
		$query = isset( $context['query'] ) && is_array( $context['query'] ) ? $context['query'] : array();
		$out   = array(
			'name'     => $block->name,
			'label'    => $attributes['label'],
			'postId'   => $context['postId'] ?? null,
			'postType' => $context['postType'] ?? null,
			'queryId'  => $context['queryId'] ?? null,
			'perPage'  => $query['perPage'] ?? null,
			'scope'    => $context['hyscribe-test/scope'] ?? null,
			'filtered' => $context['hyscribe-test/filtered'] ?? null,
			'extra'    => $context['hyscribe-test/extra'] ?? null,
			'undecl'   => $context['hyscribe-test/undeclared'] ?? null,
			'keys'     => count( $context ),
			'inner'    => $count( $block->parsed_block['innerBlocks'] ),
			'loop'     => var_export( in_the_loop(), true ),
			'id'       => var_export( get_the_ID(), true ),
		);
		// Plain `key=value;...` text: nothing for wptexturize to change.
		$fields = array();
		foreach ( $out as $name => $value ) {
			$fields[] = $name . '=' . ( null === $value ? 'null' : $value );
		}
		return '<i class="ext-bc">' . implode( ';', $fields ) . '</i>' . $content;
	};

	$hyscribe_test_register = function () use ( $hyscribe_test_card ) {
		foreach ( array( 'ctx', 'hooked', 'single' ) as $folder ) {
			register_block_type( __DIR__ . '/blocks/' . $folder, array( 'render_callback' => $hyscribe_test_card ) );
		}
	};
	// Loaded by the write oracle after `init`, the types are made at once.
	if ( did_action( 'init' ) ) {
		$hyscribe_test_register();
	} else {
		add_action( 'init', $hyscribe_test_register );
	}

	add_filter(
		'render_block_context',
		function ( $context, $parsed_block ) {
			if ( 'hyscribe-test/card' === $parsed_block['blockName'] ) {
				$context['hyscribe-test/filtered'] = 'yes';
				// The card's label says what else the filter does to its context.
				$label = $parsed_block['attrs']['label'] ?? 'plain';
				if ( 'add' === $label ) {
					$context['hyscribe-test/extra']      = 'added';
					$context['hyscribe-test/undeclared'] = 'added';
				} elseif ( 'drop' === $label ) {
					unset( $context['hyscribe-test/scope'], $context['postId'] );
				} elseif ( 'change' === $label ) {
					$context['postType'] = 'changed';
				}
			}
			return $context;
		},
		10,
		3
	);

	add_filter(
		'hooked_block_types',
		function ( $types, $position, $anchor ) {
			if ( 'before' === $position && 'core/site-title' === $anchor ) {
				$types[] = 'hyscribe-test/hooked';
			}
			return $types;
		},
		10,
		4
	);

	add_filter(
		'hooked_block_hyscribe-test/hooked',
		function ( $parsed, $type, $position ) {
			$parsed['attrs'] = array( 'label' => 'hooked-' . $position );
			return $parsed;
		},
		10,
		5
	);
}

// While `ext_hooks` is `compose`: a block that renders its inner blocks once
// for each post it lists, as WooCommerce's product template does, then the
// blocks of a text of its own, with what the block supports and the style
// helpers answer it; the card, and the filters of a block's data and output.
// `loops` adds the block that gives a query, below.
if ( in_array( get_option( 'ext_hooks' ), array( 'compose', 'loops' ), true ) ) {
	$hyscribe_test_shown = function ( $value ) {
		return esc_html( null === $value ? 'null' : ( is_bool( $value ) ? var_export( $value, true ) : (string) $value ) );
	};
	$hyscribe_test_each  = function ( $attributes, $content, $block ) use ( $hyscribe_test_shown ) {
		global $post;
		$outer = $post;
		$out   = '<!--each--><div ' . get_block_wrapper_attributes(
			array(
				'class'  => 'ext-each',
				'style'  => 'margin:1px;',
				'data-n' => (string) count( $attributes['ids'] ),
			)
		) . '>' . $content;
		foreach ( $attributes['ids'] as $id ) {
			$html = '';
			// What the host checks for an extension.
			if ( is_post_publicly_viewable( $id ) || current_user_can( 'read_post', $id ) ) {
				$post = get_post( $id );
				setup_postdata( $post );
				$parsed              = $block->parsed_block;
				$parsed['blockName'] = 'core/null';
				$html                = ( new WP_Block(
					$parsed,
					array(
						'postType' => get_post_type( $id ),
						'postId'   => $id,
					) + ( $attributes['give'] ?? array() )
				) )->render( array( 'dynamic' => false ) );
			}
			$out .= '<section>' . $html . '</section>';
		}
		$post = $outer;
		setup_postdata( $post );
		$out .= do_blocks( $attributes['text'] );
		if ( $attributes['tools'] ) {
			$fluid = array( 'typography' => array( 'fluid' => true ) );
			$tools = array(
				get_block_wrapper_attributes(),
				safecss_filter_attr( 'color:red;position:fixed;width:expression(1);margin:2px' ),
				wp_get_typography_font_size_value( array( 'size' => '2rem', 'fluid' => array( 'min' => '1rem', 'max' => '3rem' ) ) ),
				wp_get_typography_font_size_value( array( 'size' => '20px' ) ),
				wp_get_typography_font_size_value( array( 'name' => 'none' ) ),
				wp_get_typography_font_size_value( array( 'size' => '20px' ), $fluid ),
				wp_get_typography_font_size_value( array( 'size' => '20px', 'fluid' => false ), $fluid ),
				post_password_required( 7714 ),
				post_password_required( 1 ),
			);
			$out  .= '<pre>' . implode( "\n", array_map( $hyscribe_test_shown, $tools ) ) . '</pre>';
		}
		return $out . '</div><!--/each-->';
	};
	$hyscribe_test_cards = function ( $attributes, $content, $block ) {
		$fields = array( $attributes['label'] );
		foreach ( array( 'postId', 'postType', 'hyscribe-test/scope' ) as $name ) {
			$fields[] = $block->context[ $name ] ?? 'null';
		}
		$fields[] = var_export( get_the_ID(), true );
		return '<!--each--><i>' . implode( ';', $fields ) . '</i>' . $content . '<!--/each-->';
	};
	$hyscribe_test_register_each = function () use ( $hyscribe_test_each, $hyscribe_test_cards ) {
		register_block_type(
			__DIR__ . '/blocks/each',
			array(
				'render_callback'   => $hyscribe_test_each,
				'skip_inner_blocks' => true,
			)
		);
		register_block_type( __DIR__ . '/blocks/ctx', array( 'render_callback' => $hyscribe_test_cards ) );
	};
	if ( did_action( 'init' ) ) {
		$hyscribe_test_register_each();
	} else {
		add_action( 'init', $hyscribe_test_register_each );
	}
	add_filter(
		'render_block_data',
		function ( $parsed, $source, $parent ) {
			$attrs = $parsed['attrs'] ?? array();
			if ( 'data' === ( $attrs['label'] ?? '' ) ) {
				$parsed['attrs']['label'] = $source['attrs']['label'] . ' in ' . ( $parent ? $parent->name : 'none' );
			} elseif ( 'swap' === ( $attrs['className'] ?? '' ) ) {
				$parsed = parse_blocks( '<!-- wp:heading --><h2>Swapped</h2><!-- /wp:heading -->' )[0];
			}
			return $parsed;
		},
		10,
		3
	);
	foreach ( array( 'hyscribe-test/each', 'core/null' ) as $name ) {
		add_filter(
			'render_block_' . $name,
			function ( $html, $parsed ) {
				return $html . '<!--rb:' . $parsed['blockName'] . '-->';
			},
			10,
			2
		);
	}
}

// While `ext_hooks` is `loops`: a block that gives its inner blocks a query,
// as WooCommerce's product collection does, and the filter of the query's
// arguments, which the query's `ext` says how to change. The block prints
// what the filter was handed since the last one.
if ( 'loops' === get_option( 'ext_hooks' ) ) {
	$hyscribe_test_vars = array();
	$hyscribe_test_loop = function ( $attributes, $content ) use ( &$hyscribe_test_vars ) {
		$handed             = implode( "\n", $hyscribe_test_vars );
		$hyscribe_test_vars = array();
		return '<!--each--><div ' . get_block_wrapper_attributes() . '>' . $content . '</div><pre>' . esc_html( $handed ) . '</pre><!--/each-->';
	};
	$hyscribe_test_register_loop = function () use ( $hyscribe_test_loop ) {
		register_block_type( __DIR__ . '/blocks/loop', array( 'render_callback' => $hyscribe_test_loop ) );
	};
	if ( did_action( 'init' ) ) {
		$hyscribe_test_register_loop();
	} else {
		add_action( 'init', $hyscribe_test_register_loop );
	}
	add_filter(
		'query_loop_block_query_vars',
		function ( $query, $block, $page ) use ( &$hyscribe_test_vars ) {
			$hyscribe_test_vars[] = $block->name . ' ' . $page . ' ' . wp_json_encode( $block->context ) . ' ' . wp_json_encode( $query );
			switch ( $block->context['query']['ext'] ?? '' ) {
				case 'ids':
					$query['post__in'] = array( 7723, 1, 7722, 7724, 7725 );
					$query['orderby']  = 'post__in';
					break;
				case 'meta':
					$query['meta_query'] = array( array( 'key' => '_ext', 'value' => '1' ) );
					break;
				case 'tag':
					$query['tax_query'] = array( array( 'taxonomy' => 'post_tag', 'field' => 'slug', 'terms' => array( 'ext-blue' ) ) );
					break;
				case 'all':
					$query['posts_per_page'] = -1;
					break;
				case 'uncounted':
					$query['no_found_rows'] = true;
					break;
				case 'product':
					$query['post_type'] = 'ext_product';
					break;
				case 'empty':
					return array();
				case 'nothing':
					return null;
			}
			return $query;
		},
		10,
		3
	);
}

// While `ext_hooks` is `patterns`: block patterns and categories of its own,
// one of them in another, one of core's in another's place, and some of
// core's taken out, then one of what the calls answered.
if ( 'patterns' === get_option( 'ext_hooks' ) ) {
	add_action(
		'init',
		function () {
			$button  = '<!-- wp:paragraph -->\n<p>Buy now</p>\n<!-- /wp:paragraph -->';
			$button  = str_replace( '\n', "\n", $button );
			$answers = array(
				register_block_pattern_category( 'ext-shop', array( 'label' => 'Shop & more', 'description' => 'Of the shop.' ) ),
				register_block_pattern_category( 'ext-gone', array( 'label' => 'Gone' ) ),
				register_block_pattern_category( 'featured', array( 'label' => 'Ext featured' ) ),
				register_block_pattern( 'hyscribe-test/buy', array( 'title' => 'Buy', 'content' => $button, 'categories' => array( 'ext-shop', 'buttons' ), 'keywords' => array( 'shop' ), 'blockTypes' => array( 'core/paragraph' ), 'postTypes' => array( 'page' ), 'templateTypes' => array( 'single' ), 'viewportWidth' => 700, 'inserter' => false, 'description' => 'A <b>button</b>.', 'source' => 'plugin' ) ),
				register_block_pattern( 'hyscribe-test/page', array( 'title' => 'Page', 'content' => '<!-- wp:group --><div class="wp-block-group"><!-- wp:pattern {"slug":"hyscribe-test/buy"} /--><!-- wp:pattern {"slug":"hyscribe-test/page"} /--></div><!-- /wp:group -->' ) ),
				register_block_pattern( 'hyscribe-test/gone', array( 'title' => 'Gone', 'content' => 'x' ) ),
				register_block_pattern( 'hyscribe-test/twice', array( 'title' => 'First', 'content' => 'x' ) ),
				register_block_pattern( 'hyscribe-test/twice', array( 'title' => 'Second', 'content' => $button ) ),
				register_block_pattern( 'core/query-small-posts', array( 'title' => 'Ext small', 'content' => $button ) ),
				@register_block_pattern( 'hyscribe-test/bad', array( 'title' => 'Bad' ) ),
				unregister_block_pattern( 'hyscribe-test/gone' ),
				unregister_block_pattern( 'core/query-grid-posts' ),
				@unregister_block_pattern( 'core/query-grid-posts' ),
				@unregister_block_pattern( 'hyscribe-test/none' ),
				unregister_block_pattern_category( 'ext-gone' ),
				unregister_block_pattern_category( 'gallery' ),
				@unregister_block_pattern_category( 'gallery' ),
			);
			register_block_pattern( 'hyscribe-test/answers', array( 'title' => 'Answers', 'content' => wp_json_encode( $answers ) ) );
		}
	);
}

// The recurrences the manifest's `[hooks] schedules` adds (SDK 0.9).
add_filter(
	'cron_schedules',
	function ( $schedules ) {
		$schedules['ext_minute']    = array(
			'interval' => 60,
			'display'  => 'Every minute',
		);
		$schedules['ext_week'] = array(
			'interval' => 604800,
			'display'  => 'Every seven days',
		);
		return $schedules;
	}
);

// The hooks of a user's screens and checks, in the user-hooks states; with
// user-hooks-none no query argument is removable.
if ( 0 === strpos( (string) get_option( 'ext_hooks' ), 'user-hooks' ) ) {
	add_filter(
		'login_message',
		function ( $message ) {
			return $message . '<p class="ext-login">' . strlen( $message ) . '</p>';
		}
	);
	add_action(
		'personal_options',
		function ( $user ) {
			echo '<tr class="ext-personal"><td>' . (int) $user->ID . '</td></tr>';
		}
	);
	add_action(
		'wp_meta',
		function () {
			echo '<li class="ext-meta">ext</li>';
		}
	);
	add_filter(
		'removable_query_args',
		function ( $args ) {
			if ( 'user-hooks-none' === get_option( 'ext_hooks' ) ) {
				return array();
			}
			$args[] = 'ext_note';
			return $args;
		}
	);
	foreach ( array( 'clear_auth_cookie', 'wp_logout' ) as $hook ) {
		add_action(
			$hook,
			function () use ( $hook ) {
				update_option( 'ext_ran', get_option( 'ext_ran', '' ) . $hook . ';' );
			}
		);
	}
	// Whoever edits posts holds ext_lent, the post 7 is open to anyone, and no one
	// keeps ext_cap.
	add_filter(
		'user_has_cap',
		function ( $allcaps, $caps, $args, $user ) {
			$allcaps['ext_lent'] = ! empty( $allcaps['edit_posts'] ) && $user->ID === $args[1];
			if ( in_array( 'ext_open', $caps, true ) && 7 === ( $args[2] ?? 0 ) ) {
				$allcaps['ext_open'] = true;
			}
			unset( $allcaps['ext_cap'] );
			return $allcaps;
		},
		10,
		4
	);
}

// While `ext_hooks` is `titles`: every title WordPress shows through
// the_title gains the ID it is given.
if ( 'titles' === get_option( 'ext_hooks' ) ) {
	add_filter(
		'the_title',
		function ( $title, $id = 'none' ) {
			return $title . ' [t:' . $id . ']';
		},
		10,
		2
	);
}

// While `ext_hooks` is `personal`: the plugin's exporters and erasers of
// personal data, two of each that answer, one of pages, among entries and
// answers that are not as WordPress asks, and its privacy policy text.
if ( 'personal' === get_option( 'ext_hooks' ) ) {
	add_filter(
		'wp_privacy_personal_data_exporters',
		function ( $exporters ) {
			return array_merge(
				$exporters,
				array(
					'ext-orders'  => array(
						'exporter_friendly_name' => 'Orders <b>',
						'callback'               => 'ext_export_orders',
					),
					'ext-text'    => 'not an entry',
					'ext-unnamed' => array( 'callback' => 'ext_export_orders' ),
					'ext-idle'    => array( 'exporter_friendly_name' => 'Idle <b>' ),
					'ext-gone'    => array(
						'exporter_friendly_name' => 'Gone <b>',
						'callback'               => 'ext_export_gone',
					),
					'ext-bad'     => array(
						'exporter_friendly_name' => 'Bad <b>',
						'callback'               => 'ext_export_bad',
					),
					'ext-last'    => array(
						'exporter_friendly_name' => 'Last',
						'callback'               => 'ext_export_last',
					),
				)
			);
		}
	);
	add_filter(
		'wp_privacy_personal_data_erasers',
		function ( $erasers ) {
			return array_merge(
				$erasers,
				array(
					'ext-orders'  => array(
						'eraser_friendly_name' => 'Orders <b>',
						'callback'             => 'ext_erase_orders',
					),
					'ext-text'    => 'not an entry',
					'ext-unnamed' => array( 'callback' => 'ext_erase_orders' ),
					'ext-idle'    => array( 'eraser_friendly_name' => 'Idle <b>' ),
					'ext-gone'    => array(
						'eraser_friendly_name' => 'Gone <b>',
						'callback'             => 'ext_erase_gone',
					),
					'ext-bad'     => array(
						'eraser_friendly_name' => 'Bad <b>',
						'callback'             => 'ext_erase_bad',
					),
					'ext-last'    => array(
						'eraser_friendly_name' => 'Last',
						'callback'             => 'ext_erase_last',
					),
				)
			);
		}
	);
	add_action(
		'admin_init',
		function () {
			wp_add_privacy_policy_content( 'Orders <b>', '<h2>Orders</h2><p class="privacy-policy-tutorial">We keep <em>orders</em>.</p>' );
			wp_add_privacy_policy_content( 'Orders <b>', '<h2>Orders</h2><p class="privacy-policy-tutorial">We keep <em>orders</em>.</p>' );
			wp_add_privacy_policy_content( 'No text', '' );
			wp_add_privacy_policy_content( 'Second', '<p>More.</p>' );
		}
	);

	function ext_export_orders( $email, $page ) {
		$group = array(
			'group_id'          => 'ext-orders',
			'group_label'       => 'Orders & more',
			'group_description' => 'What was ordered.',
		);
		if ( 1 === $page ) {
			$order = array(
				'item_id' => 'order-1',
				'data'    => array(
					array(
						'name'  => 'Number',
						'value' => "1 of $email",
					),
					array(
						'name'  => 'Note',
						'value' => '<a href="https://example.test/">a link</a> <em>and</em> text',
					),
				),
			);
			return array(
				'data' => array( $group + $order ),
				'done' => false,
			);
		}
		$said  = array(
			'email'     => wp_privacy_anonymize_data( 'email', $email ),
			'url'       => wp_privacy_anonymize_data( 'url', 'https://example.test/' ),
			'ip'        => wp_privacy_anonymize_data( 'ip', '203.0.113.9' ),
			'date'      => wp_privacy_anonymize_data( 'date', '2026-01-02 03:04:05' ),
			'text'      => wp_privacy_anonymize_data( 'text', 'Some text' ),
			'longtext'  => wp_privacy_anonymize_data( 'longtext', 'Some text' ),
			'other'     => wp_privacy_anonymize_data( 'other', 'Some text' ),
			'title'     => sanitize_title( "Héllo Wörld & <b>More</b> 50% \u{2013} ok" ),
			'query'     => sanitize_title( 'Héllo Wörld', '', 'query' ),
			'fallback'  => sanitize_title( '<b></b>', 'none' ),
			'accents'   => remove_accents( 'Ærøskøbing Straße' ),
			'user'      => sanitize_user( 'Jö <b>é</b> &amp; %41x  y!' ),
			'strict'    => sanitize_user( 'Jö <b>é</b> &amp; %41x  y!', true ),
		);
		$pairs = array();
		foreach ( $said as $name => $value ) {
			$pairs[] = array(
				'name'  => $name,
				'value' => $value,
			);
		}
		return array(
			'data' => array(
				$group + array(
					'item_id' => 'order-1',
					'data'    => array(
						array(
							'name'  => 'Paid',
							'value' => 'yes',
						),
					),
				),
				$group + array(
					'item_id' => 'order-2',
					'data'    => $pairs,
				),
			),
			'done' => true,
		);
	}

	function ext_export_bad( $email, $page ) {
		$answers = array(
			1 => 'text',
			2 => array( 'done' => true ),
			3 => array(
				'data' => 'text',
				'done' => true,
			),
			4 => array( 'data' => array() ),
		);
		return $answers[ $page ];
	}

	function ext_export_last() {
		return array(
			'data' => array(),
			'done' => true,
		);
	}

	function ext_erase_orders( $email, $page ) {
		update_option( 'ext_ran', "erased $email $page" );
		return array(
			'items_removed'  => 1 === $page,
			'items_retained' => 2 === $page,
			'messages'       => 1 === $page ? array() : array( 'Order 2 is <em>kept</em> for taxes.' ),
			'done'           => 2 === $page,
		);
	}

	function ext_erase_bad( $email, $page ) {
		$answer = array(
			'items_removed'  => false,
			'items_retained' => false,
			'messages'       => array(),
			'done'           => true,
		);
		if ( 1 === $page ) {
			return 'text';
		}
		if ( 5 === $page ) {
			return array( 'messages' => 'text' ) + $answer;
		}
		$missing = array(
			2 => 'items_removed',
			3 => 'items_retained',
			4 => 'messages',
			6 => 'done',
		);
		unset( $answer[ $missing[ $page ] ] );
		return $answer;
	}

	function ext_erase_last() {
		return array(
			'items_removed'  => false,
			'items_retained' => false,
			'messages'       => array(),
			'done'           => true,
		);
	}
}
