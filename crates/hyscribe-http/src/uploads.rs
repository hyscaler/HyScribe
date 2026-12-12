// SPDX-License-Identifier: AGPL-3.0-or-later

//! Uploads (MVP 6.2): `_wp_handle_upload()`, the attachment
//! `media_handle_upload()` and the REST API insert, and the sizes and
//! metadata of `wp_generate_attachment_metadata()`, made on the image
//! worker pool (ADR 0015). A file is written under a temporary name and
//! then linked to its own, so a crash leaves no half file, and never
//! outside the uploads folder. What is not ported (ADR 0020: audio and
//! video getID3 reads in depth, a type libmagic gives two ways) is answered
//! 501, and the file it wrote is deleted.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::Bytes;
use hyscribe_image::codec::Limits;
use hyscribe_image::hooks::Hooks;
use hyscribe_image::pool::Pool;
use hyscribe_image::subsizes::{Generated, Upload, wp_generate_attachment_metadata};
use hyscribe_image::upload::{wp_check_filetype_and_ext, wp_unique_filename};
use hyscribe_phpser::{Value, is_empty_string};

use crate::Site;

pub(crate) mod attach;
pub(crate) mod serve;

/// `UPLOAD_ERR_INI_SIZE`'s message: the file is over `UPLOAD_MAX_SIZE`.
const TOO_LARGE: &str = "The uploaded file exceeds the upload_max_filesize directive in php.ini.";

/// The header that names a new attachment, so a client can resume its sizes.
pub(crate) const ATTACHMENT_ID: &str = "x-wp-upload-attachment-id";

/// `UPLOAD_ERR_NO_FILE`'s message: a file field sent without a file.
const NO_FILE: &str = "No file was uploaded.";

/// `_wp_handle_upload()`'s refusal of an empty file.
const EMPTY: &str = "File is empty. Please upload something more substantial. This error could also be caused by uploads being disabled in your php.ini file or by post_max_size being defined as smaller than upload_max_filesize in php.ini.";

/// `_wp_handle_upload()`'s refusal of a type not allowed.
const NOT_ALLOWED: &str = "Sorry, you are not allowed to upload this file type.";

/// WordPress's upload hook points under their names (docs/EXTENSIONS.md);
/// each default changes nothing, and `add_attachment` reaches the
/// extensions (`hyscribe_model::hooks`).
/// The image hooks are `hyscribe-image`'s.
pub trait UploadHooks: Hooks + Send + Sync {
    /// `wp_handle_upload_prefilter`: the file as `$_FILES` gives it; an
    /// `error` refuses it.
    fn wp_handle_upload_prefilter(&self, file: Sent) -> Sent {
        file
    }

    /// `wp_handle_sideload_prefilter`, for a file sent as the body.
    fn wp_handle_sideload_prefilter(&self, file: Sent) -> Sent {
        file
    }

    /// `wp_handle_upload`: the file written, its URL and type, and the
    /// context, `upload` or `sideload`. The file stays where it was written.
    fn wp_handle_upload(&self, upload: Handled, _context: &str) -> Handled {
        upload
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
    dir: PathBuf,
    max_size: u64,
    limits: Limits,
    pool: Pool,
    hooks: Arc<dyn UploadHooks>,
}

impl std::fmt::Debug for Uploads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Uploads").field("dir", &self.dir).finish()
    }
}

impl Uploads {
    /// Uploads into `dir`, of at most `max_size` bytes, their images
    /// decoded within `limits` by a worker for each CPU.
    pub fn new(dir: PathBuf, max_size: u64, limits: hyscribe_config::ImageLimits) -> Uploads {
        let workers = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Uploads {
            dir,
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
        }
    }

    /// The uploads folder.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// `UPLOAD_MAX_SIZE`.
    pub(crate) fn max_size(&self) -> u64 {
        self.max_size
    }

