// SPDX-License-Identifier: AGPL-3.0-or-later

//! The test extension, built from source by `guest/build.sh` once per test
//! binary (ADR 0022): no compiled component is committed.

#![cfg(test)]

use std::process::Command;
use std::sync::{Arc, OnceLock};

use hyscribe_ext::{
    Asset, AssetKind, Begun, Caps, ContextCall, DateCall, Found, Grants, Incoming, Message,
    NotDone, ObjectKind, Outgoing, OwnType, Post, Removal, SignedOn, Site, Superglobals, ThemeCall,
    Unmade, Unread,
};
use hyscribe_phpser::Value;

/// The component `build.sh` builds with `arg`, read once per test binary.
fn built(arg: &str, once: &'static OnceLock<Vec<u8>>) -> &'static [u8] {
    once.get_or_init(|| {
        // From either crate that includes this module.
        let script = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../hyscribe-ext/guest/build.sh"
        );
        let built = Command::new("sh")
            .arg(script)
            .arg(arg)
            .output()
            .expect("run guest/build.sh");
        assert!(
            built.status.success(),
            "guest/build.sh failed (is the wasm32-wasip2 target installed?): {}",
            String::from_utf8_lossy(&built.stderr)
        );
        let path = String::from_utf8_lossy(&built.stdout);
        std::fs::read(path.trim()).expect("read the guest component")
    })
}

/// The test extension's component bytes.
pub fn component() -> &'static [u8] {
    static WASM: OnceLock<Vec<u8>> = OnceLock::new();
    built("", &WASM)
}

/// The test add-on's component bytes (ADR 0035).
#[allow(dead_code, reason = "only the add-on's tests load it")]
pub fn addon() -> &'static [u8] {
    static WASM: OnceLock<Vec<u8>> = OnceLock::new();
    built("addon", &WASM)
}

/// The component of the extension that keeps things from visitors.
#[allow(dead_code, reason = "only the tests over HTTP load it")]
pub fn keeps() -> &'static [u8] {
    static WASM: OnceLock<Vec<u8>> = OnceLock::new();
    built("keeps", &WASM)
}

/// Everything the test add-on asks for: filters named after its form tags
/// and its widget.
#[allow(dead_code, reason = "only the add-on's tests load it")]
pub fn addon_grants() -> Grants {
    Grants {
        filters: names(
            "ext_form_tag_render_stars ext_form_tag_render_boom \
             ext_widget_controls_banner ext_widget_render_banner",
        ),
        plugin_file: Some("hyscribe-test-addon/hyscribe-test-addon.php".into()),
        ..Grants::default()
    }
}

/// The test theme's component bytes (ADR 0023).
#[allow(dead_code, reason = "the cost harness loads no theme")]
pub fn theme() -> &'static [u8] {
    static WASM: OnceLock<Vec<u8>> = OnceLock::new();
    built("theme", &WASM)
}

/// The test extension's callbacks by name, each at its number: the variants
/// of the one list `guest/src/lib.rs` numbers them by.
#[allow(dead_code, reason = "not every crate's tests call one")]
pub fn callbacks() -> Vec<&'static str> {
    let source = include_str!("../../guest/src/lib.rs");
    let listed = source
        .split_once("enum Cb {")
        .and_then(|(_, rest)| rest.split_once('}'))
        .expect("the guest lists its callbacks")
        .0;
    listed
        .lines()
        .filter_map(|line| line.split_once(" => "))
        .map(|(name, _)| name.trim())
        .collect()
}

/// The number of the test extension's callback `name`.
#[allow(dead_code, reason = "not every crate's tests call one")]
pub fn callback(name: &str) -> u32 {
    let at = callbacks().iter().position(|listed| *listed == name);
    at.and_then(|at| u32::try_from(at).ok())
        .unwrap_or_else(|| panic!("the guest has no callback {name}"))
}

/// A site that does nothing and holds nothing, for a test that never
/// reaches it.
#[allow(dead_code, reason = "only the cost harness builds one")]
pub struct Quiet;

