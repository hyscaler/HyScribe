// SPDX-License-Identifier: AGPL-3.0-or-later

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use axum::http::{HeaderMap, HeaderValue, Method, Uri, header};
use hyscribe_config::ImageLimits;

use super::*;

/// The uploads of a test into `dir`.
fn uploads(dir: &Path) -> Uploads {
    Uploads::new(dir.into(), 1 << 20, ImageLimits::default())
}

pub(super) fn corpus(name: &str) -> Bytes {
    let path = format!(
        "{}/../hyscribe-image/tests/corpus/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap().into()
}

#[test]
fn only_the_upload_routes_take_uploads() {
    for (uri, takes) in [
        ("/hs-admin/async-upload", true),
        ("/hs-admin/media-new?post_id=1", true),
        ("/?rest_route=/wp/v2/media", true),
        ("/index.php?rest_route=%2Fwp%2Fv2%2Fmedia&x=1", true),
        ("/wp-json/wp/v2/media", true),
        ("/index.php/wp-json/wp/v2/media", true),
        ("/hs-admin/upload", false),
        ("/?rest_route=/wp/v2/media/5", false),
        ("/?rest_route[]=/wp/v2/media", false),
        ("/wp-json/wp/v2/media/5", false),
        ("/wp-comments-post.php", false),
    ] {
        assert_eq!(takes_upload(&uri.parse::<Uri>().unwrap()), takes, "{uri}");
    }
}

#[test]
fn forms_give_post_and_files() {
    let body = Bytes::from_static(
        b"--B\r\nContent-Disposition: form-data; name=\"async-upload\"; filename=\"a.jpg\"\r\nContent-Type: image/jpeg\r\n\r\nJPEG\r\n\
          --B\r\nContent-Disposition: form-data; name=\"big\"; filename=\"b.jpg\"\r\n\r\n0123456789\r\n\
          --B\r\nContent-Disposition: form-data; name=\"none\"; filename=\"\"\r\n\r\n\r\n\
          --B\r\nContent-Disposition: form-data; name=\"post_id\"\r\n\r\n1\r\n--B--",
    );
    let mut headers = HeaderMap::new();
    assert!(form(&headers, &body, 8).is_none());
    let kind = HeaderValue::from_static("multipart/form-data; boundary=B");
    headers.insert(header::CONTENT_TYPE, kind);
    let (post, files) = form(&headers, &body, 8).unwrap();
    assert_eq!(post.get_str("post_id"), Some(&Value::String(b"1".to_vec())));
    let [(field, sent), (_, big), (_, none)] = &files[..] else {
        panic!("{files:?}");
    };
    assert_eq!(
        (&field[..], &sent.name[..]),
        (&b"async-upload"[..], &b"a.jpg"[..])
    );
    assert_eq!(
        (&sent.kind[..], &sent.bytes[..]),
        (&b"image/jpeg"[..], &b"JPEG"[..])
    );
    assert_eq!(sent.error, None);
    assert_eq!(big.error.as_deref(), Some(TOO_LARGE));
    assert!(big.bytes.is_empty());
    assert_eq!(none.error.as_deref(), Some(NO_FILE));
    let broken = HeaderValue::from_static("multipart/form-data; boundary=C");
    headers.insert(header::CONTENT_TYPE, broken);
    assert!(form(&headers, &body, 8).is_none());
}

#[test]
fn files_are_placed_whole_and_only_in_their_folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder(dir.path(), "").unwrap();
    for bad in ["", ".hidden", "..", "a/b", "a\\b", "a\0b"] {
        assert!(!stays(bad), "{bad:?}");
        let refused = place(&folder, bad, b"x", false).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
    }
    place(&folder, "a.jpg", b"one", false).unwrap();
    let taken = place(&folder, "a.jpg", b"two", false).unwrap_err();
    assert_eq!(taken.kind(), std::io::ErrorKind::AlreadyExists);
    place(&folder, "a.jpg", b"three", true).unwrap();
    assert_eq!(std::fs::read(dir.path().join("a.jpg")).unwrap(), b"three");
    // No temporary file is left behind.
    assert_eq!(folder.names().unwrap(), ["a.jpg"]);
}

/// Placed by path, as on Windows, a file is made only under a name not
/// taken, then linked to a name not taken or renamed over one, and its
/// temporary name removed.
#[test]
fn files_placed_by_path_are_placed_whole() {
    use std::io::Write as _;
    let dir = tempfile::tempdir().unwrap();
    let folder = ByPath(dir.path().to_path_buf());
    let mut file = folder.create("one").unwrap();
    file.write_all(b"one").unwrap();
    folder.give_mode(&file).unwrap();
    let taken = folder.create("one").unwrap_err();
    assert_eq!(taken.kind(), std::io::ErrorKind::AlreadyExists);
    folder.put("one", "a.jpg", false).unwrap();
    let taken = folder.put("one", "a.jpg", false).unwrap_err();
    assert_eq!(taken.kind(), std::io::ErrorKind::AlreadyExists);
    std::fs::write(dir.path().join("two"), b"two").unwrap();
    folder.put("two", "a.jpg", true).unwrap();
    assert_eq!(std::fs::read(dir.path().join("a.jpg")).unwrap(), b"two");
    let read = std::io::read_to_string(folder.open("a.jpg").unwrap()).unwrap();
    assert_eq!(read, "two");
    folder.remove("one", &file);
    assert_eq!(folder.names().unwrap(), ["a.jpg"]);
    assert!(ByPath(dir.path().join("missing")).names().is_err());
}

/// A temporary file is made only under a name nothing has: never over a
/// file there, nor through a link to one elsewhere.
#[cfg(unix)]
#[test]
fn a_temporary_file_is_never_made_over_another() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let folder = folder(dir.path(), "").unwrap();
    std::fs::write(dir.path().join("there"), b"kept").unwrap();
    std::fs::write(outside.path().join("target"), b"kept").unwrap();
    std::os::unix::fs::symlink(outside.path().join("target"), dir.path().join("link")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("new"), dir.path().join("dangling")).unwrap();
    for name in ["there", "link", "dangling"] {
        let refused = folder.create(name).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::AlreadyExists, "{name}");
    }
    assert_eq!(std::fs::read(dir.path().join("there")).unwrap(), b"kept");
    assert_eq!(
        std::fs::read(outside.path().join("target")).unwrap(),
        b"kept"
    );
    assert!(!outside.path().join("new").exists());
}

/// A folder that cannot be read cannot be listed.
#[cfg(unix)]
#[test]
fn an_unreadable_folder_is_not_listed() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder(dir.path(), "").unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o300)).unwrap();
    let listed = folder.names();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(listed.is_err());
}

/// Whether `folder` is the folder at `path`.
#[cfg(unix)]
fn is(folder: &Folder, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let open = std::fs::File::from(folder.0.try_clone().unwrap());
    let (open, there) = (open.metadata().unwrap(), std::fs::metadata(path).unwrap());
    (open.dev(), open.ino()) == (there.dev(), there.ino())
}

#[test]
fn image_sizes_come_from_the_files_in_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    std::fs::write(dir.path().join("big.jpg"), corpus("big.jpg")).unwrap();
    std::fs::write(dir.path().join("notes.txt"), b"Plain notes.").unwrap();
    std::fs::create_dir(dir.path().join("folder.jpg")).unwrap();
    assert_eq!(uploads.image_size("big.jpg"), Some((2600, 260)));
    // Missing, not an image, and unreadable files give no size.
    for file in ["missing.jpg", "notes.txt", "folder.jpg"] {
        assert_eq!(uploads.image_size(file), None, "{file}");
    }
}

#[cfg(unix)]
#[test]
fn folders_stay_inside_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("uploads");
    assert!(folder(&base, "/2026/11").is_some_and(|f| is(&f, &base.join("2026/11"))));
    assert!(folder(&base, "").is_some_and(|f| is(&f, &base)));
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, base.join("2025")).unwrap();
    assert!(folder(&base, "/2025/01").is_none());
    std::fs::write(base.join("file"), b"").unwrap();
    assert!(folder(&base, "/file/01").is_none());
    assert!(folder(&dir.path().join("missing\0"), "").is_none());
}

/// Nothing is made outside the uploads folder, whether the way out is a
/// `..` or a link, and whatever the order of its parts.
#[cfg(unix)]
#[test]
fn no_folder_is_made_outside_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("uploads");
    std::fs::create_dir(&base).unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    for subdir in [
        "/../made",
        "/2026/../../made",
        "\\..\\made",
        "/..",
        "../outside/made",
    ] {
        assert!(folder(&base, subdir).is_none(), "{subdir}");
    }
    std::os::unix::fs::symlink(&outside, base.join("2025")).unwrap();
    assert!(folder(&base, "/2025/01/02").is_none());
    std::os::unix::fs::symlink(dir.path().join("gone"), base.join("2024")).unwrap();
    assert!(folder(&base, "/2024/01").is_none());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert!(!dir.path().join("made").exists() && !dir.path().join("gone").exists());
    // What PHP accepts stays: repeated slashes and dots.
    assert!(folder(&base, "//2026/./11/").is_some_and(|f| is(&f, &base.join("2026/11"))));
}

/// What a test does to the uploads at a point of `folder()` or of a write.
#[cfg(unix)]
pub(crate) type Hook = Box<dyn Fn(&Path)>;

#[cfg(unix)]
type Slot = std::thread::LocalKey<std::cell::RefCell<Option<Hook>>>;

#[cfg(unix)]
thread_local! {
    static BEFORE_MAKING: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
    static BEFORE_WRITING: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
    static BEFORE_UNLINKING: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
    static BEFORE_OPENING: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
    static AFTER_PLACING: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
}

/// Runs the hook a test set in `slot`, if any, with `path`.
#[cfg(unix)]
fn run(slot: &'static Slot, path: &Path) {
    slot.with_borrow(|hook| {
        if let Some(hook) = hook {
            hook(path);
        }
    });
}

/// Runs the hook a test set, if any, before `folder()` makes the folder at `path`.
#[cfg(unix)]
pub(super) fn before_making(path: &Path) {
    run(&BEFORE_MAKING, path);
}

/// Sets the hook of [`before_making`], or takes it off.
#[cfg(unix)]
pub(crate) fn on_making(hook: Option<Hook>) {
    BEFORE_MAKING.set(hook);
}

/// Sets the hook of [`before_writing`], or takes it off.
#[cfg(unix)]
pub(crate) fn on_writing(hook: Option<Hook>) {
    BEFORE_WRITING.set(hook);
}

/// Runs the hook a test set, if any, once `folder()` gave the folder at
/// `path` and before an upload is written into it.
#[cfg(unix)]
pub(super) fn before_writing(path: &Path) {
    run(&BEFORE_WRITING, path);
}

/// Runs the hook a test set, if any, once a delete checked the names of a
/// file in the folder `path` and before it opens that folder.
#[cfg(unix)]
pub(super) fn before_unlinking(path: &Path) {
    run(&BEFORE_UNLINKING, path);
}

/// Runs the hook a test set, if any, once a request's file `path` was
/// checked and before it is opened.
#[cfg(unix)]
pub(super) fn before_opening(path: &Path) {
    run(&BEFORE_OPENING, path);
}

/// Sets the hook of [`before_opening`], or takes it off.
#[cfg(unix)]
pub(crate) fn on_opening(hook: Option<Hook>) {
    BEFORE_OPENING.set(hook);
}

/// Runs the hook a test set, if any, once `place()` put its file in place,
/// with the temporary name it wrote under.
#[cfg(unix)]
pub(super) fn after_placing(temporary: &Path) {
    run(&AFTER_PLACING, temporary);
}

/// `read` on a thread of its own, `None` when it takes over five seconds.
#[cfg(unix)]
pub(super) fn within_seconds<T: Send + 'static>(
    read: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sent, got) = std::sync::mpsc::channel();
    std::thread::spawn(move || sent.send(read()));
    got.recv_timeout(std::time::Duration::from_secs(5)).ok()
}

/// Moves the folder `path` to `moved` and puts a link to `outside` in its place.
#[cfg(unix)]
fn swap(path: &Path, moved: &Path, outside: &Path) {
    std::fs::rename(path, moved).unwrap();
    std::os::unix::fs::symlink(outside, path).unwrap();
}

/// `folder(base, "/2026/11")` with `base/2026` there, after `base/2026` is
/// moved to `base/moved` and a link to `outside` put in its place just
/// before `base/2026/11` is made.
#[cfg(unix)]
fn swapped_to(base: &Path, outside: &Path) -> Option<Folder> {
    std::fs::create_dir_all(base.join("2026")).unwrap();
    let (base_, outside_) = (base.to_path_buf(), outside.to_path_buf());
    let swap = move |path: &Path| {
        if path == base_.join("2026/11") {
            std::fs::rename(base_.join("2026"), base_.join("moved")).unwrap();
            std::os::unix::fs::symlink(&outside_, base_.join("2026")).unwrap();
        }
    };
    BEFORE_MAKING.set(Some(Box::new(swap)));
    let made = folder(base, "/2026/11");
    BEFORE_MAKING.set(None);
    made
}

/// A link put in place of a folder after the checks is not followed: no
/// folder is made through it.
#[cfg(unix)]
#[test]
fn no_folder_is_made_through_a_link_put_in_later() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    assert!(swapped_to(&dir.path().join("uploads"), &outside).is_none());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
}

/// Nor is a folder outside the uploads, found through a link put in
/// after the checks, set to a new mode.
#[cfg(unix)]
#[test]
fn no_mode_is_set_through_a_link_put_in_later() {
    let dir = tempfile::tempdir().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(outside.join("11")).unwrap();
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(outside.join("11"), std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(swapped_to(&dir.path().join("uploads"), &outside).is_none());
    assert_eq!(mode(&outside.join("11")), 0o700);
}

/// Made by path, as on Windows, folders are made only once the deepest
/// folder there already is lies inside the folder they start from.
#[cfg(unix)]
#[test]
fn folders_made_by_path_are_checked_first() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("uploads");
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, base.join("2025")).unwrap();
    let parts = |parts: [&'static str; 2]| parts.map(std::ffi::OsStr::new);
    assert!(make_checked(&base, &parts(["2025", "01"])).is_err());
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    let made = make_checked(&base, &parts(["2026", "11"])).unwrap();
    assert!(made == base.join("2026/11") && made.is_dir());
}

/// An upload is written into the folder that was checked, also when a link
/// to another folder takes that folder's place before the write.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_is_written_into_the_folder_that_was_checked() {
    let dir = tempfile::tempdir().unwrap();
    let (base, outside) = (dir.path().join("uploads"), dir.path().join("outside"));
    std::fs::create_dir(&outside).unwrap();
    let uploads = uploads(&base);
    let site = site_with(&[]).await;
    let (moved, outside_) = (base.join("2026/checked"), outside.clone());
    let hook = move |path: &Path| swap(path, &moved, &outside_);
    BEFORE_WRITING.set(Some(Box::new(hook)));
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads.handle(&site, sent("a.jpg", corpus("small.jpg")), time, false);
    BEFORE_WRITING.set(None);
    assert_eq!(handled.unwrap().file, "2026/11/a.jpg");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    let written = std::fs::read(base.join("2026/checked/a.jpg")).unwrap();
    assert_eq!(written, corpus("small.jpg"));
}

