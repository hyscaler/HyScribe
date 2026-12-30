// SPDX-License-Identifier: AGPL-3.0-or-later

//! The site of a handler that reads nothing of it but `admin_url()`, the
//! configuration's constants and whether the user may switch themes.

use hyscribe_admin::actions::ActionSite;
use hyscribe_admin::own_taxonomies::TaxonomyScreen;
use hyscribe_admin::own_types::OwnType;
use hyscribe_auth::caps::{CapPost, CapabilityData};
use hyscribe_config::Constants;
use hyscribe_phpser::Value;

use super::super::Acting;
use super::SITE;

thread_local! {
    /// The files the test's actions wrote, apart from those of the tests
    /// beside it.
    static WRITTEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Whether the tickets have the terms of `types::with_labels`.
    static LABELLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What the acting user may do, where a test says: `None` reads nothing.
    static CAN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    /// Whether the active theme supports menus.
    static MENUS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Extra taxonomies registered for a test on the current thread.
    static EXTRA_TAXONOMIES: std::cell::RefCell<Vec<TaxonomyScreen>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A site any other read of fails the test: the write oracle's
/// `admin_url()`, its constants, by default HyScribe's, whether it has no
/// uploads folder, its plugins folder and the uploads its extensions place
/// files in.
#[derive(Default)]
pub(in crate::admin) struct Unread(
    pub Constants,
    pub bool,
    pub Option<hyscribe_ext::Runtime>,
    pub Option<std::sync::Arc<crate::Uploads>>,
);

impl Unread {
    /// The test's tickets have labels, categories and tags too, or not.
    pub(in crate::admin) fn label(on: bool) {
        LABELLED.set(on);
    }

    /// The acting user can do everything or nothing, and the theme supports
    /// menus or not, on the current thread.
    pub(in crate::admin) fn can(allowed: bool, menus: bool) {
        CAN.set(Some(allowed));
        MENUS.set(menus);
    }

    /// Sets extra taxonomies returned by [`Acting::registered_taxonomies`] on
    /// the current thread.
    pub(in crate::admin) fn taxonomies(screens: Vec<TaxonomyScreen>) {
        EXTRA_TAXONOMIES.with_borrow_mut(|extra| *extra = screens);
    }
}

impl CapabilityData for Unread {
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

impl ActionSite for Unread {
    /// The write oracle's administrator may switch themes.
    fn current_user_can(&self, cap: &str, _: &[Value]) -> bool {
        assert_eq!(cap, "switch_themes");
        true
    }
    fn verify_nonce(&self, nonce: &[u8], action: &str) -> bool {
        nonce == self.create_nonce(action).as_bytes()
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
    fn registered_types(&self) -> Vec<OwnType> {
        let unwritable = super::types::unwritable();
        let unwritable = OwnType::registered(&unwritable.name, &unwritable.args, Vec::new());
        let mut types = super::types::shown();
        types.push(unwritable);
        types
    }
    fn autosave(&self, _: u64) -> bool {
        false
    }
}

impl Acting for Unread {
    fn widget_form(&self, _: &str, _: Option<(&str, &Value)>, _: &[u8]) -> Option<String> {
        unreachable!()
    }
    fn customizer_form(&self, _: &str, _: (&str, &Value), _: &[u8]) -> Option<String> {
        unreachable!()
    }
    fn feed_link(&self, _: &[u8]) -> Result<Vec<u8>, Vec<u8>> {
        unreachable!()
    }
    fn admin_url(&self, path: &str) -> String {
        format!("{SITE}/hs-admin/{}", hyscribe_admin::menu::link(path))
    }
    fn comment_url(&self, _: u64) -> String {
        unreachable!()
    }
    fn user_can(&self, _: u64, _: &str) -> bool {
        CAN.get().unwrap()
    }
    fn supports(&self, _: &str) -> bool {
        MENUS.get()
    }
    fn create_nonce(&self, action: &str) -> String {
        format!("nonce-{action}")
    }
    fn thumbnail(&self, _: &str, _: i64) -> Option<u64> {
        None
    }
    fn preview_url(&self, id: u64, args: &[(&str, String)]) -> Option<String> {
        let args = args.iter().map(|(name, value)| format!("&{name}={value}"));
        Some(format!("{SITE}/?p={id}{}", args.collect::<String>()))
    }
    fn on_site(&self, _: &[u8], _: &str) -> String {
        unreachable!()
    }
    fn attachment_page(&self, id: u64) -> Vec<u8> {
        format!("{SITE}/file-{id}/").into_bytes()
    }
    fn added_image_names(&self) -> Vec<String> {
        Vec::new()
    }
    fn registered_post_types(&self) -> Vec<hyscribe_ext::OwnType> {
        let mut types = super::types::registered();
        if LABELLED.get() {
            types = types.into_iter().map(super::types::with_labels).collect();
        }
        types.push(super::types::unwritable());
        types
    }
    fn registered_taxonomies(&self) -> Vec<hyscribe_admin::own_taxonomies::TaxonomyScreen> {
        let mut screens = vec![super::types::kind_screen()];
        if LABELLED.get() {
            screens.extend(super::types::label_screens());
        }
        EXTRA_TAXONOMIES.with_borrow(|extra| screens.extend(extra.iter().cloned()));
        screens
    }
    fn theme_name(&self) -> String {
        "Twenty Twenty-Five".into()
    }
    /// The locations of `reference/writes/actions-menus.php`.
    fn registered_menus(&self) -> Vec<(String, String)> {
        [("primary", "Primary"), ("footer", "Footer")]
            .map(|(location, name)| (location.to_string(), name.to_string()))
            .to_vec()
    }
    fn constants(&self) -> Constants {
        self.0
    }
    fn secret_key(&self) -> Option<hyscribe_config::Secret> {
        None
    }
    fn shown(&self) -> crate::extensions::Shown {
        crate::extensions::Shown::default()
    }
    fn nonce_state(&self, _: &[u8], _: &str) -> u8 {
        unreachable!()
    }
    fn logged_in(&self) -> bool {
        unreachable!()
    }
    fn delete_files(&self, _: Vec<(Vec<u8>, Vec<u8>)>) -> bool {
        !self.1
    }
    fn extensions(&self) -> Option<&hyscribe_ext::Runtime> {
        self.2.as_ref()
    }
    fn uploads(&self) -> Option<std::sync::Arc<crate::Uploads>> {
        self.3.clone()
    }
    fn written(&self, files: Vec<String>) {
        WRITTEN.with_borrow_mut(|written| written.extend(files));
    }
    /// Files a failed action wrote are deleted, as the site deletes them.
    fn settle_files(&self, committed: bool) {
        let written = WRITTEN.take();
        if let Some(uploads) = self.3.as_ref().filter(|_| !committed) {
            written.iter().for_each(|file| uploads.delete_written(file));
        }
    }
    /// Sessions in a folder of the test run's own, which a login change ends.
    fn sessions(&self) -> Option<std::sync::Arc<hyscribe_auth::sessions::Sessions>> {
        let dir =
            std::env::temp_dir().join(format!("hyscribe-unread-sessions-{}", std::process::id()));
        Some(std::sync::Arc::new(hyscribe_auth::sessions::Sessions::new(
            dir,
        )))
    }
    fn accounts(&self) -> Option<&hyscribe_db::Accounts> {
        None
    }
    fn account_made(&self, _: &str) {}
    fn made_accounts(&self) -> Vec<String> {
        Vec::new()
    }
    fn outbox(&self) -> &crate::mail::Outbox {
        crate::mail::tests::outbox()
    }
}
