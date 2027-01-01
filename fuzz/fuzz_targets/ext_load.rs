// SPDX-License-Identifier: AGPL-3.0-or-later

//! Loading hostile bytes as an extension (ADR 0022) never panics: anything
//! that is not a component of the SDK's world is refused, and one that
//! loads runs its filters within its deadline, budget and memory limit.

#![no_main]

use std::path::PathBuf;
use std::sync::Arc;

use hyscribe_ext::lists::UserList;
use hyscribe_ext::manifest::Kind;
use hyscribe_ext::{
    Asset, AssetCall, AssetKind, AttachmentCall, Begun, Caps, ContextCall, DateCall, Extensions,
    Fault, Found, Grants, Host, Incoming, Kept, KeptCall, Limits, Message, NewPost, NotDone,
    ObjectKind, Opened, Outgoing, OwnType, Package, Post, Removal, Request, SavedPost, SignedOn,
    Site, Store, Superglobals, TermCall, Termed, ThemeCall, Unmade, Unread,
};
use hyscribe_phpser::Value;
use libfuzzer_sys::fuzz_target;

/// A site that has nothing and refuses every write.
struct Empty;

impl Site for Empty {
    fn hold_writes(&self, _: bool) {}
    fn user_holds(&self, _: u64, _: &str) -> bool {
        false
    }
    fn set_comment_status(&self, _: u64, _: &str) -> Result<bool, hyscribe_ext::Unkept> {
        Err(hyscribe_ext::Unkept::Failed("read only".into()))
    }
    fn delete_comment(
        &self,
        _: u64,
        _: bool,
        _: &std::collections::BTreeSet<String>,
    ) -> Result<bool, hyscribe_ext::Unkept> {
        Err(hyscribe_ext::Unkept::Failed("read only".into()))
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
        Err(hyscribe_ext::Unkept::Failed("read only".into()))
    }
    fn put_public(
        &self,
        _: (&str, &str),
        _: &[u8],
        _: &[String],
    ) -> Result<bool, hyscribe_ext::Unkept> {
        Err(hyscribe_ext::Unkept::Failed("read only".into()))
    }
    fn delete_public(&self, _: &str, _: &str) -> Result<bool, hyscribe_ext::Unkept> {
        Err(hyscribe_ext::Unkept::Failed("read only".into()))
    }
    fn sideload(
        &self,
        _: &str,
        _: &str,
        _: Vec<u8>,
    ) -> Result<Result<hyscribe_ext::Stored, String>, hyscribe_ext::Unkept> {
        Err(hyscribe_ext::Unkept::Failed("read only".into()))
    }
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
        Err("read only".into())
    }
    fn add_option(&self, _: &str, _: Value, _: Option<bool>) -> Result<bool, String> {
        Err("read only".into())
    }
    fn delete_option(&self, _: &str) -> Result<bool, String> {
        Err("read only".into())
    }
    fn insert_comment(&self, _: &Value, _: bool) -> Result<Result<u64, String>, String> {
        Err("read only".into())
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
        Err("read only".into())
    }
    fn update_meta(
        &self,
        _: ObjectKind,
        _: u64,
        _: &str,
        _: Value,
        _: Option<Value>,
    ) -> Result<bool, String> {
        Err("read only".into())
    }
    fn delete_meta(
        &self,
        _: ObjectKind,
        _: u64,
        _: &str,
        _: Option<Value>,
    ) -> Result<bool, String> {
        Err("read only".into())
    }
    fn public_post_type(&self, post_type: &str) -> bool {
        post_type == "post"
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
        Err("read only".into())
    }
    fn unschedule(&self, _: &str, _: &[Value]) -> Result<u32, String> {
        Err("read only".into())
    }
    fn next_scheduled(&self, _: &str, _: &[Value]) -> Option<i64> {
        None
    }
    fn mail(&self, _: &Message) -> Result<bool, String> {
        Err("read only".into())
    }
    fn current_user(&self) -> u64 {
        0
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
        Err("read only".into())
    }
    fn register_remote_asset(&self, _: &str, _: &Asset, _: bool, _: bool) -> Result<(), String> {
        Err("read only".into())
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
        Err("read only".into())
    }
    fn add_inline(&self, _: AssetKind, _: &str, _: &str, _: bool) -> Result<(), String> {
        Err("read only".into())
    }
    fn theme(&self, _: &str, _: &ThemeCall) -> Result<Value, String> {
        Err("read only".into())
    }
    fn settings_fields(&self, _: &str) -> Result<Vec<u8>, String> {
        Err("read only".into())
    }
    fn script_module(&self, _: &str, _: &hyscribe_ext::ScriptModule) -> Result<(), String> {
        Err("read only".into())
    }
    fn enqueue_script_module(&self, _: &str) -> Result<(), String> {
        Err("read only".into())
    }
    fn settings_notices(&self, _: &[(String, String, String, String)]) -> Vec<u8> {
        Vec::new()
    }
    fn get_transient(&self, _: &str, _: bool) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn peek_transient(&self, _: &str, _: bool) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn set_transient(&self, _: &str, _: Value, _: i64, _: bool) -> Result<bool, String> {
        Err("read only".into())
    }
    fn delete_transient(&self, _: &str, _: bool) -> Result<bool, String> {
        Err("read only".into())
    }
    fn fetch(&self, _: &Outgoing, _: &(dyn Fn(&str) -> bool + Sync)) -> Result<Incoming, String> {
        Err("no network".into())
    }
    fn role(&self, _: &str) -> Result<Option<Caps>, String> {
        Ok(None)
    }
    fn add_role(&self, _: &str, _: &str, _: &[(String, bool)]) -> Result<bool, String> {
        Err("read only".into())
    }
    fn remove_role(&self, _: &str) -> Result<bool, String> {
        Err("read only".into())
    }
    fn role_cap(&self, _: &str, _: &str, _: Option<bool>) -> Result<bool, String> {
        Err("read only".into())
    }
    fn editable_roles(&self) -> Result<Vec<(String, String)>, String> {
        Ok(Vec::new())
    }
    fn shows_user_meta(&self, _: u64, _: &Grants) -> Result<bool, String> {
        Ok(false)
    }
    fn shown_users(&self) -> Result<hyscribe_ext::sql::Shown, String> {
        Ok(hyscribe_ext::sql::Shown::Me(0))
    }
    fn add_asset_data(&self, _: AssetKind, _: &str, _: (&str, &str)) -> Result<bool, String> {
        Err("read only".into())
    }
    fn add_role_from(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: Option<&[String]>,
    ) -> Result<bool, String> {
        Err("read only".into())
    }
    fn sync_role(&self, _: &str, _: &str, _: Option<&[String]>) -> Result<bool, String> {
        Err("read only".into())
    }
    fn interactivity(&self, _: Store, _: &str, _: Option<Value>) -> Result<Value, String> {
        Err("read only".into())
    }
    fn derive(&self, _: &str, _: &str, _: &str, _: u32) -> Result<(), String> {
        Err("read only".into())
    }
    fn list_users(&self, _: &UserList, _: &Grants) -> Result<Option<Value>, String> {
        Err("read only".into())
    }
    fn keep(&self, _: &KeptCall) -> Result<Kept, String> {
        Err("read only".into())
    }
    fn asset_call(&self, _: &AssetCall) -> Result<Value, String> {
        Err("read only".into())
    }
    fn enqueue_media(&self, _: Option<u64>) -> Result<(), String> {
        Err("read only".into())
    }
    fn update_post(&self, _: &Value, _: &SavedPost) -> Result<u64, String> {
        Err("read only".into())
    }
    fn remove_post(&self, _: u64, _: (&str, Option<&OwnType>), _: Removal) -> Result<bool, String> {
        Err("read only".into())
    }
    fn untrash_page(&self, _: u64) -> Result<bool, String> {
        Err("read only".into())
    }
    fn date(&self, _: &DateCall) -> Result<Value, String> {
        Err("read only".into())
    }
    fn user_option(&self, _: &str) -> Result<Option<Value>, String> {
        Ok(None)
    }
    fn update_user_option(&self, _: &str, _: Value, _: bool) -> Result<bool, String> {
        Err("read only".into())
    }
    fn edits_user(&self, _: u64) -> Option<bool> {
        None
    }
    fn update_user(&self, _: u64, _: &[(String, String)]) -> Result<Result<u64, String>, String> {
        Err("read only".into())
    }
    fn update_login(&self, _: u64, _: &str) -> Result<Result<u64, String>, NotDone> {
        Err(NotDone::Failed("read only".into()))
    }
    fn insert_user(
        &self,
        _: &str,
        _: &[(String, String)],
        _: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        Err(NotDone::Failed("read only".into()))
    }
    fn update_own(
        &self,
        _: &[(String, String)],
        _: Option<&str>,
        _: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        Err(NotDone::Failed("read only".into()))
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
        Err(NotDone::Failed("read only".into()))
    }
    fn delete_customer(
        &self,
        _: u64,
        _: Option<u64>,
        _: &std::collections::BTreeSet<String>,
    ) -> Result<bool, NotDone> {
        Err(NotDone::Failed("read only".into()))
    }
    fn sign_on(&self, _: &str, _: &str, _: bool) -> Result<SignedOn, NotDone> {
        Err(NotDone::Failed("read only".into()))
    }
    fn start_session(&self, _: u64, _: bool) -> Result<(), NotDone> {
        Err(NotDone::Failed("read only".into()))
    }
    fn log_out(&self) -> Result<bool, NotDone> {
        Ok(false)
    }
    fn the_content(&self, _: u64) -> Result<Option<Vec<u8>>, Unread> {
        Ok(None)
    }
    fn main_query_var(
        &self,
        _: &str,
        _: &Value,
        _: &std::collections::BTreeMap<String, Value>,
    ) -> Result<(), String> {
        Ok(())
    }
    fn url_to_postid(&self, _: &str) -> Result<u64, String> {
        Ok(0)
    }
    fn attachment(&self, _: &AttachmentCall) -> Result<Value, Unread> {
        Err(Unread::Hidden("read only".into()))
    }
    fn open_upload(&self, _: &str) -> Option<Opened> {
        None
    }
    fn place_upload(&self, _: &str, _: &[u8]) -> Result<bool, String> {
        Err("read only".into())
    }
    fn insert_attachment(&self, _: &Value, _: &str) -> Result<u64, String> {
        Err("read only".into())
    }
    fn attachment_metadata(&self, _: u64, _: &str) -> Result<Value, String> {
        Err("read only".into())
    }
    fn protect_folder(&self, _: &str, _: &str) -> Result<(), String> {
        Err("read only".into())
    }
    fn edit_image(&self, _: &hyscribe_ext::ImageEdit) -> Result<Value, hyscribe_ext::Unedited> {
        Ok(Value::Null)
    }
    fn handle_upload(
        &self,
        _: &hyscribe_ext::UploadAsk,
        _: &str,
    ) -> Result<Result<hyscribe_ext::Stored, String>, hyscribe_ext::Unkept> {
        Err(hyscribe_ext::Unkept::Failed("read only".into()))
    }
    fn handled_contents(&self, _: u64, _: usize) -> Option<Vec<u8>> {
        None
    }
    fn media_handle_upload(
        &self,
        _: &hyscribe_ext::UploadAsk,
        _: u64,
    ) -> Result<Result<u64, String>, hyscribe_ext::Unkept> {
        Err(hyscribe_ext::Unkept::Failed("read only".into()))
    }
    fn set_script_translations(&self, _: &str, _: &str, _: Option<&str>) -> Result<bool, String> {
        Err("read only".into())
    }
    fn context(&self, _: &ContextCall, _: &(dyn Fn(&str) -> bool + Sync)) -> Result<Value, String> {
        Err("read only".into())
    }
    fn insert_post(&self, _: &Value, _: &NewPost) -> Result<u64, String> {
        Err("read only".into())
    }
    fn write_terms(&self, _: &TermCall) -> Result<Termed, String> {
        Err("read only".into())
    }
    fn current_time(&self, _: &str, _: bool) -> Result<Value, String> {
        Err("read only".into())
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
    fn superglobals(&self) -> Arc<Superglobals> {
        Arc::default()
    }
    fn superglobals_alike(&self) -> Arc<Superglobals> {
        Arc::default()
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
    fn writes(&self, _: &str) -> u64 {
        0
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
}

thread_local! {
    static HOST: Option<Host> = Host::new().ok();
    // A folder with no fault record, so every load starts enabled.
    static FOLDER: PathBuf = std::env::temp_dir().join(format!("hyscribe-ext-load-{}", std::process::id()));
}

fuzz_target!(|wasm: &[u8]| {
    HOST.with(|host| {
        let Some(host) = host else { return };
        let folder = FOLDER.with(PathBuf::clone);
        let _ = std::fs::create_dir_all(&folder);
        let _ = hyscribe_ext::faults::clear(&folder);
        let grants = Grants {
            filters: ["the_content".into()].into(),
            options: ["fuzz".into()].into(),
            ..Grants::default()
        };
        // As a plugin and as a theme (ADR 0023).
        for kind in [Kind::Plugin, Kind::Theme] {
            let package = Package {
                kind,
                sdk: "0.3",
                slug: "fuzz",
                wasm,
                grants: grants.clone(),
                limits: Limits::default(),
                folder: &folder,
            };
            match host.load(package) {
                Ok(extension) => {
                    let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
                    let request = Request::new(host, &extensions, Arc::new(Empty));
                    request.filter("the_content", Value::String(b"<p>x</p>".to_vec()), &[]);
                    let _ = request.activate(0);
                    let _ = request.render("index.php");
                }
                Err(fault) => assert!(!matches!(
                    fault,
                    Fault::Guest(_) | Fault::Disabled | Fault::Value(_)
                )),
            }
        }
    });
});