/// The temporary name is removed only while it still names the file
/// written: a file another writer put there since is kept, after a link
/// as after a rename.
#[cfg(unix)]
#[test]
fn only_its_own_temporary_file_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let folder = folder(dir.path(), "").unwrap();
    let base = dir.path().to_path_buf();
    let other = move |temporary: &Path| {
        std::fs::write(base.join("other"), b"other").unwrap();
        std::fs::rename(base.join("other"), base.join(temporary)).unwrap();
    };
    AFTER_PLACING.set(Some(Box::new(other)));
    let placed = [("a.jpg", false), ("b.jpg", true)]
        .map(|(name, replace)| place(&folder, name, b"x", replace));
    AFTER_PLACING.set(None);
    assert!(placed.iter().all(Result::is_ok));
    let kept = folder
        .names()
        .unwrap()
        .into_iter()
        .filter(|name| name.starts_with('.'));
    let kept: Vec<Vec<u8>> = kept
        .map(|name| std::fs::read(dir.path().join(name)).unwrap())
        .collect();
    assert_eq!(kept, [b"other", b"other"]);
}

/// An upload is discarded only from its own folder: once a link to another
/// folder takes that folder's place, nothing is deleted.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_is_discarded_only_from_its_own_folder() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads.handle(&site, sent("a.jpg", corpus("small.jpg")), time, false);
    let handled = handled.unwrap();
    std::fs::write(outside.path().join("a.jpg"), b"kept").unwrap();
    let moved = dir.path().join("2026/checked");
    swap(&dir.path().join("2026/11"), &moved, outside.path());
    uploads.discard(&handled);
    assert!(outside.path().join("a.jpg").is_file() && moved.join("a.jpg").is_file());
}

/// A FIFO in the uploads is no image: its size is not waited for.
#[cfg(unix)]
#[test]
fn a_fifo_has_no_image_size() {
    let dir = tempfile::tempdir().unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(dir.path().join("pipe.jpg"))
        .status();
    assert!(made.unwrap().success());
    let uploads = uploads(dir.path());
    assert_eq!(
        within_seconds(move || uploads.image_size("pipe.jpg")),
        Some(None)
    );
}

/// An image's sizes are written only into the uploads: once a link to
/// another folder takes the place of the upload's folder, none is written.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn no_size_is_written_through_a_link_put_in_later() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads.handle(&site, sent("photo.jpg", corpus("photo.jpg")), time, false);
    let handled = handled.unwrap();
    let moved = dir.path().join("2026/checked");
    swap(&dir.path().join("2026/11"), &moved, outside.path());
    let generated = uploads.generate(&site, &handled, 5).unwrap();
    assert!(generated.files.is_empty());
    assert!(sizes_of(&generated.meta).is_empty());
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&moved).unwrap().count(), 1);
}

/// A picture over a limit is kept with no sizes, and the line naming the
/// limit and its value is the operator's only sign of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_over_a_memory_limit_gets_no_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = Uploads::new(
        dir.path().into(),
        1 << 20,
        ImageLimits {
            memory: 1 << 12,
            ..ImageLimits::default()
        },
    );
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let bytes = corpus("photo.jpg");
    let size = hyscribe_image::header::getimagesize(&bytes).unwrap();
    let (width, height) = (size.width, size.height);
    let handled = uploads
        .handle(&site, sent("photo.jpg", bytes), time, false)
        .unwrap();
    let generated = uploads.generate(&site, &handled, 5).unwrap();
    assert_eq!(generated.files.len(), 0);
    let refusal = match generated.unedited {
        Some(Error::TooLarge(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    assert_eq!((refusal.width, refusal.height), (width, height));
    assert!(
        refusal.to_string().starts_with(&format!(
            "a {width}x{height} picture gets no sizes: IMAGE_MAX_MEMORY is 1 MB"
        )),
        "{refusal}"
    );
    // The upload itself is kept, as PHP keeps it.
    assert!(dir.path().join("2026/11/photo.jpg").is_file());
}

/// The uploads folder may itself be a link, as may a folder above it: the
/// upload and its sizes are written where the link leads.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_uploads_folder_may_be_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    std::fs::create_dir(&real).unwrap();
    let link = dir.path().join("uploads");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    for (base, written) in [
        (link.clone(), real.clone()),
        (link.join("site"), real.join("site")),
    ] {
        let uploads = uploads(&base);
        let handled = uploads.handle(&site, sent("photo.jpg", corpus("photo.jpg")), time, false);
        let handled = handled.unwrap();
        assert_eq!(handled.file, "2026/11/photo.jpg");
        uploads.generate(&site, &handled, 5).unwrap();
        for name in ["photo.jpg", "photo-150x150.jpg", "photo-300x225.jpg"] {
            assert!(
                written.join("2026/11").join(name).is_file(),
                "{base:?} {name}"
            );
        }
    }
}

/// As `wp_mkdir_p()` and `_wp_handle_upload()` set them, whatever the
/// umask: new folders take the mode of the folder above them, files their
/// folder's without execute bits.
#[cfg(unix)]
#[test]
fn folders_and_files_take_their_parent_s_mode() {
    hyscribe_testkit::clear_umask();
    let dir = tempfile::tempdir().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let set = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set(dir.path(), 0o2750);
    let base = dir.path().join("uploads");
    let made = folder(&base, "/2026/11").unwrap();
    let path = base.join("2026/11");
    for path in [&base, &base.join("2026"), &path] {
        assert_eq!(mode(path), 0o2750, "{path:?}");
    }
    place(&made, "a.txt", b"a", false).unwrap();
    assert_eq!(mode(&path.join("a.txt")), 0o640);
    set(&path, 0o755);
    place(&made, "a.txt", b"b", true).unwrap();
    assert_eq!(mode(&path.join("a.txt")), 0o644);
    // A folder already there keeps its own mode.
    set(&base, 0o700);
    assert!(folder(&base, "/2026/12").is_some());
    assert_eq!((mode(&base), mode(&base.join("2026/12"))), (0o700, 0o2750));
}

/// New folders take every mode bit of the folder above them, also those
/// `mkdir` leaves out; nothing is made when there is no folder above to
/// start from, and a file in place of a folder fails.
#[cfg(unix)]
#[test]
fn folders_take_every_bit_of_their_parent_s_mode() {
    hyscribe_testkit::clear_umask();
    let dir = tempfile::tempdir().unwrap();
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o7777;
    let parent = dir.path().join("uploads");
    std::fs::create_dir(&parent).unwrap();
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o4750)).unwrap();
    assert!(folder(&parent, "/2026/11").is_some());
    let made = parent.join("2026/11");
    assert_eq!((mode(&parent.join("2026")), mode(&made)), (0o4750, 0o4750));
    let relative = Path::new("hyscribe-uploads-test-relative");
    assert!(folder(relative, "/2026/11").is_none());
    assert!(!relative.exists());
    std::fs::write(parent.join("file"), "").unwrap();
    assert!(folder(&parent, "/file").is_none());
    assert!(folder(&parent, "/file/d").is_none());
}

/// A site over the fixture with `options` changed.
async fn site_with(options: &[(&str, &[u8])]) -> Site {
    let site = crate::tests::oracle_site().await;
    let mut site = Arc::into_inner(site).unwrap();
    for (name, value) in options {
        site.urls.retain(|(url, _)| url != name);
        Arc::make_mut(&mut site.options).insert((*name).into(), value.to_vec());
    }
    site
}

const WHO: Who = Who {
    unfiltered_html: false,
    unfiltered_upload: false,
};

fn sent(name: &str, bytes: Bytes) -> Sent {
    Sent::new(name.as_bytes().to_vec(), Vec::new(), bytes, 1 << 20)
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn uploads_are_refused_as_php_refuses_them() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let refused = |sent, who| {
        uploads
            .handle(&site, sent, (time.0, who), false)
            .unwrap_err()
    };
    let message = |text: &str| Refused::Message(text.into());
    assert_eq!(refused(sent("a.jpg", Bytes::new()), WHO), message(EMPTY));
    let over = Sent::new(b"a.jpg".to_vec(), Vec::new(), corpus("small.jpg"), 4);
    assert_eq!(refused(over, WHO), message(TOO_LARGE));
    assert_eq!(
        refused(sent("a.php", corpus("small.jpg")), WHO),
        message(NOT_ALLOWED)
    );
    let unfiltered = Who {
        unfiltered_upload: true,
        ..WHO
    };
    assert_eq!(
        refused(sent("a.php", corpus("small.jpg")), unfiltered),
        Refused::Unported
    );
    // A type PHP checks with `fileinfo`: a JPEG named as text is refused as
    // PHP refuses it, bytes libmagic gives no type are not decided.
    assert_eq!(
        refused(sent("a.txt", corpus("small.jpg")), WHO),
        message(NOT_ALLOWED)
    );
    assert_eq!(
        refused(sent("a.mp3", corpus("random.bin")), WHO),
        Refused::Unported
    );
    for (name, value) in [
        ("upload_path", &b"/elsewhere"[..]),
        ("upload_url_path", b"https://cdn.example.test/u"),
    ] {
        let site = site_with(&[(name, value)]).await;
        let handled = uploads.handle(&site, sent("a.jpg", corpus("small.jpg")), time, false);
        assert_eq!(handled.unwrap_err(), Refused::Unported, "{name}");
    }
    // The folder of the month is a file, then not writable.
    std::fs::create_dir_all(dir.path().join("2026")).unwrap();
    std::fs::write(dir.path().join("2026/11"), b"").unwrap();
    let mkdir = "Unable to create directory wp-content/uploads/2026/11. Is its parent directory writable by the server?";
    assert_eq!(
        refused(sent("a.jpg", corpus("small.jpg")), WHO),
        message(mkdir)
    );
    std::fs::remove_file(dir.path().join("2026/11")).unwrap();
    std::fs::create_dir(dir.path().join("2026/11")).unwrap();
    let locked = std::fs::Permissions::from_mode(0o500);
    std::fs::set_permissions(dir.path().join("2026/11"), locked).unwrap();
    let moved = "The uploaded file could not be moved to wp-content/uploads/2026/11.";
    assert_eq!(
        refused(sent("a.jpg", corpus("small.jpg")), WHO),
        message(moved)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn uploads_are_written_by_month_with_unique_names() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads.handle(&site, sent("a b.jpeg", corpus("small.jpg")), time, true);
    let handled = handled.unwrap();
    assert_eq!(handled.file, "2026/11/a-b.jpeg");
    assert_eq!(
        handled.url,
        b"http://127.0.0.1:8081/wp-content/uploads/2026/11/a-b.jpeg"
    );
    assert_eq!(
        (handled.mime.as_str(), &handled.name[..]),
        ("image/jpeg", &b"a b.jpeg"[..])
    );
    // A PNG named as a JPEG takes its type's extension.
    let again = uploads.handle(&site, sent("a b.jpeg", corpus("rgba.png")), time, false);
    let again = again.unwrap();
    assert_eq!(
        (again.file.as_str(), again.mime.as_str()),
        ("2026/11/a-b.png", "image/png")
    );
    let third = uploads.handle(&site, sent("a b.jpeg", corpus("small.jpg")), time, false);
    assert_eq!(third.unwrap().file, "2026/11/a-b-1.jpeg");
    uploads.discard(&handled);
    assert!(!dir.path().join("2026/11/a-b.jpeg").exists());
    // Without folders by month, in the uploads folder itself.
    let flat = site_with(&[("uploads_use_yearmonth_folders", b"")]).await;
    let handled = uploads.handle(&flat, sent("c.jpg", corpus("small.jpg")), time, false);
    assert_eq!(handled.unwrap().file, "c.jpg");
    // The hooks attached by default change nothing.
    uploads.added(1);
    // `wp_handle_upload` sees the file written, and cannot move it.
    let moves = Arc::new(Moves::default());
    let hooked = self::uploads(dir.path()).with_hooks(Arc::clone(&moves) as _);
    let handled = hooked.handle(&flat, sent("d.jpg", corpus("small.jpg")), time, false);
    assert_eq!(handled.unwrap().file, "d.jpg");
    assert_eq!(*moves.0.lock().unwrap(), "d.jpg");
}

/// `upload_dir` (the array `wp_upload_dir()` hands its filter) and
/// `wp_unique_filename` (the name, its extension and its folder) run for an
/// upload, and the folder and name the filters leave are where and as the
/// file is written; an answer of another kind leaves them.
#[tokio::test(flavor = "multi_thread")]
async fn upload_dir_and_unique_filename_choose_where_and_how() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let entry =
        |name: &str, value: &[u8]| (Key::String(name.into()), Value::String(value.to_vec()));
    let base = dir.path().to_string_lossy().into_owned();
    let url = b"http://127.0.0.1:8081/wp-content/uploads";
    let given = |subdir: &[u8]| {
        Value::Array(vec![
            entry("path", &[base.as_bytes(), subdir].concat()),
            entry("url", &[&url[..], subdir].concat()),
            entry("subdir", subdir),
            entry("basedir", base.as_bytes()),
            entry("baseurl", url),
            (Key::String(b"error".to_vec()), Value::Bool(false)),
        ])
    };
    let moved = given(b"/wc_uploads/2026/11");
    let answers = [
        ("upload_dir", moved.clone()),
        ("wp_unique_filename", Value::String(b"a-xyz.jpg".to_vec())),
    ];
    let file = sent("a.jpg", corpus("small.jpg"));
    let (handled, fired) =
        hyscribe_testkit::hooks::recorded(&answers, || uploads.handle(&site, file, time, false));
    let handled = handled.unwrap();
    assert_eq!(handled.file, "wc_uploads/2026/11/a-xyz.jpg");
    assert_eq!(
        handled.url,
        b"http://127.0.0.1:8081/wp-content/uploads/wc_uploads/2026/11/a-xyz.jpg"
    );
    assert!(dir.path().join("wc_uploads/2026/11/a-xyz.jpg").exists());
    // The filters are given the default folder and the name made for it.
    let hooks: Vec<_> = fired.iter().map(|(hook, ..)| hook.as_str()).collect();
    assert!(hooks.contains(&"upload_dir") && hooks.contains(&"wp_unique_filename"));
    let first = fired
        .iter()
        .find(|(hook, ..)| hook == "upload_dir")
        .unwrap();
    assert_eq!(first.1, given(b"/2026/11"));
    let renamed = fired.iter().find(|(hook, ..)| hook == "wp_unique_filename");
    let (_, name, args) = renamed.unwrap();
    assert_eq!(*name, Value::String(b"a.jpg".to_vec()));
    let folder = format!("{base}/wc_uploads/2026/11");
    let args_expected = vec![
        Value::String(b".jpg".to_vec()),
        Value::String(folder.into_bytes()),
    ];
    assert_eq!(*args, args_expected);
    // An answer that is not an array or not a name changes nothing.
    let odd = [
        ("upload_dir", Value::Int(1)),
        ("wp_unique_filename", Value::Int(1)),
    ];
    let file = sent("b.jpg", corpus("small.jpg"));
    let (kept, _) =
        hyscribe_testkit::hooks::recorded(&odd, || uploads.handle(&site, file, time, false));
    assert_eq!(kept.unwrap().file, "2026/11/b.jpg");
    let no_subdir = Value::Array(vec![entry("path", b"x")]);
    let file = sent("c.jpg", corpus("small.jpg"));
    let answers = [("upload_dir", no_subdir)];
    let (kept, _) =
        hyscribe_testkit::hooks::recorded(&answers, || uploads.handle(&site, file, time, false));
    assert_eq!(kept.unwrap().file, "2026/11/c.jpg");
    // A name with no extension goes to the filter with none.
    let bits = Bytes::from_static(b"x");
    let plain = hyscribe_testkit::hooks::recorded(&[], || {
        uploads.upload_bits(&site, ("noext", b"image/png"), &bits, time.0)
    });
    assert!(plain.0.is_some());
    let named: Vec<_> = plain
        .1
        .iter()
        .filter(|(hook, ..)| hook == "wp_unique_filename")
        .collect();
    assert_eq!(
        named.first().map(|(_, _, args)| args[0].clone()),
        Some(Value::String(Vec::new()))
    );
}

