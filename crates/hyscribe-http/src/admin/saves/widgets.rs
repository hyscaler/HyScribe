// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic Widgets screen's saves: its forms without JavaScript
//! (`widgets-form.php`) and the Ajax actions `save-widget`, `widgets-order`
//! and `delete-inactive-widgets`, and the Customizer's `update-widget`.

use hyscribe_admin::actions::Asked;
use hyscribe_admin::posts::Answer;
use hyscribe_db::Write;
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Maybe, Value, addslashes, json_decode, json_encode, maybe_unserialize};
use hyscribe_render::{IMAGE_SIZES, core_widgets};
use hyscribe_rest::{Updating, update_widget, widget_feed_url};
use hyscribe_write::Error;
use hyscribe_write::actions::{apply_filters, do_action, fired, update_widget as own_update};
use hyscribe_write::options::get_option;
use hyscribe_write::widgets::{
    clear_inactive, delete_instance, first_settings, get_settings, place, registered_widgets,
    save_instance, set_sidebars_widgets, stored_sidebars, without,
};

use super::super::object;
use super::{Acting, Ajax, Saving, Stop, read, text};
use crate::customize::settings::{Reads as _, Sanitized};
use crate::customize::widgets::{Widget, js_instance};

/// A feed's link, or the error of its fetch.
pub(crate) type Feed = Result<Vec<u8>, Vec<u8>>;

/// Keyed entries of an array, in order.
type Entries = Vec<(Key, Value)>;

/// What `wp_ajax_save_widget()` dies with.
const ERROR: &str = "<p>An error has occurred. Please reload the page and try again.</p>";

/// `widgets-form.php`'s sidebars once `retrieve_widgets()` ran.
pub(in crate::admin) async fn retrieve(
    write: &mut Write<'_>,
    site: &dyn Acting,
) -> Result<Entries, Error> {
    let registered = site.registered_sidebars().into_iter();
    let registered = registered
        .map(|sidebar| Key::from_php_string(sidebar.id))
        .collect();
    let stylesheet = text(&get_option(write, "stylesheet").await?.to_php_string());
    let name = read(|| site.theme_name());
    hyscribe_write::widgets::retrieve(write, (&stylesheet, &name), registered).await
}

/// `$_POST[ $name ]` as text, empty when not set.
fn field(asked: &Asked, name: &str) -> Vec<u8> {
    asked
        .post(name)
        .map(Value::to_php_string)
        .unwrap_or_default()
}

/// `! empty( $_POST[ $name ] )`.
fn filled(asked: &Asked, name: &str) -> bool {
    asked.post(name).is_some_and(|value| !value.is_empty())
}

/// `(int) $_POST[ $name ]`, 0 when not set.
fn int(asked: &Asked, name: &str) -> i64 {
    asked.post(name).map_or(0, Value::to_int)
}

/// The sidebar a request names: PHP reads it slashed, and an array is no key.
fn sidebar_key(asked: &Asked) -> Result<Key, Error> {
    match asked.post("sidebar") {
        Some(Value::Array(_)) => Err(Error::Unported("a sidebar that is an array")),
        _ => Ok(Key::from_php_string(addslashes(&field(asked, "sidebar")))),
    }
}

/// The core widget class `$_POST['id_base']` names, if any.
fn class(asked: &Asked) -> Option<&'static str> {
    let base = field(asked, "id_base");
    core_widgets().find(|class| class.as_bytes() == base)
}

/// The `id_base` of the widget class an extension registered that
/// `$_POST['id_base']` names, if any.
fn extension(asked: &Asked) -> Option<String> {
    let base = String::from_utf8(field(asked, "id_base")).ok()?;
    class(asked).is_none().then_some(())?;
    hooks::widget_type(&base).map(|_| base)
}

/// Makes ready to save an instance of an extension's widget `base`: its
/// first settings are stored as PHP stores them when it registers it.
/// Refused for a widget without a form, whose fields nothing here takes.
pub(crate) async fn open_form(write: &mut Write<'_>, base: &str) -> Result<(), Error> {
    let forms = hooks::widget_forms();
    if !forms.iter().any(|own| own.id_base == base) {
        return Err(Error::Unported("a widget registered without its form"));
    }
    first_settings(write, base).await
}

/// `preg_match( '/__i__|%i%/', key( $fields ) )` of an array.
fn is_template(fields: &[(Key, Value)]) -> bool {
    let first = fields.first().map(|(key, _)| key.to_php_string());
    first.is_some_and(|key| {
        hyscribe_kses::str_contains(&key, b"__i__") || hyscribe_kses::str_contains(&key, b"%i%")
    })
}

