// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A classic theme's templates (ADR 0023): askama's output tied to
//! WordPress's output rules. Values print through [`Esc`], `esc_html()`'s
//! behaviour written for the SDK; markup the host answers prints as it is
//! only as [`Html`]; and a page is bytes, not text: [`Html`]'s bytes are
//! kept aside behind markers and spliced back by [`render`].
//!
//! A port names the escaper in its `askama.toml`:
//!
//! ```toml
//! [[escaper]]
//! path = "::hyscribe_sdk::page::Esc"
//! extensions = ["html"]
//! ```

use alloc::string::String;
use alloc::string::ToString;
use alloc::vec::Vec;
use core::any::Any;
use core::cell::RefCell;
use core::fmt::{self, Write};

use askama::filters::Safe;

use crate::format::esc_html as escape;

/// Opens a marker; the index of the bytes kept aside follows, then
/// [`CLOSE`]. With no index between them it stands for itself.
const OPEN: char = '\u{E000}';
/// Closes a marker.
const CLOSE: char = '\u{E001}';
/// The name the kept bytes go by among the render's values.
const KEPT: &str = "hyscribe_kept";

type Kept = RefCell<Vec<Vec<u8>>>;

/// Markup printed as it is, as the host's template tags answer it.
pub type Html = Safe<Raw>;

/// The bytes of an [`Html`]: only the SDK makes one.
pub struct Raw(Vec<u8>);

/// A template tag that prints markup (`wp_head`, `the_content`,
/// `wp_nav_menu`): what the host printed, as [`Html`].
pub fn print(name: &str, args: &[crate::Value]) -> Result<Html, crate::SdkError> {
    crate::template::print(name, args).map(|bytes| Safe(Raw(bytes)))
}

impl Raw {
    /// Whether the host printed nothing, as PHP's `if ( $markup )` tests
    /// what a tag answered.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Never shown as text: a filter that takes text gets a marker character
/// standing for itself. Markup is only written into a render, kept aside.
impl fmt::Display for Raw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{OPEN}{CLOSE}")
    }
}

impl askama::FastWritable for Raw {
    fn write_into(
        &self,
        dest: &mut dyn fmt::Write,
        values: &dyn askama::Values,
    ) -> askama::Result<()> {
        let kept = askama::get_value::<Kept>(values, KEPT)?;
        let mut kept = kept.borrow_mut();
        kept.push(self.0.clone());
        write!(dest, "{OPEN}{}{CLOSE}", kept.len() - 1).map_err(askama::Error::from)
    }
}

/// Text the host answered, printed through the escaper: nothing when it
/// is not UTF-8, as `esc_html()` prints nothing for it.
pub struct Text(pub Vec<u8>);

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(core::str::from_utf8(&self.0).unwrap_or_default())
    }
}

/// The escaper of a port's templates: `esc_html()`, and a marker
/// character in a value stands for itself, so no value makes a marker.
#[derive(Clone, Copy, Debug)]
pub struct Esc;

impl askama::filters::Escaper for Esc {
    fn write_escaped_str<W: Write>(&self, mut dest: W, string: &str) -> fmt::Result {
        dest.write_str(&escape(string).replace(OPEN, "\u{E000}\u{E001}"))
    }
}

/// Renders `template` into the bytes of the page.
pub fn render<T: askama::Template + ?Sized>(template: &T) -> Result<Vec<u8>, String> {
    let kept: Kept = RefCell::new(Vec::new());
    let values: [(&str, &dyn Any); 1] = [(KEPT, &kept)];
    finish(template.render_with_values(&values), &kept)
}

/// The rendered page spliced, or why it failed to render.
fn finish(out: askama::Result<String>, kept: &Kept) -> Result<Vec<u8>, String> {
    splice(out.as_deref().map_err(ToString::to_string)?, &kept.borrow())
}

/// The render `out` with each marker replaced by the bytes kept aside.
pub fn splice(out: &str, kept: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(out.len());
    let mut chars = out.chars();
    while let Some(c) = chars.next() {
        if c != OPEN {
            bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            continue;
        }
        let mut index: Option<usize> = None;
        loop {
            match chars.next() {
                Some(CLOSE) => break,
                Some(digit @ '0'..='9') => {
                    let value = digit as usize - '0' as usize;
                    let n = index.unwrap_or(0).checked_mul(10);
                    index = Some(
                        n.and_then(|n| n.checked_add(value))
                            .ok_or("marker past the kept bytes")?,
                    );
                }
                _ => return Err("a marker not closed".into()),
            }
        }
        match index {
            None => bytes.extend_from_slice(OPEN.encode_utf8(&mut [0; 4]).as_bytes()),
            Some(at) => bytes.extend_from_slice(kept.get(at).ok_or("marker past the kept bytes")?),
        }
    }
    Ok(bytes)
}

/// `esc_html( $text )`: nothing for text that is not UTF-8.
pub fn esc_html(text: &[u8]) -> Vec<u8> {
    core::str::from_utf8(text).map_or_else(|_| Vec::new(), |text| escape(text).into_bytes())
}

/// Checks a port's sources against what would print markup unescaped
/// outside [`Html`]: askama's `safe` filter in `templates/`, a marker
/// character there, and in `src/` askama's `Safe`, `HtmlSafe` and
/// `MaybeSafe` or a template's own `escape`. A port's tests call it.
#[cfg(not(target_arch = "wasm32"))]
pub fn check_port(root: &std::path::Path) -> Result<(), String> {
    let refused: [(&str, &[&str]); 2] = [
        (
            "templates",
            &["|safe", "filtersafe", "\u{E000}", "\u{E001}"],
        ),
        ("src", &["Safe(", "HtmlSafe", "MaybeSafe", "escape="]),
    ];
    for (folder, words) in refused {
        let mut files = Vec::new();
        collect(&root.join(folder), &mut files).map_err(|err| format!("{folder}: {err}"))?;
        for file in files {
            let text = std::fs::read_to_string(&file)
                .map_err(|err| format!("{}: {err}", file.display()))?;
            let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            if let Some(word) = words.iter().find(|word| squeezed.contains(*word)) {
                return Err(format!("{}: {word:?} is refused in a port", file.display()));
            }
        }
    }
    Ok(())
}

/// Every file under `dir`.
#[cfg(not(target_arch = "wasm32"))]
fn collect(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) -> std::io::Result<()> {
    // A folder that cannot be listed fails; an entry the listing fails on
    // midway is left out.
    let entries = std::fs::read_dir(dir)?.filter_map(Result::ok);
    let paths: Vec<std::path::PathBuf> = entries.map(|entry| entry.path()).collect();
    let (dirs, plain): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| path.is_dir());
    files.extend(plain);
    dirs.iter().try_for_each(|dir| collect(dir, files))
}

#[cfg(test)]
mod tests;