/// The extension `wp_unique_filename` is given is `pathinfo()`'s: the text
/// after the last dot, none for a name that ends in one or has none.
#[test]
fn the_extension_given_to_wp_unique_filename_is_pathinfo_s() {
    for (name, ext) in [
        ("a.jpg", ".jpg"),
        (".jpg", ".jpg"),
        ("a.b.png", ".png"),
        ("a.", ""),
        ("noext", ""),
    ] {
        let (_, fired) = hyscribe_testkit::hooks::recorded(
            &[("wp_unique_filename", Value::String(name.into()))],
            || super::relocate::unique_filename(name.into(), b"/d"),
        );
        let (_, _, args) = fired
            .iter()
            .find(|(hook, ..)| hook == "wp_unique_filename")
            .unwrap();
        assert_eq!(args[0], Value::String(ext.into()), "{name}");
    }
}

/// A file kept in a folder of its own, as `upload_dir` moves it, takes the
/// folder instead of the year and month, under the same checks and numbering.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_is_kept_in_the_folder_it_is_given() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let keep = |name: &str, bytes: Bytes| {
        uploads.handle_in(&site, sent(name, bytes), time, (false, Some("logs/2026")))
    };
    let handled = keep("a.jpg", corpus("small.jpg")).unwrap();
    assert_eq!(handled.file, "logs/2026/a.jpg");
    assert_eq!(
        handled.url,
        b"http://127.0.0.1:8081/wp-content/uploads/logs/2026/a.jpg"
    );
    assert!(dir.path().join("logs/2026/a.jpg").exists());
    assert_eq!(
        keep("a.jpg", corpus("small.jpg")).unwrap().file,
        "logs/2026/a-1.jpg"
    );
    // The checks of the media library run there too.
    let refused = keep("a.php", Bytes::from_static(b"<?php"));
    assert_eq!(refused.unwrap_err(), Refused::Message(NOT_ALLOWED.into()));
    assert!(!dir.path().join("logs/2026/a.php").exists());
}

/// Hooks whose `wp_handle_upload` keeps the file it is given and asks for
/// a name outside the folder.
#[derive(Default)]
struct Moves(std::sync::Mutex<String>);

impl hyscribe_image::hooks::Hooks for Moves {}

impl UploadHooks for Moves {
    fn wp_handle_upload(&self, upload: &Handled, _: &[u8], _: &str) -> handled::Answer {
        upload.file.clone_into(&mut self.0.lock().unwrap());
        handled::Answer {
            name: Some("../moved.exe".into()),
            error: None,
        }
    }
}

/// An image with XMP PHP would read in a way not ported.
pub(super) fn with_xmp() -> Bytes {
    let mut bytes = corpus("small.jpg").to_vec();
    bytes.extend(b"<x:xmpmeta><Iptc4xmpCore:AltTextAccessibility/></x:xmpmeta>");
    bytes.into()
}

/// An image whose XMP gives an alternative text in German and a default.
fn with_alt_text() -> Bytes {
    let mut bytes = corpus("small.jpg").to_vec();
    bytes.extend(
        br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:Iptc4xmpCore="http://iptc.org/std/Iptc4xmpCore/1.0/xmlns/"><Iptc4xmpCore:AltTextAccessibility><rdf:Alt><rdf:li xml:lang="de_DE">Ein Hund</rdf:li><rdf:li xml:lang="x-default">A <b>dog</b> &amp; <i>cat</i></rdf:li></rdf:Alt></Iptc4xmpCore:AltTextAccessibility></rdf:Description></rdf:RDF></x:xmpmeta>"#,
    );
    bytes.into()
}

/// An image's own alt text is the one of the site's locale, as
/// `wp_get_image_alttext()` gives it, and kept after `wp_kses_post()`.
#[tokio::test(flavor = "multi_thread")]
async fn an_images_alt_text_is_read_for_the_sites_locale() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let time = ("2026-11-17 00:00:00", WHO);
    for (options, alt) in [
        (&[][..], "A dog &amp; cat"),
        (&[("WPLANG", &b"de_DE"[..])][..], "Ein Hund"),
    ] {
        let site = site_with(options).await;
        let sent = sent("x.jpg", with_alt_text());
        let prepared = uploads.media_handle_upload(&site, sent, 0, time).unwrap();
        assert_eq!(prepared.alt, alt.as_bytes(), "{options:?}");
    }
}

/// What stops an upload once it is written: metadata not ported deletes it
/// again and gives none, and a write refused is not ported or failed.
#[tokio::test(flavor = "multi_thread")]
async fn metadata_not_ported_stops_an_upload() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    assert!(format!("{uploads:?}").contains("Uploads"));
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let prepared = uploads.media_handle_upload(&site, sent("x.jpg", with_xmp()), 0, time);
    assert_eq!(prepared.unwrap_err(), Refused::Unported);
    assert!(!dir.path().join("2026/11/x.jpg").exists());
    let handled = uploads.handle(&site, sent("x.jpg", with_xmp()), time, false);
    let handled = handled.unwrap();
    assert!(uploads.generate(&site, &handled, 5).is_err());
    // Nothing was made before it stopped, so there is nothing to save.
    let made = uploads.made(&site, &handled, 5);
    let none = Refused::Failed("no metadata was made".into());
    assert_eq!(made.unwrap_err(), none);
    for err in [
        hyscribe_write::Error::Refused("x"),
        hyscribe_write::Error::Unported("x"),
    ] {
        assert_eq!(Refused::from(err), Refused::Unported);
    }
    // A row wpdb refuses keeps PHP's message, and is no other failure.
    let invalid = hyscribe_write::Error::InvalidText("refused".into());
    assert_eq!(Refused::from(invalid), Refused::Invalid("refused".into()));
    let random = hyscribe_write::Error::Random(std::io::ErrorKind::Other.into());
    assert!(matches!(Refused::from(random), Refused::Failed(_)));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn sizes_are_made_on_the_pool_and_written_beside_the_upload() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads.handle(&site, sent("photo.jpg", corpus("photo.jpg")), time, false);
    let handled = handled.unwrap();
    let generated = uploads.generate(&site, &handled, 5).unwrap();
    assert_eq!(generated.files.len(), 2);
    for size in ["photo-150x150.jpg", "photo-300x225.jpg"] {
        assert!(dir.path().join("2026/11").join(size).is_file(), "{size}");
    }
    // A size that cannot be written is left out.
    let locked = std::fs::Permissions::from_mode(0o500);
    std::fs::set_permissions(dir.path().join("2026/11"), locked).unwrap();
    let unwritten = uploads.generate(&site, &handled, 5).unwrap();
    assert!(unwritten.files.is_empty() && sizes_of(&unwritten.meta).is_empty());
    // Without folders by month, beside the upload in the uploads folder.
    let flat = site_with(&[("uploads_use_yearmonth_folders", b"")]).await;
    let handled = uploads.handle(&flat, sent("flat.jpg", corpus("photo.jpg")), time, false);
    uploads.generate(&flat, &handled.unwrap(), 6).unwrap();
    assert!(dir.path().join("flat-150x150.jpg").is_file());
}

/// No extension reads a password typed into core's own forms, in any
/// superglobal, while its own Ajax action and route read their fields.
#[tokio::test(flavor = "multi_thread")]
async fn core_s_passwords_reach_no_extension() {
    use crate::extensions::{admin_withheld, rest_passwords, superglobals, withhold};
    use hyscribe_phpser::{Key, Value};
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let site = site_with(&[]).await;
    let mut headers = HeaderMap::new();
    let form = HeaderValue::from_static("application/x-www-form-urlencoded");
    headers.insert(header::CONTENT_TYPE, form);
    let referer = HeaderValue::from_static("http://127.0.0.1:8081/?a=b%20c&pw%64=s3cret");
    headers.insert(header::REFERER, referer);
    let body = "pwd=s3cret&pass1=s3cret&pass2=s3cret&pass1-text=s3cret&password=s3cret&log=ann\
                &requests[0][body][password]=s3cret&requests[0][path]=/x&n=1";
    let body = axum::body::Bytes::from_static(body.as_bytes());
    let read = |names: &[&[u8]], uri: &str| {
        let mut held = superglobals(&site, (&headers, &body, None), (uri, &Method::POST)).0;
        withhold(&mut held, names);
        held
    };
    let named = |held: &Value, name: &str| held.get_str(name).is_some();
    let server = |held: &hyscribe_ext::Superglobals, name: &str| {
        let found = held.server.iter().find(|(key, _)| key == name);
        String::from_utf8(found.unwrap().1.clone()).unwrap()
    };
    let screen = read(
        &admin_withheld("/hs-admin/plugin-permissions", &Value::Null),
        "/hs-admin/x?pass1=s3cret&a=1",
    );
    for held in [&screen.post, &screen.request, &screen.get] {
        for name in ["pwd", "pass1", "pass2", "pass1-text"] {
            assert!(!named(held, name), "{name}");
        }
    }
    // A screen of the extension's own may name its field `password`.
    assert!(named(&screen.post, "password") && named(&screen.request, "log"));
    assert!(named(&screen.get, "a"));
    assert_eq!(server(&screen, "REQUEST_URI"), "/hs-admin/x");
    assert_eq!(server(&screen, "HTTP_REFERER"), "http://127.0.0.1:8081/");
    for route in ["/wp/v2/users", "/WP/v2/users/1", "/batch/v1"] {
        let held = read(rest_passwords(route.as_bytes()), "/x?password=s3cret");
        for fields in [&held.post, &held.request, &held.get] {
            assert!(!named(fields, "password"), "{route}");
        }
        let batched = |name| {
            held.post
                .get_path(&["requests"])
                .unwrap()
                .as_array()
                .unwrap()[0]
                .1
                .get_path(name)
                .is_some()
        };
        assert!(!batched(&["body", "password"]) && batched(&["path"]));
        assert_eq!(server(&held, "REQUEST_URI"), "/x");
    }
    // An extension's own Ajax action and route, whose address stays as sent.
    let own = Value::Array(vec![(Key::String(b"action".to_vec()), text("ext_login"))]);
    for names in [
        admin_withheld("/hs-admin/admin-ajax", &own),
        rest_passwords(b"/shop/v1/login").to_vec(),
    ] {
        let held = read(&names, "/x?a=b%20c");
        assert!(named(&held.post, "pwd") && named(&held.post, "password"));
        assert_eq!(server(&held, "REQUEST_URI"), "/x?a=b%20c");
    }
}

/// A post's password is in no superglobal of the editor's save or of Quick
/// Edit's, whatever extension reads the form, and stays in an extension's own.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_s_password_reaches_no_extension_from_core_s_forms() {
    use crate::extensions::{admin_withheld, superglobals, withhold};
    let site = site_with(&[]).await;
    let mut headers = HeaderMap::new();
    let form = HeaderValue::from_static("application/x-www-form-urlencoded");
    headers.insert(header::CONTENT_TYPE, form);
    let fields = "post_password=s3cret&hidden_post_password=s3cret&post_title=T";
    for (path, action, kept) in [
        ("/hs-admin/post", "editpost", false),
        ("/hs-admin/edit", "edit", false),
        ("/hs-admin/admin-ajax", "inline-save", false),
        ("/hs-admin/admin-ajax", "ext_form", true),
        ("/hs-admin/admin", "ext_form", true),
    ] {
        let body = axum::body::Bytes::from(format!("action={action}&{fields}"));
        let mut held = superglobals(&site, (&headers, &body, None), (path, &Method::POST)).0;
        let names = admin_withheld(path, &held.request);
        withhold(&mut held, &names);
        for read in [&held.post, &held.request] {
            assert!(read.get_str("post_title").is_some());
            for name in ["post_password", "hidden_post_password"] {
                assert_eq!(read.get_str(name).is_some(), kept, "{action} {name}");
            }
        }
    }
}

/// The post the classic editor autosaves is in no superglobal of the
/// heartbeat, whose other data is, and stays in an extension's own action.
#[tokio::test(flavor = "multi_thread")]
async fn an_autosaved_post_reaches_no_extension() {
    use crate::extensions::{admin_withheld, superglobals, withhold};
    let site = site_with(&[]).await;
    let mut headers = HeaderMap::new();
    let form = HeaderValue::from_static("application/x-www-form-urlencoded");
    headers.insert(header::CONTENT_TYPE, form);
    for (action, kept) in [("heartbeat", false), ("ext_form", true)] {
        let body = format!("action={action}&data[wp_autosave][content]=draft&data[ext]=1");
        let body = axum::body::Bytes::from(body);
        let path = "/hs-admin/admin-ajax";
        let mut held = superglobals(&site, (&headers, &body, None), (path, &Method::POST)).0;
        let names = admin_withheld(path, &held.request);
        withhold(&mut held, &names);
        for read in [&held.post, &held.request] {
            assert!(read.get_path(&["data", "ext"]).is_some());
            let autosave = read.get_path(&["data", "wp_autosave"]);
            assert_eq!(autosave.is_some(), kept, "{action}");
        }
    }
}

