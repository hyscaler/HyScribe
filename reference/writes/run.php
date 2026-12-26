<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Runs one action of actions.php in PHP WordPress, inside a transaction it
// rolls back, and prints the rows the action changed with generated values
// masked (docs/TESTING.md, "Write oracle"). Without an argument it lists the
// actions. hyscribe-testkit's `writes` module takes the same diff in Rust:
// the two must stay alike.

define( 'DISABLE_WP_CRON', true );
// The admin's own requests, where `is_admin()` is true as WordPress loads.
if ( str_starts_with( $argv[1] ?? '', 'admin-' ) ) {
	define( 'WP_ADMIN', true );
}
// HyScribe's default; an action named `*-unfiltered-html` runs as an
// owner's .env that allows unfiltered HTML.
if ( ! str_ends_with( $argv[1] ?? '', '-unfiltered-html' ) ) {
	define( 'DISALLOW_UNFILTERED_HTML', true );
}
// An action named `*-media-trash` runs as an owner's .env with MEDIA_TRASH.
if ( str_ends_with( $argv[1] ?? '', '-media-trash' ) ) {
	define( 'MEDIA_TRASH', true );
}
// A plugin's posts saved in hs-admin, where is_admin() adds display filters.
if ( preg_match( '/^admin-(own|plugins)-/', $argv[1] ?? '' ) ) {
	define( 'WP_ADMIN', true );
}
require '/var/www/html/wp-load.php';

