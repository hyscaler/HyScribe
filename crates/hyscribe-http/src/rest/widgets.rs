// SPDX-License-Identifier: AGPL-3.0-or-later

//! The widgets' and sidebars' writes of the REST API, each in one action of
//! the writer, with the functions the classic screen saves with.

use hyscribe_db::{DbError, Write};
use hyscribe_phpser::{Key, Value};
use hyscribe_render::{IMAGE_SIZES, core_widgets};
use hyscribe_rest::{Outcome, WidgetSave, WidgetWrite};
use hyscribe_write::Error;
use hyscribe_write::actions::do_action;
use hyscribe_write::widgets::{
    assign, delete_instance, get_settings, next_number, retrieve_registered, save_instance,
    set_sidebar,
};
use tokio::runtime::Handle;

use crate::Site;
use crate::admin::saves::widgets::{Allowed, instance_of, new_feed, open_form, updated};
use crate::login::LoginReads;

/// Keyed entries of an array, in order.
type Entries = Vec<(Key, Value)>;

/// `retrieve_widgets()` for the active `theme` with the sidebars
/// `registered`, committed: the sidebars it leaves.
pub(super) async fn retrieved(
    write: Result<Write<'_>, DbError>,
    theme: (&str, &str),
    registered: &[Key],
) -> Result<Entries, Error> {
    let mut write = write?;
    let sidebars = retrieve_registered(&mut write, theme, registered).await?;
    write.commit().await.map(|()| sidebars).map_err(Error::from)
}

/// What the class `widget` saves reads of the site, the feed of an RSS
/// widget among it, fetched before the action writes.
pub(super) fn allowed(
    site: &Site,
    unfiltered_html: bool,
    widget: &WidgetWrite,
    (now, handle): (i64, &Handle),
) -> Allowed {
    let reads = LoginReads::new(site, handle.clone(), now);
    let option = |name: &str| hyscribe_auth::caps::CapabilityData::option(&reads, name);
    let url = match widget {
        WidgetWrite::Save(WidgetSave {
            base,
            number,
            fields: Some((key, new)),
            ..
        }) if base == "rss" => {
            let key = key.clone().or(number.map(Key::Int));
            let old = key.and_then(|key| instance_of(option("widget_rss"), &key));
            new_feed(old.as_ref(), new)
        }
        WidgetWrite::Encode { base, new, old } if base == "rss" => new_feed(Some(old), new),
        _ => None,
    };
    let sizes = IMAGE_SIZES.map(String::from).into_iter();
    let added = site.added_image_sizes().into_iter().map(|size| size.name);
    Allowed {
        unfiltered_html,
        sizes: sizes.chain(added).collect(),
        feed: url.map(|url| hyscribe_render::feed_link(&reads.reads, &url, now)),
    }
}

/// Writes `widget` as one action in `write`, once begun, and commits it.
pub(super) async fn act(
    write: Result<Write<'_>, DbError>,
    widget: &WidgetWrite,
    allowed: Allowed,
) -> Result<Outcome, Error> {
    let mut write = write?;
    let outcome = written(&mut write, widget, allowed).await?;
    write.commit().await.map(|()| outcome).map_err(Error::from)
}

async fn written(
    write: &mut Write<'_>,
    widget: &WidgetWrite,
    allowed: Allowed,
) -> Result<Outcome, Error> {
    match widget {
        WidgetWrite::Save(save) => return saved(write, save, allowed).await,
        WidgetWrite::Delete {
            id,
            base,
            sidebar,
            force: true,
        } => {
            let args = [id, sidebar, &base.clone().into_bytes()];
            let args = args.map(|arg| Value::String(arg.clone()));
            do_action(write, "delete_widget", args.to_vec());
            delete_instance(write, base, id).await?;
            assign(write, id, b"").await?;
        }
        WidgetWrite::Delete { id, .. } => assign(write, id, b"wp_inactive_widgets").await?,
        WidgetWrite::Sidebar { id, widgets } => set_sidebar(write, id, widgets.clone()).await?,
        WidgetWrite::Encode { base, new, old } => {
            opened(write, base).await?;
            let instances = (new.clone(), old.clone());
            let instance = updated(write, base, instances, allowed).await?;
            return Ok(Outcome::Cached(vec![(base.clone(), instance)]));
        }
    }
    Ok(Outcome::Written(0))
}

/// Makes ready to update a widget of an extension's class `base`; a core
/// class is.
async fn opened(write: &mut Write<'_>, base: &str) -> Result<(), Error> {
    match core_widgets().any(|core| core == base) {
        true => Ok(()),
        false => open_form(write, base).await,
    }
}

/// `save_widget()`, then `wp_assign_widget_to_sidebar()`: the widget's
/// number.
async fn saved(
    write: &mut Write<'_>,
    save: &WidgetSave,
    allowed: Allowed,
) -> Result<Outcome, Error> {
    let base = &save.base;
    let number = match save.number {
        Some(number) => number,
        None => next_number(write, base).await?,
    };
    if let Some((key, new)) = &save.fields {
        opened(write, base).await?;
        let own = Key::Int(number);
        let key = key.clone().unwrap_or(own.clone());
        let settings = get_settings(write, base).await?;
        let exists = settings.iter().any(|(known, _)| *known == own);
        if !exists && key != own {
            return Err(Error::Unported("a new widget under another's number"));
        }
        let old = settings.into_iter().find(|(known, _)| *known == key);
        let old = old.map(|(_, old)| old).unwrap_or_default();
        let instance = updated(write, base, (new.clone(), old), allowed).await?;
        let kept = instance != Value::Bool(false);
        if !exists && !kept {
            return Err(Error::Unported("a new widget without an instance"));
        }
        save_instance(write, base, kept.then_some((key, instance))).await?;
    }
    if let Some(sidebar) = &save.sidebar {
        let id = format!("{base}-{number}");
        assign(write, id.as_bytes(), sidebar).await?;
    }
    Ok(Outcome::Written(number.unsigned_abs()))
}