/// The superglobals hold a POST's form only, as PHP's `$_POST` does, no
/// client address when there is none, and the site's own host and `HTTPS`.
#[tokio::test(flavor = "multi_thread")]
async fn superglobals_hold_a_post_s_form_only() {
    use hyscribe_phpser::Value;
    let site = site_with(&[]).await;
    let mut headers = HeaderMap::new();
    let form = HeaderValue::from_static("application/x-www-form-urlencoded");
    headers.insert(header::CONTENT_TYPE, form);
    let body = axum::body::Bytes::from_static(b"a=1");
    let read = |method: &Method| {
        crate::extensions::superglobals(&site, (&headers, &body, None), ("/x?b=2", method)).0
    };
    assert_eq!(read(&Method::GET).post, Value::Array(Vec::new()));
    let posted = read(&Method::POST);
    assert_eq!(
        posted.post.get_str("a"),
        Some(&Value::String(b"1".to_vec()))
    );
    // The site's own address is the home URL's, whatever `Host` says.
    let named = |name: &str, value: &str| (name.to_string(), value.as_bytes().to_vec());
    let own = [
        named("REQUEST_URI", "/x?b=2"),
        named("SERVER_NAME", "127.0.0.1"),
        named("HTTP_HOST", "127.0.0.1:8081"),
        named("REQUEST_METHOD", "POST"),
    ];
    assert_eq!(posted.server, own);
    // The method as PHP has it, whatever it is: HEAD and PUT keep their name.
    for method in [Method::GET, Method::HEAD, Method::PUT, Method::DELETE] {
        let held = read(&method);
        let found = held.server.iter().find(|(key, _)| key == "REQUEST_METHOD");
        assert_eq!(found, Some(&named("REQUEST_METHOD", method.as_str())));
    }
    assert_eq!(posted.get.get_str("b"), Some(&Value::String(b"2".to_vec())));
    headers.insert(header::HOST, HeaderValue::from_static("evil.test"));
    // What the client accepts, a header sent twice joined by a comma.
    headers.append(header::ACCEPT, HeaderValue::from_static("text/html"));
    headers.append(header::ACCEPT, HeaderValue::from_static("*/*;q=0.8"));
    headers.insert(
        header::ACCEPT_LANGUAGE,
        HeaderValue::from_static("fr-FR,fr;q=0.9"),
    );
    let accepted =
        crate::extensions::superglobals(&site, (&headers, &body, None), ("/", &Method::POST)).0;
    let accept = [
        named("HTTP_ACCEPT", "text/html, */*;q=0.8"),
        named("HTTP_ACCEPT_LANGUAGE", "fr-FR,fr;q=0.9"),
    ];
    assert_eq!(accepted.server.get(1..3), Some(&accept[..]));
    headers.remove(header::ACCEPT);
    headers.remove(header::ACCEPT_LANGUAGE);
    let mut secure = site_with(&[("siteurl", b"HTTPS://example.com/wp")]).await;
    secure.home = "https://example.com/blog".into();
    let server =
        crate::extensions::superglobals(&secure, (&headers, &body, None), ("/", &Method::POST)).0;
    let own = [
        named("REQUEST_URI", "/"),
        named("SERVER_NAME", "example.com"),
        named("HTTP_HOST", "example.com"),
        named("HTTPS", "on"),
        named("REQUEST_METHOD", "POST"),
    ];
    assert_eq!(server.server, own);
    // A multipart body is read as the form of a page's `POST`; one that
    // cannot be read, and another kind of body, are no form.
    let multipart = HeaderValue::from_static("multipart/form-data; boundary=B");
    headers.insert(header::CONTENT_TYPE, multipart);
    let unread = axum::body::Bytes::from_static(b"junk");
    assert!(crate::extensions::form(&site, &headers, &unread).is_none());
    assert!(crate::extensions::form(&site, &headers, &body).is_none());
    let sent = "--B\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n--B--\r\n";
    let sent = axum::body::Bytes::from(sent);
    let (post, files, uploads) = crate::extensions::form(&site, &headers, &sent).unwrap();
    assert_eq!(post.get_str("a"), Some(&Value::String(b"1".to_vec())));
    assert_eq!((files, uploads.len()), (Value::Array(Vec::new()), 0));
    headers.remove(header::CONTENT_TYPE);
    assert!(crate::extensions::form(&site, &headers, &sent).is_none());
}

/// A body is refused with 413 once past its limit: an upload's
/// `UPLOAD_MAX_SIZE` and its form's allowance, as any multipart form's,
/// any other's 2 MB.
#[tokio::test(flavor = "multi_thread")]
async fn bodies_are_refused_past_their_limits() {
    use tower::ServiceExt;
    let dir = tempfile::tempdir().unwrap();
    let uploads = Uploads::new(dir.path().into(), 3 << 20, ImageLimits::default());
    let site = Arc::new(site_with(&[]).await.with_uploads(uploads));
    let sent = |uri: &str, len: usize, kind: &str| {
        let site = Arc::clone(&site);
        let request = axum::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header(axum::http::header::CONTENT_TYPE, kind)
            .body(axum::body::Body::from(vec![b'x'; len]))
            .unwrap();
        async move {
            let response = crate::router(site).oneshot(request).await.unwrap();
            response.status()
        }
    };
    let status = |uri: &str, len: usize| sent(uri, len, "application/octet-stream");
    let large = axum::http::StatusCode::PAYLOAD_TOO_LARGE;
    let multipart = "multipart/form-data; boundary=B";
    assert_ne!(sent("/", 4 << 20, multipart).await, large);
    assert_eq!(sent("/", (4 << 20) + 1, multipart).await, large);
    assert_eq!(status("/hs-admin/async-upload", (4 << 20) + 1).await, large);
    assert_ne!(status("/hs-admin/async-upload", 4 << 20).await, large);
    assert_eq!(status("/", (2 << 20) + 1).await, large);
    assert_ne!(status("/", 2 << 20).await, large);
}

/// What an upload's route reads into values, not as a file, is held to
/// PHP's default `post_max_size`, or to the upload's limit below it.
#[tokio::test]
async fn forms_sent_to_an_upload_s_route_have_their_own_limit() {
    use tower::ServiceExt;
    let status = async |limit: usize, kind: Option<&str>, len: usize| {
        let state = (
            limit,
            crate::Turns::new(),
            std::time::Duration::from_secs(9),
        );
        let app = axum::Router::new().fallback(|| async { "served" }).layer(
            axum::middleware::from_fn_with_state(state, crate::body_limit),
        );
        let mut request = axum::http::Request::post("/wp-json/wp/v2/media");
        if let Some(kind) = kind {
            request = request.header(axum::http::header::CONTENT_TYPE, kind);
        }
        let body = axum::body::Body::from(vec![b'x'; len]);
        let request = request.body(body).unwrap();
        app.oneshot(request).await.unwrap().status().as_u16()
    };
    let most = 8 << 20;
    for kind in [
        None,
        Some(""),
        Some("Application/X-WWW-Form-Urlencoded ; charset=UTF-8"),
        Some("application/json"),
        Some("application/problem+json; charset=UTF-8"),
    ] {
        assert_eq!(status(65 << 20, kind, most).await, 200, "{kind:?}");
        assert_eq!(status(65 << 20, kind, most + 1).await, 413, "{kind:?}");
        assert_eq!(status(1 << 20, kind, (1 << 20) + 1).await, 413, "{kind:?}");
    }
    for kind in ["image/png", "multipart/form-data; boundary=B"] {
        assert_eq!(status(65 << 20, Some(kind), most + 1).await, 200, "{kind}");
    }
}

/// A large JSON body waits until others are answered, one of up to 64 KiB
/// and any other body never; none takes more than every turn.
#[tokio::test]
async fn large_json_bodies_wait_for_their_turn() {
    use tower::ServiceExt;
    let status = async |left: usize, kind: &str, len: usize| {
        let turns = crate::Turns {
            json: Arc::new(tokio::sync::Semaphore::new(left)),
            ..crate::Turns::new()
        };
        let state = (65 << 20, turns, std::time::Duration::from_millis(10));
        let app = axum::Router::new().fallback(|| async { "served" }).layer(
            axum::middleware::from_fn_with_state(state, crate::body_limit),
        );
        let request = axum::http::Request::post("/wp-json/wp/v2/media")
            .header(axum::http::header::CONTENT_TYPE, kind)
            .body(axum::body::Body::from(vec![b'x'; len]))
            .unwrap();
        app.oneshot(request).await.unwrap().status().as_u16()
    };
    let json = "application/json";
    assert_eq!(status(0, json, 64 << 10).await, 200);
    assert_eq!(status(64 << 10, json, (64 << 10) + 1).await, 503);
    assert_eq!(status((64 << 10) + 1, json, (64 << 10) + 1).await, 200);
    assert_eq!(status(0, "image/png", 1 << 20).await, 200);
    assert_eq!(status(4 << 20, json, 6 << 20).await, 200);
    assert_eq!(status((4 << 20) - 1, json, 6 << 20).await, 503);
}

/// Uploads wait for room by the length they name, or by the most they may be.
#[tokio::test]
async fn uploads_wait_for_room_for_their_bytes() {
    use tower::ServiceExt;
    let status = async |left: usize, limit: usize, body: axum::body::Body| {
        let turns = crate::Turns {
            room: Arc::new(tokio::sync::Semaphore::new(left)),
            ..crate::Turns::new()
        };
        let state = (limit, turns, std::time::Duration::from_millis(10));
        let app = axum::Router::new().fallback(|| async { "served" }).layer(
            axum::middleware::from_fn_with_state(state, crate::body_limit),
        );
        let request = axum::http::Request::post("/wp-json/wp/v2/media")
            .header(axum::http::header::CONTENT_TYPE, "image/png")
            .body(body)
            .unwrap();
        app.oneshot(request).await.unwrap().status().as_u16()
    };
    let named = |len: usize| axum::body::Body::from(vec![b'x'; len]);
    let unnamed = || {
        let piece = Ok::<_, std::io::Error>(Bytes::from("x"));
        axum::body::Body::from_stream(futures_util::stream::iter([piece]))
    };
    let limit = 4 << 20;
    assert_eq!(status(2, limit, named(2 << 10)).await, 200);
    assert_eq!(status(2, limit, named((2 << 10) + 1)).await, 503);
    assert_eq!(status(4 << 10, limit, unnamed()).await, 200);
    assert_eq!(status((4 << 10) - 1, limit, unnamed()).await, 503);
    // One past the limit waits for nothing.
    assert_eq!(status(0, limit, named(limit + 1)).await, 413);
    // One that may be longer than all the room takes it all.
    assert_eq!(status(256 << 10, usize::MAX, unnamed()).await, 200);
    assert_eq!(status((256 << 10) - 1, usize::MAX, unnamed()).await, 503);
    assert_eq!(crate::Turns::new().room.available_permits(), 256 << 10);
}

/// A body of no named length doubles its room up to 1 MiB, then takes all
/// it may need, or what there is.
#[test]
fn a_growing_body_is_moved_seldom() {
    const LIMIT: usize = 3 << 20;
    let room = |held: usize, spare: usize, piece: usize, limit: usize| {
        let mut whole = Vec::with_capacity(held + spare);
        whole.resize(held, 0);
        crate::make_room(&mut whole, piece, limit).map(|()| whole.capacity())
    };
    assert_eq!(room(5, 3, 3, LIMIT), Some(8));
    assert_eq!(room(5, 2, 3, LIMIT), Some(10));
    assert_eq!(room(5, 0, 9, LIMIT), Some(14));
    assert_eq!(room(1 << 20, 0, 1, LIMIT), Some(2 << 20));
    assert_eq!(room((1 << 20) + 1, 0, 1, LIMIT), Some(LIMIT));
    assert!(room((1 << 20) + 1, 0, 1, usize::MAX).is_some_and(|room| room < LIMIT));
    assert_eq!(room(1, 0, usize::MAX, usize::MAX), None);
}

/// A body arrives whole, in one piece, whether its length is named or not.
#[tokio::test]
async fn bodies_are_read_in_one_piece() {
    use crate::whole;
    use axum::body::Body;
    let pieces = |count: usize| {
        let piece = Bytes::from(vec![b'x'; 300 << 10]);
        let pieces = std::iter::repeat_n(piece, count).map(Ok::<_, std::io::Error>);
        Body::from_stream(futures_util::stream::iter(pieces))
    };
    let len = 10 * (300 << 10);
    for limit in [len, 64 << 20, usize::MAX] {
        assert_eq!(whole(pieces(10), limit).await.unwrap().len(), len);
    }
    assert!(whole(pieces(10), len - 1).await.is_none());
    assert_eq!(whole(Body::from("abc"), 3).await.unwrap(), "abc");
    assert!(whole(Body::from("abc"), 2).await.is_none());
    let failed = [Ok(Bytes::from("a")), Err(std::io::Error::other("gone"))];
    let failed = Body::from_stream(futures_util::stream::iter(failed));
    assert!(whole(failed, 9).await.is_none());
}

/// A body that names `exact` bytes and sends `pieces`, last first.
struct Named {
    exact: u64,
    pieces: Vec<Bytes>,
}

impl hyper::body::Body for Named {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Result<hyper::body::Frame<Bytes>, std::io::Error>>> {
        let piece = self.pieces.pop();
        std::task::Poll::Ready(piece.map(|piece| Ok(hyper::body::Frame::data(piece))))
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        hyper::body::SizeHint::with_exact(self.exact)
    }
}

/// A length the client names that memory cannot hold is refused, not
/// allocated.
#[tokio::test]
async fn a_named_length_that_cannot_be_reserved_is_refused() {
    let huge = Named {
        exact: u64::MAX,
        pieces: Vec::new(),
    };
    let huge = axum::body::Body::new(huge);
    assert!(crate::whole(huge, usize::MAX).await.is_none());
}

/// A body that fails while it is read is answered 413, as one past its limit.
#[tokio::test]
async fn a_body_that_fails_is_answered_413() {
    use tower::ServiceExt;
    let state = (
        1 << 20,
        crate::Turns::new(),
        std::time::Duration::from_secs(9),
    );
    let app = axum::Router::new().fallback(|| async { "served" }).layer(
        axum::middleware::from_fn_with_state(state, crate::body_limit),
    );
    let failed = [Ok(Bytes::from("a")), Err(std::io::Error::other("gone"))];
    let body = axum::body::Body::from_stream(futures_util::stream::iter(failed));
    let request = axum::http::Request::post("/").body(body).unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::PAYLOAD_TOO_LARGE);
}

/// A turn that is closed gives no permit, whichever of the two it is.
#[tokio::test]
async fn a_closed_turn_gives_an_upload_no_permit() {
    let closed = Arc::new(tokio::sync::Semaphore::new(1));
    closed.close();
    let uploads = crate::Turns {
        uploads: Arc::clone(&closed),
        ..crate::Turns::new()
    };
    assert!(uploads.upload(1).await.is_none());
    let room = crate::Turns {
        room: closed,
        ..crate::Turns::new()
    };
    assert!(room.upload(1).await.is_none());
    assert!(crate::Turns::new().upload(1).await.is_some());
}

/// Served, an upload's body and any multipart body may pass 4 MiB, up to
/// `UPLOAD_MAX_SIZE` and its form's allowance.
#[tokio::test(flavor = "multi_thread")]
async fn served_bodies_take_their_route_s_limit() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = tempfile::tempdir().unwrap();
    let uploads = Uploads::new(dir.path().into(), 8 << 20, ImageLimits::default());
    let site = Arc::new(site_with(&[]).await.with_uploads(uploads));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = crate::router(site);
    tokio::spawn(crate::serve_connections(
        listener,
        app,
        crate::Limits::total(4),
        std::future::pending(),
    ));
    for (path, kind) in [
        ("/hs-admin/async-upload", "application/octet-stream"),
        ("/", "multipart/form-data; boundary=B"),
    ] {
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let len = 9 << 20;
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {len}\r\n\r\n"
        );
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(&vec![b'x'; len]).await.unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 "), "{path}");
        assert!(!answer.starts_with(b"HTTP/1.1 413"), "{path}");
    }
}

