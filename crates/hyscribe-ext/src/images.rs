// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `images` interface (SDK 0.9): `WP_Image_Editor`'s calls checked
//! against the grant and bounded before the site makes them.

use std::time::Duration;

use hyscribe_model::image_steps::Step;
use hyscribe_phpser::{Value, json_encode};
use wasmtime::component::{ComponentType, Lift};

use crate::calls::{SdkError, attachment_fields, denied, failed, lifted, wrote};
use crate::host::State;
use crate::site::{ImageEdit, ImageSource, ImageTarget, Unedited};
use crate::value::Lifted;

/// The most steps one call makes, and all of an extension's in a request.
const MAX_STEPS: usize = 32;
const MAX_ALL_STEPS: usize = 64;

/// The most calls an extension makes in a request.
const MAX_CALLS: usize = 16;

/// The time an extension's calls take in a request: no step begins after it.
const TIME: Duration = Duration::from_secs(20);

/// The fields of `$attachment` a new attachment takes; its URL, type and
/// file are the ones written.
const FIELDS: [&str; 4] = ["post_title", "post_content", "post_excerpt", "post_status"];

/// What an extension's calls used in the request so far.
#[derive(Default)]
pub(crate) struct Used {
    calls: usize,
    steps: usize,
    time: Duration,
}

impl Used {
    /// Counts a call of `steps` steps: the time left to it, or the bound
    /// it is past.
    fn take(&mut self, steps: usize) -> Result<Duration, SdkError> {
        if steps > MAX_STEPS {
            let why = format!("an edit makes at most {MAX_STEPS} steps");
            return Err(SdkError::Invalid(why));
        }
        let left = TIME.saturating_sub(self.time);
        if self.calls >= MAX_CALLS || self.steps + steps > MAX_ALL_STEPS || left.is_zero() {
            return Err(failed("the request edits no more images".into()));
        }
        self.calls += 1;
        self.steps += steps;
        Ok(left)
    }
}

/// `images.image-source`.
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum Source {
    #[component(name = "attachment")]
    Attachment(u64),
    #[component(name = "file")]
    File(String),
}

/// `images.image-step`.
#[derive(ComponentType, Lift)]
#[component(variant)]
pub(crate) enum Asked {
    #[component(name = "resize")]
    Resize((u32, u32, Lifted)),
    #[component(name = "crop")]
    Crop((i32, i32, i32, i32, u32, u32)),
    #[component(name = "rotate")]
    Rotate(f64),
    #[component(name = "flip")]
    Flip((bool, bool)),
    #[component(name = "set-quality")]
    SetQuality(i32),
    #[component(name = "maybe-exif-rotate")]
    MaybeExifRotate,
}

fn step(asked: Asked) -> Result<Step, SdkError> {
    Ok(match asked {
        Asked::Resize((width, height, crop)) => Step::Resize {
            width,
            height,
            crop: lifted(crop)?,
        },
        Asked::Crop((x, y, width, height, to_width, to_height)) => Step::Crop {
            from: (x, y),
            size: (width, height),
            to: (to_width, to_height),
        },
        Asked::Rotate(angle) => Step::Rotate(angle),
        Asked::Flip((horz, vert)) => Step::Flip(horz, vert),
        Asked::SetQuality(quality) => Step::Quality(quality),
        Asked::MaybeExifRotate => Step::ExifRotate,
    })
}

/// An edit the site made, or the code of the `WP_Error` PHP answers.
type Edited<T> = Result<Result<T, String>, SdkError>;

/// Runs the edit of `source` on the site, its grants checked and its time
/// counted against the request's.
fn edit(
    state: &State,
    (source, steps): (Source, Vec<Asked>),
    target: ImageTarget,
) -> Edited<Value> {
    let source = match source {
        Source::Attachment(id) => ImageSource::Attachment(id),
        Source::File(file) => {
            state.grants.upload(&file).map_err(denied)?;
            ImageSource::File(file)
        }
    };
    let (site, shared, me) = state.live()?;
    let time = shared.edits(me, |used| used.take(steps.len()))?;
    let steps = steps.into_iter().map(step).collect::<Result<_, _>>()?;
    let began = state.meter.wall();
    let edited = site.edit_image(&ImageEdit {
        source,
        steps,
        target,
        time,
    });
    let took = state.meter.wall().saturating_sub(began);
    shared.edits(me, |used| used.time += took);
    answered(edited)
}

/// The site's answer as the interface gives it.
fn answered(edited: Result<Value, Unedited>) -> Edited<Value> {
    match edited {
        Ok(answer) => Ok(Ok(answer)),
        Err(Unedited::Error(code)) => Ok(Err(code)),
        Err(Unedited::Hidden(why)) => Err(denied(why)),
        Err(Unedited::Invalid(why)) => Err(SdkError::Invalid(why)),
        Err(Unedited::Failed(why)) => Err(failed(why)),
    }
}

/// `$editor->save( $file )` of a file the manifest grants, as JSON.
pub(crate) fn save(
    state: &State,
    (source, steps, file): (Source, Vec<Asked>, String),
) -> Edited<String> {
    state.grants.images().map_err(denied)?;
    state.grants.upload(&file).map_err(denied)?;
    match edit(state, (source, steps), ImageTarget::File(file))? {
        Ok(saved) => json(&saved).map(Ok),
        Err(code) => Ok(Err(code)),
    }
}

/// `value` as JSON, which crosses as text.
fn json(value: &Value) -> Result<String, SdkError> {
    let json = json_encode(value);
    let json = json.ok_or(failed("not UTF-8, which cannot cross".into()))?;
    Ok(String::from_utf8_lossy(&json).into_owned())
}

/// The result saved as a new attachment of `attachment`: its ID.
pub(crate) fn save_attachment(
    state: &State,
    (source, steps, attachment, name): (Source, Vec<Asked>, String, Option<String>),
) -> Edited<u64> {
    state.grants.images().map_err(denied)?;
    let fields = attachment_fields(&attachment, &FIELDS)?;
    let target = ImageTarget::Attachment { fields, name };
    let saved = edit(state, (source, steps), target)?;
    wrote(state);
    Ok(saved.map(|id| u64::try_from(id.to_int()).unwrap_or_default()))
}

#[cfg(test)]
mod tests;