/// The number and fields `WP_Widget::update_callback()` reads of `fields`,
/// `$_POST[ "widget-$id_base" ]`: the first instance of an array, if it has
/// one, else none of the number sent.
fn sent(asked: &Asked, fields: Option<&Value>) -> Option<(Key, Value)> {
    if let Some(Value::Array(fields)) = fields {
        return fields.first().cloned();
    }
    let number = match filled(asked, "multi_number") {
        true => int(asked, "multi_number"),
        false => int(asked, "widget_number"),
    };
    Some((Key::Int(number), Value::Array(Vec::new())))
}

/// The URL of the feed an RSS widget's `fields` give where it is not that of
/// its `old` instance.
pub(crate) fn new_feed(old: Option<&Value>, fields: &Value) -> Option<Vec<u8>> {
    let url = fields.get_str("url")?;
    let known = old.and_then(|old| old.get_str("url")) == Some(url);
    (!known).then(|| widget_feed_url(Some(url)))?
}

/// The instance `number` of a class's `stored` option.
pub(crate) fn instance_of(stored: Option<Vec<u8>>, number: &Key) -> Option<Value> {
    let Maybe::Value(Value::Array(stored)) = maybe_unserialize(&stored?) else {
        return None;
    };
    let mut stored = stored.into_iter();
    let old = stored.find(|(known, _)| known == number);
    old.map(|(_, old)| old)
}

/// The feed of an RSS widget whose URL is not the stored one, fetched before
/// the action writes, as its cache is stored in an action of its own.
fn feed(site: &dyn Acting, number: &Key, fields: &Value) -> Option<Feed> {
    let old = instance_of(site.option("widget_rss"), number);
    Some(site.feed_link(&new_feed(old.as_ref(), fields)?))
}

/// `WP_Widget::update_callback()` of the class `base` with the instance
/// `sent`.
async fn update(
    write: &mut Write<'_>,
    site: &dyn Acting,
    base: &str,
    sent: (Key, Value),
    feed: Option<Feed>,
) -> Result<(), Error> {
    let kept = made(write, site, base, sent, feed).await?;
    save_instance(write, base, kept).await
}

/// The instance `update_callback()` of the class `base` stores for `sent`:
/// made by its `update()`, then `widget_update_callback`, whose `false`
/// keeps the old one.
async fn made(
    write: &mut Write<'_>,
    site: &dyn Acting,
    base: &str,
    (number, new): (Key, Value),
    feed: Option<Feed>,
) -> Result<Option<(Key, Value)>, Error> {
    let sizes = IMAGE_SIZES.map(String::from).into_iter();
    let with = read(|| Allowed {
        unfiltered_html: site.current_user_can("unfiltered_html", &[]),
        sizes: sizes.chain(site.added_image_names()).collect(),
        feed,
    });
    let settings = get_settings(write, base).await?;
    let old = settings.into_iter().find(|(known, _)| *known == number);
    let old = old.map(|(_, old)| old).unwrap_or_default();
    let instance = updated(write, base, (new, old), with).await?;
    Ok((instance != Value::Bool(false)).then_some((number, instance)))
}

/// What a widget class's `update()` reads beside the instances.
pub(crate) struct Allowed {
    /// `current_user_can( 'unfiltered_html' )`.
    pub(crate) unfiltered_html: bool,
    /// The names of the image sizes.
    pub(crate) sizes: Vec<String>,
    /// The new feed of an RSS widget.
    pub(crate) feed: Option<Feed>,
}

/// `$widget_object->update( $new, $old )` of the class `base`, then
/// `widget_update_callback`.
pub(crate) async fn updated(
    write: &mut Write<'_>,
    base: &str,
    (new, old): (Value, Value),
    with: Allowed,
) -> Result<Value, Error> {
    let old = match old {
        Value::Null => Vec::new(),
        Value::Array(old) => old,
        _ => return Err(Error::Unported("a widget instance that is not an array")),
    };
    let siteurl = get_option(write, "siteurl").await?.to_php_string();
    let with = Updating {
        unfiltered_html: with.unfiltered_html,
        upload_host: &hyscribe_render::link::host(&siteurl),
        sizes: &with.sizes,
        feed: with.feed,
    };
    let mut instance = match core_widgets().any(|core| core == base) {
        true => update_widget(base, &new, old.clone(), &with)
            .map(Value::Array)
            .ok_or(Error::Unported("widget fields PHP does not take"))?,
        false => own_update(write, base, [new.clone(), Value::Array(old.clone())])
            .filter(|kept| matches!(kept, Value::Array(_) | Value::Bool(false)))
            .ok_or(Error::Unported(
                "an extension's widget that keeps no instance",
            ))?,
    };
    let hook = "widget_update_callback";
    if fired(hook) {
        let class = Value::String(base.as_bytes().to_vec());
        let args = vec![new, Value::Array(old), class];
        instance = apply_filters(write, hook, instance, args);
    }
    Ok(instance)
}

