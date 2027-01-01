// SPDX-License-Identifier: AGPL-3.0-or-later

//! Uploads (MVP 6.2): `_wp_handle_upload()`, the attachment
//! `media_handle_upload()` and the REST API insert, and the sizes and
//! metadata of `wp_generate_attachment_metadata()`, made on the image
//! worker pool (ADR 0015). A file is written under a temporary name and
//! then linked to its own, so a crash leaves no half file, and never
//! outside the uploads folder. What is not ported (ADR 0020: audio and
//! video getID3 reads in depth, a type libmagic gives two ways) is answered
//! 501, and the file it wrote is deleted.

use std::ffi::OsStr;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, OnceLock};

use axum::body::Bytes;
use hyscribe_image::codec::{Error, Limits};
use hyscribe_image::hooks::Hooks;
use hyscribe_image::meta::SiteText;
use hyscribe_image::pool::Pool;
use hyscribe_image::subsizes::{
    First, Generated, SubSize, Upload, wp_generate_attachment_metadata_telling,
};
use hyscribe_image::upload::{wp_check_filetype_and_ext_in, wp_unique_filename};
use hyscribe_phpser::{Key, Value, is_empty_string};

use crate::Site;

pub(crate) mod attach;
pub(crate) mod classic;
pub(crate) mod download;
mod edit;
pub(crate) mod htaccess;
mod kept;
pub(crate) mod mimes;
pub(crate) mod own;
pub(crate) use own::Put;
pub(crate) mod handled;
pub(crate) mod picture;
mod prefilter;
pub(crate) mod range;
mod relocate;
mod remote;
pub(crate) mod serve;
mod store;
pub mod sync;

use remote::Remote;
use store::{Fault, Local, Store};

/// How many times an upload is numbered past names a bucket says are taken.
const TAKEN_TRIES: u32 = 8;

/// `UPLOAD_ERR_INI_SIZE`'s message: the file is over `UPLOAD_MAX_SIZE`.
pub(crate) const TOO_LARGE: &str =
    "The uploaded file exceeds the upload_max_filesize directive in php.ini.";

/// The header that names a new attachment, so a client can resume its sizes.
pub(crate) const ATTACHMENT_ID: &str = "x-wp-upload-attachment-id";

/// `UPLOAD_ERR_NO_FILE`'s message: a file field sent without a file.
pub(crate) const NO_FILE: &str = "No file was uploaded.";

/// `_wp_handle_upload()`'s refusal of an empty file.
pub(crate) const EMPTY: &str = "File is empty. Please upload something more substantial. This error could also be caused by uploads being disabled in your php.ini file or by post_max_size being defined as smaller than upload_max_filesize in php.ini.";

/// `_wp_handle_upload()`'s refusal of a type not allowed.
pub(crate) const NOT_ALLOWED: &str = "Sorry, you are not allowed to upload this file type.";

/// The refusal of a file an extension's check did not run on.
pub(crate) const NOT_CHECKED: &str =
    "Sorry, this file could not be checked. Please try again later.";

/// WordPress's upload hook points under their names (docs/EXTENSIONS.md);
/// each default changes nothing without an extension, and the prefilters and
/// `add_attachment` reach the extensions (`hyscribe_model::hooks`).
/// The image hooks are `hyscribe-image`'s.
pub trait UploadHooks: Hooks + Send + Sync {
    /// `wp_handle_upload_prefilter`: the file as `$_FILES` gives it; an
    /// `error` refuses it.
    fn wp_handle_upload_prefilter(&self, file: Sent) -> Sent {
        prefilter::prefiltered("wp_handle_upload_prefilter", file)
    }

    /// `wp_handle_sideload_prefilter`, for a file sent as the body.
    fn wp_handle_sideload_prefilter(&self, file: Sent) -> Sent {
        prefilter::prefiltered("wp_handle_sideload_prefilter", file)
    }

    /// `wp_handle_upload`: refuses the file written below `basedir`, or names
    /// it anew, which `handle_in()` checks.
    fn wp_handle_upload(&self, upload: &Handled, basedir: &[u8], context: &str) -> handled::Answer {
        handled::filtered(upload, basedir, context)
    }

    /// `wp_upload_bits`: the name and bytes of a file `wp_upload_bits()`
    /// writes; an error message stops it.
    fn wp_upload_bits(&self, _name: &str, _bits: &[u8]) -> Option<String> {
        None
    }

    /// `attachment_thumbnail_args`: the arguments of the attachment made of
    /// an audio or video file's cover picture, and the picture's file;
    /// the file's metadata is not given.
    fn attachment_thumbnail_args(
        &self,
        args: hyscribe_write::posts::PostArgs,
        _uploaded: &Handled,
    ) -> hyscribe_write::posts::PostArgs {
        args
    }

    /// `add_attachment`: an attachment was inserted.
    fn add_attachment(&self, id: u64) {
        hyscribe_model::hooks::do_action("add_attachment", &[&id]);
    }
}

/// No hook attached.
pub struct NoHooks;

impl Hooks for NoHooks {}

impl UploadHooks for NoHooks {}

/// The uploads folder and what uploads are held to.
pub struct Uploads {
    store: Arc<dyn Store>,
    place: Place,
    max_size: u64,
    limits: Limits,
    pool: Pool,
    hooks: Arc<dyn UploadHooks>,
    /// With a bucket, the folder the personal data exports are kept in.
    exports: Option<Arc<Local>>,
}

/// The files of the attachments the scheduled delete of the trash removes,
/// kept until its action commits and then deleted from the uploads store,
/// the folder or the bucket.
pub struct CronFiles {
    uploads: Arc<Uploads>,
    kept: std::sync::Mutex<Vec<(Vec<u8>, Vec<u8>)>>,
}

impl CronFiles {
    /// Files deleted from `uploads`.
    pub fn new(uploads: Arc<Uploads>) -> CronFiles {
        CronFiles {
            uploads,
            kept: std::sync::Mutex::default(),
        }
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Vec<(Vec<u8>, Vec<u8>)>> {
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl hyscribe_write::cron::Files for CronFiles {
    fn keep(&self, files: Vec<(Vec<u8>, Vec<u8>)>) {
        self.kept().extend(files);
    }

    fn settle(&self, committed: bool) {
        let files = std::mem::take(&mut *self.kept());
        if committed {
            self.uploads.delete(&files);
        }
    }
}

/// Where the files of the uploads are, for what serves them.
pub(crate) enum Place {
    /// The uploads folder of the installation.
    Folder(Arc<Local>),
    /// A bucket.
    Bucket(Arc<Remote>),
}

impl std::fmt::Debug for Uploads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Uploads")
            .field("dir", &String::from_utf8_lossy(&self.basedir()))
            .finish()
    }
}

impl Uploads {
    /// Uploads into `dir`, of at most `max_size` bytes, their images
    /// decoded within `limits` by a worker for each CPU.
    pub fn new(dir: PathBuf, max_size: u64, limits: hyscribe_config::ImageLimits) -> Uploads {
        let local = Arc::new(Local::new(dir));
        Uploads::kept(Place::Folder(Arc::clone(&local)), local, max_size, limits)
    }

