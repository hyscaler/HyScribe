// SPDX-License-Identifier: AGPL-3.0-or-later

//! The image editor, shaped like `WP_Image_Editor_Imagick` (ADR 0015):
//! loaded from a file's bytes, then `resize()`, `crop()`, `rotate()`,
//! `flip()`, `maybe_exif_rotate()`, `save()` and `make_subsize()` as
//! WordPress calls them. Files are named, not written: a save gives the
//! bytes and the path within the uploads folder, for the caller to write.

use crate::codec::{self, Error, Kept, Limits};
use crate::header::{ImageType, image_type};
use crate::hooks::Hooks;
use crate::pixels::Pixels;
use crate::subsizes::{Crop, SubSize, image_resize_dimensions};

/// A file the editor made: `_save()`'s answer, with its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// `path`: within the uploads folder.
    pub path: String,
    /// `file`: the base name, after `image_make_intermediate_size`.
    pub file: String,
    /// `width`.
    pub width: u32,
    /// `height`.
    pub height: u32,
    /// `mime-type`.
    pub mime: &'static str,
    /// The file's bytes, whose length is `filesize`.
    pub bytes: Vec<u8>,
}

/// An image being edited.
pub struct Editor<'a> {
    pub(crate) image: Pixels,
    kept: Kept,
    /// The file's path within the uploads folder.
    file: String,
    mime: &'static str,
    quality: u8,
    hooks: &'a dyn Hooks,
}

/// `$dir/$name` of a path, the name without its extension, and the
/// extension.
fn parts(path: &str) -> (&str, &str, &str) {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    (dir, stem, ext)
}

