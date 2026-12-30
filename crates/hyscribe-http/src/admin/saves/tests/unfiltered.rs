// SPDX-License-Identifier: AGPL-3.0-or-later

//! A site where `DISALLOW_UNFILTERED_HTML` is false: the current user, an
//! administrator unless capabilities are denied, may post unfiltered HTML,
//! and so may comment authors when `authors` says so.

use hyscribe_admin::actions::ActionSite;
use hyscribe_auth::caps::{CapPost, CapabilityData};
use hyscribe_phpser::Value;

use super::super::Acting;

/// The nonce the site creates.
pub(in crate::admin::saves) const NONCE: &str = "0123456789";

pub(in crate::admin::saves) struct Unfiltered {
    /// Whether comment authors may post unfiltered HTML.
    pub(in crate::admin::saves) authors: bool,
    /// The capabilities the current user lacks.
    pub(in crate::admin::saves) denied: &'static [&'static str],
}

impl CapabilityData for Unfiltered {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        unreachable!()
    }
    fn user_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        unreachable!()
    }
    fn user_exists(&self, _: u64) -> bool {
        unreachable!()
    }
    fn post(&self, _: u64) -> Option<CapPost> {
        unreachable!()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        unreachable!()
    }
    fn comment_post(&self, _: u64) -> Option<u64> {
        unreachable!()
    }
    fn term_taxonomy(&self, _: u64) -> Option<String> {
        unreachable!()
    }
    fn constant(&self, _: &str) -> bool {
        unreachable!()
    }
}

impl ActionSite for Unfiltered {
    /// An administrator's, with `unfiltered_html`, but for those denied.
    fn current_user_can(&self, cap: &str, _: &[Value]) -> bool {
        !self.denied.contains(&cap)
    }
    fn verify_nonce(&self, _: &[u8], _: &str) -> bool {
        unreachable!()
    }
    fn validate_redirect(&self, _: &[u8]) -> Vec<u8> {
        unreachable!()
    }
    fn comment_approved(&self, _: u64) -> Option<Vec<u8>> {
        unreachable!()
    }
    fn user_roles(&self) -> Option<Vec<u8>> {
        unreachable!()
    }
    fn lock_holder(&self, _: u64) -> Option<String> {
        unreachable!()
    }
    fn user_option(&self, _: &str) -> Option<Vec<u8>> {
        unreachable!()
    }
    fn stylesheet(&self) -> String {
        unreachable!()
    }
    fn changeset(&self, _: &str) -> Option<(u64, String)> {
        unreachable!()
    }
    fn adopted_changeset(&self) -> Option<String> {
        unreachable!()
    }
    fn classic_widgets_screen(&self) -> bool {
        unreachable!()
    }
    fn registered_settings(&self) -> Vec<(String, String)> {
        unreachable!()
    }
    fn registered_types(&self) -> Vec<hyscribe_admin::own_types::OwnType> {
        Vec::new()
    }
    fn autosave(&self, _: u64) -> bool {
        false
    }
}

impl Acting for Unfiltered {
    fn supports(&self, _: &str) -> bool {
        unreachable!()
    }
    fn thumbnail(&self, _: &str, _: i64) -> Option<u64> {
        unreachable!()
    }
    fn preview_url(&self, _: u64, _: &[(&str, String)]) -> Option<String> {
        unreachable!()
    }
    fn on_site(&self, _: &[u8], _: &str) -> String {
        unreachable!()
    }
    fn attachment_page(&self, _: u64) -> Vec<u8> {
        unreachable!()
    }
    fn widget_form(&self, _: &str, _: Option<(&str, &Value)>, _: &[u8]) -> Option<String> {
        unreachable!()
    }
    fn customizer_form(&self, _: &str, _: (&str, &Value), _: &[u8]) -> Option<String> {
        unreachable!()
    }
    fn theme_name(&self) -> String {
        unreachable!()
    }
    fn registered_menus(&self) -> Vec<(String, String)> {
        unreachable!()
    }
    fn feed_link(&self, _: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
        unreachable!()
    }
    fn admin_url(&self, path: &str) -> String {
        format!("{}/hs-admin/{path}", super::SITE)
    }
    fn comment_url(&self, _: u64) -> String {
        unreachable!()
    }
    fn user_can(&self, _: u64, cap: &str) -> bool {
        cap == "unfiltered_html" && self.authors
    }
    fn create_nonce(&self, _: &str) -> String {
        NONCE.into()
    }
    fn added_image_names(&self) -> Vec<String> {
        Vec::new()
    }
    fn registered_post_types(&self) -> Vec<hyscribe_ext::OwnType> {
        Vec::new()
    }
    fn registered_taxonomies(&self) -> Vec<hyscribe_admin::own_taxonomies::TaxonomyScreen> {
        Vec::new()
    }
    fn constants(&self) -> hyscribe_config::Constants {
        hyscribe_config::Constants {
            disallow_unfiltered_html: false,
            ..hyscribe_config::Constants::default()
        }
    }
    fn secret_key(&self) -> Option<hyscribe_config::Secret> {
        None
    }
    fn shown(&self) -> crate::extensions::Shown {
        crate::extensions::Shown::default()
    }
    fn nonce_state(&self, nonce: &[u8], _: &str) -> u8 {
        u8::from(nonce == NONCE.as_bytes())
    }
    fn logged_in(&self) -> bool {
        unreachable!()
    }
    fn delete_files(&self, _: Vec<(Vec<u8>, Vec<u8>)>) -> bool {
        unreachable!()
    }
    fn extensions(&self) -> Option<&hyscribe_ext::Runtime> {
        unreachable!()
    }
    fn uploads(&self) -> Option<std::sync::Arc<crate::Uploads>> {
        unreachable!()
    }
    fn sessions(&self) -> Option<std::sync::Arc<hyscribe_auth::sessions::Sessions>> {
        unreachable!()
    }
    fn accounts(&self) -> Option<&hyscribe_db::Accounts> {
        None
    }
    fn account_made(&self, _: &str) {
        unreachable!()
    }
    /// The site makes no extension's database account.
    fn made_accounts(&self) -> Vec<String> {
        Vec::new()
    }
    fn outbox(&self) -> &crate::mail::Outbox {
        crate::mail::tests::outbox()
    }
}

/// A site that keeps no files lets the files an action names go.
#[test]
fn a_site_without_uploads_notes_no_written_files() {
    let site = Unfiltered {
        authors: false,
        denied: &[],
    };
    site.written(vec!["2026/12/cropped-photo.jpg".into()]);
}