    /// Uploads into the bucket of `storage` (ADR 0029), `objects` reaching
    /// it, with the limits of `new`.
    pub fn bucket(
        objects: Arc<dyn hyscribe_storage::Objects>,
        storage: &hyscribe_config::storage::Bucket,
        max_size: u64,
        limits: hyscribe_config::ImageLimits,
    ) -> Uploads {
        let put = (storage.cache_control.clone(), storage.acl.clone());
        let named = (storage.name.as_str(), storage.prefix.clone());
        let remote = Remote::new(objects, named, put, storage.public_url.clone());
        let remote = Arc::new(remote);
        Uploads::kept(Place::Bucket(Arc::clone(&remote)), remote, max_size, limits)
    }

    /// The uploads kept in `store`, at `place`.
    fn kept(
        place: Place,
        store: Arc<dyn Store>,
        max_size: u64,
        limits: hyscribe_config::ImageLimits,
    ) -> Uploads {
        let workers = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Uploads {
            store,
            place,
            max_size,
            limits: Limits {
                bytes: limits.bytes,
                width: limits.width,
                height: limits.height,
                area: limits.area,
                memory: limits.memory,
            },
            pool: Pool::new(workers, workers * 4),
            hooks: Arc::new(NoHooks),
            exports: None,
        }
    }

    /// With a bucket, the personal data exports stay in `dir` on this
    /// machine: they are never put in the bucket or sent there.
    #[must_use]
    pub fn with_exports_in(mut self, dir: PathBuf) -> Uploads {
        self.exports = Some(Arc::new(Local::new(dir)));
        self
    }

    /// `wp_upload_dir()`'s `basedir`.
    pub(crate) fn basedir(&self) -> Vec<u8> {
        self.store.basedir()
    }

    /// `wp_max_upload_size()`: `UPLOAD_MAX_SIZE`, lowered by what
    /// `upload_size_limit` answers and never raised past it.
    pub(crate) fn max_size(&self) -> u64 {
        prefilter::size_limit(self.max_size)
    }

    /// `wp_filesize()` of `file` when `is_readable()`, else none; `None`
    /// for a file outside the folder.
    pub(crate) fn file_size(&self, file: &[u8]) -> Option<Option<u64>> {
        self.store.size(file)
    }

    /// `wp_delete_file_from_directory()` of each file within its folder:
    /// deleted when the file lies below the folder, which lies below the
    /// uploads folder. On Unix both are opened one folder at a time without
    /// following a link and the file is unlinked from its open parent, so a
    /// link put in a folder's place later is never followed; a link inside
    /// the uploads on the way is refused, where PHP resolves it.
    pub(crate) fn delete(&self, files: &[(Vec<u8>, Vec<u8>)]) {
        self.store.delete(files);
    }

    /// The regular file at `path` in its granted uploads folder, opened
    /// without following a link and retained for its download answer. With a
    /// bucket, the files of the extensions lie in the exports' folder.
    pub(crate) fn open_served(&self, path: &str) -> Option<hyscribe_ext::Opened> {
        if private(path) {
            return None;
        }
        let opened = self.kept_in()?.open(path)?;
        Some(hyscribe_ext::Opened {
            file: Arc::new(opened.file),
            size: opened.size,
        })
    }

    /// Where the files are, for what serves them.
    pub(crate) fn place(&self) -> &Place {
        &self.place
    }

    /// The personal data export `name` with `bytes`, over the one of that
    /// name, in a folder of its own with WordPress's `index.php`, on this
    /// machine whatever keeps the uploads. PHP's message when it cannot be.
    pub(crate) fn keep_export(&self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        const FOLDER: &str = "Unable to create personal data export folder.";
        let local = match &self.place {
            Place::Folder(local) => Some(local),
            Place::Bucket(_) => self.exports.as_ref(),
        };
        let local = local.ok_or(FOLDER)?;
        local.names(EXPORTS).map_err(|_| FOLDER)?;
        let index = format!("{EXPORTS}/index.php");
        if local.open(&index).is_none() {
            let silence = b"<?php\n// Silence is golden.\n";
            local
                .put(EXPORTS, "index.php", silence, false)
                .map_err(|_| "Unable to protect personal data export folder from browsing.")?;
        }
        local
            .put(EXPORTS, name, bytes, true)
            .map_err(|_| "Unable to open personal data export file (archive) for writing.")
    }

    /// Where a bucket keeps the uploads, for Media Settings; none for the
    /// uploads folder.
    pub(crate) fn note(&self) -> Option<hyscribe_admin::settings::StorageNote> {
        match &self.place {
            Place::Bucket(remote) => Some(hyscribe_admin::settings::StorageNote {
                location: String::from_utf8_lossy(&self.basedir()).into_owned(),
                public_url: remote.public(),
            }),
            Place::Folder(_) => None,
        }
    }

    /// The URL below which the bucket's uploads are fetched when visitors
    /// fetch them from it, the address the site gives its uploads.
    pub fn public_url(&self) -> Option<Vec<u8>> {
        match &self.place {
            Place::Bucket(remote) => remote.public().map(String::into_bytes),
            Place::Folder(_) => None,
        }
    }

