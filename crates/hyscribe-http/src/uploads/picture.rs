// SPDX-License-Identifier: AGPL-3.0-or-later

//! The pictures an extension edits: read from the uploads, never through a
//! link, their steps made on the image pool, and written as new uploads.

use std::io::Read as _;
use std::time::Instant;

use hyscribe_image::edit::Edited;
use hyscribe_image::header::{getimagesize, image_type};
use hyscribe_image::meta::wp_read_image_metadata;
use hyscribe_image::steps::{Step, Stop, run};
use hyscribe_image::upload::wp_check_filetype;

use super::{Handled, Place, Uploads, Who, private, serve, stays};

/// Whether `name` is a file name with an extension of the type of the
/// picture `bytes`: no picture is saved as another type.
pub(crate) fn names_type_of(name: &str, bytes: &[u8]) -> bool {
    let base = name.rsplit('/').next().unwrap_or_default();
    let named = wp_check_filetype(base, false).map(|(_, kind)| kind);
    named.is_some() && named == image_type(bytes).map(|kind| kind.mime())
}

impl Uploads {
    /// The bytes of the picture `file` within the uploads folder, one past
    /// the image byte limit at most, which tells the editor it is over.
    /// `None` for a file that is not there, and for one no visitor is
    /// served: hidden, a personal data export or, unless it is the
    /// extension's `own`, in a folder kept from the web. An `own` file is in
    /// the folder of the installation, as those the extension places are.
    pub(crate) fn picture(&self, file: &str, own: bool) -> Option<Vec<u8>> {
        if private(file) || !file.split('/').all(stays) {
            return None;
        }
        let limit = self.limits.bytes.saturating_add(1);
        match &self.place {
            Place::Folder(local) => {
                if !own && serve::denied(local.dir(), file) {
                    return None;
                }
                let mut bytes = Vec::new();
                let read = local.open(file)?.file.take(limit).read_to_end(&mut bytes);
                read.ok().map(|_| bytes)
            }
            Place::Bucket(_) if own => None,
            Place::Bucket(_) => self.store.read(file, limit),
        }
    }

    /// `steps` made on the picture `bytes` on the image pool, none begun
    /// once it is `until`, and the size they leave.
    pub(crate) fn stepped(
        &self,
        bytes: Vec<u8>,
        steps: Vec<Step>,
        until: Instant,
    ) -> Result<(Edited, (u32, u32)), Stop> {
        self.worked(move |limits, hooks| run(&bytes, &steps, limits, hooks, until))
            .unwrap_or(Err(Stop::Error("invalid_image")))
    }

    /// The picture `edited` written as `name`, made unique, in the uploads
    /// folder of the month `time`, under the options `option` reads.
    pub(crate) fn write_picture(
        &self,
        option: &dyn Fn(&str) -> Vec<u8>,
        (time, name): (&str, &str),
        edited: Edited,
    ) -> Result<Handled, String> {
        if self.elsewhere(option) {
            return Err("only the default uploads folder is served".into());
        }
        // Metadata PHP reads in ways not ported would leave the attachment
        // without its own, so nothing is written.
        let read = getimagesize(&edited.bytes).is_some_and(|size| {
            wp_read_image_metadata(&edited.bytes, &size, &super::site_text(option)).is_ok()
        });
        if !read {
            return Err("the picture's metadata is not served by this host yet".into());
        }
        let nobody = Who {
            unfiltered_html: false,
            unfiltered_upload: false,
        };
        let written = self.write_file(option, (time, None), name.as_bytes(), &edited.bytes, nobody);
        let (file, url) = written.map_err(|_| format!("{name} was not written"))?;
        Ok(Handled {
            file,
            url,
            mime: edited.mime.into(),
            name: name.as_bytes().to_vec(),
            bytes: edited.bytes.into(),
        })
    }
}

#[cfg(test)]
mod tests;
