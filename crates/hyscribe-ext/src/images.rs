// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `images` interface (SDK 0.9): `WP_Image_Editor`'s calls checked
//! against the grant and bounded before the site makes them.

use std::time::Duration;

use hyscribe_model::image_steps::Step;
use hyscribe_phpser::{Value, json_encode};
use wasmtime::component::{ComponentType, Lift};

use crate::calls::{SdkError, attachment_fields, denied, failed, lifted, lifted_all, wrote};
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
    /// Counts a call of `steps` steps: the time left to it, bounded by
    /// `limit` when a longer call has less left, or the bound it is past.
    fn take(&mut self, steps: usize, limit: Option<Duration>) -> Result<Duration, SdkError> {
        if steps > MAX_STEPS {
            let why = format!("an edit makes at most {MAX_STEPS} steps");
            return Err(SdkError::Invalid(why));
        }
        let left = TIME.saturating_sub(self.time);
        let left = limit.map_or(left, |limit| left.min(limit));
        if self.calls >= MAX_CALLS || self.steps + steps > MAX_ALL_STEPS || left.is_zero() {
            return Err(failed("the request edits no more images".into()));
        }
        self.calls += 1;
        self.steps += steps;
        Ok(left)
    }
}

/// `images.image-call`.
#[derive(ComponentType, Lift, Clone, Copy)]
#[component(enum)]
#[repr(u8)]
#[allow(dead_code, reason = "lifted from the guest, never built by the host")]
pub(crate) enum Call {
    #[component(name = "resize")]
    Resize,
    #[component(name = "crop")]
    Crop,
    #[component(name = "rotate")]
    Rotate,
    #[component(name = "flip")]
    Flip,
    #[component(name = "set-quality")]
    SetQuality,
    #[component(name = "maybe-exif-rotate")]
    MaybeExifRotate,
}

/// `images.image-step`: a call and its arguments.
type Asked = (Call, Vec<Lifted>);

/// The call with its arguments as PHP reads them, one left out `null`; a
/// number no picture has is held to the largest there is.
fn step((call, args): Asked) -> Result<Step, SdkError> {
    let args = lifted_all(args)?;
    let arg = |at: usize| args.get(at).unwrap_or(&Value::Null);
    let int = |at| arg(at).to_int().clamp(i32::MIN.into(), i32::MAX.into()) as i32;
    let side = |at| int(at).max(0).unsigned_abs();
    Ok(match call {
        Call::Resize => Step::Resize {
            width: side(0),
            height: side(1),
            crop: arg(2).clone(),
        },
        Call::Crop => Step::Crop {
            from: (int(0), int(1)),
            size: (int(2), int(3)),
            to: (side(4), side(5)),
        },
        Call::Rotate => Step::Rotate(arg(0).to_float()),
        Call::Flip => Step::Flip(!arg(0).is_empty(), !arg(1).is_empty()),
        Call::SetQuality => Step::Quality(int(0)),
        Call::MaybeExifRotate => Step::ExifRotate,
    })
}

/// The picture `source` names: an attachment's ID, or a file's path, which
/// the manifest must grant.
fn picture(state: &State, source: Lifted) -> Result<ImageSource, SdkError> {
    match lifted(source)? {
        Value::Int(id) => Ok(ImageSource::Attachment(id.cast_unsigned())),
        Value::String(file) => {
            let file = String::from_utf8_lossy(&file).into_owned();
            state.grants.upload(&file).map_err(denied)?;
            Ok(ImageSource::File(file))
        }
        _ => Err(SdkError::Invalid(
            "a picture is an attachment's ID or a file".into(),
        )),
    }
}

/// An edit the site made, or the code of the `WP_Error` PHP answers.
type Edited<T> = Result<Result<T, String>, SdkError>;

/// Runs the edit of `source` on the site, its grants checked and its time
/// counted against the request's.
fn edit(
    state: &State,
    (source, steps): (Lifted, Vec<Asked>),
    target: ImageTarget,
) -> Edited<Value> {
    let source = picture(state, source)?;
    let count = steps.len();
    let steps = steps.into_iter().map(step).collect::<Result<_, _>>()?;
    let (site, shared, me) = state.live()?;
    let limit = state.long_call.as_ref().map(|_| state.time_left());
    let time = shared.edits(me, |used| used.take(count, limit))?;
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
    (source, steps, file): (Lifted, Vec<Asked>, String),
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
    (source, steps, attachment, name): (Lifted, Vec<Asked>, String, Option<String>),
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
