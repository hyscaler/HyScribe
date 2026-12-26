// SPDX-License-Identifier: AGPL-3.0-or-later

//! The sizes a theme or an extension adds with `add_image_size()`, kept as
//! PHP keeps `$_wp_additional_image_sizes`: by name, in the order first
//! added, a later call of the same name replacing the earlier in its place.
//! Their number and their sides are bounded, as an upload makes each one.

use hyscribe_phpser::Value;

/// The most sizes a site adds beyond core's.
pub const MAX_ADDED: usize = 32;

/// The longest side of an added size, in pixels: themes give 9999 or more for
/// a side they leave open, and a size is never made larger than its image.
pub const MAX_SIDE: u32 = 99_999;

/// The longest name of an added size.
pub const MAX_NAME: usize = 64;

/// One `add_image_size( $name, $width, $height, $crop )`.
#[derive(Clone, Debug, PartialEq)]
pub struct AddedSize {
    /// The size's name.
    pub name: String,
    /// `absint( $width )`.
    pub width: u32,
    /// `absint( $height )`.
    pub height: u32,
    /// `$crop`: a boolean, or the two positions as a list.
    pub crop: Value,
}

/// Why a size is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The name is empty or longer than [`MAX_NAME`].
    Name,
    /// A side is longer than [`MAX_SIDE`].
    Side,
    /// The site already adds [`MAX_ADDED`] sizes.
    Count,
}

impl Refused {
    /// Why, for the extension that asked.
    pub fn why(self) -> &'static str {
        match self {
            Refused::Name => "an image size's name is 1 to 64 bytes",
            Refused::Side => "an image size's width and height are at most 99999",
            Refused::Count => "a site adds at most 32 image sizes",
        }
    }
}

/// `add_image_size()` into `sizes`: a size of a name core registers
/// replaces core's, as `wp_get_registered_image_subsizes()` takes an added
/// size over the media options.
pub fn add(sizes: &mut Vec<AddedSize>, size: AddedSize) -> Result<(), Refused> {
    if size.name.is_empty() || size.name.len() > MAX_NAME {
        return Err(Refused::Name);
    }
    if size.width > MAX_SIDE || size.height > MAX_SIDE {
        return Err(Refused::Side);
    }
    if let Some(known) = sizes.iter_mut().find(|known| known.name == size.name) {
        *known = size;
    } else if sizes.len() >= MAX_ADDED {
        return Err(Refused::Count);
    } else {
        sizes.push(size);
    }
    Ok(())
}

/// The size `name` as `wp_get_additional_image_sizes()` holds it.
pub fn find<'a>(sizes: &'a [AddedSize], name: &str) -> Option<&'a AddedSize> {
    sizes.iter().find(|size| size.name == name)
}

#[cfg(test)]
mod tests;
