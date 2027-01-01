# The permission each SDK call needs

This page is written by `scripts/sdk-permissions.py` from the SDK's source and the host's checks. Do not edit it: change the script or the code and run it again.

Each function of `hyscribe_sdk` stands here with the keys of `hyscribe.ext.toml` it needs, which [Plugins and themes](../EXTENSIONS.md#manifest) describes. Keys separated by `;` are each asked for when the call touches what they name.

- A call the manifest has no key for answers `SdkError::Denied`. An `init` that returns that error refuses the package. A key the administrator refused is withheld instead: a registration is left out and `init` goes on, any other call answers `Denied`
- A key is not always enough: a call that acts for a person also checks what that person may do. The function's own documentation says so
- [Some options](#options) are read by every extension without a key
- `[capabilities] post_writes` is asked for in a request alone (a REST route, a page, an hs-admin screen), not in `activate`, `upgrade` and the other actions of the Plugins screen, nor in a cron event
- `Only in` names where a call is taken when it is not taken everywhere: `init` for a registration, or an export of the plugin
- With `[init] reads`, `init` may also call `transients::get` and run a `SELECT` on the extension's own tables
- `template`, `theme` and `customize` are a classic theme's, built with the SDK's `theme` feature

## `admin`

No key: `get_current_screen`, `add_help_tab`, `set_help_sidebar`, `settings_fields`, `wp_die`, `get_settings_errors`, `settings_errors`, `enqueue_media`, `do_settings_sections`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `add_dashboard_page` | none | `init` |
| `add_posts_page` | none | `init` |
| `add_media_page` | none | `init` |
| `add_links_page` | none | `init` |
| `add_pages_page` | none | `init` |
| `add_comments_page` | none | `init` |
| `add_theme_page` | none | `init` |
| `add_plugins_page` | none | `init` |
| `add_management_page` | none | `init` |
| `add_options_page` | none | `init` |
| `add_menu_page` | none | `init` |
| `add_submenu_page` | none | `init` |
| `add_menu_page_at` | none | `init` |
| `remove_submenu_page` | none for a menu it added, else `[admin] hidden_items` | `init` |
| `register_setting` | `[capabilities] options` | `init` |
| `add_settings_section` | `[admin] core_settings` for a core screen | `init` |
| `add_settings_field` | `[admin] core_settings` for a core screen | `init` |
| `add_dashboard_widget` | `[admin] dashboard_widgets` | `init` |
| `add_meta_box` | `[admin] meta_boxes` | `init` or `add_meta_boxes` |
| `remove_meta_box` | none | `init` or `add_meta_boxes` |
| `add_admin_bar_node` | `[admin] bar_nodes` | `init` |
| `set_admin_bar_node_class` | `[admin] bar_nodes` | `init` |
| `add_settings_error` | none for a group it registered, else `[capabilities] options` | |
| `wp_safe_redirect` | `[http] redirect_hosts` for another host, or `redirect_dynamic` and the owner's approval | |

## `ajax`

No key: `wp_send_json`, `wp_send_json_success`, `wp_send_json_error`, `not_handled`, `wp_die`, `check_ajax_referer`.

## `assets`

No key: `enqueue`, `add_data`, `dequeue`, `deregister`, `is`, `enqueue_module`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `register` | `[admin] scripts` for a script on an hs-admin screen, from SDK 0.10; `[assets] remote_hosts` or `remote_admin_hosts` for another site's file | |
| `add_inline` | `[admin] scripts` for a script on an hs-admin screen, from SDK 0.10 | |
| `set_script_translations` | `[admin] scripts` for a script on an hs-admin screen, from SDK 0.10 | |
| `localize` | `[admin] scripts` for a script on an hs-admin screen, from SDK 0.10 | |
| `register_module` | `[admin] scripts` for a script on an hs-admin screen, from SDK 0.10 | |

## `attachments`

No key: `url_to_postid`, `url`, `image_src`, `metadata`, `image`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `thumbnail_id` | none for a public post type, else `[capabilities] post_types` | |

## `auth`

No key: `current_user`, `can`, `create_nonce`, `verify_nonce`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `set_guest_nonce_subject` | `[capabilities] guest_nonces` | |
| `map_meta_cap` | `[roles] capabilities` | `init` |

## `block_patterns`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `register` | none | `init` |
| `unregister` | none | `init` |
| `register_category` | none | `init` |
| `unregister_category` | none | `init` |

## `block_templates`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `register` | `[capabilities] block_templates` | `init` |
| `unregister` | none | `init` |
| `register_part` | `[capabilities] block_template_parts` | `init` |

## `blocks`

No key: `inner`, `get_block_wrapper_attributes`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `do_blocks` | `[capabilities] render_blocks` | |
| `register` | none | `init` |
| `register_skipping_inner` | none | `init` |
| `compose` | `[capabilities] render_blocks` | |

## `clock`

No key: `time`, `current_time`.

## `comments`

No key: `add_where`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `insert` | `[comments] types` | |
| `new` | `[comments] types` | |
| `set_status` | `[comments] status` | |
| `delete` | `[comments] delete` and `types`; `[capabilities] post_writes` | |
| `spam` | `[comments] status` and `types`; `[capabilities] post_writes` | |
| `unspam` | `[comments] status` and `types`; `[capabilities] post_writes` | |
| `trash` | `[comments] status` and `types`; `[capabilities] post_writes`; `trash` on a site without a trash also `[comments] delete` | |
| `untrash` | `[comments] status` and `types`; `[capabilities] post_writes` | |

## `constants`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get` | `[constants] read` | |

## `content`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `register_post_type` | `[capabilities] post_types` | `init` |
| `register_taxonomy` | `[capabilities] post_types`; `[taxonomies] write` | `init` |
| `register_post_status` | `[post_statuses] registers` | `init` |
| `add_post_type_support` | `[capabilities] post_types` | `init` |
| `remove_post_type_support` | `[capabilities] post_types` | `init` |

## `context`

No key: `is_front_page`, `is_home`, `is_single`, `is_page`, `is_archive`, `is_category`, `is_tag`, `is_author`, `is_search`, `is_404`, `is_paged`, `is_rtl`, `in_the_loop`, `is_feed`, `is_comment_feed`, `is_ssl`, `is_attachment`, `is_date`, `is_day`, `is_month`, `is_year`, `is_time`, `is_embed`, `is_preview`, `is_privacy_policy`, `is_tax`, `is_page_template`, `is_admin`, `is_blog_admin`, `is_network_admin`, `is_multisite`, `wp_doing_ajax`, `wp_doing_cron`, `is_user_logged_in`, `is_admin_bar_showing`, `is_robots`, `is_favicon`, `is_trackback`, `is`, `current_theme_supports`, `is_singular`, `post_password_required`, `safecss_filter_attr`, `wp_get_typography_font_size_value`, `get_queried_object_id`, `get_queried_object`, `content_width`, `get_registered_nav_menus`, `get_the_id`, `request_uri`, `home_url`, `get_rest_url`, `get_locale`, `determine_locale`, `switch_to_locale`, `restore_previous_locale`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get` | the key of the read it names | |

## `cron`

No key: `schedules`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `schedule` | `[hooks] actions` or `sensitive` | |
| `unschedule` | `[hooks] actions` or `sensitive` | |
| `next` | `[hooks] actions` or `sensitive` | |

## `customize`

No key: `remove`, `change`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `add` | `[capabilities] options` for a setting kept as an option | |
| `register_type` | `[admin] scripts` for a script on an hs-admin screen, from SDK 0.10 | |
| `register_panel_type` | `[admin] scripts` for a script on an hs-admin screen, from SDK 0.10 | |
| `register_type_like` | none: core's templates are no script of its own | |

## `dates`

No key: `wp_date`, `date_i18n`, `get_date_from_gmt`, `get_gmt_from_date`, `mysql2date`.

## `db`

No key: `prefix`, `table`, `charset_collate`, `commit`, `rollback`, `prepare`, `Prepared::join`, `esc_like`, `Row::get`, `Row::text`, `Row::values`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `delta` | `[database] own` | `activate`, `upgrade` or `uninstall` |
| `alter` | `[database] alter`; `[database] own` | |
| `drop` | `[database] alter`; `[database] own` | `uninstall` |
| `truncate` | `[database] own` | |
| `table_exists` | `[database] own`, `read` or `write` | |
| `column_exists` | `[database] own`, `read` or `write` | |
| `indexes` | `[database] own`, `read` or `write` | |
| `add_index` | `[database] indexes` | |
| `drop_index` | `[database] indexes` | |
| `begin` | `[database] own`, `read` or `write` | |
| `transaction` | `[database] own`, `read` or `write` | |
| `Db::query` | `[database] own`, `read` or `write`, and `personal` for personal data | |
| `Db::get_results` | `[database] own`, `read` or `write`, and `personal` for personal data | |
| `Db::get_row` | `[database] own`, `read` or `write`, and `personal` for personal data | |
| `Db::get_var` | `[database] own`, `read` or `write`, and `personal` for personal data | |
| `Db::get_col` | `[database] own`, `read` or `write`, and `personal` for personal data | |
| `Db::insert` | `[database] own`, `read` or `write`; `[database] own`, `read` or `write`, and `personal` for personal data | |
| `Db::replace` | `[database] own`, `read` or `write`; `[database] own`, `read` or `write`, and `personal` for personal data | |
| `Db::update` | `[database] own`, `read` or `write`; `[database] own`, `read` or `write`, and `personal` for personal data | |
| `Db::delete` | `[database] own`, `read` or `write`; `[database] own`, `read` or `write`, and `personal` for personal data | |

## `files`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `serve` | `[capabilities] serve_folders` | |
| `list` | `[uploads] folders` | |
| `read` | `[uploads] folders` | |
| `append` | `[uploads] folders` | |
| `keep_upload` | `[uploads] folders` | |
| `remove` | `[uploads] folders` | |

## `format`

No key: `esc_html`, `esc_attr`, `esc_url`, `esc_url_raw`, `wp_strip_all_tags`, `wptexturize`, `make_clickable`, `strip_shortcodes`, `do_shortcode`, `wp_hash`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get_the_excerpt` | none for a public post type, else `[capabilities] post_types` | |
| `wp_hash_scheme` | `[capabilities] hash_schemes` | |
| `hmac_sha256_salt` | `[capabilities] salt_hmac` | |
| `get_avatar_url` | `[users] profiles` | |

## `headers`

No key: `nocache_headers`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `set_cookie` | `[request] set_cookies` | |
| `clear_cookie` | `[request] set_cookies` | |
| `get_header` | `[headers] read`; `Range` outside REST requests `[headers] range` | |
| `header` | `[headers] send` | |

## `hooks`

No key: `remove`, `filter`, `fire`, `current`, `did_action`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `on_filter` | `[hooks] filters`, or `sensitive` for a sensitive hook | `init` |
| `on_action` | `[hooks] actions`, or `sensitive` for a sensitive hook | `init` |
| `print` | none, but `[hooks] sensitive` for a sensitive hook | |
| `has_filter` | none, but `[hooks] sensitive` for a sensitive hook | |
| `has_action` | none, but `[hooks] sensitive` for a sensitive hook | |
| `remove_core` | `[hooks] actions`, `filters` or `sensitive` | |
| `restore_core` | `[hooks] actions`, `filters` or `sensitive` | |

## `http`

No key: `host_approved`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `send` | `[http] hosts`, or `dynamic` and the owner's approval | |
| `host_pending` | `[http] dynamic` | |

## `i18n`

No key: `translate`, `translate_with_context`, `plural`, `plural_with_context`.

## `image_sizes`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `add` | `[capabilities] image_sizes` | `init` |

## `images`

No key: `Editor::of_attachment`, `Editor::of_file`, `Editor::resize`, `Editor::crop`, `Editor::rotate`, `Editor::flip`, `Editor::set_quality`, `Editor::maybe_exif_rotate`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `Editor::save` | `[capabilities] images`; `[uploads] files` or `folders` | |
| `Editor::save_attachment` | `[capabilities] images`; `[uploads] files` or `folders` | |

## `interactivity`

No key: `state`, `config`, `derive`, `data_wp_context`.

## `json`

No key: `string`, `object`.

## `mail`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `send` | `[capabilities] mail`; `filesystem` and `[uploads] folders` for attachments | |

## `main_query`

No key: `get`, `is`, `add_where`, `set_orderby`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `set` | `[meta] keys` or `read`; `[capabilities] post_types`; `[taxonomies] read` or `write` | |
| `add_join` | `[database] own`, `read` or `write` | |
| `add_where_children` | `[database] own`, `read` or `write`; `[capabilities] post_types` | |

## `meta`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get` | `[meta] keys` or `read`, or `[users] meta` for a user's | |
| `add` | `[meta] keys`, or `[users] meta` for a user's | |
| `update` | `[meta] keys`, or `[users] meta` for a user's | |
| `delete` | `[meta] keys`, or `[users] meta` for a user's | |
| `register` | `[meta] keys`, or `[users] meta` for a user's | `init` |

## `options`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get` | `[capabilities] options` or `[options] read`, but for the options every extension reads | |
| `set` | `[capabilities] options` | |
| `add` | `[capabilities] options` | |
| `delete` | `[capabilities] options` | |

Read without a key, as every page of a site shows them: `blogname`, `blogdescription`, `home`, `siteurl`, `html_type`, `timezone_string`, `gmt_offset`, `date_format`, `time_format`, `start_of_week`, `show_avatars`, `blog_charset`, `blog_public`, `WPLANG`, `permalink_structure`, `category_base`, `tag_base`, `posts_per_page`, `posts_per_rss`, `show_on_front`, `page_on_front`, `page_for_posts`, `template`, `stylesheet`.

## `page`

No key: `print`, `Raw::is_empty`, `render`, `splice`, `esc_html`, `check_port`.

## `plugin_templates`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `add` | `[templates] own` | `init` |
| `theme_part` | `[templates] theme_part` | |
| `get_sidebar` | `[templates] theme_part` | |

## `post_content`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `the_content` | none for a public post type, else `[capabilities] post_types` | |

## `posts`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `insert` | `[capabilities] post_types`, `core_posts` for a page in `activate` and `upgrade`, or `other_posts` for a type it did not register; `[meta] keys` and `[taxonomies] write` or `assign` for what the post carries; `[capabilities] post_writes` | |
| `update` | `[taxonomies] assign`; `[capabilities] change_posts` and `other_posts` for a type it did not register; `[meta] keys`; `[capabilities] post_types`; `[capabilities] post_writes` | |
| `trash` | `[capabilities] change_posts` and `other_posts` for a type it did not register; `[capabilities] core_posts` for a page; `[capabilities] post_types`; `[capabilities] post_writes` | |
| `untrash` | `[capabilities] change_posts` and `other_posts` for a type it did not register; `[capabilities] core_posts` for a page; `[capabilities] post_types`; `[capabilities] post_writes` | |
| `delete` | `[capabilities] change_posts` and `other_posts` for a type it did not register; `[capabilities] core_posts` for a page; `[capabilities] post_types`; `[capabilities] post_writes` | |

## `privacy`

No key: `add_policy_content`, `with_exporter`, `with_eraser`.

## `query`

No key: `Query::new`, `Query::var`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `Query::posts` | none for a public post type, else `[capabilities] post_types`; `[meta] keys` or `read` and `[taxonomies] read` or `write` for what the query names | |
| `get_post` | none for a public post type, else `[capabilities] post_types` | |

## `random`

No key: `random_bytes`, `wp_rand`, `wp_generate_password`, `wp_generate_uuid4`, `microtime`, `hrtime`.

## `reads`

No key: `get_search_link`, `force_balance_tags`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get_permalink` | none for a public post type, else `[capabilities] post_types` | |
| `get_term_link` | `[taxonomies] read` or `write` | |
| `get_author_posts_url` | `[users] profiles` | |
| `comment_status` | none for a public post type, else `[capabilities] post_types` | |
| `comment_count` | none for a public post type, else `[capabilities] post_types` | |
| `get_post_field` | none for a public post type, else `[capabilities] post_types` | |
| `the_title_attribute` | none for a public post type, else `[capabilities] post_types` | |
| `get_the_author_meta` | `[users] profiles`, `logins` for the sign in name and the registration date, `[users] meta` for its own keys | |
| `the_author_meta` | `[users] profiles`, `logins` for the sign in name and the registration date, `[users] meta` for its own keys | |
| `get_user_meta` | `[users] meta`, or `profiles` for a profile's key | |
| `count_user_posts` | `[users] profiles` | |
| `get_users` | `[users] profiles`, and `queries` or `served` for users beyond the authors of published posts | |
| `wp_user_query` | `[users] queries` or `served`, and `profiles` | |
| `get_the_terms` | `[taxonomies] read` or `write` | |
| `get_term` | `[taxonomies] read` or `write` | |
| `get_terms` | `[taxonomies] read` or `write` | |
| `get_term_children` | `[taxonomies] read` or `write` | |
| `taxonomy_exists` | `[taxonomies] read` or `write` | |
| `get_taxonomy` | `[taxonomies] read` or `write` | |
| `get_taxonomies` | lists those of `[taxonomies] read` or `write` | |
| `get_object_taxonomies` | lists those of `[taxonomies] read` or `write` | |
| `get_post_type_object` | none for a public post type, else `[capabilities] post_types` | |
| `get_post_types` | lists the public types and those of `[capabilities] post_types` | |
| `get_term_by` | `[taxonomies] read` or `write` | |

## `rest`

No key: `linked`, `response`, `error`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `route` | `[rest] namespaces` | `init` |
| `batch_route` | `[rest] namespaces` | `init` |
| `register` | `[rest] namespaces` | `init` |

## `rewrite`

No key: `query_var`, `respond`, `not_handled`, `set_404`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `add_rule` | none | `init` |
| `add_query_var` | none | `init` |
| `add_endpoint` | none | `init` |
| `add_tag` | none | `init` |
| `redirect` | `[http] redirect_hosts` for another host, or `redirect_dynamic` and the owner's approval | |
| `redirect_approved` | none: false for a host not approved | |

## `roles`

No key: `get`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `add` | `[roles] names`; `[roles] capabilities` or `core_capabilities` | |
| `remove` | `[roles] names` | |
| `add_cap` | `[roles] capabilities` or `core_capabilities` | |
| `remove_cap` | `[roles] capabilities` or `core_capabilities` | |
| `add_from` | `[roles] copy_from`; `[roles] names`; `[roles] capabilities` or `core_capabilities` | |
| `sync` | `[roles] copy_from`; `[roles] names`; `[roles] capabilities` or `core_capabilities` | |
| `editable` | `[roles] editable` | |

## `shortcodes`

No key: `remove`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `register` | `[hooks] shortcodes` | `init` |

## `site`

No key: `is_plugin_active`, `is_plugin_inactive`, `wp_max_upload_size`, `wp_get_theme`, `wp_get_global_settings`, `wp_get_global_styles`, `wp_get_global_stylesheet`, `wp_get_global_styles_resolved`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get_bloginfo` | none, but `[options] read` for `admin_email` | |
| `get_bloginfo_display` | none, but `[options] read` for `admin_email` | |

## `superglobals`

No key: `uploaded`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `server` | none for `REQUEST_URI`, else `[request] client` | |
| `post` | none, but `[admin] meta_boxes` while the editor saves meta boxes | |
| `files` | none, but `[admin] meta_boxes` while the editor saves meta boxes | |
| `get` | none, but `[admin] meta_boxes` while the editor saves meta boxes | |
| `request` | none, but `[admin] meta_boxes` while the editor saves meta boxes | |
| `cookie` | `[request] cookies` | |

## `template`

No key: `have_posts`, `the_post`, `rewind_posts`, `wp_reset_postdata`, `in_the_loop`, `is`, `print`, `get`, `get_search_form`, `get_header`, `get_footer`, `get_sidebar`, `get_template_part`.

## `terms`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `insert` | `[capabilities] post_writes`; `[taxonomies] write` | |
| `update` | `[capabilities] post_writes`; `[taxonomies] write` | |
| `delete` | `[capabilities] post_writes`; `[taxonomies] write` | |
| `set_object_terms` | `[capabilities] post_types`; `[capabilities] post_writes`; `[taxonomies] write` | |
| `count_posts` | `[taxonomies] write` | |
| `set_count` | `[taxonomies] write` | |

## `theme`

No key: `add_support`, `remove_support`, `register_nav_menus`, `register_sidebar`, `add_image_size`, `set_post_thumbnail_size`, `add_editor_style`, `set_content_width`, `register_block_style`, `register_block_pattern`, `register_block_pattern_category`, `get_mod`, `set_mod`, `remove_mod`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `templates` | none | `init` |

## `transients`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get` | `[transients] names` | |
| `set` | `[transients] names` | |
| `delete` | `[transients] names` | |
| `get_site` | `[transients] site` | |
| `set_site` | `[transients] site` | |
| `delete_site` | `[transients] site` | |

## `uploads`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `copy_file` | `[uploads] files` or `folders` | |
| `insert_attachment` | `[uploads] files` or `folders` | |
| `generate_attachment_metadata` | `[uploads] files` or `folders` | |
| `protect_folder` | `[uploads] folders` | |
| `handle_upload` | `[uploads] handle`; `[uploads] folders` | |
| `sideload` | `[uploads] sideload` and `folders`; `handle` with `visitors` where the person may not upload files | |
| `put_file` | `[uploads] write` and `folders` | |
| `delete_file` | `[uploads] write` and `folders` | |
| `read_handled` | `[uploads] contents` | |
| `media_handle_upload` | `[uploads] handle` | |

## `urls`

No key: `site_url`, `home_url`, `admin_url`, `network_site_url`, `network_home_url`, `network_admin_url`, `self_admin_url`, `includes_url`, `content_url`, `rest_url`, `plugins_url`, `plugin_dir_url`, `plugin_dir_path`, `plugin_basename`, `wp_login_url`, `wp_registration_url`, `wp_lostpassword_url`, `url_to_postid`, `wp_upload_dir`.

## `user_options`

| Call | Manifest key | Only in |
| --- | --- | --- |
| `get` | `[capabilities] options` | |
| `update` | `[capabilities] options` | |

## `users`

No key: `get_current_user_id`, `wp_rand`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `wp_get_current_user` | none for the ID and roles, `[users] profiles` and `logins` for the rest, `own_email` for the address | |
| `get_user_by_id` | `[users] profiles` | |
| `get_user_by_slug` | `[users] profiles` | |
| `get_user_by_login` | `[users] profiles` and `logins` | |
| `get_user_by_email` | `[users] profiles` and `[database] personal` | |
| `wp_update_user` | `[users] write` | |
| `update_login` | `[users] login_write` | |
| `user_can` | `[users] capabilities` | |
| `wp_insert_user` | `[users] create` | |
| `update_own_account` | `[users] own` | |
| `update_customer` | `[users] customers` | |
| `delete_customer` | `[users] delete_customers` | |
| `wp_signon` | `[users] sign_in` | |
| `start_session` | `[users] sessions` | |
| `wp_logout` | `[users] log_out` | |
| `update_user_meta` | `[users] meta` | |
| `add_user_meta` | `[users] meta` | |
| `delete_user_meta` | `[users] meta` | |

## `widgets`

No key: `dynamic_sidebar`, `registered_sidebars`, `field_id`, `field_name`.

| Call | Manifest key | Only in |
| --- | --- | --- |
| `register` | `[widgets] registers` | `init` |
| `register_form` | `[widgets] registers` | `init` |

## `wp`

No key: `absint`, `sanitize_key`, `sanitize_text_field`, `sanitize_email`, `sanitize_title`, `sanitize_title_as`, `remove_accents`, `sanitize_user`, `wp_privacy_anonymize_data`, `esc_js`, `wp_kses_post`, `wp_kses`, `wp_nonce_url`, `wp_nonce_field`, `wp_referer_field`, `check_admin_referer`, `add_query_arg`, `remove_query_arg`.