impl<'a> Editor<'a> {
    /// `wp_get_image_editor( $file )`: the first frame of `bytes`, the
    /// file at `file` within the uploads folder, held to `limits`. A BMP is
    /// not edited yet, only given sizes ([`Editor::load_for_sizes`]).
    pub fn load(
        bytes: &[u8],
        file: &str,
        limits: &Limits,
        hooks: &'a dyn Hooks,
    ) -> Result<Editor<'a>, Error> {
        match image_type(bytes) {
            Some(ImageType::Bmp) => Err(Error::Undecodable),
            _ => Editor::load_for_sizes(bytes, file, limits, hooks),
        }
    }

    /// [`Editor::load`] for the sizes of an upload, which a BMP gets too:
    /// as BMP when its header is longer than a version 3 one, else as JPEG,
    /// as `WP_Image_Editor_Imagick` saves them.
    pub fn load_for_sizes(
        bytes: &[u8],
        file: &str,
        limits: &Limits,
        hooks: &'a dyn Hooks,
    ) -> Result<Editor<'a>, Error> {
        let kind = image_type(bytes).ok_or(Error::Undecodable)?;
        let decoded = codec::decode(bytes, kind, limits)?;
        let mime = match kind {
            ImageType::Bmp => crate::bmp::output_mime(bytes),
            _ => kind.mime(),
        };
        let mut editor = Editor {
            image: decoded.pixels,
            kept: decoded.kept,
            file: file.into(),
            mime,
            quality: 82,
            hooks,
        };
        editor.set_quality(editor.size());
        Ok(editor)
    }

    /// `get_size()`.
    pub fn size(&self) -> (u32, u32) {
        (self.image.width, self.image.height)
    }

    /// `set_quality( null, $dims )`: the default, 82, through
    /// `wp_editor_set_quality` and, for a JPEG, `jpeg_quality`; outside 0
    /// to 100 the default, and 0 is 1.
    fn set_quality(&mut self, size: (u32, u32)) {
        let mut quality = self.hooks.wp_editor_set_quality(82, self.mime, size);
        if self.mime == "image/jpeg" {
            quality = self.hooks.jpeg_quality(quality, "image_resize");
        }
        self.quality = u8::try_from(quality)
            .ok()
            .filter(|&q| q <= 100)
            .unwrap_or(82)
            .max(1);
    }

    /// `set_quality( $quality )`: 0 is 1; `false`, the quality left as it
    /// was, for one outside 0 to 100.
    pub(crate) fn give_quality(&mut self, quality: i32) -> bool {
        let given = u8::try_from(quality).ok().filter(|&q| q <= 100);
        if let Some(quality) = given {
            self.quality = quality.max(1);
        }
        given.is_some()
    }

    /// `thumbnail_image()`: point sampled to 5 times a big reduction, measured
    /// against `size`, then the triangle filter (a JPEG's unsharp mask changes no pixel).
    pub(crate) fn thumbnail(&mut self, (width, height): (u32, u32), size: (u32, u32)) {
        let ratio = f64::from(width) / f64::from(size.0) * (f64::from(height) / f64::from(size.1));
        if ratio < 0.111 && width > 25 && height > 25 {
            self.image = self.image.sample(width * 5, height * 5);
        }
        self.image = self.image.resize(width, height);
    }

    /// `resize( $max_w, $max_h, $crop )`; `false` where
    /// `image_resize_dimensions()` gives no size.
    pub fn resize(&mut self, max_w: u32, max_h: u32, crop: &Crop) -> bool {
        let size = self.size();
        if size == (max_w, max_h) {
            return true;
        }
        let Some(dims) = image_resize_dimensions(size, (max_w, max_h), crop) else {
            return false;
        };
        let [_, _, src_x, src_y, dst_w, dst_h, src_w, src_h] = dims;
        if *crop != Crop::No {
            self.crop((src_x, src_y, src_w, src_h), (dst_w, dst_h));
        } else {
            self.set_quality((dst_w, dst_h));
            self.thumbnail((dst_w, dst_h), size);
        }
        true
    }

    /// `crop( $src_x, $src_y, $src_w, $src_h )` as the edit route calls
    /// it, with no destination size: `cropImage()` alone, none of
    /// `crop()`'s resize, the rectangle kept within the image.
    pub fn trim(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.image = self.image.crop(x, y, width, height);
    }

    /// `crop( $src_x, $src_y, $src_w, $src_h, $dst_w, $dst_h )`.
    pub fn crop(&mut self, (x, y, width, height): (u32, u32, u32, u32), target: (u32, u32)) {
        let size = self.size();
        self.image = self.image.crop(x, y, width, height);
        let target = (
            if target.0 == 0 { width } else { target.0 },
            if target.1 == 0 { height } else { target.1 },
        );
        self.thumbnail(target, size);
    }

    /// `rotate( $angle )`, counter-clockwise in quarter turns.
    pub fn rotate(&mut self, angle: u32) {
        let quarters = (angle / 90 % 4) as u8;
        self.image = self.image.rotate(4 - quarters);
    }

    /// `rotate( $angle )` by an angle that is no quarter turn, onto the
    /// canvas of `size` that [`crate::modifiers::resolve`] made for it:
    /// `degrees` is what Imagick is given, clockwise. The image has an
    /// alpha channel afterwards, and is no palette image.
    pub fn turn(&mut self, degrees: f64, size: (u32, u32)) {
        self.image = self.image.turn(degrees, size);
        self.kept.indexed = false;
    }

    /// A crop of a rectangle wholly before the first pixel: one transparent
    /// white pixel, with an alpha channel and no palette.
    pub fn blank(&mut self) {
        self.image = Pixels {
            width: 1,
            height: 1,
            channels: 4,
            data: vec![255, 255, 255, 0],
        };
        self.kept.indexed = false;
    }

    /// What Imagick makes of a crop whose selection is beside the image,
    /// then sized to `size`: a canvas of zeros, black for a JPEG and
    /// transparent black for a PNG. `false` for any other kind of image,
    /// and for a palette PNG, whose colour is the palette's.
    pub fn beside(&mut self, (width, height): (u32, u32)) -> bool {
        let channels = match (self.mime, self.kept.indexed) {
            ("image/jpeg", _) => 3,
            ("image/png", false) => 4,
            _ => return false,
        };
        let len = width as usize * height as usize * channels;
        self.image = Pixels {
            width,
            height,
            channels,
            data: vec![0; len],
        };
        true
    }

    /// `flip( $horz, $vert )`: `$horz` upside down, `$vert` left to right.
    pub fn flip(&mut self, horz: bool, vert: bool) {
        if horz {
            self.image = self.image.flip();
        }
        if vert {
            self.image = self.image.flop();
        }
    }

    /// `maybe_exif_rotate()` for a JPEG's EXIF `orientation`: whether the
    /// image was turned or mirrored.
    pub fn maybe_exif_rotate(&mut self, orientation: Option<u32>) -> bool {
        match orientation.filter(|_| self.mime == "image/jpeg") {
            Some(2) => self.flip(false, true),
            Some(3) => self.flip(true, true),
            Some(4) => self.flip(true, false),
            Some(5) => {
                self.rotate(90);
                self.flip(true, false);
            }
            Some(6) => self.rotate(270),
            Some(7) => {
                self.rotate(90);
                self.flip(false, true);
            }
            Some(8) => self.rotate(90),
            _ => return false,
        }
        true
    }

    /// `generate_filename( $suffix )`: the file's name with `-$suffix`,
    /// the size's `-WxH` without one, and the extension in lower case.
    pub fn generate_filename(&self, suffix: Option<&str>) -> String {
        let (dir, stem, ext) = parts(&self.file);
        let (width, height) = self.size();
        let suffix = suffix.map_or(format!("-{width}x{height}"), |s| match s {
            "" => String::new(),
            s => format!("-{s}"),
        });
        let dir = if dir.is_empty() {
            String::new()
        } else {
            format!("{dir}/")
        };
        self.in_output_format(format!("{dir}{stem}{suffix}.{}", ext.to_lowercase()))
    }

    /// The image as its type's file, at the editor's quality.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        codec::encode(&self.image, self.mime, self.quality, &self.kept)
    }

    /// `get_output_format()`'s file name: a JPEG made of another type's file
    /// (a BMP's) is saved with the extension `.jpg`. A name with none is left.
    fn in_output_format(&self, path: String) -> String {
        let (dir, stem, ext) = parts(&path);
        let jpeg = matches!(ext.to_lowercase().as_str(), "jpg" | "jpeg" | "jpe");
        if self.mime != "image/jpeg" || jpeg || ext.is_empty() {
            return path;
        }
        match dir.is_empty() {
            true => format!("{stem}.jpg"),
            false => format!("{dir}/{stem}.jpg"),
        }
    }

    /// The image's MIME type.
    pub fn mime(&self) -> &'static str {
        self.mime
    }

    /// `save( $filename )`, or `_save()` at the generated name.
    pub fn save(&self, path: Option<String>) -> Result<Saved, Error> {
        let path = path.unwrap_or_else(|| self.generate_filename(None));
        let path = self.in_output_format(path);
        let bytes = self.encode()?;
        let file = self.hooks.image_make_intermediate_size(path.clone());
        let file = file.rsplit('/').next().unwrap_or_default().to_string();
        let (width, height) = self.size();
        Ok(Saved {
            path,
            file,
            width,
            height,
            mime: self.mime,
            bytes,
        })
    }

    /// What `save()` does to the editor beyond writing: the file it wrote is
    /// the file, which the sizes made after it are named after.
    pub fn saved_as(&mut self, path: &str) {
        self.file = path.into();
    }

    /// `make_subsize( $size_data )`: the size saved from the image as it
    /// is, which stays as it was (its quality does not, as in PHP); `None`
    /// where it is the image's own size or no size comes of it.
    pub fn make_subsize(&mut self, size: &SubSize) -> Option<Result<Saved, Error>> {
        if self.size() == (size.width, size.height) {
            return None;
        }
        let image = self.image.clone();
        let saved = self
            .resize(size.width, size.height, &size.crop)
            .then(|| self.save(None));
        self.image = image;
        saved
    }
}

#[cfg(test)]
mod tests;