impl Site for Quiet {
    fn hold_writes(&self, _: bool) {}
    fn now(&self) -> u64 {
        0
    }
    fn page_over(&self) -> bool {
        false
    }
    fn get_option(&self, _: &str) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn update_option(&self, _: &str, _: Value, _: Option<bool>) -> Result<bool, String> {
        Ok(false)
    }
    fn add_option(&self, _: &str, _: Value, _: Option<bool>) -> Result<bool, String> {
        Ok(false)
    }
    fn delete_option(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn get_transient(&self, _: &str, _: bool) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn peek_transient(&self, _: &str, _: bool) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn set_transient(&self, _: &str, _: Value, _: i64, _: bool) -> Result<bool, String> {
        Ok(false)
    }
    fn delete_transient(&self, _: &str, _: bool) -> Result<bool, String> {
        Ok(false)
    }
    fn fetch(&self, _: &Outgoing, _: &(dyn Fn(&str) -> bool + Sync)) -> Result<Incoming, String> {
        Err(String::new())
    }
    fn role(&self, _: &str) -> Result<Option<Caps>, String> {
        Ok(None)
    }
    fn add_role(&self, _: &str, _: &str, _: &[(String, bool)]) -> Result<bool, String> {
        Ok(false)
    }
    fn add_role_from(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&[String]>,
    ) -> Result<bool, String> {
        Ok(false)
    }
    fn sync_role(&self, _: &str, _: &str, _: Option<&[String]>) -> Result<bool, String> {
        Ok(false)
    }
    fn remove_role(&self, _: &str) -> Result<bool, String> {
        Ok(false)
    }
    fn role_cap(&self, _: &str, _: &str, _: Option<bool>) -> Result<bool, String> {
        Ok(false)
    }
    fn editable_roles(&self) -> Result<Vec<(String, String)>, String> {
        Ok(Vec::new())
    }
    fn get_meta(&self, _: ObjectKind, _: u64, _: &str) -> Result<Vec<Value>, String> {
        Ok(Vec::new())
    }
    fn add_meta(
        &self,
        _: ObjectKind,
        _: u64,
        _: &str,
        _: Value,
        _: bool,
    ) -> Result<Option<u64>, String> {
        Ok(None)
    }
    fn update_meta(
        &self,
        _: ObjectKind,
        _: u64,
        _: &str,
        _: Value,
        _: Option<Value>,
    ) -> Result<bool, String> {
        Ok(false)
    }
    fn delete_meta(
        &self,
        _: ObjectKind,
        _: u64,
        _: &str,
        _: Option<Value>,
    ) -> Result<bool, String> {
        Ok(false)
    }
    fn shows_user_meta(&self, _: u64, _: &hyscribe_ext::Grants) -> Result<bool, String> {
        Ok(false)
    }
    fn shown_users(&self) -> Result<hyscribe_ext::sql::Shown, String> {
        Ok(hyscribe_ext::sql::Shown::Me(0))
    }
    fn public_post_type(&self, _: &str) -> bool {
        false
    }
    fn query(
        &self,
        _: &Value,
        _: &[hyscribe_ext::OwnStatus],
        _: std::time::Duration,
    ) -> Result<Found, String> {
        Ok(Found::default())
    }
    fn post(&self, _: u64) -> Result<Option<Post>, String> {
        Ok(None)
    }
    fn schedule(
        &self,
        _: &Grants,
        _: i64,
        _: Option<&str>,
        _: &str,
        _: &[Value],
    ) -> Result<(), String> {
        Ok(())
    }
    fn unschedule(&self, _: &str, _: &[Value]) -> Result<u32, String> {
        Ok(0)
    }
    fn next_scheduled(&self, _: &str, _: &[Value]) -> Option<i64> {
        None
    }
    fn mail(&self, _: &Message) -> Result<bool, String> {
        Ok(false)
    }
    fn current_user(&self) -> u64 {
        0
    }
    fn user_holds(&self, _: u64, _: &str) -> bool {
        false
    }
    fn user_can(&self, _: &str, _: &[Value]) -> bool {
        false
    }
    fn create_nonce(&self, _: &str, _: Option<&str>) -> String {
        String::new()
    }
    fn verify_nonce(&self, _: &str, _: &str, _: Option<&str>) -> u8 {
        0
    }
    fn keep(&self, _: &hyscribe_ext::KeptCall) -> Result<hyscribe_ext::Kept, String> {
        Err("not kept".into())
    }
    fn translate(&self, _: &str, text: &str, _: Option<&str>) -> String {
        text.into()
    }
    fn translate_plural(
        &self,
        _: &str,
        (single, _): (&str, &str),
        _: u64,
        _: Option<&str>,
    ) -> String {
        single.into()
    }
    fn register_asset(&self, _: &str, _: &Asset) -> Result<(), String> {
        Ok(())
    }
    fn register_remote_asset(&self, _: &str, _: &Asset, _: bool, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn admin_screen(&self) -> bool {
        false
    }
    fn admin_ajax(&self) -> bool {
        false
    }
    fn admin_markup(&self, markup: &[u8]) -> Vec<u8> {
        markup.to_vec()
    }
    fn enqueue(&self, _: AssetKind, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn add_inline(&self, _: AssetKind, _: &str, _: &str, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn script_module(&self, _: &str, _: &hyscribe_ext::ScriptModule) -> Result<(), String> {
        Ok(())
    }
    fn enqueue_script_module(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn interactivity(
        &self,
        _: hyscribe_ext::Store,
        _: &str,
        _: Option<Value>,
    ) -> Result<Value, String> {
        Ok(Value::Array(Vec::new()))
    }
    fn derive(&self, _: &str, _: &str, _: &str, _: u32) -> Result<(), String> {
        Ok(())
    }
    fn add_asset_data(&self, _: AssetKind, _: &str, _: (&str, &str)) -> Result<bool, String> {
        Ok(true)
    }
    fn set_script_translations(&self, _: &str, _: &str, _: Option<&str>) -> Result<bool, String> {
        Ok(true)
    }
    fn asset_call(&self, _: &hyscribe_ext::AssetCall) -> Result<Value, String> {
        Ok(Value::Bool(true))
    }
    fn enqueue_media(&self, _: Option<u64>) -> Result<(), String> {
        Ok(())
    }
    fn theme(&self, _: &str, _: &ThemeCall) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn context(&self, _: &ContextCall, _: &(dyn Fn(&str) -> bool + Sync)) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn list_users(
        &self,
        _: &hyscribe_ext::lists::UserList,
        _: &hyscribe_ext::Grants,
    ) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn settings_fields(&self, _: &str) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }
    fn settings_notices(&self, _: &[(String, String, String, String)]) -> Vec<u8> {
        Vec::new()
    }
    fn insert_post(&self, _: &Value, _: &hyscribe_ext::NewPost) -> Result<u64, String> {
        Ok(0)
    }
    fn date(&self, _: &DateCall) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn user_option(&self, _: &str) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn update_user_option(&self, _: &str, _: Value, _: bool) -> Result<bool, String> {
        Ok(false)
    }
    fn update_post(&self, _: &Value, _: &hyscribe_ext::SavedPost) -> Result<u64, String> {
        Ok(0)
    }
    fn edits_user(&self, _: u64) -> Option<bool> {
        None
    }
    fn update_user(&self, _: u64, _: &[(String, String)]) -> Result<Result<u64, String>, String> {
        Ok(Ok(0))
    }
    fn update_login(&self, _: u64, _: &str) -> Result<Result<u64, String>, NotDone> {
        Ok(Ok(0))
    }
    fn insert_user(
        &self,
        _: &str,
        _: &[(String, String)],
        _: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        Ok(Ok(0))
    }
    fn update_own(
        &self,
        _: &[(String, String)],
        _: Option<&str>,
        _: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        Ok(Ok(0))
    }
    fn vouched(&self) -> bool {
        false
    }
    fn update_customer(
        &self,
        _: u64,
        _: &[(String, String)],
        _: &std::collections::BTreeSet<String>,
    ) -> Result<Result<u64, String>, NotDone> {
        Ok(Ok(0))
    }
    fn delete_customer(
        &self,
        _: u64,
        _: Option<u64>,
        _: &std::collections::BTreeSet<String>,
    ) -> Result<bool, NotDone> {
        Ok(false)
    }
    fn sign_on(&self, _: &str, _: &str, _: bool) -> Result<SignedOn, NotDone> {
        Ok(Ok(0))
    }
    fn start_session(&self, _: u64, _: bool) -> Result<(), NotDone> {
        Ok(())
    }
    fn log_out(&self) -> Result<bool, NotDone> {
        Ok(false)
    }
    fn remove_post(&self, _: u64, _: (&str, Option<&OwnType>), _: Removal) -> Result<bool, String> {
        Ok(false)
    }
    fn untrash_page(&self, _: u64) -> Result<bool, String> {
        Ok(false)
    }
    fn current_time(&self, _: &str, _: bool) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn answers(&self) -> bool {
        true
    }
    fn settled(&self) -> bool {
        true
    }
    fn serving(&self) -> Option<&'static str> {
        None
    }
    fn superglobals(&self) -> std::sync::Arc<Superglobals> {
        std::sync::Arc::default()
    }
    fn superglobals_alike(&self) -> std::sync::Arc<Superglobals> {
        std::sync::Arc::default()
    }
    fn uploaded(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn database(&self) -> Result<(String, String), String> {
        Err(String::new())
    }
    fn delta(
        &self,
        _: &str,
        _: &std::collections::BTreeSet<String>,
    ) -> Result<Vec<String>, Unmade> {
        Err(Unmade::Failed(String::new()))
    }
    fn drop_table(&self, _: &str) -> Result<(), String> {
        Err(String::new())
    }
    fn alter_table(
        &self,
        _: &str,
        _: &std::collections::BTreeSet<String>,
        _: std::time::Duration,
    ) -> Result<(), Unmade> {
        Err(Unmade::Failed(String::new()))
    }
    fn truncate_table(&self, _: &str) -> Result<(), String> {
        Err(String::new())
    }
    fn write_terms(&self, _: &hyscribe_ext::TermCall) -> Result<hyscribe_ext::Termed, String> {
        Err(String::new())
    }
    fn writes(&self, _: &str) -> u64 {
        0
    }
    fn set_comment_status(&self, _: u64, _: &str) -> Result<bool, hyscribe_ext::Unkept> {
        Ok(false)
    }
    fn delete_comment(
        &self,
        _: u64,
        _: bool,
        _: &std::collections::BTreeSet<String>,
    ) -> Result<bool, hyscribe_ext::Unkept> {
        Ok(false)
    }
    fn mark_comment(
        &self,
        _: u64,
        _: hyscribe_ext::Mark,
        _: (
            &std::collections::BTreeSet<String>,
            &std::collections::BTreeSet<String>,
        ),
    ) -> Result<bool, hyscribe_ext::Unkept> {
        Ok(false)
    }
    fn insert_comment(&self, _: &Value, _: bool) -> Result<Result<u64, String>, String> {
        Err(String::new())
    }
    fn begin(&self, _: &str) -> Result<Begun, String> {
        Err(String::new())
    }
    fn commit(&self, _: Begun) -> Result<(), String> {
        Err(String::new())
    }
    fn rollback(&self, _: Begun) {}
    fn core_index(&self, _: &hyscribe_ext::sql::CoreIndex, _: bool) -> Result<bool, String> {
        Err(String::new())
    }
    fn statement(
        &self,
        _: &str,
        _: &hyscribe_ext::sql::CheckedStatement,
        _: hyscribe_ext::sql::Bounds,
    ) -> Result<hyscribe_ext::sql::Answer, hyscribe_ext::sql::Unanswered> {
        Err(hyscribe_ext::sql::Unanswered::Failed(String::new()))
    }
    fn columns(&self, _: &str) -> Result<Vec<hyscribe_ext::Column>, String> {
        Err(String::new())
    }
    fn has_table(&self, _: &str) -> Result<bool, String> {
        Err(String::new())
    }
    fn indexes(&self, _: &str) -> Result<Vec<hyscribe_ext::Index>, String> {
        Err(String::new())
    }
    fn the_content(&self, _: u64) -> Result<Option<Vec<u8>>, Unread> {
        Ok(None)
    }
    fn url_to_postid(&self, _: &str) -> Result<u64, String> {
        Ok(0)
    }
    fn attachment(&self, _: &hyscribe_ext::AttachmentCall) -> Result<Value, Unread> {
        Ok(Value::Bool(false))
    }
    fn open_upload(&self, _: &str) -> Option<hyscribe_ext::Opened> {
        None
    }
    fn place_upload(&self, _: &str, _: &[u8]) -> Result<bool, String> {
        Ok(false)
    }
    fn insert_attachment(&self, _: &Value, _: &str) -> Result<u64, String> {
        Ok(0)
    }
    fn attachment_metadata(&self, _: u64, _: &str) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn protect_folder(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn edit_image(&self, _: &hyscribe_ext::ImageEdit) -> Result<Value, hyscribe_ext::Unedited> {
        Ok(Value::Null)
    }

    fn main_query_var(
        &self,
        _: &str,
        _: &Value,
        _: &std::collections::BTreeMap<String, Value>,
    ) -> Result<(), String> {
        Ok(())
    }
    fn handle_upload(
        &self,
        _: &hyscribe_ext::UploadAsk,
        _: &str,
    ) -> Result<Result<hyscribe_ext::Stored, String>, hyscribe_ext::Unkept> {
        Ok(Err("Specified file failed upload test.".into()))
    }
    fn handled_contents(&self, _: u64, _: usize) -> Option<Vec<u8>> {
        None
    }

    fn put_public(
        &self,
        _: (&str, &str),
        _: &[u8],
        _: &[String],
    ) -> Result<bool, hyscribe_ext::Unkept> {
        Ok(false)
    }
    fn delete_public(&self, _: &str, _: &str) -> Result<bool, hyscribe_ext::Unkept> {
        Ok(false)
    }
    fn sideload(
        &self,
        _: &str,
        _: &str,
        _: Vec<u8>,
    ) -> Result<Result<hyscribe_ext::Stored, String>, hyscribe_ext::Unkept> {
        Ok(Err("Specified file failed upload test.".into()))
    }
    fn media_handle_upload(
        &self,
        _: &hyscribe_ext::UploadAsk,
        _: u64,
    ) -> Result<Result<u64, String>, hyscribe_ext::Unkept> {
        Ok(Err("Specified file failed upload test.".into()))
    }
}

pub fn names(names: &str) -> std::collections::BTreeSet<String> {
    names
        .split(' ')
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}

/// Everything the test extension asks for.
pub fn grants() -> Grants {
    Grants {
        filters: names(
            "block_editor_settings_all the_content removable_query_args pre_render_block ext_trap ext_loop ext_grow ext_late ext_order the_title ext_export_orders ext_export_bad ext_export_last ext_erase_orders ext_erase_bad ext_erase_last ext_options ext_cron ext_echo \
             ext_meta ext_query ext_mail ext_auth ext_assets ext_interactivity script_module_data_ext/live ext_fire ext_chain ext_remove ext_current \
             ext_bad_json ext_error ext_stack ext_dive ext_refire ext_count ext_gone ext_nest ext_form ext_widget body_class \
             register_post_type_args register_ext_closed_post_type_args register_taxonomy_args register_ext_hidden_taxonomy_args \
             rest_route_for_post_type_items rest_route_for_taxonomy_items \
             admin_footer_text ext_transients ext_roles ext_http ext_slow ext_core ext_context \
             wp_sitemaps_enabled ext_rewrite ext_kept pre_get_document_title document_title_separator \
             document_title_parts document_title wp_robots ext_posts ext_users ext_accounts ext_superglobals ext_uploads ext_reads ext_db ext_sql ext_fields \
             render_block render_block_core/site-title the_password_form \
             query_loop_block_query_vars render_block_data render_block_hyscribe-test/each render_block_core/null \
             render_block_context block_type_metadata block_type_metadata_settings hooked_block_types hooked_block_hyscribe-test/hooked \
             wp_get_attachment_image_attributes wp_nav_menu_args nav_menu_css_class \
             nav_menu_item_id nav_menu_item_title nav_menu_link_attributes \
             walker_nav_menu_start_el nav_menu_submenu_css_class wp_nav_menu_items wp_nav_menu_objects nav_menu_item_args \
             pre_get_avatar pre_get_avatar_data get_avatar_data get_avatar_url get_avatar wp_nav_menu \
             get_archives_link get_comment_date get_comment_time attachment_link emoji_svg_url \
             wp_list_categories widget_tag_cloud_args widget_custom_html_content embed_defaults wp_resource_hints wp_get_attachment_metadata frontpage_template get_the_author_display_name get_the_author_description get_the_author_user_description the_author_description get_the_author_user_registered the_author_registered the_author_user_registered get_the_author_user_login the_author_login the_author_ext_title wp_get_custom_css wp_theme_json_data_theme wp_theme_json_data_user \
             plugin_action_links_hyscribe-test/hyscribe-test.php plugin_row_meta views_users user_row_actions illegal_user_logins ext_lookups ext_random ext_constants \
             comment_form_default_fields comment_form_defaults \
             comment_form_fields comment_form_field_comment comment_form_field_author comment_form_field_ext \
             comment_form_logged_in comment_form_submit_button comment_form_submit_field comments_open pings_open get_comments_number comment_id_fields \
             cancel_comment_reply_link posts_where posts_join posts_orderby posts_clauses ext_headers ext_part template_include wp_headers rest_exposed_cors_headers rest_allowed_cors_headers upload_dir wp_unique_filename \
             manage_ext_product_posts_columns manage_ext_coupon_posts_columns \
             manage_edit-ext_product_sortable_columns list_table_primary_column \
             default_hidden_columns get_search_query post_row_actions \
             bulk_actions-edit-ext_product views_edit-ext_product disable_months_dropdown \
             excerpt_length excerpt_more the_content_more_link get_calendar get_the_archive_title get_the_archive_title_prefix default_wp_template_part_areas \
             use_block_editor_for_post_type use_block_editor_for_post \
             default_page_template_title wp_link_query term_search_min_chars ajax_term_search_results pre_get_shortlink get_shortlink mce_buttons mce_buttons_2 mce_buttons_3 mce_buttons_4 mce_external_plugins mce_css tiny_mce_before_init teeny_mce_before_init tiny_mce_plugins teeny_mce_buttons teeny_mce_plugins quicktags_settings wp_editor_settings the_editor the_editor_content wp_default_editor user_can_richedit",
        ),
        actions: names(
            "ext_action ext_event parse_request template_redirect wp_loaded wp shutdown wp_head rest_api_init save_post_ext_item save_post edited_term admin_init add_meta_boxes add_meta_boxes_page wp_enqueue_scripts enqueue_block_assets ext_tally_count ext_tally_set publish_post publish_page \
             admin_enqueue_scripts enqueue_block_editor_assets in_admin_header admin_head admin_notices all_admin_notices admin_footer \
             wp_ajax_ext_locale wp_ajax_nopriv_ext_locale wp_ajax_ext_ping wp_ajax_nopriv_ext_ping wp_ajax_ext_echo wp_ajax_nopriv_ext_echo \
             wp_ajax_ext_nonce wp_ajax_ext_die wp_ajax_ext_files wp_ajax_heartbeat load-toplevel_page_hyscribe-test-top load-options-permalink.php load-toplevel_page_hyscribe-test-file load-ext_product_page_hyscribe-test-reviews \
             load-index.php load-edit.php load-post.php load-page.php load-post-new.php load-page-new.php load-edit-tags.php load-categories.php load-term.php load-upload.php \
             load-media-new.php load-edit-comments.php load-users.php load-user-new.php load-profile.php load-tools.php load-options-general.php load-options.php load-plugins.php \
             admin_print_styles-toplevel_page_hyscribe-test-top admin_print_scripts-toplevel_page_hyscribe-test-top \
             admin_head-toplevel_page_hyscribe-test-top admin_print_footer_scripts-toplevel_page_hyscribe-test-top \
             admin_footer-toplevel_page_hyscribe-test-top admin_head-plugins.php admin_footer-plugins.php \
             comment_form_before comment_form_top comment_form_before_fields comment_form_after_fields \
             comment_form_after comment_form_must_log_in_after comment_form_comments_closed comment_form \
             comment_form_logged_in_after comment_post wp_insert_comment wp_ajax_ext_context wp_ajax_nopriv_ext_context wp_ajax_ext_cookie wp_ajax_nopriv_ext_cookie send_headers wp_ajax_ext_duplicate wp_ajax_nopriv_ext_duplicate wp_ajax_ext_staff wp_ajax_nopriv_ext_staff wp_ajax_ext_may wp_ajax_nopriv_ext_may wp_ajax_ext_account wp_ajax_nopriv_ext_account restrict_manage_users pre_get_posts wp_footer wp_print_footer_scripts \
             manage_ext_product_posts_custom_column manage_ext_coupon_posts_custom_column \
             restrict_manage_posts quick_edit_custom_box bulk_edit_custom_box init wp_body_open \
             wp_ajax_ext_hooks wp_ajax_nopriv_ext_hooks media_buttons dbx_post_advanced do_meta_boxes ext_label_box \
             comment_closed comment_on_trash comment_on_draft comment_on_password_protected personal_options wp_meta clear_auth_cookie wp_logout",
        ),
        sensitive: names(
            "login_head login_footer map_meta_cap rest_pre_dispatch rest_pre_insert_post wp_insert_post_data preprocess_comment \
             wp_mail pre_wp_mail wp_mail_from wp_mail_from_name wp_mail_content_type wp_mail_charset wp_mail_succeeded wp_mail_failed script_loader_tag login_enqueue_scripts register_form login_form login_form_top login_form_middle \
             login_form_bottom lostpassword_form lostpassword_errors authenticate pre_comment_on_post \
             wp_authenticate_user wp_login_failed login_errors resetpass_form wp_handle_upload \
             page_attributes_dropdown_pages_args redirect_post_location preview_post_link wp_link_query_args wp_revisions_to_keep wp_ext_record_revisions_to_keep post_password_required admin_action_ext_copy admin_action_ext_quiet admin_action_ext_unchecked admin_action_trash wp_privacy_personal_data_exporters wp_privacy_personal_data_erasers login_message user_has_cap",
        ),
        shortcodes: names("ext ext_gone"),
        options: names(
            "ext ext_fail ext_bytes ext_active ext_hooks ext_title ext_locale ext_ran ext_types ext_catalog ext_life ext_template ext_probe ext_part ext_templates ext_form_note ext_inside ext_unchecked ext_parts ext_shop_page ext_init ext_vars ext_admin ext_permalinks ext_endpoints ext_clients ext_term_screens ext_screens ext_mail_log ext_boxes ext_classic ext_loop ext_media ext_user_meta ext_shown ext_layout ext_unshown",
        ),
        meta: names("_ext _ext_* ext_priority ext_labels ext_count ext_unshown"),
        read_meta: names("_ext _thumbnail_id"),
        post_types: names(
            "ext_item ext_note ext_item_named_too_long ext_stored ext_limited ext_product ext_gadget ext_doc ext_coupon ext_ticket ext_lease ext_closed ext_record",
        ),
        core_posts: names("page"),
        other_posts: names("post page"),
        change_posts: names("post page"),
        post_writes: names("rest page admin"),
        taxonomies: names(
            "ext_pa_* ext_kind ext_kind_named_far_too_long_for_wp ext_product_cat ext_product_tag ext_cat_plain ext_cat_off ext_flat_path ext_cat ext_odd ext_brand ext_label ext_private ext_hidden ext_tally ext_tally_set ext_ticket_kind",
        ),
        read_taxonomies: names("category post_tag"),
        assign_taxonomies: names(""),
        rest: names("ext/v1 ext/store ext-batch/v1"),
        api_keys: false,
        mail: true,
        images: true,
        filesystem: names("uploads/ext_uploads"),
        transients: names("ext_cache ext_tmp_*"),
        site_transients: names("ext_site*"),
        roles: names("ext_base ext_manager ext_fail ext_shop ext_customer"),
        capabilities: names(
            "ext_cap ext_edit ext_manage ext_probe ext_bad ext_lent ext_open read view_site_health_checks",
        ),
        core_capabilities: hyscribe_ext::ROLE_CEILING
            .iter()
            .map(|cap| cap.to_string())
            .collect(),
        copy_from: names("author administrator"),
        editable_roles: true,
        hosts: names("api.test redirect.test"),
        dynamic_hosts: true,
        dynamic_redirects: true,
        redirect_hosts: names("pay.example.com *.auth.example.org"),
        remote_hosts: names(""),
        remote_admin_hosts: names(""),
        schedules: names("ext_week=604800 ext_minute=60"),
        background: true,
        long_calls: names(""),
        client: true,
        init_reads: true,
        cookies: names("ext_pref ext_c_*"),
        constants: names("WC_REMOVE_ALL_DATA EXT_LIMIT EXT_UNSET"),
        upload_files: names("ext-placeholder.png"),
        upload_folders: names("ext_uploads ext-logs"),
        serve_folders: names("ext_downloads ext_uploads"),
        comment_types: names("review ext_review"),
        comment_client: false,
        comment_display: true,
        comment_status: true,
        comment_delete: true,
        upload_sideload: true,
        upload_contents: true,
        upload_write: names("css js json txt csv map"),
        upload_handle: names("users visitors"),
        set_cookies: names("ext_pref ext_c_*"),
        script_cookies: names("ext_c_*"),
        read_headers: names("Nonce Cart-Token"),
        range: true,
        send_headers: names(
            "Cache-Control Cart-Token Nonce Referrer-Policy Vary X-Ext-Count X-Ext-Given X-Ext-Page X-Ext-Range X-Ext-Sent X-Ext-Visit X-Robots-Tag",
        ),
        read_options: names("users_can_register"),
        own_nonce: names("ext/store"),
        nonce_action: Some("ext_store".into()),
        guest_nonces: names("ext_guest"),
        salt_hmac: true,
        render_blocks: true,
        dashboard_widgets: names("ext_widget ext_widget_side ext_widget_late"),
        meta_boxes: names("post page ext_record"),
        bar_nodes: names("ext-bar ext-bar-child ext-bar-late ext-bar-admin"),
        core_settings: names("permalink"),
        hidden_items: names("options-general.php/options-writing.php"),
        admin_scripts: true,
        profiles: true,
        logins: true,
        user_queries: true,
        served_users: names("ext_customer:ext_manage"),
        own_email: true,
        capabilities_of_users: true,
        user_meta: names("ext_title ext_note_* _ext_note _ext_bio"),
        user_writes: names("user_nicename user_url first_name last_name nickname description"),
        login_write: true,
        user_creates: names("ext_customer ext_shop subscriber"),
        customers: names("ext_customer"),
        delete_customers: names("ext_customer"),
        own_writes: names("first_name last_name display_name user_email user_pass"),
        sign_in: true,
        sessions: true,
        log_out: true,
        hash_schemes: names("ext_scheme"),
        image_sizes: names("ext_wide ext_crop ext_corner"),
        widgets: names(
            "ext_widget ext_w1 ext_w2 ext_w3 ext_w4 ext_w5 ext_w6 ext_w7 ext_w8 ext_w9 ext_w10 ext_w11 ext_w12 ext_w13 ext_w14 ext_w15 ext_w16",
        ),
        post_statuses: names("ext_hold ext_closed"),
        templates: names("templates/ext-archive.php"),
        template_pages: names("ext_shop_page"),
        page_ids: std::collections::BTreeMap::new(),
        theme_part: true,
        block_templates: names(
            "single-ext_product archive-ext_product taxonomy-ext_product_cat page-ext-cart 404 ext-landing",
        ),
        block_template_parts: names(
            "checkout-header mini-cart footer-note nested-part loop-part site-part",
        ),
        database: hyscribe_ext::Tables {
            own: names("ext_log ext_lookup"),
            read: names("posts comments options usermeta users"),
            write: names("ext_fields postmeta"),
            indexes: names("comments.ext_idx_type(comment_type,comment_post_ID)"),
            ..hyscribe_ext::Tables::default()
        },
        plugin_file: Some("hyscribe-test/hyscribe-test.php".into()),
    }
}
