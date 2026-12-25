<?php
// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Run by golden.sh inside the PHP container: what `pre_comment_approved`
// is handed at the end of wp_allow_comment() and what wp_new_comment()
// stores for each answer it gives, in each state of the discussion
// options. Every case runs in a transaction that is rolled back. Prints,
// tab separated:
//   <state> <answer, serialized> <given first, serialized>
//   <stored comment_approved> <every call, serialized>
// where an answer of `none` is the status given back, and a call is the
// status, the content and what the data holds of `comment_approved` and
// `filtered`.

define('WP_USE_THEMES', false);
require '/var/www/html/wp-load.php';
global $wpdb;

add_filter('pre_wp_mail', '__return_true');
$states = [
	'default' => ['A held comment.', []],
	'moderation' => ['A held comment.', ['pre_option_comment_moderation' => '1']],
	'disallowed' => ['A badword.', ['pre_option_disallowed_keys' => 'badword']],
	'markup' => ['A <b onclick="x()">held</b> comment.', []],
];
$answers = [
	'none' => null,
	'i0' => 0,
	'i1' => 1,
	'spam' => 'spam',
	'trash' => 'trash',
	'hold' => 'hold',
	'approve' => 'approve',
	's1' => '1',
	's0' => '0',
	'garbage' => 'garbage',
	'i2' => 2,
	'true' => true,
	'null' => 'null',
];
foreach ($states as $state => [$content, $options]) {
	foreach ($answers as $name => $answer) {
		$wpdb->query('START TRANSACTION');
		foreach ($options as $hook => $value) {
			add_filter($hook, fn() => $value);
		}
		$given = [];
		add_filter('pre_comment_approved', function ($approved, $data) use (&$given, $answer, $name) {
			$given[] = [$approved, wp_unslash($data['comment_content']), array_intersect_key($data, ['comment_approved' => 1, 'filtered' => 1])];
			return 'none' === $name ? $approved : ('null' === $name ? null : $answer);
		}, 10, 2);
		$id = wp_new_comment([
			'comment_post_ID' => 1,
			'comment_author' => 'A WordPress Commenter',
			'comment_author_email' => 'wapuu@wordpress.example',
			'comment_author_url' => '',
			'comment_content' => wp_slash($content),
			'comment_type' => 'comment',
			'comment_parent' => 0,
			'user_id' => 0,
			'comment_author_IP' => '192.0.2.7',
			'comment_agent' => 'Oracle',
		], true);
		$stored = is_wp_error($id) ? 'error:' . $id->get_error_code() : $wpdb->get_var($wpdb->prepare("SELECT comment_approved FROM {$wpdb->comments} WHERE comment_ID = %d", $id));
		echo $state, "\t", serialize('null' === $name ? null : ('none' === $name ? 'none' : $answer)), "\t", serialize($given[0][0]), "\t", $stored, "\t", serialize($given), "\n";
		remove_all_filters('pre_comment_approved');
		foreach (array_keys($options) as $hook) {
			remove_all_filters($hook);
		}
		$wpdb->query('ROLLBACK');
		wp_cache_flush();
	}
}
