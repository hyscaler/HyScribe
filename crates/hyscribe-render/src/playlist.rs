// SPDX-License-Identifier: AGPL-3.0-or-later

//! The playlist blocks: the tracks with their image and artist shown as the
//! playlist sets, and the playlist's store, context, state and waveform
//! player.

use hyscribe_html::TagProcessor;
use hyscribe_kses::{esc_attr, esc_html, esc_url, wp_strip_all_tags};
use hyscribe_phpser::{Key, Value, is_empty_string, json_encode};

use crate::blocks::Block;
use crate::core_blocks::prepared;
use crate::interactivity::list;
use crate::supports::get_block_wrapper_attributes;
use crate::template::Renderer;

impl Renderer<'_> {
    /// `render_block_core_playlist()` around its tracks, rendered with its
    /// `showImages` as context.
    pub(crate) fn playlist(&mut self, block: &Block) -> Vec<u8> {
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let attributes = prepared("core/playlist", parsed);
        let outer = self.playlist.replace(attributes.clone());
        let content = self.saved_markup(block);
        self.playlist = outer;
        let playlist_id = self.unique_id("playlist-");
        let (tracks, data): (Vec<Value>, Vec<(Key, Value)>) = block
            .inner_blocks
            .iter()
            .filter(|track| track.name.as_deref() == Some("core/playlist-track"))
            .map(|track| {
                prepared(
                    "core/playlist-track",
                    track.attrs.as_deref().unwrap_or_default(),
                )
            })
            .filter(|track| track.get_str("id").is_some_and(|id| !id.is_empty()))
            .enumerate()
            .map(|(index, track)| {
                let id = format!("track-{index}").into_bytes();
                (
                    Value::String(id.clone()),
                    (Key::String(id), track_data(&track)),
                )
            })
            .unzip();
        let Some(first) = tracks.first().cloned() else {
            return Vec::new();
        };
        self.assets
            .enqueue_module("@wordpress/block-library/playlist/view");
        let entry = |key: &str, value: Value| (Key::String(key.as_bytes().to_vec()), value);
        let playlist = vec![(
            Key::String(playlist_id.clone()),
            Value::Array(vec![entry("tracks", Value::Array(data))]),
        )];
        self.assets.interactivity_state(
            "core/playlist",
            vec![entry("playlists", Value::Array(playlist))],
        );
        let mut waveform = String::new();
        for (key, name) in [
            ("waveformColor", "color"),
            ("waveformGradient", "gradient"),
            ("waveformBackgroundColor", "background-color"),
            ("waveformBackgroundGradient", "background-gradient"),
        ] {
            if let Some(value) = attributes.get_str(key).filter(|v| !v.is_empty()) {
                let value = esc_attr(&value.to_php_string());
                waveform.push_str(&format!(" data-waveform-player-{name}=\"{value}\""));
            }
        }
        let player = format!(
            "<div class=\"wp-block-playlist__waveform-player\"{waveform}\n\t\tdata-wp-watch=\"callbacks.initWaveformPlayer\"\n\t\tdata-label-play=\"Play\"\n\t\tdata-label-pause=\"Pause\"\n\t\tdata-label-seek=\"Seek\"\n\t\tdata-label-seek-value=\"%1$s of %2$s\"\n\t></div>"
        );
        let show_artwork = attributes
            .get_str("showPlayButtonArtwork")
            .is_some_and(|v| !v.is_empty());
        let context = Value::Array(vec![
            entry("playlistId", Value::String(playlist_id)),
            entry("currentId", first),
            entry("isPlaying", Value::Bool(false)),
            entry("tracks", Value::Array(list(tracks.clone()))),
            entry(
                "waveformStyle",
                attributes
                    .get_str("waveformStyle")
                    .cloned()
                    .unwrap_or(Value::Null),
            ),
            entry("showPlayButtonArtwork", Value::Bool(show_artwork)),
            entry("labelPauseTrack", Value::String(b"Pause".to_vec())),
            entry("labelSelectTrack", Value::String(b"Play".to_vec())),
        ]);
        // The player goes in just after the figure's tag, which the tag
        // processor finds (WordPress 7.1.4).
        let mut tags = TagProcessor::new(&content);
        if tags.next_tag(Some(b"FIGURE"), None) {
            let end = tags.parsed_up_to();
            tags.replace_range(end, end, player.as_bytes());
            tags.set_attribute(b"data-wp-interactive", b"core/playlist");
            tags.set_attribute(
                b"data-wp-context",
                &json_encode(&context).unwrap_or_default(),
            );
        }
        for track in &tracks {
            if !tags.next_tag(None, Some(b"wp-block-playlist-track__button")) {
                break;
            }
            let context = Value::Array(vec![entry("trackId", track.clone())]);
            tags.set_attribute(
                b"data-wp-context",
                &json_encode(&context).unwrap_or_default(),
            );
        }
        tags.get_updated_html().to_vec()
    }

    /// `render_block_core_playlist_track()`: the track's button, with its
    /// image unless the playlist hides images.
    pub(crate) fn playlist_track(&mut self, block: &Block) -> Vec<u8> {
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let attributes = prepared("core/playlist-track", parsed);
        if attributes.get_str("id").is_none_or(Value::is_empty) {
            return Vec::new();
        }
        let wrapper = get_block_wrapper_attributes(
            "core/playlist-track",
            parsed,
            &[],
            &self.context.theme.global,
        );
        let show_images = self
            .playlist
            .as_ref()
            .and_then(|playlist| playlist.get_str("showImages"))
            .is_none_or(|show| !show.is_empty());
        let text = |key| {
            attributes
                .get_str(key)
                .map(Value::to_php_string)
                .unwrap_or_default()
        };
        let (artist, image, alt, length) = (
            text("artist"),
            text("image"),
            text("imageAlt"),
            text("length"),
        );
        let title = Some(text("title"))
            .filter(|title| !is_empty_string(title))
            .unwrap_or(b"Unknown title".to_vec());
        let mut html = format!(
            "<li {wrapper}><button data-wp-on--click=\"actions.changeTrack\" data-wp-bind--aria-current=\"state.isCurrentTrack\" class=\"wp-block-playlist-track__button\">"
        );
        if show_images && !is_empty_string(&image) {
            html.push_str(&format!(
                "<img class=\"wp-block-playlist-track__image\" src=\"{}\" alt=\"{}\" />",
                String::from_utf8_lossy(&esc_url(&image)),
                esc_attr(&alt)
            ));
        }
        html.push_str("<span class=\"wp-block-playlist-track__content\">");
        html.push_str(&format!(
            "<span class=\"wp-block-playlist-track__title\">{}</span>",
            esc_html(&title)
        ));
        if !is_empty_string(&artist) {
            html.push_str(&format!(
                "<span class=\"wp-block-playlist-track__artist\">{}</span>",
                esc_html(&artist)
            ));
        }
        html.push_str("</span>");
        if !is_empty_string(&length) {
            html.push_str(&format!(
                "<span class=\"wp-block-playlist-track__length\"><span class=\"screen-reader-text\">Duration: </span>{}</span>",
                esc_html(&length)
            ));
        }
        html.push_str("<span class=\"screen-reader-text\" data-wp-text=\"state.trackButtonActionLabel\">Play</span></button></li>");
        html.into_bytes()
    }
}