    /// The uploads folder's path of `file`, an attachment's
    /// `_wp_attached_file`: `None` for one that leaves the folder, as an
    /// absolute path or `..` would.
    pub(crate) fn path(&self, file: &[u8]) -> Option<PathBuf> {
        let inside = |relative: &&Path| {
            let mut parts = relative.components();
            parts.all(|part| matches!(part, std::path::Component::Normal(_)))
        };
        relative(file)
            .filter(inside)
            .map(|relative| self.dir.join(relative))
    }

    /// `wp_filesize()` of `file` when `is_readable()`, else none; `None`
    /// for a file outside the folder.
    pub(crate) fn file_size(&self, file: &[u8]) -> Option<Option<u64>> {
        let path = self.path(file)?;
        Some(std::fs::metadata(path).ok().map(|meta| meta.len()))
    }

    /// `wp_delete_file_from_directory()` of each file within its folder:
    /// deleted when both resolve inside the uploads folder, the file
    /// below the folder.
    pub(crate) fn delete(&self, files: &[(Vec<u8>, Vec<u8>)]) {
        for (file, folder) in files {
            let (Some(path), Some(folder)) = (self.path(file), self.path(folder)) else {
                continue;
            };
            let real = |path: &Path| std::fs::canonicalize(path).ok();
            let (Some(real_file), Some(real_folder)) = (real(&path), real(&folder)) else {
                continue;
            };
            if real_file != real_folder && real_file.starts_with(&real_folder) {
                let _ = std::fs::remove_file(path);
            }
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

/// `$_POST` and `$_FILES` of a `multipart/form-data` body, by field, a
/// file over `max` bytes refused as PHP refuses one over
/// `upload_max_filesize`; `None` for another body, or one it cannot read.
pub(crate) fn form(
    headers: &axum::http::HeaderMap,
    body: &Bytes,
    max: u64,
) -> Option<(Value, Files)> {
    let kind = headers.get(axum::http::header::CONTENT_TYPE)?.as_bytes();
    let form = crate::multipart::read(body, crate::multipart::boundary(kind)?)?;
    let files = form.files.iter().map(|file| {
        let (name, kind) = (file.name.clone(), file.kind.clone());
        let sent = Sent::new(name, kind, body.slice_ref(file.bytes), max);
        (file.field.clone(), sent)
    });
    Some((form.post(), files.collect()))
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

/// A file name Windows keeps as one: no drive or stream colon, no trailing
/// dot or space (which Windows drops), and no device name (`CON`, `NUL`,
/// `COM1`, `LPT1` and so on, with an extension too).
#[cfg(windows)]
fn portable(name: &str) -> bool {
    const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = ["COM", "LPT"].iter().any(|device| {
        stem.strip_prefix(device)
            .is_some_and(|n| n.len() == 1 && n.bytes().all(|b| b.is_ascii_digit()))
    });
    !name.contains(':')
        && !name.ends_with(['.', ' '])
        && !DEVICES.contains(&stem.as_str())
        && !numbered
}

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

/// File names (not paths) directly in `folder`, lossy UTF-8; one unreadable entry fails the listing.
fn names(folder: &Path) -> std::io::Result<Vec<String>> {
    std::fs::read_dir(folder)?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect()
}

/// `folder/name` with `bytes`, written under a temporary name first: linked
/// to a name not taken, or renamed over one with `replace`.
fn place(folder: &Path, name: &str, bytes: &[u8], replace: bool) -> std::io::Result<()> {
    static TEMPORARY: AtomicU64 = AtomicU64::new(0);
    if !stays(name) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let n = TEMPORARY.fetch_add(1, Ordering::Relaxed);
    let temporary = folder.join(format!(".hyscribe-upload-{}-{n}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.write(true).create_new(true).open(&temporary)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| folder_mode(folder, &file))
        .and_then(|()| file.sync_all());
    let placed = written.and_then(|()| match replace {
        true => std::fs::rename(&temporary, folder.join(name)),
        false => std::fs::hard_link(&temporary, folder.join(name)),
    });
    // Renamed, the temporary name is gone already.
    let _ = std::fs::remove_file(&temporary);
    placed
}

/// `_wp_handle_upload()`'s mode for a file of `folder`: the folder's own
/// without execute bits, whatever the umask.
#[cfg(unix)]
fn folder_mode(folder: &Path, file: &std::fs::File) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(folder).map(|meta| meta.permissions().mode() & 0o666);
    mode.and_then(|mode| file.set_permissions(std::fs::Permissions::from_mode(mode)))
}

/// Windows keeps the folder's permissions.
#[cfg(not(unix))]
fn folder_mode(_: &Path, _: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}

/// `wp_upload_dir()`'s folder for `subdir`, made if missing: `None` when
/// it cannot be made or leads outside `base`. As `wp_mkdir_p()` does, the
/// folders it makes take the mode of the folder above them, whatever the
/// umask: they are made with that mode, never wider, then set to it.
fn folder(base: &Path, subdir: &str) -> Option<PathBuf> {
    let folder = base.join(subdir.trim_start_matches('/'));
    let made: Vec<&Path> = folder
        .ancestors()
        .take_while(|path| !path.is_dir())
        .collect();
    let mode = make(&folder, &made).ok()?;
    match (base.canonicalize(), folder.canonicalize()) {
        (Ok(base), Ok(folder)) if folder.starts_with(&base) => {
            set_modes(&made, mode).ok().map(|()| folder)
        }
        _ => None,
    }
}

/// The mode of the folder at `path` (`0` on Windows, which has none), none
/// if it cannot be read.
fn mode_of(path: &Path) -> Option<u32> {
    #[cfg(unix)]
    let mode = |metadata: std::fs::Metadata| {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o7777
    };
    #[cfg(not(unix))]
    let mode = |_: std::fs::Metadata| 0;
    std::fs::metadata(path).ok().map(mode)
}

/// Makes `folder` and its missing parents `made`, nearest first, with the
/// mode of the folder above them less the umask: that mode, which they are
/// then set to, or none when nothing was missing. An error, and nothing
/// made, when that mode cannot be read. On Windows the folders take their
/// parent's permissions.
fn make(folder: &Path, made: &[&Path]) -> std::io::Result<Option<u32>> {
    let Some(top) = made.last() else {
        return Ok(None);
    };
    let Some(mode) = top.parent().and_then(mode_of) else {
        return Err(std::io::ErrorKind::NotFound.into());
    };
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, mode);
    builder.create(folder).map(|()| Some(mode))
}

/// Sets the folders `made` to `mode` exactly, as `wp_mkdir_p()` chmods them.
fn set_modes(made: &[&Path], mode: Option<u32>) -> std::io::Result<()> {
    #[cfg(unix)]
    let set = |mode| {
        use std::os::unix::fs::PermissionsExt;
        let to =
            |path: &&Path| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
        made.iter().try_for_each(to)
    };
    #[cfg(not(unix))]
    let set = |_: u32| {
        let _ = made;
        Ok(())
    };
    mode.map_or(Ok(()), set)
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
        let checked = wp_check_filetype_and_ext(&sent.bytes, &name, who.unfiltered_html)
            .map_err(|_| Refused::Unported)?;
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
        let option = |name: &str| site.raw_option(name);
        let path = hyscribe_phpser::php_trim(option("upload_path"));
        let default = is_empty_string(path) || path == b"wp-content/uploads";
        if !default || !is_empty_string(option("upload_url_path")) {
            return Err(Refused::Unported);
        }
        let (file, url) = match self.write_file(site, time, &name, &sent.bytes, who) {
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
            file: file.clone(),
            mime: mime.into(),
            name,
            bytes: sent.bytes,
        };
        let context = if sideload { "sideload" } else { "upload" };
        let filtered = self.hooks.wp_handle_upload(handled, context);
        Ok(Handled { file, ..filtered })
    }

    /// `bytes` written as `name`, numbered past the files of the uploads
    /// folder of the month `time` (`wp_upload_dir( $time )`), made if
    /// missing: the file's path within the uploads folder and its URL.
    fn write_file(
        &self,
        site: &Site,
        time: &str,
        name: &[u8],
        bytes: &[u8],
        who: Who,
    ) -> Result<(String, Vec<u8>), Unwritten> {
        let subdir = match is_empty_string(site.raw_option("uploads_use_yearmonth_folders")) {
            true => String::new(),
            false => {
                let part = |range| time.get(range).unwrap_or_default();
                format!("/{}/{}", part(0..4), part(5..7))
            }
        };
        let shown = format!("wp-content/uploads{subdir}");
        let folder = folder(&self.dir, &subdir).ok_or_else(|| Unwritten::Folder(shown.clone()))?;
        let unique = names(&folder)
            .and_then(|files| {
                let unique = wp_unique_filename(name, &files, who.unfiltered_html);
                place(&folder, &unique, bytes, false).map(|()| unique)
            })
            .map_err(|_| Unwritten::File(shown))?;
        let base =
            hyscribe_render::attachment::upload_baseurl(&|name| site.raw_option(name).to_vec());
        let file = format!("{}/{unique}", subdir.trim_start_matches('/'));
        let file = file.trim_start_matches('/').to_string();
        Ok((file.clone(), [&base[..], b"/", file.as_bytes()].concat()))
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
        let (file, url) = self
            .write_file(site, time, name.as_bytes(), bits, nobody)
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
        let _ = std::fs::remove_file(self.dir.join(&handled.file));
    }

    /// `wp_generate_attachment_metadata( $id, $file )` of the attachment
    /// `id`, made on a worker, its files written beside the upload.
    pub(crate) fn generate(
        &self,
        site: &Site,
        handled: &Handled,
        id: u64,
    ) -> std::io::Result<Generated> {
        let sizes = hyscribe_image::subsizes::wp_get_registered_image_subsizes(&|name| {
            site.raw_option(name).to_vec()
        });
        let host = hyscribe_render::link::host(site.raw_option("siteurl"));
        let (bytes, file, mime) = (
            handled.bytes.clone(),
            handled.file.clone(),
            handled.mime.clone(),
        );
        let (limits, hooks) = (self.limits, Arc::clone(&self.hooks));
        let generated = self.pool.run(move || {
            let upload = Upload {
                bytes: &bytes,
                file: &file,
                attachment: id,
            };
            let hooks: &dyn Hooks = &*hooks;
            wp_generate_attachment_metadata(upload, &mime, sizes, &limits, hooks, &host)
        });
        // A job the pool drops, or metadata not ported, which the routes
        // read before the insert, leaves the attachment without metadata.
        let Some(Ok(generated)) = generated else {
            return Err(std::io::Error::other("no metadata was made"));
        };
        let folder = self.dir.join(&handled.file);
        let folder = folder.parent().unwrap_or(&self.dir);
        for saved in &generated.files {
            let name = saved.path.rsplit('/').next().unwrap_or_default();
            place(folder, name, &saved.bytes, true)?;
        }
        Ok(generated)
    }

    /// `wp_getimagesize()` of the file `file` within the uploads folder,
    /// read up to the image byte limit: `None` for a file that is missing,
    /// unreadable or not an image.
    pub(crate) fn image_size(&self, file: &str) -> Option<(u32, u32)> {
        use std::io::Read as _;
        let mut bytes = Vec::new();
        let opened = std::fs::File::open(self.dir.join(file)).ok()?;
        opened
            .take(self.limits.bytes)
            .read_to_end(&mut bytes)
            .ok()?;
        let size = hyscribe_image::header::getimagesize(&bytes)?;
        Some((size.width, size.height))
    }

    /// `add_attachment`, once the attachment's action is committed.
    pub(crate) fn added(&self, id: u64) {
        self.hooks.add_attachment(id);
    }
}

#[cfg(test)]
mod tests;