/// An upload waits its turn among those read at once for at most the
/// request's time limit, then answers 503.
#[tokio::test]
async fn an_upload_waits_for_its_turn_within_the_time_limit() {
    use tower::ServiceExt;
    let turns = crate::Turns {
        uploads: Arc::new(tokio::sync::Semaphore::new(0)),
        ..crate::Turns::new()
    };
    let state = (1 << 20, turns, std::time::Duration::from_millis(10));
    let app = axum::Router::new().fallback(|| async { "served" }).layer(
        axum::middleware::from_fn_with_state(state, crate::body_limit),
    );
    let request = axum::http::Request::post("/hs-admin/async-upload")
        .body(axum::body::Body::from("x"))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(
        response.status(),
        axum::http::StatusCode::SERVICE_UNAVAILABLE
    );
}

/// An attachment's files are read and deleted only inside the uploads
/// folder, each below its own folder, as `wp_delete_file_from_directory()`
/// resolves them; a link is left, and so is what it points to.
#[cfg(unix)]
#[test]
fn files_stay_inside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    std::fs::create_dir_all(dir.path().join("2026/05")).unwrap();
    for name in ["2026/05/a.png", "2026/05/b.png", "c.png"] {
        std::fs::write(dir.path().join(name), b"abc").unwrap();
    }
    std::fs::write(outside.path().join("d.png"), b"d").unwrap();
    let link = dir.path().join("2026/05/d.png");
    std::os::unix::fs::symlink(outside.path().join("d.png"), &link).unwrap();
    assert_eq!(uploads.file_size(b"2026/05/a.png"), Some(Some(3)));
    assert_eq!(uploads.file_size(b"2026/05/none.png"), Some(None));
    assert_eq!(uploads.file_size(b"/etc/passwd"), None);
    assert_eq!(uploads.file_size(b"2026/../../x"), None);
    let pair = |file: &str, folder: &str| (file.as_bytes().to_vec(), folder.as_bytes().to_vec());
    uploads.delete(&[
        pair("2026/05/a.png", "2026/05"),
        pair("c.png", "2026/05"),
        pair("2026/05", "2026/05"),
        pair("2026/05/d.png", "2026/05"),
        pair("2026/05/none.png", "2026/05"),
        pair("../b.png", ""),
        pair("2026/05/b.png", "/"),
    ]);
    let exists = |name: &str| dir.path().join(name).exists();
    assert!(!exists("2026/05/a.png") && exists("2026/05/b.png") && exists("c.png"));
    assert!(exists("2026/05") && link.symlink_metadata().is_ok());
    assert!(outside.path().join("d.png").exists());
}

/// A folder swapped for a link after the names were checked is not followed:
/// nothing outside the uploads is deleted, and the moved folder keeps its file.
#[cfg(unix)]
#[test]
fn no_file_is_deleted_through_a_link_put_in_later() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    std::fs::create_dir_all(dir.path().join("2026/05")).unwrap();
    std::fs::write(dir.path().join("2026/05/a.png"), b"a").unwrap();
    std::fs::write(outside.path().join("a.png"), b"o").unwrap();
    let (base, away) = (dir.path().to_path_buf(), outside.path().to_path_buf());
    let put = move |path: &Path| swap(path, &base.join("moved"), &away);
    BEFORE_UNLINKING.set(Some(Box::new(put)));
    let pair = (b"2026/05/a.png".to_vec(), b"2026/05".to_vec());
    uploads.delete(&[pair]);
    BEFORE_UNLINKING.set(None);
    assert!(outside.path().join("a.png").exists());
    assert!(dir.path().join("moved/a.png").exists());
}

/// A link to a folder inside the uploads is not followed to delete a file.
/// A deliberate divergence from `wp_delete_file_from_directory()`, which
/// resolves such a link and deletes the file.
#[cfg(unix)]
#[test]
fn a_folder_link_inside_the_uploads_is_not_deleted_through() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    std::fs::create_dir_all(dir.path().join("2025")).unwrap();
    std::fs::write(dir.path().join("2025/a.png"), b"a").unwrap();
    std::os::unix::fs::symlink(dir.path().join("2025"), dir.path().join("legacy")).unwrap();
    let pair = (b"legacy/a.png".to_vec(), b"legacy".to_vec());
    uploads.delete(&[pair]);
    assert!(dir.path().join("2025/a.png").exists());
    let pair = (b"2025/a.png".to_vec(), b"2025".to_vec());
    uploads.delete(&[pair]);
    assert!(!dir.path().join("2025/a.png").exists());
}

/// A name that is not UTF-8 is left alone, and so is its size.
#[cfg(unix)]
#[test]
fn a_name_that_is_not_text_is_neither_sized_nor_deleted() {
    use std::os::unix::ffi::OsStrExt as _;
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let name = std::ffi::OsStr::from_bytes(b"\xff.png");
    std::fs::write(dir.path().join(name), b"abc").unwrap();
    assert_eq!(uploads.file_size(b"\xff.png"), Some(None));
    uploads.delete(&[(b"\xff.png".to_vec(), b"".to_vec())]);
    assert!(dir.path().join(name).exists());
}

/// A size is read only inside the uploads: a folder swapped for a link
/// after the names were checked, or a link as the file, gives none.
#[cfg(unix)]
#[test]
fn no_size_is_read_through_a_link() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    std::fs::create_dir_all(dir.path().join("2026/05")).unwrap();
    std::fs::write(outside.path().join("a.png"), b"outside").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("linked")).unwrap();
    std::os::unix::fs::symlink(
        outside.path().join("a.png"),
        dir.path().join("2026/05/a.png"),
    )
    .unwrap();
    assert_eq!(uploads.file_size(b"linked/a.png"), Some(None));
    assert_eq!(uploads.file_size(b"2026/05/a.png"), Some(None));
}

/// A path that leaves the uploads, or a name that does not stay in its
/// folder, is not opened, sized or deleted; a folder is no file.
#[cfg(unix)]
#[test]
fn only_a_plain_file_inside_the_uploads_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    std::fs::create_dir_all(dir.path().join("2026")).unwrap();
    std::fs::write(dir.path().join("2026/a.png"), b"abc").unwrap();
    std::fs::write(dir.path().join("2026/.x.png"), b"abc").unwrap();
    let local = Local::new(dir.path().to_path_buf());
    for file in ["../a.png", "/a.png", "2026", "2026/none.png", "2026/.x.png"] {
        assert!(local.open(file).is_none(), "{file}");
    }
    assert_eq!(local.open("2026/a.png").map(|opened| opened.size), Some(3));
    assert_eq!(uploads.file_size(b"2026/.x.png"), Some(None));
    let pair = (b"2026/.x.png".to_vec(), b"2026".to_vec());
    uploads.delete(&[pair]);
    assert!(dir.path().join("2026/.x.png").exists());
}

/// Without month folders an attachment's `dirname()` is `.`, the uploads
/// folder itself: its sizes and backups are deleted there as its original is.
#[test]
fn files_beside_the_month_folders_are_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    for name in ["b.png", "b-150x150.png", "b-e1.png", "kept.png"] {
        std::fs::write(dir.path().join(name), b"abc").unwrap();
    }
    let pair = |file: &str, folder: &str| (file.as_bytes().to_vec(), folder.as_bytes().to_vec());
    uploads.delete(&[
        pair("b-150x150.png", "."),
        pair("./b-e1.png", "."),
        pair("b.png", ""),
        pair(".", "."),
        pair("./../kept.png", "."),
    ]);
    let left = std::fs::read_dir(dir.path()).unwrap();
    let left: Vec<_> = left.map(|file| file.unwrap().file_name()).collect();
    assert_eq!(left, ["kept.png"]);
}

#[test]
fn add_attachment_reaches_the_extensions() {
    let ((), fired) = hyscribe_testkit::hooks::recorded(&[], || NoHooks.add_attachment(5));
    let expected = (
        "add_attachment".to_string(),
        Value::Null,
        vec![Value::Int(5)],
    );
    assert_eq!(fired, [expected]);
}

/// Device names, streams and names Windows trims are files elsewhere, as
/// PHP keeps them.
#[cfg(unix)]
#[test]
fn every_name_windows_would_misread_is_a_file_on_unix() {
    for name in ["CON", "nul.jpg", "COM1.png", "a:b.jpg", "a.jpg.", "a.jpg "] {
        assert!(stays(name), "{name:?}");
    }
    let uploads = Local::new(PathBuf::from("u"));
    assert_eq!(
        uploads.path(b"2026/11/CON.jpg"),
        Some(Path::new("u/2026/11/CON.jpg").to_path_buf())
    );
}

/// Names Windows would read as devices or streams, or trim, never reach
/// its file system.
#[cfg(windows)]
#[test]
fn windows_names_stay_files() {
    for name in [
        "CON", "con.jpg", "Nul", "COM1.png", "lpt9", "AUX .txt", "a:b.jpg", "a.jpg.", "a.jpg ",
    ] {
        assert!(!stays(name), "{name:?}");
    }
    for name in [
        "CONSOLE.jpg",
        "COM10.png",
        "icon.png",
        "a.b.jpg",
        "null.jpg",
    ] {
        assert!(stays(name), "{name:?}");
    }
    let uploads = Local::new(PathBuf::from("u"));
    assert_eq!(uploads.path(b"2026/11/CON.jpg"), None);
    assert_eq!(uploads.path(b"2026/11/a:b.jpg"), None);
    assert_eq!(uploads.path(b"2026/11/\xff.jpg"), None);
    assert_eq!(uploads.path(b"C:/a.jpg"), None);
    assert_eq!(uploads.path(b"2026/../a.jpg"), None);
    assert_eq!(
        uploads.path(b"2026/11/a.jpg"),
        Some(Path::new("u/2026/11/a.jpg").to_path_buf())
    );
}

/// An extension's copy is a file of a folder within the uploads, placed
/// once; what it reads back is a file, never a folder.
#[test]
fn an_extension_s_copies_stay_within_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let outside = uploads.copy_new("../a.png", b"a").unwrap_err();
    assert_eq!(
        outside.to_string(),
        "the folder is not one in the uploads folder"
    );
    let hidden = uploads.copy_new("logs/.a", b"a").unwrap_err();
    assert_eq!(hidden.kind(), std::io::ErrorKind::InvalidInput);
    assert!(uploads.copy_new("logs/a.png", b"a").unwrap());
    assert!(!uploads.copy_new("logs/a.png", b"b").unwrap());
    let folder = uploads.read_upload("logs").map(|_| ()).unwrap_err();
    assert_eq!(folder.to_string(), "logs is not a file");
    let outside = uploads.read_upload("../a.png").map(|_| ()).unwrap_err();
    assert_eq!(
        outside.to_string(),
        "the folder is not one in the uploads folder"
    );
    std::fs::write(dir.path().join("logs/big.png"), vec![0u8; (1 << 20) + 1]).unwrap();
    let big = uploads.read_upload("logs/big.png").map(|_| ()).unwrap_err();
    assert_eq!(
        big.to_string(),
        "logs/big.png is larger than an upload may be"
    );
    std::fs::write(dir.path().join("logs/edge.png"), vec![0u8; 1 << 20]).unwrap();
    let edge = uploads.read_upload("logs/edge.png").unwrap();
    assert_eq!(edge.bytes.len(), 1 << 20);
    let gone = uploads.read_upload("logs/b.png").map(|_| ()).unwrap_err();
    assert_eq!(gone.kind(), std::io::ErrorKind::NotFound);
    let outside = uploads.protect("../logs", b"deny from all").unwrap_err();
    assert_eq!(
        outside.to_string(),
        "the folder is not one in the uploads folder"
    );
    #[cfg(unix)]
    {
        let logs = dir.path().join("logs");
        std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o500)).unwrap();
        let refused = uploads.copy_new("logs/b.png", b"b").unwrap_err();
        let unprotected = uploads.protect("logs", b"deny from all").unwrap_err();
        std::fs::set_permissions(&logs, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(unprotected.kind(), std::io::ErrorKind::PermissionDenied);
    }
}

/// Uploads kept in a bucket have no folder for an extension to copy into,
/// read from or protect.
#[test]
fn an_extension_s_uploads_calls_need_the_uploads_folder() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let uploads = in_bucket(&store, None);
    let message = "the folder is not one in the uploads folder";
    assert_eq!(
        uploads.copy_new("a.png", b"a").unwrap_err().to_string(),
        message
    );
    assert_eq!(
        uploads
            .read_upload("a.png")
            .map(|_| ())
            .unwrap_err()
            .to_string(),
        message
    );
    assert_eq!(
        uploads.protect("logs", b"x").unwrap_err().to_string(),
        message
    );
}