    /// The uploads with `hooks` attached, as a test attaches them until
    /// the extension runtime does.
    #[cfg(test)]
    pub(crate) fn with_hooks(self, hooks: Arc<dyn UploadHooks>) -> Uploads {
        Uploads { hooks, ..self }
    }
}

/// An uploaded file as `$_FILES` describes it.
#[derive(Clone, Debug)]
pub struct Sent {
    /// `name`, as sent.
    pub name: Vec<u8>,
    /// `type`, as sent.
    pub kind: Vec<u8>,
    /// `error`: why the file did not arrive, as its message.
    pub error: Option<String>,
    /// The file's bytes.
    pub bytes: Bytes,
}

impl Sent {
    /// The file `name` of `kind` with `bytes`, as PHP takes it: no file
    /// without a name, and none over `max` bytes, as over
    /// `upload_max_filesize`.
    pub(crate) fn new(name: Vec<u8>, kind: Vec<u8>, bytes: Bytes, max: u64) -> Sent {
        let error = match name.is_empty() {
            true => Some(NO_FILE),
            false => (bytes.len() as u64 > max).then_some(TOO_LARGE),
        };
        Sent {
            name,
            kind,
            bytes: if error.is_some() { Bytes::new() } else { bytes },
            error: error.map(String::from),
        }
    }
}

/// What `_wp_handle_upload()` gives: the file written, its URL and type.
#[derive(Clone, Debug)]
pub struct Handled {
    /// `file`: its path within the uploads folder.
    pub file: String,
    /// `url`.
    pub url: Vec<u8>,
    /// `type`.
    pub mime: String,
    /// The name the file was sent as, with the extension its type gives.
    pub name: Vec<u8>,
    /// The file's bytes.
    pub bytes: Bytes,
}

/// Why an upload stops.
#[derive(Debug, PartialEq)]
pub(crate) enum Refused {
    /// The error message PHP gives.
    Message(String),
    /// What is not ported: 501, before anything is written.
    Unported,
    /// A write or file that failed, the error page's text.
    Failed(String),
    /// An insert `wpdb` refused for text that is not valid UTF-8, with its
    /// `$last_error`: PHP leaves the file it wrote.
    Invalid(String),
    /// An error PHP gives: its code, message and status.
    Error(&'static str, &'static str, u16),
}

impl From<hyscribe_write::Error> for Refused {
    fn from(err: hyscribe_write::Error) -> Refused {
        match err {
            hyscribe_write::Error::Unported(_) | hyscribe_write::Error::Refused(_) => {
                Refused::Unported
            }
            hyscribe_write::Error::InvalidText(last_error) => Refused::Invalid(last_error),
            err => Refused::Failed(format!("{err:?}")),
        }
    }
}

/// Why a file was not written, with the folder as PHP shows it.
enum Unwritten {
    /// The folder could not be made.
    Folder(String),
    /// The file could not be written.
    File(String),
}

/// Who uploads: what the type check allows them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Who {
    /// `current_user_can( 'unfiltered_html' )`.
    pub unfiltered_html: bool,
    /// `current_user_can( 'unfiltered_upload' )`.
    pub unfiltered_upload: bool,
}

/// Whether a request is one that takes an upload: hs-admin's upload
/// screens, and the REST API's media collection.
pub(crate) fn takes_upload(uri: &axum::http::Uri) -> bool {
    let path = uri.path();
    let route = hyscribe_phpser::parse_str(uri.query().unwrap_or_default().as_bytes());
    let route = route.get_str("rest_route").and_then(Value::as_bytes);
    ["/hs-admin/async-upload", "/hs-admin/media-new"].contains(&path)
        || path.ends_with("/wp-json/wp/v2/media")
        || route == Some(b"/wp/v2/media")
}

/// `$_FILES`: each file sent, by its field.
pub(crate) type Files = Vec<(Vec<u8>, Sent)>;

/// `$_POST` and `$_FILES` of a `multipart/form-data` body; `None` for
/// another body, or one it cannot read.
pub(crate) fn form(
    headers: &axum::http::HeaderMap,
    body: &Bytes,
    max: u64,
) -> Option<(Value, Files)> {
    let form = crate::multipart::sent(headers, body)?;
    Some((form.post(), files(&form, body, max)))
}

/// `$_FILES` of `form`, read from `body`, by field, a file over `max` bytes
/// refused as PHP refuses one over `upload_max_filesize`.
pub(crate) fn files(form: &crate::multipart::Form, body: &Bytes, max: u64) -> Files {
    let files = form.files.iter().map(|file| {
        let (name, kind) = (file.name.to_vec(), file.kind.to_vec());
        let sent = Sent::new(name, kind, body.slice_ref(file.bytes), max);
        (file.field.to_vec(), sent)
    });
    files.collect()
}

/// The first bytes read of an image to find its size, then sixteen times more.
const HEADER_BYTES: u64 = 64 << 10;

/// The folder of the personal data export files, which hold what a person
/// asked for and never leave the machine.
pub(crate) const EXPORTS: &str = "wp-personal-data-exports";

/// Whether `relative` is in a folder the host keeps private.
pub(crate) fn private(relative: &str) -> bool {
    relative
        .split('/')
        .next()
        .is_some_and(hyscribe_ext::reserved)
}

/// A file name that stays in its folder: not empty, no separator or NUL,
/// and no leading dot, so never `.`, `..` or a temporary file.
pub(crate) fn stays(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', '\0'])
        && portable(name)
}

/// Every file name is one on Unix.
#[cfg(unix)]
fn portable(_name: &str) -> bool {
    true
}

#[cfg(windows)]
use hyscribe_ext::portable;

/// `file`, an attachment's path in the database, as a path.
#[cfg(unix)]
fn relative(file: &[u8]) -> Option<&Path> {
    use std::os::unix::ffi::OsStrExt as _;
    Some(Path::new(std::ffi::OsStr::from_bytes(file)))
}

/// `file` as a path on Windows: UTF-8, each name one Windows keeps.
#[cfg(windows)]
fn relative(file: &[u8]) -> Option<&Path> {
    let text = std::str::from_utf8(file).ok()?;
    let mut names = text.split(['/', '\\']).filter(|name| !name.is_empty());
    names.all(portable).then(|| Path::new(text))
}

/// An uploads folder once walked and checked, which every later step works
/// in. On Unix it is the folder's open descriptor, so a link put in its
/// place afterwards is never followed.
#[cfg(unix)]
pub(crate) struct Folder(std::os::fd::OwnedFd);

/// An uploads folder once checked, by its path: Windows's way.
#[cfg(not(unix))]
pub(crate) type Folder = ByPath;

/// An uploads folder by its path, each name joined to the folder's: a
/// junction put in place of a folder of that path after the check is
/// followed. Windows's way; Unix tests it too.
#[cfg(any(test, not(unix)))]
pub(crate) struct ByPath(PathBuf);

#[cfg(unix)]
impl Folder {
    /// File names (not paths) in the folder, lossy UTF-8; one unreadable
    /// entry fails the listing.
    fn names(&self) -> std::io::Result<Vec<String>> {
        let named = |entry: rustix::io::Result<rustix::fs::DirEntry>| {
            let name = entry.map(|entry| entry.file_name().to_string_lossy().into_owned());
            match name.as_deref() {
                Ok("." | "..") => None,
                _ => Some(name.map_err(std::io::Error::from)),
            }
        };
        let entries = rustix::fs::Dir::read_from(&self.0).map_err(std::io::Error::from);
        entries.and_then(|entries| entries.filter_map(named).collect())
    }