/// `do_action( 'delete_widget', $widget_id, $sidebar_id, $id_base )`.
fn deleted(write: &mut Write<'_>, asked: &Asked, widget: &[u8], sidebar: &Key) {
    let args = [
        widget.to_vec(),
        sidebar.to_php_string(),
        field(asked, "id_base"),
    ];
    do_action(write, "delete_widget", args.map(Value::String).to_vec());
}

/// The widgets of `sidebar`, none for one not listed.
fn widgets_of(sidebars: &[(Key, Value)], sidebar: &Key) -> Result<Entries, Error> {
    match sidebars.iter().find(|(known, _)| known == sidebar) {
        None | Some((_, Value::Null)) => Ok(Vec::new()),
        Some((_, Value::Array(widgets))) => Ok(widgets.clone()),
        Some(_) => Err(Error::Unported("a sidebar that is not a list of widgets")),
    }
}

/// `$sidebars[ $sidebar ] = $widgets`.
fn set(sidebars: &mut Entries, sidebar: Key, widgets: Entries) {
    let widgets = Value::Array(widgets);
    match sidebars.iter_mut().find(|(known, _)| *known == sidebar) {
        Some((_, held)) => *held = widgets,
        None => sidebars.push((sidebar, widgets)),
    }
}

/// `widgets-form.php`'s save, or deletion with `removewidget`, of a widget.
pub(super) fn save_form<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let base = class(asked);
        let own = extension(asked);
        let of = base.or(own.as_deref());
        let widget = addslashes(&field(asked, "widget-id"));
        let removes = filled(asked, "removewidget");
        if let Some(base) = own.as_deref().filter(|_| !removes) {
            open_form(write, base).await?;
        }
        // A deletion sends no instance, so it fetches no feed.
        let saved = of.filter(|_| !removes);
        let sent = saved.and_then(|base| sent(asked, numbered(asked, base).as_ref()));
        let feed = match (&sent, base) {
            (Some((number, fields)), Some("rss")) => read(|| feed(site, number, fields)),
            _ => None,
        };
        do_action(write, "sidebar_admin_setup", Vec::new());
        let mut sidebars = retrieve(write, site).await?;
        let sidebar = sidebar_key(asked)?;
        let mut widgets = widgets_of(&sidebars, &sidebar)?;
        if removes {
            let listed = widgets.len();
            without(&mut widgets, &widget);
            if widgets.len() == listed {
                return Ok(Answer::Redirect(site.admin_url("widgets.php?error=0")));
            }
            deleted(write, asked, &widget, &sidebar);
            if let Some(base) = of {
                delete_instance(write, base, &widget).await?;
            }
            set(&mut sidebars, sidebar, widgets);
        } else {
            if let (Some(base), Some(sent)) = (of, sent) {
                update(write, site, base, sent, feed).await?;
            }
            let position = format!("{}_position", text(&sidebar.to_php_string()));
            let position = asked
                .post(&position)
                .map_or(0, |at| at.to_int().saturating_sub(1));
            set(&mut sidebars, sidebar.clone(), widgets);
            place(&mut sidebars, &sidebar, position, &widget);
        }
        set_sidebars_widgets(write, sidebars).await?;
        Ok(Answer::Redirect(site.admin_url("widgets.php?message=0")))
    })
}

/// `$_POST[ "widget-$base" ]` once `widgets-form.php` gave the first
/// template instance sent, of any field, the number of `multi_number`.
fn numbered(asked: &Asked, base: &str) -> Option<Value> {
    let name = Key::String(format!("widget-{base}").into_bytes());
    let number = int(asked, "multi_number");
    let template = asked
        .post
        .iter()
        .find(|(_, fields)| matches!(fields, Value::Array(fields) if is_template(fields)));
    if let Some((found, Value::Array(fields))) = template.filter(|_| number != 0)
        && *found == name
    {
        let first = fields.first().map(|(_, fields)| fields.clone());
        let first = first.map(|fields| (Key::Int(number), fields));
        return Some(Value::Array(first.into_iter().collect()));
    }
    asked.post(&format!("widget-{base}")).cloned()
}