/// The configuration of a bucket of a test, its files public at `public`.
fn bucket_config(public: Option<&str>) -> hyscribe_config::storage::Bucket {
    let mut values: std::collections::HashMap<String, String> = [
        ("STORAGE", "s3"),
        ("STORAGE_BUCKET", "test-bucket"),
        ("STORAGE_REGION", "us-east-1"),
        ("STORAGE_ACCESS_KEY_ID", "id"),
        ("STORAGE_SECRET_ACCESS_KEY", "secret"),
        ("STORAGE_PREFIX", "site/uploads"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect();
    if let Some(public) = public {
        values.insert("STORAGE_PUBLIC_URL".into(), public.into());
    }
    match hyscribe_config::storage::storage(&values).unwrap() {
        hyscribe_config::storage::Storage::S3(bucket) => bucket,
        hyscribe_config::storage::Storage::Local | hyscribe_config::storage::Storage::Azure(_) => {
            unreachable!()
        }
    }
}

pub(crate) fn in_bucket(
    store: &Arc<hyscribe_storage::memory::Memory>,
    public: Option<&str>,
) -> Uploads {
    let objects = Arc::clone(store) as Arc<dyn hyscribe_storage::Objects>;
    Uploads::bucket(
        objects,
        &bucket_config(public),
        1 << 20,
        ImageLimits::default(),
    )
}

/// A bucket that lists nothing the first `blind` times, as one does that has not caught up with
/// the puts of a request that just ran.
struct Stale {
    inner: Arc<hyscribe_storage::memory::Memory>,
    blind: std::sync::atomic::AtomicU32,
}

impl hyscribe_storage::Objects for Stale {
    fn put(
        &self,
        key: &hyscribe_storage::Key,
        bytes: &[u8],
        options: &hyscribe_storage::PutOptions,
        condition: hyscribe_storage::Condition,
    ) -> Result<hyscribe_storage::Stored, hyscribe_storage::Error> {
        self.inner.put(key, bytes, options, condition)
    }

    fn get(
        &self,
        key: &hyscribe_storage::Key,
        range: Option<(u64, u64)>,
        max: usize,
    ) -> Result<Option<hyscribe_storage::Object>, hyscribe_storage::Error> {
        self.inner.get(key, range, max)
    }

    fn head(
        &self,
        key: &hyscribe_storage::Key,
    ) -> Result<Option<hyscribe_storage::Meta>, hyscribe_storage::Error> {
        self.inner.head(key)
    }

    fn list(
        &self,
        prefix: &str,
        max: usize,
    ) -> Result<Vec<hyscribe_storage::xml::Entry>, hyscribe_storage::Error> {
        let left = self.blind.load(std::sync::atomic::Ordering::SeqCst);
        match left {
            0 => self.inner.list(prefix, max),
            _ => {
                self.blind
                    .store(left - 1, std::sync::atomic::Ordering::SeqCst);
                Ok(Vec::new())
            }
        }
    }

    fn delete(&self, key: &hyscribe_storage::Key) -> Result<(), hyscribe_storage::Error> {
        self.inner.delete(key)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_takes_uploads_by_month_under_its_prefix() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let uploads = in_bucket(&store, None);
    assert_eq!(uploads.public_url(), None);
    assert_eq!(uploads.basedir(), b"s3://test-bucket/site/uploads");
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let first = uploads
        .handle(&site, sent("a b.jpeg", corpus("small.jpg")), time, true)
        .unwrap();
    assert_eq!(first.file, "2026/11/a-b.jpeg");
    // Served by HyScribe: the address is the site's own.
    assert_eq!(
        first.url,
        b"http://127.0.0.1:8081/wp-content/uploads/2026/11/a-b.jpeg"
    );
    let second = uploads
        .handle(&site, sent("a b.jpeg", corpus("small.jpg")), time, true)
        .unwrap();
    assert_eq!(second.file, "2026/11/a-b-1.jpeg");
    let held: Vec<String> = store.objects().keys().cloned().collect();
    assert_eq!(
        held,
        [
            "site/uploads/2026/11/a-b-1.jpeg",
            "site/uploads/2026/11/a-b.jpeg"
        ]
    );
    assert_eq!(
        uploads.file_size(b"2026/11/a-b.jpeg"),
        Some(Some(corpus("small.jpg").len() as u64))
    );
    assert!(uploads.image_size("2026/11/a-b.jpeg").is_some());
    uploads.discard(&first);
    assert_eq!(store.objects().len(), 1);
    uploads.delete(&[(b"2026/11/a-b-1.jpeg".to_vec(), b"2026/11".to_vec())]);
    assert!(store.objects().is_empty());
    // The options of the folder and its address are not the bucket's.
    let moved = site_with(&[
        ("upload_path", b"elsewhere"),
        ("upload_url_path", b"http://other/up"),
    ])
    .await;
    let handled = uploads.handle(&moved, sent("c.jpg", corpus("small.jpg")), time, true);
    assert_eq!(handled.unwrap().file, "2026/11/c.jpg");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bucket_with_a_public_url_gives_it_as_the_address() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let uploads = in_bucket(&store, Some("https://cdn.example.com/media"));
    assert_eq!(
        uploads.public_url().as_deref(),
        Some(&b"https://cdn.example.com/media/site/uploads"[..])
    );
    let site = site_with(&[]).await.with_uploads(uploads);
    let uploads = site.uploads.clone().unwrap();
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads
        .handle(&site, sent("a.jpg", corpus("small.jpg")), time, true)
        .unwrap();
    assert_eq!(
        handled.url,
        b"https://cdn.example.com/media/site/uploads/2026/11/a.jpg"
    );
    // A folder's uploads change no address.
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(self::uploads(dir.path()).public_url(), None);
}

/// What Media Settings say about where the uploads are.
#[test]
fn a_bucket_describes_itself_for_media_settings_and_a_folder_does_not() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let note = in_bucket(&store, Some("https://cdn.example.com/media"))
        .note()
        .unwrap();
    assert_eq!(note.location, "s3://test-bucket/site/uploads");
    assert_eq!(
        note.public_url.as_deref(),
        Some("https://cdn.example.com/media/site/uploads")
    );
    assert_eq!(in_bucket(&store, None).note().unwrap().public_url, None);
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(self::uploads(dir.path()).note(), None);
}

/// Uploads into a bucket that lists nothing the first `blind` times.
fn blind_bucket(memory: &Arc<hyscribe_storage::memory::Memory>, blind: u32) -> Uploads {
    let stale = Arc::new(Stale {
        inner: Arc::clone(memory),
        blind: blind.into(),
    });
    let config = bucket_config(None);
    let remote = remote::Remote::new(
        stale,
        (&config.name, config.prefix),
        ("x".into(), None),
        None,
    );
    let remote = Arc::new(remote);
    Uploads::kept(
        Place::Bucket(Arc::clone(&remote)),
        remote,
        1 << 20,
        ImageLimits::default(),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_taken_in_the_meantime_is_numbered_past() {
    let memory = Arc::new(hyscribe_storage::memory::Memory::new());
    memory.insert("site/uploads/2026/11/a.jpg", b"first");
    let uploads = blind_bucket(&memory, 1);
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads
        .handle(&site, sent("a.jpg", corpus("small.jpg")), time, true)
        .unwrap();
    assert_eq!(handled.file, "2026/11/a-1.jpg");
    assert_eq!(
        memory.objects()["site/uploads/2026/11/a.jpg"].bytes,
        b"first"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_stays_taken_gives_php_s_message() {
    let memory = Arc::new(hyscribe_storage::memory::Memory::new());
    memory.insert("site/uploads/2026/11/a.jpg", b"x");
    for n in 1..=8 {
        memory.insert(&format!("site/uploads/2026/11/a-{n}.jpg"), b"x");
    }
    let uploads = blind_bucket(&memory, u32::MAX);
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads.handle(&site, sent("a.jpg", corpus("small.jpg")), time, true);
    assert_eq!(
        handled.unwrap_err(),
        Refused::Message(
            "The uploaded file could not be moved to wp-content/uploads/2026/11.".into()
        )
    );
    // A bucket that is down says the same.
    let down = Arc::new(hyscribe_storage::memory::Memory::new());
    down.fail_when(|_, _| true);
    let uploads = in_bucket(&down, None);
    let handled = uploads.handle(&site, sent("b.jpg", corpus("small.jpg")), time, true);
    assert_eq!(
        handled.unwrap_err(),
        Refused::Message(
            "The uploaded file could not be moved to wp-content/uploads/2026/11.".into()
        )
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_size_that_cannot_be_put_is_left_out_and_the_original_stays() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let uploads = in_bucket(&store, None);
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads
        .handle(&site, sent("photo.jpg", corpus("photo.jpg")), time, false)
        .unwrap();
    let generated = uploads.generate(&site, &handled, 5).unwrap();
    assert_eq!(generated.files.len(), 2);
    assert_eq!(store.objects().len(), 3);
    uploads.delete(&[
        (b"2026/11/photo-150x150.jpg".to_vec(), b"2026/11".to_vec()),
        (b"2026/11/photo-300x225.jpg".to_vec(), b"2026/11".to_vec()),
    ]);
    store.fail_when(|call, key| {
        call == hyscribe_storage::memory::Call::Put && key.ends_with("photo-300x225.jpg")
    });
    let kept = uploads.generate(&site, &handled, 5).unwrap();
    // The row's original and the other size stay; the metadata names only them.
    assert_eq!(kept.files.len(), 1);
    assert!(kept.files[0].path.ends_with("photo-150x150.jpg"));
    let held = store.objects();
    let keys: Vec<&str> = held.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "site/uploads/2026/11/photo-150x150.jpg",
            "site/uploads/2026/11/photo.jpg"
        ]
    );
    assert_eq!(sizes_of(&kept.meta), [Key::String(b"thumbnail".to_vec())]);
}

/// The names of the sizes `meta` lists.
fn sizes_of(meta: &Value) -> Vec<Key> {
    let sizes = meta.get_str("sizes").unwrap().as_array().unwrap();
    sizes.iter().map(|(name, _)| name.clone()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scaled_original_that_cannot_be_put_leaves_the_original() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let uploads = in_bucket(&store, None);
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads
        .handle(&site, sent("big.jpg", corpus("big.jpg")), time, false)
        .unwrap();
    store.fail_when(|call, key| {
        call == hyscribe_storage::memory::Call::Put && key.ends_with("-scaled.jpg")
    });
    let kept = uploads.generate(&site, &handled, 5).unwrap();
    assert_eq!(kept.attached_file, None);
    let text = |key: &str| kept.meta.get_str(key).map(Value::to_php_string);
    assert_eq!(text("file"), Some(b"2026/11/big.jpg".to_vec()));
    assert_eq!(text("width"), Some(b"2600".to_vec()));
    assert_eq!(text("original_image"), None);
    let size = corpus("big.jpg").len().to_string().into_bytes();
    assert_eq!(text("filesize"), Some(size));
    let sizes = sizes_of(&kept.meta);
    assert_eq!(sizes.len(), kept.files.len());
    assert!(
        sizes.contains(&Key::String(b"medium".to_vec())),
        "{sizes:?}"
    );
    let held = store.objects();
    assert_eq!(held.len(), sizes.len() + 1);
    assert!(held.contains_key("site/uploads/2026/11/big.jpg"));
}

/// A folder whose third write fails, as a disk that fills does.
struct Filling {
    inner: Arc<Local>,
    puts: std::sync::atomic::AtomicU32,
}

impl Store for Filling {
    fn names(&self, subdir: &str) -> Result<Vec<String>, Fault> {
        self.inner.names(subdir)
    }

    fn put(&self, subdir: &str, name: &str, bytes: &[u8], replace: bool) -> Result<(), Fault> {
        match self.puts.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            2 => Err(Fault::File),
            _ => self.inner.put(subdir, name, bytes, replace),
        }
    }

    fn size(&self, file: &[u8]) -> Option<Option<u64>> {
        self.inner.size(file)
    }

    fn delete(&self, files: &[(Vec<u8>, Vec<u8>)]) {
        self.inner.delete(files);
    }

    fn remove(&self, file: &str) {
        self.inner.remove(file);
    }

    fn read(&self, file: &str, limit: u64) -> Option<Vec<u8>> {
        self.inner.read(file, limit)
    }

    fn basedir(&self) -> Vec<u8> {
        self.inner.basedir()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_size_that_fails_leaves_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let local = Arc::new(Local::new(dir.path().into()));
    let store = Arc::new(Filling {
        inner: Arc::clone(&local),
        puts: std::sync::atomic::AtomicU32::new(0),
    });
    let uploads = Uploads::kept(
        Place::Folder(local),
        Arc::clone(&store) as Arc<dyn Store>,
        3 << 20,
        ImageLimits::default(),
    );
    let site = site_with(&[]).await;
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads
        .handle(&site, sent("big.jpg", corpus("big.jpg")), time, false)
        .unwrap();
    store.puts.store(0, std::sync::atomic::Ordering::SeqCst);
    let month = dir.path().join("2026/11");
    let before = std::fs::read_dir(&month).unwrap().count();
    let kept = uploads.generate(&site, &handled, 5).unwrap();
    let scaled = kept.attached_file.unwrap();
    assert_eq!(scaled, "2026/11/big-scaled.jpg");
    assert!(dir.path().join(scaled).is_file());
    let sizes = sizes_of(&kept.meta);
    assert_eq!(sizes.len(), kept.files.len() - 1);
    let now = std::fs::read_dir(&month).unwrap().count();
    assert_eq!(now - before, kept.files.len());
}

/// A bucket that counts the bytes it hands out.
struct Counting {
    inner: Arc<hyscribe_storage::memory::Memory>,
    sent: std::sync::atomic::AtomicU64,
}

impl hyscribe_storage::Objects for Counting {
    fn put(
        &self,
        key: &hyscribe_storage::Key,
        bytes: &[u8],
        options: &hyscribe_storage::PutOptions,
        condition: hyscribe_storage::Condition,
    ) -> Result<hyscribe_storage::Stored, hyscribe_storage::Error> {
        self.inner.put(key, bytes, options, condition)
    }

    fn get(
        &self,
        key: &hyscribe_storage::Key,
        range: Option<(u64, u64)>,
        max: usize,
    ) -> Result<Option<hyscribe_storage::Object>, hyscribe_storage::Error> {
        let got = self.inner.get(key, range, max)?;
        let len = got.as_ref().map_or(0, |got| got.bytes.len() as u64);
        self.sent
            .fetch_add(len, std::sync::atomic::Ordering::SeqCst);
        Ok(got)
    }

    fn head(
        &self,
        key: &hyscribe_storage::Key,
    ) -> Result<Option<hyscribe_storage::Meta>, hyscribe_storage::Error> {
        self.inner.head(key)
    }

    fn list(
        &self,
        prefix: &str,
        max: usize,
    ) -> Result<Vec<hyscribe_storage::xml::Entry>, hyscribe_storage::Error> {
        self.inner.list(prefix, max)
    }

    fn delete(&self, key: &hyscribe_storage::Key) -> Result<(), hyscribe_storage::Error> {
        self.inner.delete(key)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_size_of_an_image_in_a_bucket_is_read_from_its_first_bytes() {
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let counting = Arc::new(Counting {
        inner: Arc::clone(&store),
        sent: std::sync::atomic::AtomicU64::new(0),
    });
    let objects = Arc::clone(&counting) as Arc<dyn hyscribe_storage::Objects>;
    let uploads = Uploads::bucket(
        objects,
        &bucket_config(None),
        1 << 20,
        ImageLimits::default(),
    );
    // A real header followed by megabytes that are never needed.
    let mut image = corpus("small.jpg").to_vec();
    image.extend(std::iter::repeat_n(0_u8, 5 << 20));
    store.insert("site/uploads/2026/11/a.jpg", &image);
    let size = uploads.image_size("2026/11/a.jpg");
    assert_eq!(size.map(|s| s.0 > 0 && s.1 > 0), Some(true));
    let sent = counting.sent.load(std::sync::atomic::Ordering::SeqCst);
    assert!(sent <= HEADER_BYTES, "{sent} bytes were read");
    // A file that is no image is read in growing parts, up to the limit, and gives none.
    store.insert("site/uploads/2026/11/b.jpg", &vec![7_u8; 3 << 20]);
    assert_eq!(uploads.image_size("2026/11/b.jpg"), None);
    // A header that needs more than the first part is still found.
    let small = corpus("small.jpg").to_vec();
    let at = small.windows(2).position(|w| w == [0xFF, 0xDB]).unwrap();
    let (head, tail) = small.split_at(at);
    let mut late = head.to_vec();
    for _ in 0..4 {
        late.extend([0xFF, 0xFE, 0xEA, 0x62]);
        late.extend(vec![0_u8; 0xEA62 - 2]);
    }
    late.extend(tail);
    store.insert("site/uploads/2026/11/c.jpg", &late);
    assert!(uploads.image_size("2026/11/c.jpg").is_some());
    // A file shorter than the first part is read once.
    store.insert("site/uploads/2026/11/d.txt", b"Plain notes.");
    assert_eq!(uploads.image_size("2026/11/d.txt"), None);
    let reads = store
        .calls()
        .iter()
        .filter(|(call, key)| {
            *call == hyscribe_storage::memory::Call::Get && key.ends_with("d.txt")
        })
        .count();
    assert_eq!(reads, 1);
}

/// Uploads, their sizes, a range, a condition and a delete against a real store: the MinIO container.
#[tokio::test(flavor = "multi_thread")]
async fn a_real_bucket_keeps_serves_and_forgets_uploads() {
    hyscribe_storage::minio::with_minio(|| {
        tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(real_bucket()));
    });
}

async fn real_bucket() {
    use tower::ServiceExt as _;
    let name = format!(
        "e2e-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().unwrap().as_millis()
    );
    let client = Arc::new(hyscribe_storage::minio::bucket(&name));
    let mut config = bucket_config(None);
    config.name = name;
    let uploads = Uploads::bucket(client.clone(), &config, 1 << 20, ImageLimits::default());
    let site = Arc::new(site_with(&[]).await.with_uploads(uploads));
    let uploads = site.uploads.clone().unwrap();
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads
        .handle(&site, sent("photo.jpg", corpus("photo.jpg")), time, false)
        .unwrap();
    assert_eq!(handled.file, "2026/11/photo.jpg");
    let generated = uploads.generate(&site, &handled, 5).unwrap();
    assert_eq!(generated.files.len(), 2);
    // A second upload of the name is numbered past it, the first kept.
    let again = uploads
        .handle(&site, sent("photo.jpg", corpus("photo.jpg")), time, false)
        .unwrap();
    assert_eq!(again.file, "2026/11/photo-1.jpg");
    let _turn = serve::tests::TURNS.lock().await;
    let get = |path: &'static str, headers: Vec<(&'static str, String)>| {
        let site = Arc::clone(&site);
        async move {
            let mut request = axum::http::Request::builder().uri(path);
            for (name, value) in headers {
                request = request.header(name, value);
            }
            let request = request.body(axum::body::Body::empty()).unwrap();
            crate::router(site).oneshot(request).await.unwrap()
        }
    };
    let whole = get("/wp-content/uploads/2026/11/photo.jpg", vec![]).await;
    assert_eq!(whole.status(), 200);
    let etag = whole.headers()[header::ETAG].to_str().unwrap().to_string();
    assert!(whole.headers().contains_key(header::LAST_MODIFIED));
    let bytes = axum::body::to_bytes(whole.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&bytes[..], &corpus("photo.jpg")[..]);
    let part = get(
        "/wp-content/uploads/2026/11/photo.jpg",
        vec![("range", "bytes=0-9".into())],
    )
    .await;
    assert_eq!(part.status(), 206);
    let part = axum::body::to_bytes(part.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(&part[..], &corpus("photo.jpg")[..10]);
    let cached = get(
        "/wp-content/uploads/2026/11/photo.jpg",
        vec![("if-none-match", etag)],
    )
    .await;
    assert_eq!(cached.status(), 304);
    // A size is there, and every size goes with a delete.
    assert_eq!(
        get("/wp-content/uploads/2026/11/photo-150x150.jpg", vec![])
            .await
            .status(),
        200
    );
    let files = [
        (b"2026/11/photo.jpg".to_vec(), b"2026/11".to_vec()),
        (b"2026/11/photo-150x150.jpg".to_vec(), b"2026/11".to_vec()),
        (b"2026/11/photo-300x225.jpg".to_vec(), b"2026/11".to_vec()),
    ];
    uploads.delete(&files);
    assert_eq!(
        get("/wp-content/uploads/2026/11/photo.jpg", vec![])
            .await
            .status(),
        404
    );
    assert_eq!(
        get("/wp-content/uploads/2026/11/photo-150x150.jpg", vec![])
            .await
            .status(),
        404
    );
    assert_eq!(
        uploads.file_size(b"2026/11/photo-1.jpg"),
        Some(Some(corpus("photo.jpg").len() as u64))
    );
    uploads.discard(&again);
    assert_eq!(uploads.file_size(b"2026/11/photo-1.jpg"), Some(None));
}

#[test]
fn a_folder_that_leads_nowhere_is_refused_by_a_put_too() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = Local::new(dir.path().to_path_buf());
    assert!(matches!(
        uploads.put("../out", "a.jpg", b"x", false),
        Err(Fault::Folder)
    ));
    assert!(matches!(uploads.names("../out"), Err(Fault::Folder)));
}

#[test]
fn a_size_leaves_the_metadata_only_by_its_file_name() {
    let text = |bytes: &[u8]| Value::String(bytes.to_vec());
    let name = |bytes: &[u8]| Key::String(bytes.to_vec());
    let size = |file: &[u8]| Value::Array(vec![(name(b"file"), text(file))]);
    let sizes = Value::Array(vec![
        (name(b"thumbnail"), size(b"a.jpg")),
        (name(b"medium"), size(b"b.jpg")),
        (name(b"odd"), Value::Int(2)),
    ]);
    let mut meta = Value::Array(vec![
        (name(b"width"), Value::Int(1)),
        (name(b"sizes"), sizes),
    ]);
    leave_out(&mut meta, "a.jpg");
    let Value::Array(entries) = &meta else {
        panic!("an array");
    };
    let Value::Array(left) = &entries[1].1 else {
        panic!("sizes");
    };
    let keys: Vec<&Key> = left.iter().map(|(key, _)| key).collect();
    assert_eq!(keys, [&name(b"medium"), &name(b"odd")]);
    // What is not the shape of metadata stays as it is.
    let mut other = Value::Int(3);
    leave_out(&mut other, "a.jpg");
    without_copy(&mut other, &meta);
    assert_eq!(other, Value::Int(3));
}

#[test]
fn a_folder_names_itself_as_the_base_directory() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    assert_eq!(
        uploads.basedir(),
        dir.path().to_string_lossy().as_bytes().to_vec()
    );
}

/// An edit of an image kept in a real store reads it from there and writes
/// the edited one beside it, numbered past an earlier edit.
#[tokio::test(flavor = "multi_thread")]
async fn a_real_bucket_keeps_edited_images() {
    hyscribe_storage::minio::with_minio(|| {
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(edited_in_bucket())
        });
    });
}

async fn edited_in_bucket() {
    let name = format!(
        "edit-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().unwrap().as_millis()
    );
    let client = Arc::new(hyscribe_storage::minio::bucket(&name));
    let mut config = bucket_config(None);
    config.name = name;
    let uploads = Uploads::bucket(client, &config, 1 << 20, ImageLimits::default());
    let site = Arc::new(site_with(&[]).await.with_uploads(uploads));
    let uploads = site.uploads.clone().unwrap();
    let time = ("2026-11-17 00:00:00", WHO);
    let handled = uploads
        .handle(&site, sent("photo.jpg", corpus("photo.jpg")), time, false)
        .unwrap();
    let edit = hyscribe_rest::Edit {
        id: 5,
        modifiers: vec![hyscribe_rest::Modifier::Rotate { angle: 90.0 }],
        title: None,
        caption: None,
        description: None,
        alt_text: None,
        post: None,
        file: handled.file.clone(),
        original: Default::default(),
        alt: Vec::new(),
        meta: Value::Null,
        root: 0,
    };
    let first = uploads.edited(&site, &edit, time).unwrap();
    assert_eq!(first.handled.file, "2026/11/photo-edited.jpg");
    let second = uploads.edited(&site, &edit, time).unwrap();
    assert_eq!(second.handled.file, "2026/11/photo-edited-1.jpg");
    for file in [&first.handled.file, &second.handled.file] {
        let bytes = uploads.store.read(file, 1 << 20).unwrap();
        let size = hyscribe_image::header::getimagesize(&bytes).unwrap();
        assert_eq!((size.width, size.height), (480, 640));
    }
}

/// The scheduled delete's files go from the folder and from the bucket once
/// its action commits, and stay when it does not.
#[test]
fn the_scheduled_delete_removes_its_files_after_the_commit() {
    use hyscribe_write::cron::Files;
    let pair = |file: &str, folder: &str| (file.as_bytes().to_vec(), folder.as_bytes().to_vec());
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("2026/05")).unwrap();
    std::fs::write(dir.path().join("2026/05/a.png"), b"abc").unwrap();
    let folder = CronFiles::new(Arc::new(uploads(dir.path())));
    folder.keep(vec![pair("2026/05/a.png", "2026/05")]);
    folder.settle(false);
    assert!(dir.path().join("2026/05/a.png").exists());
    // What a failed action kept is forgotten, not deleted by the next one.
    folder.settle(true);
    assert!(dir.path().join("2026/05/a.png").exists());
    folder.keep(vec![pair("2026/05/a.png", "2026/05")]);
    folder.settle(true);
    assert!(!dir.path().join("2026/05/a.png").exists());
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    store.insert("site/uploads/2026/05/a.png", b"abc");
    let bucket = CronFiles::new(Arc::new(in_bucket(&store, None)));
    bucket.keep(vec![pair("2026/05/a.png", "2026/05")]);
    bucket.settle(false);
    assert_eq!(store.objects().len(), 1);
    bucket.keep(vec![pair("2026/05/a.png", "2026/05")]);
    bucket.settle(true);
    assert!(store.objects().is_empty());
    // A poisoned lock does not stop the files from going.
    let poisoned = Arc::new(CronFiles::new(Arc::new(uploads(dir.path()))));
    let held = Arc::clone(&poisoned);
    let _ = std::thread::spawn(move || {
        let _guard = held.kept();
        panic!("poisoned");
    })
    .join();
    poisoned.keep(vec![pair("2026/05/none.png", "2026/05")]);
    poisoned.settle(true);
}

/// `$_FILES`' array of a file as a filter answers it.
fn file_array(name: &[u8], kind: &[u8], error: Value) -> Value {
    let text = |key: &str, value: &[u8]| (Key::String(key.into()), Value::String(value.to_vec()));
    Value::Array(vec![
        text("name", name),
        text("type", kind),
        text("tmp_name", b""),
        (Key::String(b"error".to_vec()), error),
        (Key::String(b"size".to_vec()), Value::Int(3)),
    ])
}

/// A prefilter run with `answer` for `hook` over `file`: what it left.
fn prefiltered(hook: &str, answer: Value, file: Sent) -> Sent {
    let answers = [(hook, answer)];
    let run = || match hook {
        "wp_handle_upload_prefilter" => NoHooks.wp_handle_upload_prefilter(file),
        _ => NoHooks.wp_handle_sideload_prefilter(file),
    };
    hyscribe_testkit::hooks::recorded(&answers, run).0
}

/// `wp_handle_upload_prefilter` and `wp_handle_sideload_prefilter` run
/// over `$_FILES`' array of the file, and what the filters answer is
/// taken as `_wp_handle_upload()` takes it: a name and type changed, a
/// message in `error` or a code above 0 refusing the file.
#[test]
fn the_prefilters_run_over_the_file_array() {
    let bytes = corpus("small.jpg");
    let file = || {
        Sent::new(
            b"a.jpg".to_vec(),
            b"image/jpeg".to_vec(),
            bytes.clone(),
            1 << 20,
        )
    };
    let ok = || Value::Int(0);
    let over_again = || Sent::new(b"a.jpg".to_vec(), Vec::new(), corpus("small.jpg"), 4);
    let upload = "wp_handle_upload_prefilter";
    // Nothing attached, or an answer unchanged: the file as it was.
    let (kept, fired) =
        hyscribe_testkit::hooks::recorded(&[], || NoHooks.wp_handle_upload_prefilter(file()));
    assert_eq!(kept.name, b"a.jpg");
    assert!(kept.error.is_none());
    assert_eq!(kept.bytes, bytes);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].0, upload);
    let Value::Array(mut given) = file_array(b"a.jpg", b"image/jpeg", ok()) else {
        unreachable!()
    };
    given[4].1 = Value::Int(i64::try_from(bytes.len()).unwrap());
    assert_eq!(fired[0].1, Value::Array(given));
    let (_, fired) =
        hyscribe_testkit::hooks::recorded(&[], || NoHooks.wp_handle_sideload_prefilter(file()));
    assert_eq!(fired[0].0, "wp_handle_sideload_prefilter");
    // A file the host refused goes to the filters with the code PHP gives
    // it, or the message it carries.
    let error_of = |file: Sent| {
        let (_, fired) =
            hyscribe_testkit::hooks::recorded(&[], || NoHooks.wp_handle_upload_prefilter(file));
        let entries = fired[0].1.as_array().unwrap().to_vec();
        entries
            .into_iter()
            .find(|(key, _)| *key == Key::String(b"error".to_vec()))
            .unwrap()
            .1
    };
    let nameless = Sent::new(Vec::new(), Vec::new(), bytes.clone(), 1 << 20);
    assert_eq!(error_of(nameless), Value::Int(4));
    assert_eq!(error_of(over_again()), Value::Int(1));
    let custom = Sent {
        error: Some("Custom.".into()),
        ..file()
    };
    assert_eq!(error_of(custom), Value::String(b"Custom.".to_vec()));
    // A name and a type changed, on either hook.
    for hook in [upload, "wp_handle_sideload_prefilter"] {
        let changed = prefiltered(hook, file_array(b"b.png", b"image/png", ok()), file());
        assert_eq!(changed.name, b"b.png", "{hook}");
        assert_eq!(changed.kind, b"image/png", "{hook}");
        assert!(changed.error.is_none());
        assert_eq!(changed.bytes, bytes);
    }
    // An error: a message, a code of PHP's list, a numeric string for a
    // code, the empty ones that let it through, and what is not taken.
    let message = |error: Value| {
        prefiltered(upload, file_array(b"a.jpg", b"image/jpeg", error), file()).error
    };
    let text = |text: &str| Value::String(text.into());
    assert_eq!(
        message(text("Not for this role.")).as_deref(),
        Some("Not for this role.")
    );
    assert_eq!(message(Value::Int(1)).as_deref(), Some(TOO_LARGE));
    assert_eq!(message(text("4")).as_deref(), Some(NO_FILE));
    let codes = [
        (
            2,
            "The uploaded file exceeds the MAX_FILE_SIZE directive that was specified in the HTML form.",
        ),
        (3, "The uploaded file was only partially uploaded."),
        (5, ""),
        (6, "Missing a temporary folder."),
        (7, "Failed to write file to disk."),
        (8, "File upload stopped by extension."),
        (9, ""),
    ];
    for (code, expected) in codes {
        assert_eq!(
            message(Value::Int(code)).as_deref(),
            Some(expected),
            "{code}"
        );
    }
    for none in [
        Value::Int(0),
        Value::Int(-1),
        text(""),
        text("0"),
        Value::Bool(false),
        Value::Null,
    ] {
        assert_eq!(message(none.clone()), None, "{none:?}");
    }
    // A file the host refused stays refused when the filter leaves it be.
    let over = Sent::new(b"a.jpg".to_vec(), Vec::new(), bytes.clone(), 4);
    let left = prefiltered(upload, file_array(b"a.jpg", b"", Value::Int(1)), over);
    assert_eq!(left.error.as_deref(), Some(TOO_LARGE));
    // A filter that clears the error lets the file through; one that
    // answers what means nothing leaves the host's error be, as does an
    // answer without the entry.
    for clear in [Value::Int(0), Value::Bool(false), Value::Null, text("")] {
        let left = prefiltered(upload, file_array(b"a.jpg", b"", clear), over_again());
        assert_eq!(left.error, None);
    }
    let left = prefiltered(
        upload,
        file_array(b"a.jpg", b"", Value::Bool(true)),
        over_again(),
    );
    assert_eq!(left.error.as_deref(), Some(TOO_LARGE));
    let bare = Value::Array(vec![(Key::String(b"size".to_vec()), Value::Int(0))]);
    let left = prefiltered(upload, bare, over_again());
    assert_eq!(
        (left.name.as_slice(), left.error.as_deref()),
        (&b"a.jpg"[..], Some(TOO_LARGE))
    );
    // An answer that is not an array is not taken.
    let left = prefiltered(upload, Value::Int(1), file());
    assert_eq!(left.name, b"a.jpg");
    assert!(left.error.is_none());
}