    /// The new file `name`, for its owner only, made only where no file or
    /// link has that name.
    fn create(&self, name: &str) -> std::io::Result<std::fs::File> {
        let owner = rustix::fs::Mode::from_raw_mode(0o600);
        let file = rustix::fs::openat(&self.0, name, NEW_FILE, owner);
        file.map(std::fs::File::from).map_err(std::io::Error::from)
    }

    /// The file `name`, made for its owner only where it is missing, open
    /// to write at its end, or emptied first with `restart`; never through a
    /// link, and not waiting on a FIFO.
    fn append(&self, name: &str, restart: bool) -> std::io::Result<std::fs::File> {
        use rustix::fs::OFlags;
        let owner = rustix::fs::Mode::from_raw_mode(0o600);
        let end = match restart {
            true => OFlags::TRUNC,
            false => OFlags::APPEND,
        };
        let flags = OFlags::WRONLY
            .union(OFlags::CREATE)
            .union(OFlags::NOFOLLOW)
            .union(OFlags::NONBLOCK)
            .union(OFlags::CLOEXEC)
            .union(end);
        let file = rustix::fs::openat(&self.0, name, flags, owner);
        file.map(std::fs::File::from).map_err(std::io::Error::from)
    }

    /// The file `from` linked to the name `to` when it is not taken, or
    /// renamed over it with `replace`.
    fn put(&self, from: &str, to: &str, replace: bool) -> std::io::Result<()> {
        let put = match replace {
            true => rustix::fs::renameat(&self.0, from, &self.0, to),
            false => rustix::fs::linkat(&self.0, from, &self.0, to, rustix::fs::AtFlags::empty()),
        };
        put.map_err(std::io::Error::from)
    }

    /// Deletes the file `name` while it is still `file`, never one another
    /// writer put under that name.
    fn remove(&self, name: &str, file: &std::fs::File) {
        use rustix::fs::{AtFlags, fstat, statat, unlinkat};
        let key = |stat: rustix::fs::Stat| (stat.st_dev, stat.st_ino);
        let there = statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW).map(key);
        if there.ok() == fstat(file).map(key).ok() {
            let _ = unlinkat(&self.0, name, AtFlags::empty());
        }
    }

    /// The file `name` in the folder opened for reading, `None` unless it
    /// opens there and is not a link; a FIFO is opened without waiting on it.
    pub(crate) fn open_file(&self, name: &str) -> Option<std::fs::File> {
        let flags = NOT_WAITING.union(rustix::fs::OFlags::NOFOLLOW);
        rustix::fs::openat(&self.0, name, flags, rustix::fs::Mode::empty())
            .ok()
            .map(std::fs::File::from)
    }

    /// The size of the file `name` in the folder, as `open_file()` opens it.
    pub(crate) fn size(&self, name: &str) -> Option<u64> {
        let meta = self.open_file(name)?.metadata();
        meta.ok().map(|meta| meta.len())
    }

    /// Deletes the file `name` unless it is a link, which is left as it is.
    pub(crate) fn delete_unless_link(&self, name: &str) {
        use rustix::fs::{AtFlags, FileType, statat};
        let stat = statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW);
        if stat.is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) != FileType::Symlink) {
            self.delete(name);
        }
    }

    /// Deletes the file `name`.
    pub(crate) fn delete(&self, name: &str) {
        let _ = rustix::fs::unlinkat(&self.0, name, rustix::fs::AtFlags::empty());
    }

    /// Deletes the folder `name` if it is empty; a link is never followed.
    fn delete_empty(&self, name: &str) {
        let _ = rustix::fs::unlinkat(&self.0, name, rustix::fs::AtFlags::REMOVEDIR);
    }

    /// The file `name` open to read, never through a link.
    fn open(&self, name: &str) -> std::io::Result<std::fs::File> {
        let flags = NOT_WAITING.union(rustix::fs::OFlags::NOFOLLOW);
        let file = rustix::fs::openat(&self.0, name, flags, rustix::fs::Mode::empty());
        file.map(std::fs::File::from).map_err(std::io::Error::from)
    }

    /// `_wp_handle_upload()`'s mode for `file`: the folder's own without
    /// execute bits, whatever the umask.
    fn give_mode(&self, file: &std::fs::File) -> std::io::Result<()> {
        use rustix::fs::{Mode, fchmod, fstat};
        let mode =
            fstat(&self.0).and_then(|stat| fchmod(file, Mode::from_raw_mode(stat.st_mode & 0o666)));
        mode.map_err(std::io::Error::from)
    }
}

#[cfg(any(test, not(unix)))]
impl ByPath {
    fn names(&self) -> std::io::Result<Vec<String>> {
        std::fs::read_dir(&self.0)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect()
    }

    fn create(&self, name: &str) -> std::io::Result<std::fs::File> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true).open(self.0.join(name))
    }

    fn append(&self, name: &str, restart: bool) -> std::io::Result<std::fs::File> {
        let mut options = std::fs::OpenOptions::new();
        options.create(true).write(true);
        match restart {
            true => options.truncate(true),
            false => options.append(true),
        };
        options.open(self.0.join(name))
    }

    fn put(&self, from: &str, to: &str, replace: bool) -> std::io::Result<()> {
        let (from, to) = (self.0.join(from), self.0.join(to));
        match replace {
            true => std::fs::rename(from, to),
            false => std::fs::hard_link(from, to),
        }
    }

    /// Deletes the file `name`: Windows has no stable way to tell it is
    /// still `file`, and the name's random part keeps it apart.
    fn remove(&self, name: &str, _: &std::fs::File) {
        self.delete(name);
    }

    fn delete(&self, name: &str) {
        let _ = std::fs::remove_file(self.0.join(name));
    }

    fn delete_empty(&self, name: &str) {
        let _ = std::fs::remove_dir(self.0.join(name));
    }

    fn open(&self, name: &str) -> std::io::Result<std::fs::File> {
        std::fs::File::open(self.0.join(name))
    }

    /// Windows keeps the folder's permissions.
    fn give_mode(&self, _: &std::fs::File) -> std::io::Result<()> {
        Ok(())
    }
}

/// `folder/name` with `bytes`, written under a temporary name first: linked
/// to a name not taken, or renamed over one with `replace`.
fn place(folder: &Folder, name: &str, bytes: &[u8], replace: bool) -> std::io::Result<()> {
    if !stays(name) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    placed(folder, name, bytes, replace)
}