// A function's scope, so no variable here overwrites a WordPress global.
( function ( $argv ) {
	$actions = require __DIR__ . '/actions.php';
	if ( count( $argv ) < 2 ) {
		echo implode( "\n", array_keys( $actions ) ), "\n";
		exit;
	}
	$case = $actions[ $argv[1] ];

	// Table => [auto increment column or null, key columns, column => [table its IDs are of, whole value (true), digit runs (false) or a term map ('map')]].
	$tables = array(
		'wp_posts'              => array( 'ID', array( 'ID' ), array( 'ID' => array( 'wp_posts', true ), 'post_parent' => array( 'wp_posts', true ), 'post_author' => array( 'wp_users', true ), 'guid' => array( 'wp_posts', false ), 'post_name' => array( 'wp_posts', false ) ) ),
		'wp_postmeta'           => array( 'meta_id', array( 'meta_id' ), array( 'meta_id' => array( 'wp_postmeta', true ), 'post_id' => array( 'wp_posts', true ) ) ),
		'wp_comments'           => array( 'comment_ID', array( 'comment_ID' ), array( 'comment_ID' => array( 'wp_comments', true ), 'comment_parent' => array( 'wp_comments', true ), 'comment_post_ID' => array( 'wp_posts', true ), 'user_id' => array( 'wp_users', true ) ) ),
		'wp_commentmeta'        => array( 'meta_id', array( 'meta_id' ), array( 'meta_id' => array( 'wp_commentmeta', true ), 'comment_id' => array( 'wp_comments', true ) ) ),
		'wp_terms'              => array( 'term_id', array( 'term_id' ), array( 'term_id' => array( 'wp_terms', true ), 'slug' => array( 'wp_terms', true ) ) ),
		'wp_term_taxonomy'      => array( 'term_taxonomy_id', array( 'term_taxonomy_id' ), array( 'term_taxonomy_id' => array( 'wp_term_taxonomy', true ), 'term_id' => array( 'wp_terms', true ), 'parent' => array( 'wp_terms', true ) ) ),
		'wp_term_relationships' => array( null, array( 'object_id', 'term_taxonomy_id' ), array( 'object_id' => array( 'wp_posts', true ), 'term_taxonomy_id' => array( 'wp_term_taxonomy', true ) ) ),
		'wp_termmeta'           => array( 'meta_id', array( 'meta_id' ), array( 'meta_id' => array( 'wp_termmeta', true ), 'term_id' => array( 'wp_terms', true ) ) ),
		'wp_options'            => array( 'option_id', array( 'option_name' ), array( 'option_id' => array( 'wp_options', true ), 'option_value' => array( 'wp_terms', 'map' ) ) ),
		'wp_users'              => array( 'ID', array( 'ID' ), array( 'ID' => array( 'wp_users', true ) ) ),
		'wp_usermeta'           => array( 'umeta_id', array( 'umeta_id' ), array( 'umeta_id' => array( 'wp_usermeta', true ), 'user_id' => array( 'wp_users', true ), 'meta_value' => array( 'wp_posts', true ) ) ),
		'wp_links'              => array( 'link_id', array( 'link_id' ), array( 'link_id' => array( 'wp_links', true ), 'link_owner' => array( 'wp_users', true ) ) ),
	);

	// Every row of every table, by the raw key.
	$snapshot = function () use ( $tables ) {
		global $wpdb;
		$all = array();
		foreach ( $tables as $table => list( , $key ) ) {
			$all[ $table ] = array();
			foreach ( $wpdb->get_results( "SELECT * FROM `$table`", ARRAY_A ) as $row ) {
				$all[ $table ][ implode( ',', array_map( fn( $c ) => $row[ $c ], $key ) ) ] = $row;
			}
		}
		return $all;
	};

	global $wpdb;
	wp_set_current_user( 1 );
	// A case's `prepare` makes the state it starts from, kept, before its transaction.
	if ( isset( $case['prepare'] ) ) {
		$case['prepare']();
	}
	$wpdb->query( 'START TRANSACTION' );
	$start  = time();
	$fresh  = $snapshot();
	$state  = isset( $case['setup'] ) ? $case['setup']() : null;
	$before = $snapshot();
	$case['action']( $state );
	$after = $snapshot();
	$end   = time();
	$wpdb->query( 'ROLLBACK' );

	// New IDs in the order of their values, per table: ID => %table:n%.
	$new = array();
	foreach ( $tables as $table => list( $id ) ) {
		$new[ $table ] = array();
		if ( null === $id ) {
			continue;
		}
		$ids = array();
		$old = array_flip( array_column( $fresh[ $table ], $id ) );
		foreach ( array( $before, $after ) as $rows ) {
			foreach ( $rows[ $table ] as $row ) {
				if ( ! isset( $old[ $row[ $id ] ] ) ) {
					$ids[ $row[ $id ] ] = true;
				}
			}
		}
		$ids = array_keys( $ids );
		sort( $ids, SORT_NUMERIC );
		foreach ( $ids as $n => $value ) {
			$new[ $table ][ (string) $value ] = '%' . $table . ':' . ( $n + 1 ) . '%';
		}
	}

	// A `{$taxonomy}_children` map, a:n:{i:<parent>;a:m:{i:<n>;i:<child>;...}...},
	// with its IDs masked; any other value as it is.
	$term_map = function ( $value, $id ) {
		$parents = @unserialize( $value, array( 'allowed_classes' => false ) );
		if ( ! is_array( $parents ) ) {
			return $value;
		}
		$out = 'a:' . count( $parents ) . ':{';
		foreach ( $parents as $parent => $children ) {
			if ( ! is_int( $parent ) || ! is_array( $children ) ) {
				return $value;
			}
			$out .= 'i:' . $id( (string) $parent ) . ';a:' . count( $children ) . ':{';
			foreach ( $children as $n => $child ) {
				if ( ! is_int( $n ) || ! is_int( $child ) ) {
					return $value;
				}
				$out .= "i:$n;i:" . $id( (string) $child ) . ';';
			}
			$out .= '}';
		}
		return $out . '}';
	};

	$mask = function ( $table, $column, $value ) use ( $tables, $new, $start, $end, $term_map ) {
		if ( null === $value ) {
			return null;
		}
		// An upload's folder of the month, and its sizes in bytes, which
		// differ by image encoder (ADR 0015); a theme mod keeps the URL of one.
		if ( ( 'wp_posts' === $table && in_array( $column, array( 'guid', 'post_content' ), true ) ) || ( 'wp_postmeta' === $table && 'meta_value' === $column ) || ( 'wp_options' === $table && 'option_value' === $column ) ) {
			$value = str_replace( gmdate( 'Y/m/', $start ), '%ym%/', $value );
			$value = preg_replace( '/s:8:"filesize";i:\d+;/', 's:8:"filesize";i:%filesize%;', $value );
			// The suffix an image edit gives the copies it keeps, time() . rand( 100, 999 ), in the backup tags and in the names of the files an edit makes (-e<suffix>).
			$value = preg_replace( '/-\d{13}(?=")/', '-%suffix%', $value );
			$value = preg_replace( '/-e\d{13}(?=["\-.])/', '-e%suffix%', $value );
		}
		// The time a changeset's setting was last saved, inside its JSON.
		if ( 'wp_posts' === $table && 'post_content' === $column ) {
			$value = preg_replace_callback(
				'/(?<="date_modified_gmt": ")\d{4}-\d\d-\d\d \d\d:\d\d:\d\d(?=")/',
				fn( $m ) => $m[0] >= gmdate( 'Y-m-d H:i:s', $start ) && $m[0] <= gmdate( 'Y-m-d H:i:s', $end ) ? '%now%' : $m[0],
				$value
			);
		}
		// A password hash: bcrypt salts are random.
		if ( preg_match( '/\A\$wp\$2y\$12\$[.\/A-Za-z0-9]{53}\z/', $value ) ) {
			return '%password%';
		}
		// The hash of a random password reset key.
		$value = preg_replace( '/\$generic\$.{0,40}/s', '%fasthash%', $value );
		// Such dates sort as text in time order.
		$is_date = preg_match( '/\A\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\z/', $value );
		if ( $is_date && $value >= gmdate( 'Y-m-d H:i:s', $start ) && $value <= gmdate( 'Y-m-d H:i:s', $end ) ) {
			return '%now%';
		}
		// From five seconds before, as wp_user_settings() saves a newer cookie's time.
		$value = preg_replace_callback(
			'/\d+/',
			fn( $m ) => strlen( $m[0] ) === 10 && $m[0] >= $start - 5 && $m[0] <= $end ? '%unix%' : $m[0],
			$value
		);
		if ( ! isset( $tables[ $table ][2][ $column ] ) ) {
			return $value;
		}
		list( $of, $whole ) = $tables[ $table ][2][ $column ];
		if ( 'map' === $whole ) {
			return $term_map( $value, fn( $id ) => isset( $new[ $of ][ $id ] ) ? $new[ $of ][ $id ] : $id );
		}
		if ( $whole ) {
			return isset( $new[ $of ][ $value ] ) ? $new[ $of ][ $value ] : $value;
		}
		return preg_replace_callback( '/\d+/', fn( $m ) => isset( $new[ $of ][ $m[0] ] ) ? $new[ $of ][ $m[0] ] : $m[0], $value );
	};

	$escape = function ( $value ) {
		return null === $value ? '\N' : strtr( $value, array( '\\' => '\\\\', "\t" => '\t', "\n" => '\n', "\r" => '\r' ) );
	};

	// Masked rows by masked key.
	$masked = function ( $table, $rows ) use ( $tables, $mask, $escape, $new, $start, $end ) {
		$out = array();
		foreach ( $rows as $row ) {
			foreach ( $row as $column => $value ) {
				$row[ $column ] = $escape( $mask( $table, $column, $value ) );
			}
			// A transient's expiry is the time plus its lifetime.
			if ( 'wp_options' === $table && preg_match( '/\A_(site_)?transient_timeout_/', $row['option_name'] ) ) {
				$row['option_value'] = '%expiry%';
			}
			// wp_reschedule_event() moves an event due at a time of the run on by its interval.
			if ( 'wp_options' === $table && 'cron' === $row['option_name'] ) {
				$row['option_value'] = preg_replace_callback(
					'/\d+/',
					function ( $m ) use ( $start, $end ) {
						foreach ( array( 3600, 43200, 86400, 604800 ) as $interval ) {
							if ( strlen( $m[0] ) === 10 && $m[0] - $interval >= $start - 5 && $m[0] - $interval <= $end ) {
								return "%unix+$interval%";
							}
						}
						return $m[0];
					},
					$row['option_value']
				);
			}
			// update_option_new_admin_email()'s confirmation key is random, as is
			// send_confirmation_on_profile_email()'s.
			if ( 'wp_options' === $table && 'adminhash' === $row['option_name'] ) {
				$row['option_value'] = preg_replace( '/s:32:"[0-9a-f]{32}"/', 's:32:"%hash%"', $row['option_value'] );
			}
			if ( 'wp_usermeta' === $table && '_new_email' === $row['meta_key'] ) {
				$row['meta_value'] = preg_replace( '/s:32:"[0-9a-f]{32}"/', 's:32:"%hash%"', $row['meta_value'] );
			}
			// A new privacy policy page's ID.
			if ( 'wp_options' === $table && 'wp_page_for_privacy_policy' === $row['option_name'] && isset( $new['wp_posts'][ $row['option_value'] ] ) ) {
				$row['option_value'] = $new['wp_posts'][ $row['option_value'] ];
			}
			// The replies a note was trashed with, among the comments of the action.
			if ( 'wp_commentmeta' === $table && '_wp_trash_meta_children' === $row['meta_key'] ) {
				$row['meta_value'] = preg_replace_callback(
					'/(?<=[{;])i:(\d+);i:(\d+);/',
					fn( $m ) => "i:{$m[1]};i:" . ( isset( $new['wp_comments'][ $m[2] ] ) ? $new['wp_comments'][ $m[2] ] : $m[2] ) . ';',
					$row['meta_value']
				);
			}
			// A post's thumbnail among the posts of the action, as an audio file's new cover.
			if ( 'wp_postmeta' === $table && '_thumbnail_id' === $row['meta_key'] && isset( $new['wp_posts'][ $row['meta_value'] ] ) ) {
				$row['meta_value'] = $new['wp_posts'][ $row['meta_value'] ];
			}
			// The items a classic menu's item is under and links to, among the posts of the action.
			if ( 'wp_postmeta' === $table && in_array( $row['meta_key'], array( '_menu_item_menu_item_parent', '_menu_item_object_id' ), true ) && isset( $new['wp_posts'][ $row['meta_value'] ] ) ) {
				$row['meta_value'] = $new['wp_posts'][ $row['meta_value'] ];
			}
			// The post a theme's Additional CSS is kept in, among the posts of the action.
			if ( 'wp_options' === $table && str_starts_with( $row['option_name'], 'theme_mods_' ) ) {
				$row['option_value'] = preg_replace_callback(
					'/(s:18:"custom_css_post_id";)i:(\d+);/',
					fn( $m ) => $m[1] . 'i:' . ( isset( $new['wp_posts'][ $m[2] ] ) ? $new['wp_posts'][ $m[2] ] : $m[2] ) . ';',
					$row['option_value']
				);
			}
			// The classic menus at the theme's locations and those new pages are added to.
			if ( 'wp_options' === $table && ( 'nav_menu_options' === $row['option_name'] || str_starts_with( $row['option_name'], 'theme_mods_' ) ) ) {
				$row['option_value'] = preg_replace_callback(
					'/\bi:(\d+);/',
					fn( $m ) => 'i:' . ( isset( $new['wp_terms'][ $m[1] ] ) ? $new['wp_terms'][ $m[1] ] : $m[1] ) . ';',
					$row['option_value']
				);
			}
			if ( 'wp_usermeta' === $table && 'nav_menu_recently_edited' === $row['meta_key'] && isset( $new['wp_terms'][ $row['meta_value'] ] ) ) {
				$row['meta_value'] = $new['wp_terms'][ $row['meta_value'] ];
			}
			$out[ implode( ',', array_map( fn( $c ) => $row[ $c ], $tables[ $table ][1] ) ) ] = $row;
		}
		return $out;
	};

	$lines = array();
	foreach ( $tables as $table => $spec ) {
		$old = $masked( $table, $before[ $table ] );
		$now = $masked( $table, $after[ $table ] );
		foreach ( $now as $key => $row ) {
			foreach ( $row as $column => $value ) {
				if ( ! isset( $old[ $key ] ) ) {
					$lines[] = "$table\t$key\t+\t$column\t$value";
				} elseif ( $old[ $key ][ $column ] !== $value ) {
					$lines[] = "$table\t$key\t~\t$column\t{$old[ $key ][ $column ]}\t$value";
				}
			}
		}
		foreach ( array_diff_key( $old, $now ) as $key => $row ) {
			foreach ( $row as $column => $value ) {
				$lines[] = "$table\t$key\t-\t$column\t$value";
			}
		}
	}
	// An action that should write and wrote nothing fails the run; one
	// marked 'nothing' records an empty golden.
	if ( ! $lines ) {
		if ( ! empty( $case['nothing'] ) ) {
			exit( 0 );
		}
		fwrite( STDERR, "{$argv[1]} wrote nothing\n" );
		exit( 1 );
	}
	sort( $lines, SORT_STRING );

	echo "# The rows PHP WordPress writes for the action {$argv[1]} (reference/writes/golden.sh).\n";
	echo '# %now% and %unix% stand for times from ', gmdate( 'Y-m-d H:i:s', $start ), ' to ', gmdate( 'Y-m-d H:i:s', $end ), " UTC.\n";
	foreach ( $new as $of => $ids ) {
		foreach ( $ids as $value => $token ) {
			echo "# $token is $value.\n";
		}
	}
	echo implode( "\n", $lines ), "\n";
} )( $argv );