/// A file a prefilter did not run to its end on is refused, whatever name it
/// was left with; an error it has already is the one shown.
#[test]
fn a_file_its_prefilter_did_not_check_is_refused() {
    let hook = "wp_handle_upload_prefilter";
    let left = |answer: Option<Value>, error: Option<&str>| {
        let file = Sent {
            name: b"a.jpg".to_vec(),
            kind: b"image/jpeg".to_vec(),
            error: error.map(Into::into),
            bytes: corpus("small.jpg"),
        };
        let checks = hyscribe_testkit::hooks::unrun(&[hook], answer);
        let run = || NoHooks.wp_handle_upload_prefilter(file);
        hyscribe_model::hooks::scoped(&checks, run).error
    };
    assert_eq!(left(None, None).as_deref(), Some(NOT_CHECKED));
    assert_eq!(left(None, Some(TOO_LARGE)).as_deref(), Some(TOO_LARGE));
    let ok = file_array(b"b.jpg", b"image/jpeg", Value::Int(0));
    assert_eq!(left(Some(ok), None).as_deref(), Some(NOT_CHECKED));
    let own = file_array(b"b.jpg", b"", Value::String(b"No.".to_vec()));
    assert_eq!(left(Some(own), None).as_deref(), Some("No."));
}

/// A filter that stops the upload stops it through `handle()`.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_prefilter_error_refuses_the_upload() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let site = site_with(&[]).await;
    let answer = file_array(
        b"a.jpg",
        b"image/jpeg",
        Value::String(b"Not today.".to_vec()),
    );
    let file = sent("a.jpg", corpus("small.jpg"));
    let time = ("2026-11-17 00:00:00", WHO);
    let answers = [("wp_handle_upload_prefilter", answer)];
    let (refused, _) =
        hyscribe_testkit::hooks::recorded(&answers, || uploads.handle(&site, file, time, false));
    assert_eq!(refused.unwrap_err(), Refused::Message("Not today.".into()));
    assert!(std::fs::read_dir(dir.path()).unwrap().next().is_none());
}