/// `folder/name` with `bytes` where no file is there: whether it was
/// written. `name` may be the host's own hidden one, `.htaccess`.
fn place_new(folder: &Folder, name: &str, bytes: &[u8]) -> std::io::Result<bool> {
    match placed(folder, name, bytes, false) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

/// [`place`] of any name.
fn placed(folder: &Folder, name: &str, bytes: &[u8], replace: bool) -> std::io::Result<()> {
    // Random, so no other writer of the folder picks it, not even one with
    // the same process id in another container.
    let made = hyscribe_auth::generate_password(16, false).and_then(|random| {
        let temporary = format!(".hyscribe-upload-{random}");
        folder.create(&temporary).map(|file| (temporary, file))
    });
    let (temporary, mut file) = made?;
    let written = file
        .write_all(bytes)
        .and_then(|()| folder.give_mode(&file))
        .and_then(|()| file.sync_all());
    let placed = written.and_then(|()| folder.put(&temporary, name, replace));
    #[cfg(all(test, unix))]
    tests::after_placing(Path::new(&temporary));
    // Renamed, the temporary name is gone, or another file's by now.
    folder.remove(&temporary, &file);
    placed
}

/// The error of a folder `folder()` refuses or cannot make.
fn not_a_folder() -> std::io::Error {
    std::io::Error::other("the folder is not one in the uploads folder")
}

/// `wp_upload_dir()`'s folder for `subdir`, made if missing and opened for
/// the writes into it. `None`, with nothing made, for a `..`, a root or a
/// name the system cannot keep in `subdir` or in the part of `base` not
/// there yet; `None` too when a folder cannot be made or opened, when a link
/// or a file stands in place of any folder below `base` (on Windows, a link
/// that leads outside it), or when the folder does not resolve inside
/// `base`. Only `base` and the folders above it are followed as links.
pub(crate) fn folder(base: &Path, subdir: &str) -> Option<Folder> {
    let anchor = base.ancestors().find(|path| path.is_dir())?;
    let below = base.strip_prefix(anchor).unwrap_or(base);
    let subdir: Vec<&str> = subdir
        .split(['/', '\\'])
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    let parts: Vec<&OsStr> = below.iter().chain(subdir.iter().map(OsStr::new)).collect();
    let named = |part: &&OsStr| {
        let components = Path::new(part).components().collect::<Vec<_>>();
        matches!(components[..], [Component::Normal(_)])
    };
    if !(parts.iter().all(named) && subdir.iter().all(|part| portable(part))) {
        return None;
    }
    #[cfg(unix)]
    let (made, path) = walk(anchor, &parts).ok()?;
    #[cfg(not(unix))]
    let (made, path) = make_checked(anchor, &parts)
        .and_then(|path| path.canonicalize())
        .map(|path| (ByPath(path.clone()), path))
        .ok()?;
    match (path.canonicalize(), base.canonicalize()) {
        (Ok(path), Ok(base)) if path.starts_with(&base) => Some(made),
        _ => None,
    }
}

/// Up to `limit` bytes of the file at `path` and its metadata, `None` unless
/// it is a regular file: a FIFO or a device is opened without waiting on it.
pub(crate) fn read_plain(path: &Path, limit: u64) -> Option<(Vec<u8>, std::fs::Metadata)> {
    use std::io::Read as _;
    #[cfg(unix)]
    let file = rustix::fs::open(path, NOT_WAITING, rustix::fs::Mode::empty())
        .ok()
        .map(std::fs::File::from)?;
    #[cfg(not(unix))]
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok().filter(std::fs::Metadata::is_file)?;
    let mut bytes = Vec::new();
    let read = file.take(limit).read_to_end(&mut bytes);
    read.ok().map(|_| (bytes, meta))
}

/// Flags that open a file to read without waiting on a FIFO.
#[cfg(unix)]
const NOT_WAITING: rustix::fs::OFlags = rustix::fs::OFlags::RDONLY
    .union(rustix::fs::OFlags::NONBLOCK)
    .union(rustix::fs::OFlags::CLOEXEC);

/// `anchor/parts...` open, and its path, each folder of `parts` made if
/// missing and opened from the one above it without following a link.
#[cfg(unix)]
fn walk(anchor: &Path, parts: &[&OsStr]) -> rustix::io::Result<(Folder, PathBuf)> {
    let start = rustix::fs::open(anchor, FOLDER, rustix::fs::Mode::empty());
    let walk = |start| parts.iter().try_fold((start, anchor.to_path_buf()), step);
    start.and_then(walk).map(|(dir, path)| (Folder(dir), path))
}

/// `anchor/parts...` open, each folder of `parts` opened from the one above
/// it without following a link and never made. The anchor itself is followed,
/// as `walk()` does.
#[cfg(unix)]
pub(crate) fn open_below(anchor: &Path, parts: &[&OsStr]) -> rustix::io::Result<Folder> {
    let start = rustix::fs::open(anchor, FOLDER, rustix::fs::Mode::empty())?;
    let open = |dir: std::os::fd::OwnedFd, part: &&OsStr| open_part(&dir, part);
    parts.iter().try_fold(start, open).map(Folder)
}

/// The folder `part` of the open folder `dir`, only if it is a folder and
/// not a link.
#[cfg(unix)]
fn open_part(dir: &std::os::fd::OwnedFd, part: &OsStr) -> rustix::io::Result<std::os::fd::OwnedFd> {
    rustix::fs::openat(dir, part, NOT_A_LINK, rustix::fs::Mode::empty())
}

/// Flags that open a folder, and nothing else.
#[cfg(unix)]
const FOLDER: rustix::fs::OFlags = rustix::fs::OFlags::RDONLY
    .union(rustix::fs::OFlags::DIRECTORY)
    .union(rustix::fs::OFlags::CLOEXEC);

/// Flags that open a folder that is not a link.
#[cfg(unix)]
const NOT_A_LINK: rustix::fs::OFlags = FOLDER.union(rustix::fs::OFlags::NOFOLLOW);

/// Flags that make a new file to write, never over a file or link there.
#[cfg(unix)]
const NEW_FILE: rustix::fs::OFlags = rustix::fs::OFlags::WRONLY
    .union(rustix::fs::OFlags::CREATE)
    .union(rustix::fs::OFlags::EXCL)
    .union(rustix::fs::OFlags::NOFOLLOW)
    .union(rustix::fs::OFlags::CLOEXEC);

/// The folder `part` of the open folder `dir` at `path`, made if missing,
/// opened only if it is a folder and not a link. As `wp_mkdir_p()` does, a
/// folder made takes the mode of the folder above it, whatever the umask:
/// it is made with that mode, never wider, then set to it.
#[cfg(unix)]
fn step(
    (dir, path): (std::os::fd::OwnedFd, PathBuf),
    part: &&OsStr,
) -> rustix::io::Result<(std::os::fd::OwnedFd, PathBuf)> {
    use rustix::fs::{Mode, fchmod, fstat, mkdirat};
    let path = path.join(part);
    #[cfg(test)]
    tests::before_making(&path);
    let made = fstat(&dir).and_then(|stat| {
        let mode = Mode::from_raw_mode(stat.st_mode);
        mkdirat(&dir, *part, mode).map(|()| mode)
    });
    let next = open_part(&dir, part)?;
    match made {
        Ok(mode) => fchmod(&next, mode).map(|()| (next, path)),
        Err(_) => Ok((next, path)),
    }
}

/// `anchor/parts...`, made if missing once the deepest folder there already
/// is lies inside `anchor`, links followed: Windows's way, where the
/// folders keep the permissions Windows gives them. Unix tests it too.
/// A junction put in place of a folder between the check and the making
/// leads the making outside `anchor`, where it leaves only empty folders:
/// `folder()`'s check then refuses the folder.
#[cfg(any(test, not(unix)))]
fn make_checked(anchor: &Path, parts: &[&OsStr]) -> std::io::Result<PathBuf> {
    let folder = parts
        .iter()
        .fold(anchor.to_path_buf(), |path, part| path.join(part));
    let deepest = folder.ancestors().find(|path| path.is_dir());
    match (deepest.map(Path::canonicalize), anchor.canonicalize()) {
        (Some(Ok(deepest)), Ok(anchor)) if deepest.starts_with(&anchor) => {
            std::fs::create_dir_all(&folder).map(|()| folder)
        }
        _ => Err(std::io::ErrorKind::PermissionDenied.into()),
    }
}

impl Uploads {
    /// `_wp_handle_upload( $file, $overrides, $time )` of `sent` by `who`
    /// for a post dated `time` (`current_time( 'mysql' )` without one):
    /// the file written, once its prefilter, error, size and type pass.
    pub(crate) fn handle(
        &self,
        site: &Site,
        sent: Sent,
        (time, who): (&str, Who),
        sideload: bool,
    ) -> Result<Handled, Refused> {
        self.handle_in(site, sent, (time, who), (sideload, None))
    }

    /// [`Uploads::handle`] that keeps the file in `folder` of the uploads
    /// folder, as the `upload_dir` filter moves it, instead of its year and
    /// month folder: the caller has checked the folder is one it may use.
    pub(crate) fn handle_in(
        &self,
        site: &Site,
        sent: Sent,
        (time, who): (&str, Who),
        (sideload, folder): (bool, Option<&str>),
    ) -> Result<Handled, Refused> {
        let sent = match sideload {
            true => self.hooks.wp_handle_sideload_prefilter(sent),
            false => self.hooks.wp_handle_upload_prefilter(sent),
        };
        if let Some(error) = sent.error {
            return Err(Refused::Message(error));
        }
        if sent.bytes.is_empty() {
            return Err(Refused::Message(EMPTY.into()));
        }
        let name = String::from_utf8_lossy(&sent.name).into_owned();
        let checked = mimes::checked(&sent.bytes, &name, who.unfiltered_html)?;
        let name = checked
            .proper_filename
            .map_or(sent.name, String::into_bytes);
        let (_, mime) = match checked.ext_type {
            Some(found) => found,
            // A type PHP lets through by the browser's word alone.
            None if who.unfiltered_upload => return Err(Refused::Unported),
            None => return Err(Refused::Message(NOT_ALLOWED.into())),
        };
        // Only the default folder and URL are ported.
        // A bucket keeps the files where its prefix says, whatever the options.
        let option = |name: &str| site.raw_option(name).to_vec();
        if self.elsewhere(&option) {
            return Err(Refused::Unported);
        }
        let (file, url) = match self.write_file(&option, (time, folder), &name, &sent.bytes, who) {
            Ok(written) => written,
            Err(Unwritten::Folder(shown)) => {
                return Err(Refused::Message(format!(
                    "Unable to create directory {shown}. Is its parent directory writable by the server?"
                )));
            }
            Err(Unwritten::File(shown)) => {
                return Err(Refused::Message(format!(
                    "The uploaded file could not be moved to {shown}."
                )));
            }
        };
        let handled = Handled {
            url,
            file,
            mime: mime.into(),
            name,
            bytes: sent.bytes,
        };
        let context = if sideload { "sideload" } else { "upload" };
        let basedir = self.store.basedir();
        let answer = self.hooks.wp_handle_upload(&handled, &basedir, context);
        if let Some(error) = answer.error {
            self.store.remove(&handled.file);
            return Err(Refused::Message(error));
        }
        Ok(match answer.name {
            Some(name) => self.renamed(handled, &name, who),
            None => handled,
        })
    }

    /// `handled` under the name a `wp_handle_upload` filter gave it, as it was
    /// where its bytes may not have that name or it cannot be written.
    fn renamed(&self, handled: Handled, name: &str, who: Who) -> Handled {
        let (folder, old) = match handled.file.rsplit_once('/') {
            Some((folder, old)) => (format!("/{folder}"), old),
            None => (String::new(), handled.file.as_str()),
        };
        let Ok(files) = self.store.names(&folder) else {
            return handled;
        };
        let new = wp_unique_filename(name.as_bytes(), &files, who.unfiltered_html);
        let table = mimes::allowed(who.unfiltered_html).unwrap_or_default();
        let checked = wp_check_filetype_and_ext_in(&handled.bytes, &new, &table).ok();
        let checked = checked.filter(|checked| checked.proper_filename.is_none());
        let Some((_, mime)) = checked.and_then(|checked| checked.ext_type) else {
            return handled;
        };
        if self
            .store
            .put(&folder, &new, &handled.bytes, false)
            .is_err()
        {
            return handled;
        }
        self.store.remove(&handled.file);
        let base = handled.url.strip_suffix(old.as_bytes()).unwrap_or_default();
        Handled {
            url: [base, new.as_bytes()].concat(),
            file: format!("{folder}/{new}").trim_start_matches('/').into(),
            mime: mime.into(),
            ..handled
        }
    }

    /// Whether the options `option` reads put the uploads anywhere but the
    /// default folder and URL; a bucket's are where its prefix says.
    fn elsewhere(&self, option: &dyn Fn(&str) -> Vec<u8>) -> bool {
        let path = option("upload_path");
        let path = hyscribe_phpser::php_trim(&path);
        let default = is_empty_string(path) || path == b"wp-content/uploads";
        let folder = matches!(self.place, Place::Folder(_));
        folder && (!default || !is_empty_string(&option("upload_url_path")))
    }

    /// `bytes` written as `name`, numbered past the files of the uploads
    /// folder of the month `time` (`wp_upload_dir( $time )`), made if
    /// missing: the file's path within the uploads folder and its URL.
    fn write_file(
        &self,
        option: &dyn Fn(&str) -> Vec<u8>,
        (time, folder): (&str, Option<&str>),
        name: &[u8],
        bytes: &[u8],
        who: Who,
    ) -> Result<(String, Vec<u8>), Unwritten> {
        let subdir = match (
            folder,
            is_empty_string(&option("uploads_use_yearmonth_folders")),
        ) {
            (Some(""), _) => String::new(),
            (Some(folder), _) => format!("/{folder}"),
            (None, true) => String::new(),
            (None, false) => {
                let part = |range| time.get(range).unwrap_or_default();
                format!("/{}/{}", part(0..4), part(5..7))
            }
        };
        let basedir = self.store.basedir();
        let baseurl = hyscribe_render::attachment::upload_baseurl(option);
        // `wp_upload_dir()`'s `upload_dir` filter, which an extension's
        // folders bound.
        let subdir = relocate::upload_subdir(&basedir, &baseurl, subdir);
        let shown = format!("wp-content/uploads{subdir}");
        let folder = [&basedir[..], subdir.as_bytes()].concat();
        let mut files = self
            .store
            .names(&subdir)
            .map_err(|fault| fault.at(shown.clone()))?;
        // A name another upload took since the listing is numbered past.
        let mut tries = 0;
        let unique = loop {
            let unique = wp_unique_filename(name, &files, who.unfiltered_html);
            let unique = relocate::unique_filename(unique, &folder);
            match self.store.put(&subdir, &unique, bytes, false) {
                Ok(()) => break unique,
                Err(Fault::Taken) if tries < TAKEN_TRIES => {
                    tries += 1;
                    files.push(unique);
                }
                Err(fault) => return Err(fault.at(shown)),
            }
        };
        let file = format!("{}/{unique}", subdir.trim_start_matches('/'));
        let file = file.trim_start_matches('/').to_string();
        Ok((file.clone(), [&baseurl[..], b"/", file.as_bytes()].concat()))
    }

    /// `wp_upload_bits( $name, null, $bits )` of a picture of `mime`, at
    /// `time`: the file written, `None` where PHP gives an error.
    pub(crate) fn upload_bits(
        &self,
        site: &Site,
        (name, mime): (&str, &[u8]),
        bits: &Bytes,
        time: &str,
    ) -> Option<Handled> {
        if self.hooks.wp_upload_bits(name, bits).is_some() {
            return None;
        }
        let nobody = Who {
            unfiltered_html: false,
            unfiltered_upload: false,
        };
        let option = |name: &str| site.raw_option(name).to_vec();
        let (file, url) = self
            .write_file(&option, (time, None), name.as_bytes(), bits, nobody)
            .ok()?;
        Some(Handled {
            file,
            url,
            mime: String::from_utf8_lossy(mime).into_owned(),
            name: name.as_bytes().to_vec(),
            bytes: bits.clone(),
        })
    }

    /// Deletes an upload `handle()` wrote, when what follows stops it.
    pub(crate) fn discard(&self, handled: &Handled) {
        self.store.remove(&handled.file);
    }

    /// `wp_generate_attachment_metadata( $id, $file )` of the attachment
    /// `id`, made on a worker, its files written beside the upload, with the
    /// registered sizes and the uploads URL's host, as [`sized`] reads them.
    pub(crate) fn generate_with(
        &self,
        sizes_of_site: (Vec<SubSize>, SiteText),
        handled: &Handled,
        id: u64,
    ) -> Result<Generated, Refused> {
        let generated = self.generate_kept(sizes_of_site, handled, id);
        generated.map_err(|(refused, _)| refused)
    }

    /// [`Uploads::generate_with`] that gives, where it fails, the metadata
    /// PHP had saved by then.
    pub(crate) fn generate_kept(
        &self,
        (sizes, text): (Vec<SubSize>, SiteText),
        handled: &Handled,
        id: u64,
    ) -> Result<Generated, (Refused, Option<Box<First>>)> {
        let (bytes, file, mime) = (
            handled.bytes.clone(),
            handled.file.clone(),
            handled.mime.clone(),
        );
        let (limits, hooks) = (self.limits, Arc::clone(&self.hooks));
        let first = Arc::new(OnceLock::new());
        let told = Arc::clone(&first);
        let generated = self.pool.run(move || {
            let upload = Upload {
                bytes: &bytes,
                file: &file,
                attachment: id,
            };
            let site: (&dyn Hooks, &SiteText) = (&*hooks, &text);
            let tell = |first| told.set(first).unwrap_or_default();
            wp_generate_attachment_metadata_telling(upload, &mime, sizes, &limits, site, &tell)
        });
        let failed = |why: &str| {
            (
                Refused::Failed(why.into()),
                first.get().cloned().map(Box::new),
            )
        };
        // A job the pool drops, or metadata not ported, which the routes
        // read before the insert, leaves the attachment without metadata.
        let Some(Ok(mut generated)) = generated else {
            return Err(failed("no metadata was made"));
        };
        // The upload is kept, so only the log tells why it has no sizes.
        if let Some(Error::TooLarge(refusal)) = generated.unedited {
            eprintln!("uploads: {refusal}");
        }
        let subdir = handled
            .file
            .rsplit_once('/')
            .map_or("", |(subdir, _)| subdir);
        let attached = generated.attached_file.as_deref().unwrap_or(&handled.file);
        let attached = attached.rsplit('/').next().unwrap_or_default().to_string();
        // A file that cannot be written is left out, as PHP goes on where the
        // editor's save() fails.
        let meta = &mut generated.meta;
        generated.files.retain(|saved| {
            let name = saved.path.rsplit('/').next().unwrap_or_default();
            if self.store.put(subdir, name, &saved.bytes, true).is_ok() {
                return true;
            }
            eprintln!("uploads: {name} was not written and is left out");
            match first.get() {
                Some(first) if name == attached => {
                    generated.attached_file = None;
                    without_copy(meta, &first.original);
                }
                _ => leave_out(meta, name),
            }
            false
        });
        Ok(generated)
    }

    /// What `first` leaves of `handled`: the copy put beside it and its
    /// metadata, or the original's where there is none or it cannot be put.
    pub(crate) fn first_kept(&self, handled: &Handled, first: First) -> Generated {
        let mut kept = Generated {
            meta: first.original,
            files: Vec::new(),
            attached_file: None,
            unedited: None,
            cover: None,
        };
        let subdir = handled.file.rsplit_once('/').map_or("", |(dir, _)| dir);
        if let Some((meta, copy)) = first.copy
            && let name = copy.path.rsplit('/').next().unwrap_or_default()
            && self.store.put(subdir, name, &copy.bytes, true).is_ok()
        {
            kept.meta = meta;
            kept.attached_file = Some(copy.path.clone());
            kept.files.push(copy);
        }
        kept
    }

    /// `wp_getimagesize()` of the file `file` within the uploads folder,
    /// read up to the image byte limit: `None` for a file that is missing,
    /// unreadable or not an image.
    pub(crate) fn image_size(&self, file: &str) -> Option<(u32, u32)> {
        // A header is in the first bytes: a bucket is asked for a small
        // prefix, and for more only while the header needs it.
        let mut asked = HEADER_BYTES;
        loop {
            let take = asked.min(self.limits.bytes);
            let bytes = self.store.read(file, take)?;
            if let Some(size) = hyscribe_image::header::getimagesize(&bytes) {
                return Some((size.width, size.height));
            }
            if (bytes.len() as u64) < take || take >= self.limits.bytes {
                return None;
            }
            asked = asked.saturating_mul(16);
        }
    }

    /// The folder of `file`, a path within the uploads folder of the
    /// installation, walked and checked as when the file was written, and
    /// the file's name. Uploads kept in a bucket have no such folder.
    fn upload_folder<'a>(&self, file: &'a str) -> Option<(Folder, &'a str)> {
        let Place::Folder(local) = &self.place else {
            return None;
        };
        let (subdir, name) = file.rsplit_once('/').unwrap_or(("", file));
        folder(local.dir(), subdir).map(|folder| (folder, name))
    }

    /// `copy()` of `bytes` to `file`, a path within the uploads folder,
    /// where no file is there yet: whether it was written. Its folder is
    /// made as `wp_mkdir_p()` makes it, never through a link.
    pub(crate) fn copy_new(&self, file: &str, bytes: &[u8]) -> std::io::Result<bool> {
        let (folder, name) = self.upload_folder(file).ok_or_else(not_a_folder)?;
        if !stays(name) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        place_new(&folder, name, bytes)
    }

    /// The upload `file` as `wp_generate_attachment_metadata()` reads it:
    /// all its bytes and its type by its name. A file over the size an
    /// upload may have is refused, as an upload of it is, never read cut.
    pub(crate) fn read_upload(&self, file: &str) -> std::io::Result<Handled> {
        use std::io::Read as _;
        let (folder, name) = self.upload_folder(file).ok_or_else(not_a_folder)?;
        let opened = folder.open(name)?;
        // A folder, or what cannot be told one, is not read.
        let meta = opened.metadata().ok().filter(std::fs::Metadata::is_file);
        let Some(meta) = meta else {
            return Err(std::io::Error::other(format!("{file} is not a file")));
        };
        if meta.len() > self.max_size {
            return Err(std::io::Error::other(format!(
                "{file} is larger than an upload may be"
            )));
        }
        let mut bytes = Vec::new();
        let read = opened.take(self.max_size).read_to_end(&mut bytes);
        let mime = hyscribe_image::upload::wp_check_filetype(name, false);
        read.map(|_| Handled {
            file: file.to_string(),
            url: Vec::new(),
            mime: mime.map(|(_, kind)| kind.to_string()).unwrap_or_default(),
            name: name.as_bytes().to_vec(),
            bytes: bytes.into(),
        })
    }

    /// `wp_mkdir_p()` of `folder` within the uploads folder, then its
    /// `index.html`, empty, and `.htaccess` of `htaccess`, each where
    /// missing, as WooCommerce keeps its uploads and logs from the web.
    pub(crate) fn protect(&self, folder: &str, htaccess: &[u8]) -> std::io::Result<()> {
        let Place::Folder(local) = &self.place else {
            return Err(not_a_folder());
        };
        let made = self::folder(local.dir(), folder).ok_or_else(not_a_folder)?;
        place_new(&made, "index.html", b"")?;
        place_new(&made, ".htaccess", htaccess).map(drop)
    }

    /// `add_attachment`, once the attachment's action is committed.
    pub(crate) fn added(&self, id: u64) {
        self.hooks.add_attachment(id);
    }
}