/// A track's data in the playlist's state: its metadata without tags, its
/// URLs escaped, and a label naming its artist and album when it has both.
fn track_data(track: &Value) -> Value {
    let text = |key| {
        track
            .get_str(key)
            .map(Value::to_php_string)
            .unwrap_or_default()
    };
    let title = Some(text("title"))
        .filter(|title| !is_empty_string(title))
        .unwrap_or(b"Unknown title".to_vec());
    let (artist, album) = (text("artist"), text("album"));
    let label = if is_empty_string(&artist) || is_empty_string(&album) {
        title.clone()
    } else {
        [&title[..], b" by ", &artist, b" from the album ", &album].concat()
    };
    let stripped = |text: &[u8]| Value::String(wp_strip_all_tags(text, false));
    let entry = |key: &str, value: Value| (Key::String(key.as_bytes().to_vec()), value);
    Value::Array(vec![
        entry("url", Value::String(esc_url(&text("src")))),
        entry("title", stripped(&title)),
        entry("artist", stripped(&artist)),
        entry("album", stripped(&album)),
        entry("image", Value::String(esc_url(&text("image")))),
        entry("imageAlt", stripped(&text("imageAlt"))),
        entry("ariaLabel", stripped(&label)),
    ])
}

#[cfg(test)]
mod tests;