/// `widgets-form.php`'s Clear Inactive Widgets.
pub(super) fn clear_form<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        do_action(write, "sidebar_admin_setup", Vec::new());
        let sidebars = retrieve(write, site).await?;
        if filled(asked, "removeinactivewidgets") {
            clear_inactive(write, sidebars).await?;
        }
        Ok(Answer::Redirect(site.admin_url("widgets.php?message=0")))
    })
}

/// The actions the Ajax saves fire as the screen would.
fn loaded(write: &mut Write<'_>) {
    for hook in ["load-widgets.php", "widgets.php", "sidebar_admin_setup"] {
        do_action(write, hook, Vec::new());
    }
}

/// `wp_ajax_save_widget()`: a widget saved, added or deleted, answered with
/// the form of a widget registered before.
pub(super) fn save<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let base = class(asked);
        let own = extension(asked);
        let of = base.or(own.as_deref());
        let mut widget = field(asked, "widget-id");
        let id_base = field(asked, "id_base");
        let deletes = filled(asked, "delete_widget");
        if let Some(base) = own.as_deref().filter(|_| !deletes) {
            open_form(write, base).await?;
        }
        let fields = asked.post(&format!("widget-{}", text(&id_base)));
        let mut sent = (!deletes).then(|| sent(asked, fields)).flatten();
        if let Some(Value::Array(fields)) = fields
            && is_template(fields)
            && !deletes
        {
            let number = int(asked, "multi_number");
            if number == 0 {
                return Err(Stop::Died(Ajax::Text(ERROR.into())));
            }
            widget = [&id_base, format!("-{number}").as_bytes()].concat();
            sent = sent.map(|(_, fields)| (Key::Int(number), fields));
        }
        let feed = match (&sent, base) {
            (Some((number, fields)), Some("rss")) => read(|| feed(site, number, fields)),
            _ => None,
        };
        loaded(write);
        let registered = registered_widgets(write).await?;
        let registered = registered.into_iter().find(|known| known.id == widget);
        let sidebar = sidebar_key(asked)?;
        if deletes {
            if registered.is_none() {
                return Err(Stop::Died(Ajax::Text(ERROR.into())));
            }
            let mut sidebars = stored_sidebars(write).await?;
            let mut widgets = widgets_of(&sidebars, &sidebar)?;
            without(&mut widgets, &widget);
            deleted(write, asked, &widget, &sidebar);
            if let Some(base) = of {
                delete_instance(write, base, &widget).await?;
            }
            set(&mut sidebars, sidebar, widgets);
            set_sidebars_widgets(write, sidebars).await?;
            return Ok(Ajax::Text(format!("deleted:{}", text(&widget))));
        }
        if let (Some(base), Some(sent)) = (of, sent) {
            update(write, site, base, sent, feed).await?;
        }
        let Some(shown) = registered.filter(|_| !filled(asked, "add_new")) else {
            return Ok(Ajax::Text(String::new()));
        };
        let settings = get_settings(write, &shown.base).await?;
        let instance = shown.number.and_then(|number| {
            let instance = settings
                .iter()
                .find(|(known, _)| *known == Key::Int(number));
            instance.map(|(_, instance)| (number.to_string(), instance))
        });
        let instance = instance
            .as_ref()
            .map(|(number, instance)| (number.as_str(), *instance));
        let form = read(|| site.widget_form(&shown.base, instance, asked.agent));
        let form = form.ok_or(Error::Unported("a widget form"))?;
        Ok(Ajax::Text(form))
    })
}