/// The registered image sizes, with the `added` ones, and the uploads URL's
/// host and the locale, from the options `option` reads.
pub(crate) fn sized(
    option: &dyn Fn(&str) -> Vec<u8>,
    added: &[hyscribe_model::image_sizes::AddedSize],
) -> (Vec<SubSize>, SiteText) {
    let sizes = hyscribe_image::subsizes::registered_image_subsizes(option, added);
    (sizes, site_text(option))
}

/// What the metadata reader takes of the site, from the options `option`
/// reads: `get_locale()` is `WPLANG`, else `en_US`.
pub(crate) fn site_text(option: &dyn Fn(&str) -> Vec<u8>) -> SiteText {
    let locale = Some(option("WPLANG")).filter(|locale| !locale.is_empty());
    SiteText {
        upload_host: hyscribe_render::link::host(&option("siteurl")),
        locale: locale.unwrap_or_else(|| b"en_US".to_vec()),
    }
}

/// `meta` of a copy that was not written as that of the original it was made
/// of, `original`, with the sizes kept.
fn without_copy(meta: &mut Value, original: &Value) {
    let named = |name: &str| Key::String(name.into());
    if let (Value::Array(entries), Value::Array(original)) = (meta, original) {
        entries.retain(|(key, _)| *key != named("original_image"));
        for (key, value) in entries {
            let before = original.iter().find(|(name, _)| name == key);
            if let Some((_, before)) = before.filter(|(name, _)| *name != named("sizes")) {
                *value = before.clone();
            }
        }
    }
}

/// `meta` without the size whose file is `name`.
fn leave_out(meta: &mut Value, name: &str) {
    let Value::Array(entries) = meta else {
        return;
    };
    for (key, sizes) in entries.iter_mut() {
        let (Key::String(key), Value::Array(sizes)) = (&*key, sizes) else {
            continue;
        };
        if key != b"sizes" {
            continue;
        }
        sizes.retain(|(_, size)| {
            let Value::Array(fields) = size else {
                return true;
            };
            !fields.iter().any(|(field, value)| {
                matches!((field, value), (Key::String(f), Value::String(v)) if f == b"file" && v == name.as_bytes())
            })
        });
    }
}

#[cfg(test)]
pub(crate) mod tests;
