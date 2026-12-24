// SPDX-License-Identifier: AGPL-3.0-or-later

//! Additional CSS (ADR 0037): `wp_update_custom_css_post()` as the
//! Customizer's `WP_Customize_Custom_CSS_Setting::update()` calls it, over
//! the `custom_css` post a theme's CSS is kept in.

use hyscribe_phpser::{Key, Value, lookup};

use super::{Context, PostArgs, Result, custom_css_post_lookup, hooks, wp_insert_post};
use crate::themes::set_theme_mod;
use crate::{Error, actions};

/// `wp_update_custom_css_post( $css, [ 'stylesheet' => $stylesheet ] )` of
/// the active theme `stylesheet` (named `theme`), and the theme mod that
/// keeps its post: the post's ID.
pub async fn update_custom_css(
    write: &mut hyscribe_db::Write<'_>,
    ctx: &Context,
    (stylesheet, theme): (&str, &str),
    css: &[u8],
) -> Result<u64> {
    let (css, preprocessed) = filtered(write, stylesheet, css)?;
    let name = hyscribe_render::formatting::sanitize_title(stylesheet.as_bytes());
    let id = match custom_css_post_lookup(write, stylesheet, theme).await? {
        Some(id) => {
            let change = |args: &mut PostArgs| {
                args.title = stylesheet.as_bytes().to_vec();
                args.name = Some(name.clone());
                args.post_type = "custom_css".into();
                args.status = "publish".into();
                args.content = css.clone();
                args.content_filtered = preprocessed.clone();
            };
            super::wp_update_post(write, ctx, id, &change).await?
        }
        None => {
            let args = PostArgs {
                title: stylesheet.as_bytes().to_vec(),
                name: Some(name),
                post_type: "custom_css".into(),
                status: "publish".into(),
                content: css,
                content_filtered: preprocessed,
                ..PostArgs::default()
            };
            let id = wp_insert_post(write, ctx, args).await?;
            set_theme_mod(write, (stylesheet, theme), "custom_css_post_id", int(id)).await?;
            // The revision of a post that has none, which `wp_insert_post()`
            // does not make for a new post.
            hooks::save_revision(write, ctx, super::Kind::CustomCss, id).await?;
            id
        }
    };
    set_theme_mod(write, (stylesheet, theme), "custom_css_post_id", int(id)).await?;
    Ok(id)
}

fn refused() -> Error {
    Error::Unported("custom CSS that is not text")
}

fn int(id: u64) -> Value {
    Value::Int(id.cast_signed())
}

fn text(name: &str, value: &[u8]) -> (Key, Value) {
    (
        Key::String(name.as_bytes().to_vec()),
        Value::String(value.to_vec()),
    )
}

/// `apply_filters( 'update_custom_css_data', $data, $args )`: the CSS and
/// its pre-processed form, which a filter must answer as text.
fn filtered(
    write: &mut hyscribe_db::Write<'_>,
    stylesheet: &str,
    css: &[u8],
) -> Result<(Vec<u8>, Vec<u8>)> {
    let hook = "update_custom_css_data";
    if !actions::fired(hook) {
        return Ok((css.to_vec(), Vec::new()));
    }
    let data = Value::Array(vec![text("css", css), text("preprocessed", b"")]);
    let args = Value::Array(vec![
        text("preprocessed", b""),
        text("stylesheet", stylesheet.as_bytes()),
        text("css", css),
    ]);
    let answer = actions::apply_filters(write, hook, data, vec![args]);
    let Value::Array(answer) = answer else {
        return Err(refused());
    };
    match (lookup(&answer, "css"), lookup(&answer, "preprocessed")) {
        (Some(Value::String(css)), Some(Value::String(preprocessed))) => {
            Ok((css.clone(), preprocessed.clone()))
        }
        _ => Err(refused()),
    }
}

#[cfg(test)]
mod tests;