/// `WP_Customize_Widgets::wp_ajax_update_widget()`: the instance a widget's
/// form in the Customizer makes, signed, and its form, with nothing stored.
pub(super) fn customize<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let error = |code: &str| format!("{{\"success\":false,\"data\":\"{code}\"}}");
        let nonce = asked.request("nonce").and_then(Value::as_bytes);
        let nonce = nonce.unwrap_or_default();
        let may = read(|| {
            site.verify_nonce(nonce, "update-widget")
                && site.current_user_can("edit_theme_options", &[])
        });
        if !may {
            return Ok(Ajax::Text("-1".into()));
        }
        let ctx = super::dashboard::context(asked.user, "", "", site.constants());
        let reading = super::customize::Reading(site, &ctx);
        if !reading.classic_theme() {
            return Err(Error::Unported("a widget of a block theme").into());
        }
        if !filled(asked, "widget-id") {
            return Ok(Ajax::Json(error("missing_widget-id")));
        }
        loaded(write);
        let widget = text(&field(asked, "widget-id"));
        let id = widget.rsplit_once('-').and_then(|(base, number)| {
            let number = Key::from_php_string(number.as_bytes().to_vec());
            matches!(number, Key::Int(0..)).then_some((base, number))
        });
        let (base, number) = id.ok_or(Error::Unported("a widget without a number"))?;
        if core_widgets().all(|class| class != base) {
            open_form(write, base).await?;
        }
        let mut fields = asked.post(&format!("widget-{base}")).cloned();
        if matches!(&fields, Some(Value::Array(fields)) if is_template(fields)) {
            return Ok(Ajax::Json(error("template_widget_not_updatable")));
        }
        if filled(asked, "sanitized_widget_setting") {
            let sent = field(asked, "sanitized_widget_setting");
            let sent = json_decode(&sent).unwrap_or(Value::Null);
            let setting = Widget::Instance(base.to_string());
            let Sanitized::Value(instance) = read(|| setting.sanitize(&reading, &sent)) else {
                return Ok(Ajax::Json(error("widget_setting_unsanitized")));
            };
            fields = Some(Value::Array(vec![(number.clone(), instance)]));
        }
        if filled(asked, "delete_widget") {
            return Err(Error::Unported("a widget deleted from its form").into());
        }
        // The class makes no instance without fields or its `id_base`.
        let named = field(asked, "id_base") == base.as_bytes();
        let updates = named || matches!(fields, Some(Value::Array(_)));
        let sent = sent(asked, fields.as_ref()).filter(|_| updates);
        let feed = match &sent {
            Some((number, fields)) if base == "rss" => read(|| feed(site, number, fields)),
            _ => None,
        };
        let made = match sent {
            Some(sent) => made(write, site, base, sent, feed).await?,
            None => None,
        };
        let stored = get_settings(write, base).await?;
        let instance = made
            .into_iter()
            .chain(stored)
            .find(|(known, _)| *known == number)
            .map(|(_, instance)| instance)
            .ok_or(Error::Unported("a widget that is not registered"))?;
        let number = text(&number.to_php_string());
        let form = read(|| site.customizer_form(base, (&number, &instance), asked.agent));
        let form = form.ok_or(Error::Unported("a widget form"))?;
        let data = object(vec![
            ("form", Value::String(form.into_bytes())),
            (
                "instance",
                read(|| {
                    let made = if updates {
                        instance.clone()
                    } else {
                        Value::Null
                    };
                    js_instance(&reading, base, made)
                }),
            ),
        ]);
        let answer = object(vec![("success", Value::Bool(true)), ("data", data)]);
        let answer = json_encode(&answer).unwrap_or_default();
        Ok(Ajax::Json(text(&answer)))
    })
}

/// `wp_ajax_widgets_order()`: every sidebar's widgets, as dragged.
pub(super) fn order<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    _: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let Some(Value::Array(sent)) = asked.post("sidebars") else {
            return Ok(Ajax::Text("-1".into()));
        };
        let mut sidebars = Vec::new();
        for (sidebar, ids) in sent {
            let ids = match ids {
                Value::Array(_) => {
                    return Err(Error::Unported("a sidebar's order that is an array").into());
                }
                ids => dragged(&ids.to_php_string()),
            };
            sidebars.push((sidebar.clone(), Value::Array(ids)));
        }
        set_sidebars_widgets(write, sidebars).await?;
        Ok(Ajax::Text("1".into()))
    })
}

/// The widgets of a sidebar's `order`, its elements' IDs: what follows the
/// first `_` of each, at its place among them.
fn dragged(order: &[u8]) -> Entries {
    let ids = (0..).zip(order.split(|byte| *byte == b','));
    let ids = ids.filter(|(_, id)| hyscribe_kses::str_contains(id, b"widget-"));
    ids.map(|(at, id)| {
        // `strpos()`'s `false` counts as 0.
        let under = id.iter().position(|byte| *byte == b'_').unwrap_or(0);
        let id = id.get(under + 1..).unwrap_or_default();
        (Key::Int(at), Value::String(id.to_vec()))
    })
    .collect()
}

/// `wp_ajax_delete_inactive_widgets()`.
pub(super) fn delete_inactive<'a>(
    write: &'a mut Write<'_>,
    _: &'a Asked<'a>,
    _: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        loaded(write);
        let sidebars = stored_sidebars(write).await?;
        clear_inactive(write, sidebars).await?;
        Ok(Ajax::Text(String::new()))
    })
}

#[cfg(test)]
pub(crate) mod tests;
