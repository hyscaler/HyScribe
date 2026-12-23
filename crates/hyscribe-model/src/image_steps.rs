// SPDX-License-Identifier: AGPL-3.0-or-later

//! The calls of `WP_Image_Editor` an extension asks for, in order, as the
//! host hands them to the image code.

use hyscribe_phpser::Value;

/// One call on the editor.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// `resize( $max_w, $max_h, $crop )`, 0 for PHP's `null`.
    Resize {
        /// `$max_w`.
        width: u32,
        /// `$max_h`.
        height: u32,
        /// `$crop`: a boolean, or the two positions as a list.
        crop: Value,
    },
    /// `crop( $src_x, $src_y, $src_w, $src_h, $dst_w, $dst_h )`.
    Crop {
        /// `$src_x` and `$src_y`.
        from: (i32, i32),
        /// `$src_w` and `$src_h`.
        size: (i32, i32),
        /// `$dst_w` and `$dst_h`, 0 for PHP's `null`.
        to: (u32, u32),
    },
    /// `rotate( $angle )`, degrees counter-clockwise.
    Rotate(f64),
    /// `flip( $horz, $vert )`: upside down, and left to right.
    Flip(bool, bool),
    /// `set_quality( $quality )`.
    Quality(i32),
    /// `maybe_exif_rotate()`.
    ExifRotate,
}