/// `upload-handled.tsv` (`reference/upload-handled/golden.sh`), where a
/// callback in PHP moves or deletes the file itself.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_handled_file_is_named_and_refused_as_in_php() {
    use hyscribe_phpser::json_decode;
    let site = site_with(&[]).await;
    let golden = include_str!("../../tests/golden/upload-handled.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [state, given, left, files, media] = fields.try_into().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let uploads = uploads(dir.path());
        let base = uploads.store.basedir();
        let base = String::from_utf8(base).unwrap();
        let url = "http://127.0.0.1:8081/wp-content/uploads";
        let read = |json: &str| {
            let json = json.replace("%dir%", &base).replace("%url%", url);
            json_decode(json.as_bytes()).unwrap()
        };
        let left = read(left);
        let file = sent("Beach day.jpg", corpus("small.jpg"));
        let time = ("2026-05-17 00:00:00", WHO);
        let answers = [("wp_handle_upload", left.clone())];
        let (handled, fired) =
            hyscribe_testkit::hooks::recorded(&answers, || uploads.handle(&site, file, time, true));
        let (_, value, args) = fired
            .iter()
            .find(|(hook, ..)| hook == "wp_handle_upload")
            .unwrap();
        let asked = Value::Array(vec![
            (Key::Int(0), value.clone()),
            (Key::Int(1), args[0].clone()),
        ]);
        assert_eq!(asked, read(given), "{state}");
        let text = |name: &str| {
            let text = left.get_str(name).and_then(Value::as_bytes);
            text.map(|text| String::from_utf8(text.to_vec()).unwrap())
        };
        match handled {
            Ok(handled) => {
                let kept = format!("{base}/{}", handled.file);
                assert_eq!(Some(kept), text("file"), "{state}");
                let url = String::from_utf8(handled.url).unwrap();
                assert_eq!(Some(url), text("url"), "{state}");
                assert_eq!(Some(handled.mime), text("type"), "{state}");
                assert_eq!(handled.name, b"Beach day.jpg", "{state}");
                let stored = std::fs::read(dir.path().join(&handled.file)).unwrap();
                assert_eq!(stored, corpus("small.jpg"), "{state}");
            }
            Err(refused) => {
                let error = text("error").unwrap();
                assert!(media.ends_with(&format!(",\"{error}\"]")), "{media}");
                assert_eq!(refused, Refused::Message(error), "{state}");
            }
        }
        let folder = dir.path().join("2026/05");
        let names: Vec<(Key, Value)> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_encoded_bytes())
            .enumerate()
            .map(|(at, name)| (Key::Int(at as i64), Value::String(name)))
            .collect();
        assert_eq!(Value::Array(names), read(files), "{state}");
        seen += 1;
    }
    assert_eq!(seen, 4);
}

/// A name the bytes may not have leaves the file as it was, one that is
/// taken is numbered, and an unsafe one sanitized.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_handled_file_keeps_to_what_its_bytes_are() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let base = String::from_utf8(uploads.store.basedir()).unwrap();
    let handle = |site: &Site, folder: &str, name: &str| {
        let pair =
            |key: &str, value: String| (Key::String(key.into()), Value::String(value.into()));
        let slash = if folder.is_empty() { "" } else { "/" };
        let answer = Value::Array(vec![
            pair("file", format!("{base}/{folder}{slash}{name}")),
            pair("url", "http://elsewhere.test/x.html".into()),
            pair("type", "text/html".into()),
        ]);
        let file = sent("a.jpg", corpus("small.jpg"));
        let time = ("2026-05-17 00:00:00", WHO);
        let answers = [("wp_handle_upload", answer)];
        let run = || uploads.handle_in(site, file, time, (false, Some(folder)));
        let (handled, fired) = hyscribe_testkit::hooks::recorded(&answers, run);
        let (_, _, args) = fired
            .iter()
            .find(|(hook, ..)| hook == "wp_handle_upload")
            .unwrap();
        assert_eq!(args[0], Value::String(b"upload".to_vec()));
        let handled = handled.unwrap();
        assert_eq!(handled.mime, "image/jpeg");
        let url = String::from_utf8(handled.url).unwrap();
        assert!(
            url.ends_with(&format!("/uploads/{}", handled.file)),
            "{url}"
        );
        assert!(dir.path().join(&handled.file).is_file());
        handled.file
    };
    let site = site_with(&[]).await;
    for (folder, name, kept) in [
        ("logs", "b.jpg", "logs/b.jpg"),
        ("logs", "b.jpg", "logs/b-1.jpg"),
        ("logs", "C d.jpg", "logs/C-d.jpg"),
        ("logs", "page.html", "logs/a.jpg"),
        ("logs", "page.php", "logs/a-1.jpg"),
        ("logs", "picture.svg", "logs/a-2.jpg"),
        ("logs", "picture.png", "logs/a-3.jpg"),
        ("logs", "", "logs/a-4.jpg"),
        ("", "top.jpg", "top.jpg"),
    ] {
        assert_eq!(handle(&site, folder, name), kept, "{name}");
    }
    // A plain text file renamed to another allowed text type takes that type.
    let answer = Value::Array(vec![(
        Key::String(b"file".to_vec()),
        Value::String(format!("{base}/logs/table.csv").into_bytes()),
    )]);
    let file = sent("notes.txt", Bytes::from_static(b"Plain notes."));
    let time = ("2026-05-17 00:00:00", WHO);
    let (csv, _) = hyscribe_testkit::hooks::recorded(&[("wp_handle_upload", answer)], || {
        uploads.handle_in(&site, file, time, (false, Some("logs")))
    });
    let csv = csv.unwrap();
    assert_eq!(
        (csv.file.as_str(), csv.mime.as_str()),
        ("logs/table.csv", "text/csv")
    );
    // A file no one can write anew stays as it was written.
    use std::os::unix::fs::PermissionsExt as _;
    let handled = Handled {
        file: "logs/b.jpg".into(),
        url: b"http://x.test/logs/b.jpg".to_vec(),
        mime: "image/jpeg".into(),
        name: b"b.jpg".to_vec(),
        bytes: corpus("small.jpg"),
    };
    let locked = |mode: u32| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(dir.path().join("logs"), mode).unwrap();
    };
    for mode in [0o500, 0o300] {
        locked(mode);
        let kept = uploads.renamed(handled.clone(), "z.jpg", WHO);
        locked(0o755);
        assert_eq!(kept.file, "logs/b.jpg", "{mode:o}");
        assert!(!dir.path().join("logs/z.jpg").exists());
    }
}

/// `upload_size_limit` over `wp_max_upload_size()`'s three numbers, and an
/// extension can lower the limit but never raise it past `UPLOAD_MAX_SIZE`.
#[test]
fn upload_size_limit_lowers_the_limit_only() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let max = 1_i64 << 20;
    let (kept, fired) = hyscribe_testkit::hooks::recorded(&[], || uploads.max_size());
    assert_eq!(kept, 1 << 20);
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].0, "upload_size_limit");
    assert_eq!(fired[0].1, Value::Int(max));
    assert_eq!(fired[0].2, vec![Value::Int(max), Value::Int(max)]);
    let answered = |answer: Value| {
        hyscribe_testkit::hooks::recorded(&[("upload_size_limit", answer)], || uploads.max_size()).0
    };
    assert_eq!(answered(Value::Int(1000)), 1000);
    assert_eq!(answered(Value::Int(0)), 0);
    assert_eq!(answered(Value::Int(max)), 1 << 20);
    assert_eq!(answered(Value::Int(max + 1)), 1 << 20);
    assert_eq!(answered(Value::Int(i64::MAX)), 1 << 20);
    assert_eq!(answered(Value::Int(-5)), 0);
    assert_eq!(answered(Value::String(b"5".to_vec())), 1 << 20);
    // Nothing attached: the number as configured.
    assert_eq!(uploads.max_size(), 1 << 20);
}

/// A personal data export goes into a folder of its own beside the
/// uploads, or in the one kept for it when a bucket has the uploads, over
/// an earlier one of its name; never outside it.
#[test]
fn personal_data_exports_are_kept_on_this_machine() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(hyscribe_storage::memory::Memory::new());
    let kept = in_bucket(&store, None);
    let folder = "Unable to create personal data export folder.";
    assert_eq!(kept.keep_export("a.zip", b"one"), Err(folder));
    let place = dir.path().join("kept");
    let kept = kept.with_exports_in(place.clone());
    let own = dir.path().join("own");
    for (uploads, place) in [(kept, place), (uploads(&own), own)] {
        assert_eq!(uploads.keep_export("a.zip", b"one"), Ok(()));
        assert_eq!(uploads.keep_export("a.zip", b"two"), Ok(()));
        let place = place.join("wp-personal-data-exports");
        assert_eq!(std::fs::read(place.join("a.zip")).unwrap(), b"two");
        let index = std::fs::read(place.join("index.php")).unwrap();
        assert_eq!(index, b"<?php\n// Silence is golden.\n");
        std::fs::write(place.join("index.php"), "kept").unwrap();
        let writing = "Unable to open personal data export file (archive) for writing.";
        assert_eq!(uploads.keep_export("../b.zip", b""), Err(writing));
        assert_eq!(std::fs::read(place.join("index.php")).unwrap(), b"kept");
    }
    assert!(store.objects().is_empty());
}

/// An exports folder that is a file, or whose `index.php` cannot be made,
/// takes no export.
#[test]
fn an_exports_folder_that_cannot_be_kept_takes_no_export() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = uploads(dir.path());
    let place = dir.path().join("wp-personal-data-exports");
    std::fs::write(&place, "").unwrap();
    let folder = "Unable to create personal data export folder.";
    assert_eq!(uploads.keep_export("a.zip", b""), Err(folder));
    std::fs::remove_file(&place).unwrap();
    std::fs::create_dir_all(place.join("index.php")).unwrap();
    let index = "Unable to protect personal data export folder from browsing.";
    assert_eq!(uploads.keep_export("a.zip", b""), Err(index));
    assert!(!place.join("a.zip").exists());
}

/// A file is read below the uploads folder only: neither `..` in an
/// attachment's stored path nor a link leads the image editor out of it.
#[cfg(unix)]
#[test]
fn a_read_stays_below_the_uploads() {
    let dir = tempfile::tempdir().unwrap();
    let uploads = dir.path().join("uploads");
    std::fs::create_dir_all(uploads.join("2026/12")).unwrap();
    std::fs::write(dir.path().join("secret.jpg"), b"secret").unwrap();
    std::fs::write(uploads.join("2026/12/photo.jpg"), b"photo").unwrap();
    std::os::unix::fs::symlink(dir.path().join("secret.jpg"), uploads.join("link.jpg")).unwrap();
    std::os::unix::fs::symlink(dir.path(), uploads.join("out")).unwrap();
    let local = Local::new(uploads);
    let read = |file: &str| Store::read(&local, file, 3);
    assert_eq!(read("2026/12/photo.jpg").as_deref(), Some(&b"pho"[..]));
    for escape in [
        "../secret.jpg",
        "2026/12/../../../secret.jpg",
        "link.jpg",
        "out/secret.jpg",
        "2026/12",
    ] {
        assert_eq!(read(escape), None, "{escape}");
    }
    assert!(read_plain(&dir.path().join("none.txt"), 3).is_none());
}

impl Uploads {
    /// [`Uploads::generate_with`] with `site`'s own sizes.
    pub(crate) fn generate(
        &self,
        site: &Site,
        handled: &Handled,
        id: u64,
    ) -> Result<Generated, Refused> {
        let option = |name: &str| site.raw_option(name).to_vec();
        self.generate_with(sized(&option, &site.added_image_sizes()), handled, id)
    }
}
