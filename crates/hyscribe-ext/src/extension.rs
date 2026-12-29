// SPDX-License-Identifier: AGPL-3.0-or-later

//! A loaded extension: its component linked once into an `InstancePre`,
//! what its `init` registered, and its fault record.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hyscribe_model::block_templates::{RegisteredPart, RegisteredTemplate};
use hyscribe_model::image_sizes::AddedSize;
use hyscribe_phpser::{Key, Value};
use wasmtime::Engine;
use wasmtime::component::{Component, ComponentExportIndex, Instance, InstancePre};

use crate::clock::{Clock, Spent, Times};
use crate::faults::{self, Counted, Record, Tally};
use crate::host::{Lifecycle, Phase, State, begin, classify, refused};
use crate::limits::bounded;
use crate::manifest::Kind;
use crate::origin;
use crate::resolved::{Event, registration_filter};
use crate::supports::Change;
use crate::tables::Tables;
use crate::value::{Lifted, Lowered};
use crate::{Fault, Grants, Host, Limits, ObjectKind, Site};

/// What a component's SDK names start with.
const SDK: &str = "hyscribe:sdk/";

/// The interfaces only the `theme` world imports (SDK 0.3, ADR 0023).
const THEME_ONLY: [&str; 3] = ["template", "theme-setup", "customize"];

/// `guest.invoke`'s arguments and answer.
pub(crate) type Args<'a> = (u32, &'a [Lowered<'a>]);
pub(crate) type Answered = (Result<Lifted, String>,);

/// What `guest.init` and the lifecycle exports answer.
pub(crate) type Done = (Result<(), String>,);

/// `guest.upgrade`'s argument: the version it last ran.
pub(crate) type Previous<'a> = (&'a str,);

/// `theme-guest.render`'s argument and answer.
pub(crate) type Rendered = (Result<Vec<u8>, String>,);

/// What the host needs to load a package; the manifest's parsing and the
/// package's unpacking are the lifecycle's (MVP 11.3).
pub struct Package<'a> {
    /// A plugin, or a theme of the `theme` world.
    pub kind: Kind,
    /// The WordPress slug: its folder's name and its text domain.
    pub slug: &'a str,
    /// The manifest's `sdk`, which the component's imports and export name.
    pub sdk: &'a str,
    /// The component's bytes, compiled in memory, never read back compiled.
    pub wasm: &'a [u8],
    /// What the administrator approved.
    pub grants: Grants,
    /// Its limits, the defaults or what `[limits]` asked.
    pub limits: Limits,
    /// Its folder, `hyscribe/plugins/<slug>/`, where `faults.txt` lives.
    pub folder: &'a Path,
}

/// `add_action()` or `add_filter()` from `init`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    /// The hook's name.
    pub hook: String,
    /// Added as an action rather than a filter.
    pub action: bool,
    /// The guest's number for its callback.
    pub callback: u32,
    /// `$priority`.
    pub priority: i32,
    /// `$accepted_args`.
    pub accepted_args: u32,
}

/// `register_taxonomy()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taxonomy {
    /// `$taxonomy`.
    pub name: String,
    /// `$object_type`.
    pub object_types: Vec<String>,
    /// `$args`, decoded.
    pub args: Value,
}

/// `register_meta()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaKey {
    /// `$object_type`.
    pub kind: ObjectKind,
    /// `object_subtype`.
    pub subtype: String,
    /// `$meta_key`.
    pub key: String,
    /// `$args`, decoded.
    pub args: Value,
}

/// `register_rest_route()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// `$route_namespace`, one the manifest grants.
    pub namespace: String,
    /// `$route`, a pattern starting with `/`.
    pub path: String,
    /// `methods`.
    pub methods: Vec<String>,
    /// `callback`.
    pub callback: u32,
    /// `permission_callback`, always run first.
    pub permission: u32,
    /// `args`, decoded: each argument's schema by its name, a
    /// `validate_callback` or `sanitize_callback` by number.
    pub args: Value,
    /// `allow_batch` of `array( 'v1' => true )`.
    pub allow_batch: bool,
    /// The route option `schema` (SDK 0.9): the JSON object its callable
    /// answers, if it has one.
    pub schema: Option<std::sync::Arc<str>>,
}

impl Route {
    /// The route `register_rest_route()` registers:
    /// `/{namespace}/{route}`, the route's own slashes trimmed.
    pub fn full(&self) -> String {
        format!("/{}/{}", self.namespace, self.path.trim_matches('/'))
    }

    /// Whether `callback` is one of the route's: its permission callback,
    /// its callback, or one an argument names.
    pub fn owns(&self, callback: u32) -> bool {
        let args = self.args.as_array().unwrap_or_default();
        let named = args.iter().any(|(_, schema)| {
            ["validate_callback", "sanitize_callback"]
                .iter()
                .any(|kind| schema.get_str(kind) == Some(&Value::Int(callback.into())))
        });
        named || callback == self.permission || callback == self.callback
    }
}

/// `add_rewrite_rule()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// `$regex`, matched at the start of the path.
    pub regex: String,
    /// `$query`: `index.php?` and query vars.
    pub query: String,
    /// `$after` is `top`.
    pub top: bool,
}

/// `add_rewrite_endpoint()` (SDK 0.9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// `$name`, path text: names between single slashes.
    pub name: String,
    /// `$places`, the bits of the `EP_*` constants.
    pub places: u32,
    /// `$query_var`, `None` for `false`.
    pub query_var: Option<String>,
}

/// `add_rewrite_tag()` (SDK 0.9), with its query as PHP makes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    /// `%name%`.
    pub tag: String,
    /// `$regex`.
    pub regex: String,
    /// `$query`, or `name=` for an empty one.
    pub query: String,
}

/// What the rewrite rules are made of, in the order `init` registered it:
/// a post type's archive rules go among the rules added before and after it,
/// and the types' and taxonomies' permastructs follow in their order, as
/// tags replace one another and endpoints keep their first place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rewritten {
    /// `add_rewrite_rule()`.
    Rule(Rule),
    /// `register_post_type()`: its name and arguments.
    PostType(String, Value),
    /// `register_taxonomy()`.
    Taxonomy(Taxonomy),
    /// `add_rewrite_endpoint()`.
    Endpoint(Endpoint),
    /// `add_rewrite_tag()`.
    Tag(Tag),
}

/// One registration: a post type or taxonomy as it was given, a change of a
/// type's features, or the next of the rules, endpoints or tags.
#[derive(Clone, Debug)]
pub(crate) enum Registered {
    Rule,
    PostType(String, Value),
    Taxonomy(Taxonomy),
    Support(String, String, Change),
    Endpoint,
    Tag,
}

/// The most widgets an extension registers.
pub const MAX_WIDGETS: usize = 16;

/// The most page templates an extension adds.
pub const MAX_PAGE_TEMPLATES: usize = 128;

/// `register_widget()`: a widget class of an extension (SDK 0.9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widget {
    /// `$id_base`.
    pub id_base: String,
    /// `$name`.
    pub name: String,
    /// `$widget_options['classname']`.
    pub class_name: String,
    /// `$widget_options['description']`.
    pub description: String,
    /// The callback that prints `widget( $args, $instance )`.
    pub render: u32,
    /// The callbacks of `form( $instance )` and
    /// `update( $new_instance, $old_instance )`, if registered.
    pub form: Option<(u32, u32)>,
}

/// A template file of a plugin's package and the callback that prints it
/// (SDK 0.9).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageTemplate {
    /// Its path in the package.
    pub file: String,
    /// The callback that prints it.
    pub render: u32,
}

/// `register_block_type()` from the package's `block.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The block's folder inside the package.
    pub path: String,
    /// `render_callback`, for a dynamic block.
    pub render: Option<u32>,
    /// `skip_inner_blocks` (SDK 0.10).
    pub skips_inner: bool,
}

/// The most blocks of one extension whose `block.json` is read.
const MAX_BLOCK_TYPES: usize = 512;

/// The most a `block.json` may hold.
pub(crate) const MAX_BLOCK_JSON: u64 = 256 << 10;

/// A block `register_block_type()` registered from a `block.json` of the
/// package that names it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BlockType {
    /// `namespace/name`.
    pub(crate) name: String,
    /// The place of the block in the extension's `blocks`.
    pub(crate) index: usize,
    /// The file as decoded, an array.
    pub(crate) metadata: Value,
}

/// A block type as [`Extensions::block`] finds it: its extension's place, the
/// extension, the type and the block it was registered with.
type OwnBlock<'a> = (usize, &'a Extension, &'a BlockType, &'a Block);

/// The block types of `blocks`, read from the `block.json` in each folder
/// of the extension's own `folder`: those with a file that is JSON, an
/// array of at most [`MAX_BLOCK_JSON`] bytes, and a valid name.
fn block_types(folder: &Path, blocks: &[Block]) -> Vec<BlockType> {
    let mut types: Vec<BlockType> = Vec::new();
    for (index, block) in blocks.iter().enumerate().take(MAX_BLOCK_TYPES) {
        let file = folder.join(&block.path).join("block.json");
        let Ok(bytes) = crate::installed::read_at_most(&file, MAX_BLOCK_JSON) else {
            continue;
        };
        let metadata = hyscribe_phpser::json_decode(&bytes).filter(|m| m.as_array().is_some());
        let name = metadata
            .as_ref()
            .and_then(|m| m.get_str("name"))
            .and_then(|name| name.as_bytes())
            .and_then(|name| std::str::from_utf8(name).ok())
            .filter(|name| block_name(name));
        let fits = bytes.len() as u64 <= MAX_BLOCK_JSON;
        let new = name.is_some_and(|name| !types.iter().any(|t| t.name == name));
        if let (Some(name), Some(metadata), true, true) = (name, &metadata, fits, new) {
            types.push(BlockType {
                name: name.to_string(),
                index,
                metadata: metadata.clone(),
            });
        }
    }
    types
}

/// `WP_Block_Type_Registry::register()`'s name rule: lowercase
/// alphanumerics and dashes, a namespace and a name.
pub(crate) fn block_name(name: &str) -> bool {
    let word = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    name.split_once('/')
        .is_some_and(|(space, name)| word(space) && word(name))
}

/// A template file a theme has (`theme-setup.template-file`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateFile {
    /// Its path in the theme, such as `template-parts/header.php`.
    pub file: String,
    /// A page template's `Template Name`.
    pub name: Option<String>,
    /// A page template's `Template Post Type`.
    pub post_types: Vec<String>,
}

/// `add_menu_page()` or `add_submenu_page()` (SDK 0.4).
#[derive(Clone, Debug, PartialEq)]
pub struct AdminPage {
    /// The parent's file or slug; none for a top level page.
    pub parent: Option<String>,
    /// `$page_title`, markup.
    pub page_title: String,
    /// `$menu_title`, markup.
    pub menu_title: String,
    /// `$capability`, which the host checks.
    pub capability: String,
    /// `$menu_slug`.
    pub slug: String,
    /// `$callback`, whose answer the page prints.
    pub callback: u32,
    /// A top level page's `$icon_url`: a `dashicons-*` class, or empty.
    pub icon: String,
    /// `$position`.
    pub position: Option<f64>,
}

/// `wp_add_dashboard_widget()` (SDK 0.9), shown on the Dashboard to the users
/// who hold its capability.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DashboardWidget {
    /// `$widget_id`, which the manifest grants.
    pub id: String,
    /// `$widget_name`, markup.
    pub title: String,
    /// `$callback`, whose answer the widget prints.
    pub callback: u32,
    /// The capability a user needs to see it, checked by the host.
    pub capability: String,
    /// `$context`: `normal`, `side`, `column3` or `column4`.
    pub context: String,
    /// `$priority`: `high`, `core`, `default` or `low`.
    pub priority: String,
}

/// `add_meta_box()` of an extension (SDK 0.10), on the screen of one post
/// type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaBox {
    /// `$id`, which no box of core's has.
    pub id: String,
    /// `$title`, markup.
    pub title: String,
    /// `$callback`, whose answer the box prints.
    pub callback: u32,
    /// The post type whose editor shows it, one the manifest's `[admin]
    /// meta_boxes` names.
    pub screen: String,
    /// `$context`: `normal`, `side` or `advanced`.
    pub context: String,
    /// `$priority`: `high`, `core`, `default` or `low`.
    pub priority: String,
    /// Whether `dbx_post_advanced` added it, amid core's own boxes.
    pub early: bool,
}

/// What an extension did to the meta boxes of an editor: `add_meta_box()` or
/// `remove_meta_box()` of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BoxEvent {
    Add(MetaBox),
    Remove {
        id: String,
        screen: String,
        context: String,
    },
}

/// The most boxes an extension adds.
pub const MAX_META_BOXES: usize = 16;

/// A tab of the Help panel of an extension's own page, as
/// `WP_Screen::add_help_tab()` takes it (SDK 0.10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpTab {
    /// `id`, run through `sanitize_html_class()`.
    pub id: String,
    /// `title`, text.
    pub title: String,
    /// `content`, markup.
    pub content: String,
    /// `priority`, 10 for the default.
    pub priority: i32,
}

/// `WP_Admin_Bar::add_node()` of an extension's item (SDK 0.9), added where
/// `admin_bar_menu` runs at `priority`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarNode {
    /// `id`, which the manifest grants.
    pub id: String,
    /// `parent`: the node it goes under, empty for the top.
    pub parent: String,
    /// `title`, markup.
    pub title: String,
    /// `href`.
    pub href: String,
    /// The capability a user needs to see it, checked by the host.
    pub capability: String,
    /// Where it shows: `front`, `admin` or `both`.
    pub screens: String,
    /// The priority of the `admin_bar_menu` callback that adds it.
    pub priority: i32,
    /// `meta['class']` (SDK 0.10), empty for none.
    pub class: String,
}

/// `register_setting()`: its sanitize callback is a filter on
/// `sanitize_option_{$option}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    /// `$option_group`, which `options.php` saves.
    pub group: String,
    /// `$option_name`, one the manifest grants.
    pub option: String,
    /// `$args`, but its `sanitize_callback`.
    pub args: Value,
}

/// `add_settings_section()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Section {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) callback: Option<u32>,
    pub(crate) page: String,
}

/// `add_settings_field()`, with the `label_for` and `class` its row takes
/// from its `args` when they are not empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) callback: u32,
    pub(crate) page: String,
    pub(crate) section: String,
    pub(crate) args: String,
    pub(crate) label_for: Option<Vec<u8>>,
    pub(crate) class: Option<Vec<u8>>,
}

/// What `init` registered.
#[derive(Debug, Default)]
pub(crate) struct Registrations {
    pub(crate) pages: Vec<AdminPage>,
    pub(crate) dashboard_widgets: Vec<DashboardWidget>,
    pub(crate) meta_box_events: Vec<BoxEvent>,
    pub(crate) bar_nodes: Vec<BarNode>,
    /// `remove_submenu_page()`: the menu and the entry (SDK 0.10).
    pub(crate) hidden_items: Vec<(String, String)>,
    pub(crate) settings: Vec<Setting>,
    pub(crate) sections: Vec<Section>,
    pub(crate) fields: Vec<Field>,
    pub(crate) hooks: Vec<Hook>,
    pub(crate) post_types: Vec<(String, Value)>,
    /// `register_post_status()`: the name and the arguments (SDK 0.9).
    pub(crate) post_statuses: Vec<(String, Value)>,
    pub(crate) taxonomies: Vec<Taxonomy>,
    pub(crate) taxonomy_positions: HashMap<String, usize>,
    pub(crate) meta: Vec<MetaKey>,
    pub(crate) routes: Vec<Route>,
    pub(crate) shortcodes: Vec<(String, u32)>,
    pub(crate) blocks: Vec<Block>,
    pub(crate) templates: Vec<TemplateFile>,
    /// The widgets it registered (SDK 0.9).
    pub(crate) widgets: Vec<Widget>,
    /// The page templates it added (SDK 0.9).
    pub(crate) page_templates: Vec<PageTemplate>,
    pub(crate) rules: Vec<Rule>,
    pub(crate) endpoints: Vec<Endpoint>,
    pub(crate) tags: Vec<Tag>,
    /// The registrations of rules, post types, taxonomies, endpoints and
    /// tags, in their order.
    pub(crate) order: Vec<Registered>,
    /// How often a type or taxonomy was registered again or its features
    /// changed.
    pub(crate) again: usize,
    pub(crate) query_vars: Vec<String>,
    pub(crate) query_var_names: HashSet<String>,
    /// The image sizes it added (SDK 0.8).
    pub(crate) image_sizes: Vec<AddedSize>,
    /// The block templates it registered (SDK 0.9).
    pub(crate) block_templates: Vec<RegisteredTemplate>,
    /// The block template parts it registered (SDK 0.9).
    pub(crate) block_template_parts: Vec<RegisteredPart>,
    /// Its own capabilities and the capabilities each maps to (SDK 0.8).
    pub(crate) meta_caps: Vec<(String, Vec<String>)>,
    /// A registration list reached its cap, and the log says so.
    pub(crate) capped: bool,
}

/// The guest's exports beside `init`, SDK 0.7's `upgrade` and
/// `uninstall`, and a theme's `render`.
#[derive(Clone)]
pub(crate) struct Exports {
    invoke: ComponentExportIndex,
    activate: ComponentExportIndex,
    deactivate: ComponentExportIndex,
    pub(crate) schema: Option<(ComponentExportIndex, ComponentExportIndex)>,
    render: Option<ComponentExportIndex>,
}

/// A package checked, compiled and linked, its `init` not yet run: the
/// costly part of loading, done once for each installed version.
pub(crate) struct Prepared {
    engine: Engine,
    clock: Arc<dyn Clock>,
    constants: Arc<BTreeMap<String, String>>,
    slug: Arc<str>,
    grants: Arc<Grants>,
    declared: Arc<Grants>,
    limits: Limits,
    folder: PathBuf,
    page_status: bool,
    pre: InstancePre<State>,
    init: ComponentExportIndex,
    exports: Exports,
    pub(crate) record: Record,
    pub(crate) visitors: Tally,
    /// The manifest's `name`, which its block templates are shown by.
    pub(crate) name: String,
}

/// Why `init` did not finish, with the reads it made before failing.
pub(crate) struct StartFailed {
    pub(crate) kind: Option<faults::Kind>,
    pub(crate) fault: Fault,
    pub(crate) reads: Vec<crate::host::InitRead>,
}

/// The deciding hooks remembered for an active extension whose `init` failed:
/// each counts as a callback that did not run.
pub(crate) struct FailedStart {
    pub(crate) grants: Arc<Grants>,
    pub(crate) hooks: BTreeSet<String>,
}

/// A loaded extension.
pub struct Extension {
    pub(crate) slug: Arc<str>,
    pub(crate) grants: Arc<Grants>,
    declared: Arc<Grants>,
    pub(crate) limits: Limits,
    clock: Arc<dyn Clock>,
    constants: Arc<BTreeMap<String, String>>,
    folder: PathBuf,
    page_status: bool,
    pre: InstancePre<State>,
    pub(crate) exports: Exports,
    pub(crate) registered: Registrations,
    /// Its blocks with a `block.json`.
    pub(crate) block_types: Vec<BlockType>,
    /// The options its `init` read and what each was.
    pub(crate) init_reads: Vec<crate::host::InitRead>,
    /// The fault record, under the extension's lock.
    record: Mutex<Record>,
    /// The faults of visitors' requests, under a lock of their own.
    visitors: Mutex<Tally>,
    pub(crate) disabled: AtomicBool,
}

impl Host {
    /// Loads an extension that is neither disabled nor revoked (fault record, `origin.txt`):
    /// checks its grants, links it against the SDK only and runs its `init` once.
    pub fn load(&self, package: Package<'_>) -> Result<Extension, Fault> {
        self.prepare(package)?.start(None)
    }

    /// The checks, the compilation and the linking of [`Host::load`].
    pub(crate) fn prepare(&self, package: Package<'_>) -> Result<Prepared, Fault> {
        let declared = package.grants.clone();
        self.prepare_declared(package, declared)
    }

    /// [`Host::prepare`] of a package whose grants are what the site approved
    /// of `declared`, its manifest's (ADR 0032); never more than those.
    pub(crate) fn prepare_declared(
        &self,
        package: Package<'_>,
        declared: Grants,
    ) -> Result<Prepared, Fault> {
        package.grants.check().map_err(Fault::Refused)?;
        let record = faults::read(package.folder).ok_or(Fault::Disabled)?;
        if record.disabled().is_some() {
            return Err(Fault::Disabled);
        }
        let visitors = Tally::read(package.folder);
        let origin = origin::read(package.folder).map_err(Fault::Revoked)?;
        if let Some((_, reason)) = origin.and_then(|origin| origin.revoked) {
            return Err(Fault::Revoked(reason));
        }
        let component = Component::new(&self.engine, package.wasm).map_err(refused)?;
        let types = component.component_type();
        let names = types.imports(&self.engine).map(|(name, _)| name);
        if let Some(fault) = newer_sdk(names, package.sdk) {
            return Err(fault);
        }
        let pre = self.linker.instantiate_pre(&component).map_err(refused)?;
        let mut imports = types.imports(&self.engine).map(|(name, _)| name);
        if let Some(name) = imports.find(|name| !of_sdk(name, package.sdk)) {
            return Err(Fault::Refused(format!(
                "{name} is not of SDK {}, which its manifest names",
                package.sdk
            )));
        }
        let mut imports = types.imports(&self.engine).map(|(name, _)| name);
        let theme_only = |name: &&str| THEME_ONLY.iter().any(|only| of(name, only));
        if let Some(name) = imports
            .find(theme_only)
            .filter(|_| package.kind == Kind::Plugin)
        {
            return Err(Fault::Refused(format!(
                "{name} is a theme's, not a plugin's"
            )));
        }
        let theme_guest = format!("{SDK}theme-guest@{}.0", package.sdk);
        let render = match package.kind {
            Kind::Plugin => None,
            Kind::Theme => {
                let found = component.get_export_index(None, &theme_guest);
                let render = found.and_then(|at| component.get_export_index(Some(&at), "render"));
                Some(render.ok_or(Fault::Refused(format!("no {theme_guest}")))?)
            }
        };
        let guest = format!("{SDK}guest@{}.0", package.sdk);
        let found = component.get_export_index(None, &guest).and_then(|guest| {
            let export = |name| component.get_export_index(Some(&guest), name);
            let all = export("init").zip(export("invoke"));
            let all = all.zip(export("activate")).zip(export("deactivate"));
            // SDK 0.7's: an earlier SDK's guest has neither.
            let lifecycle = export("upgrade").zip(export("uninstall"));
            all.map(|(((init, invoke), activate), deactivate)| {
                let exports = Exports {
                    invoke,
                    activate,
                    deactivate,
                    schema: lifecycle,
                    render: None,
                };
                (init, exports)
            })
        });
        let (init, mut exports) = found.ok_or(Fault::Refused(format!("no {guest}")))?;
        exports.render = render;
        Ok(Prepared {
            engine: self.engine.clone(),
            clock: self.clock.clone(),
            constants: self.constants.clone(),
            slug: Arc::from(package.slug),
            grants: Arc::new(package.grants),
            declared: Arc::new(declared),
            limits: package.limits,
            folder: package.folder.to_path_buf(),
            page_status: crate::manifest::since(package.sdk, crate::manifest::ENDPOINTS),
            pre,
            init,
            exports,
            record,
            visitors,
            name: String::new(),
        })
    }
}

impl Prepared {
    /// The host's wall clock, which a stalled `init` waits by.
    pub(crate) fn wall(&self) -> Duration {
        self.clock.wall()
    }

    /// The approved grants this package runs with.
    pub(crate) fn grants(&self) -> &Arc<Grants> {
        &self.grants
    }

    /// Counts a fault of `init`; answers whether it disabled the extension,
    /// and a fault when the record could not be written.
    pub(crate) fn count(&mut self, fault: Counted) -> (bool, Option<Fault>) {
        let disabled = self.record.count(fault);
        let written = faults::write(&self.folder, &self.record);
        (
            disabled,
            written.err().map(|e| Fault::Unrecorded(e.to_string())),
        )
    }

    /// Counts a fault of `init` in a visitor's request: whether the log is
    /// told of this one, and a fault when the record could not be written.
    pub(crate) fn count_visitor(&mut self, fault: Counted) -> (bool, Option<Fault>) {
        let Some(due) = self.visitors.count(fault) else {
            return (false, None);
        };
        let written = faults::write_visitors(&self.folder, &due);
        (
            true,
            written.err().map(|e| Fault::Unrecorded(e.to_string())),
        )
    }

    /// Runs `init` once in an instance of its own, its option reads from
    /// `site`, none without one: the loaded extension.
    pub(crate) fn start(&self, site: Option<&Arc<dyn Site>>) -> Result<Extension, Fault> {
        self.start_with(site).map_err(|failed| failed.fault)
    }

    /// [`Prepared::start`], keeping its fault kind and the reads `init` made
    /// before it failed.
    pub(crate) fn start_with(
        &self,
        site: Option<&Arc<dyn Site>>,
    ) -> Result<Extension, StartFailed> {
        let (exports, init) = (self.exports.clone(), &self.init);
        let mut store = State::store(
            &self.engine,
            (&self.grants, &self.slug),
            Phase::Init,
            self.limits.memory(),
            &self.clock,
        );
        store.data_mut().init_site = site.cloned();
        store.data_mut().declared = self.declared.clone();
        store.data_mut().constants = self.constants.clone();
        store.data_mut().folder = self.folder.clone();
        store.data_mut().page_status = self.page_status;
        begin(&mut store, bounded(self.limits.call()));
        let answer = self
            .pre
            .instantiate(&mut store)
            .and_then(|instance| {
                instance
                    .get_typed_func::<Args<'_>, Answered>(&mut store, &exports.invoke)
                    .and_then(|_| {
                        instance.get_typed_func::<(), Done>(&mut store, &exports.activate)
                    })
                    .and_then(|_| {
                        instance.get_typed_func::<(), Done>(&mut store, &exports.deactivate)
                    })
                    .and_then(|_| {
                        exports.schema.iter().try_for_each(|(upgrade, uninstall)| {
                            instance
                                .get_typed_func::<Previous<'_>, Done>(&mut store, upgrade)
                                .and_then(|_| {
                                    instance.get_typed_func::<(), Done>(&mut store, uninstall)
                                })
                                .map(drop)
                        })
                    })
                    .and_then(|_| match &exports.render {
                        Some(render) => {
                            let typed =
                                instance.get_typed_func::<(&str,), Rendered>(&mut store, render);
                            typed.map(drop)
                        }
                        None => Ok(()),
                    })
                    .and_then(|()| instance.get_typed_func::<(), Done>(&mut store, init))
            })
            .and_then(|init| init.call(&mut store, ()));
        match answer {
            Ok((Ok(()),)) => {}
            Ok((Err(why),)) => {
                return Err(StartFailed {
                    kind: None,
                    fault: Fault::Refused(why),
                    reads: store.into_data().init_reads,
                });
            }
            Err(e) => {
                let (kind, fault) = classify(&e, store.data());
                return Err(StartFailed {
                    kind,
                    fault,
                    reads: store.into_data().init_reads,
                });
            }
        }
        let state = store.into_data();
        let block_types = block_types(&self.folder, &state.registered.blocks);
        // Shown by the plugin's name, as `get_plugin_data()` reads it.
        let mut block_templates = state.registered.block_templates;
        for template in &mut block_templates {
            template.author = self.name.clone().into_bytes();
        }
        let mut block_template_parts = state.registered.block_template_parts;
        for part in &mut block_template_parts {
            part.author = self.name.clone().into_bytes();
        }
        Ok(Extension {
            slug: self.slug.clone(),
            grants: self.grants.clone(),
            declared: self.declared.clone(),
            limits: self.limits,
            clock: self.clock.clone(),
            constants: self.constants.clone(),
            folder: self.folder.clone(),
            page_status: self.page_status,
            pre: self.pre.clone(),
            exports,
            registered: Registrations {
                block_templates,
                block_template_parts,
                query_var_names: HashSet::new(),
                ..state.registered
            },
            block_types,
            init_reads: state.init_reads,
            record: Mutex::new(self.record.clone()),
            visitors: Mutex::new(self.visitors.clone()),
            disabled: AtomicBool::new(false),
        })
    }
}

/// An SDK import's interface and version.
fn sdk_import(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix(SDK).and_then(|name| name.split_once('@'))
}

/// Wasmtime has validated the import names. Print only the numeric version,
/// never an interface name or build metadata supplied by the component.
pub(crate) fn newer_sdk<'a>(imports: impl Iterator<Item = &'a str>, sdk: &str) -> Option<Fault> {
    let release = |version: &str| {
        let mut parts = version.split('.').map(|part| part.parse::<u64>().ok());
        parts.next().flatten().zip(parts.next().flatten())
    };
    let versions = imports.filter_map(|name| {
        let (_, version) = sdk_import(name)?;
        let patch = version.split(['.', '-', '+']).nth(2);
        let patch = patch.and_then(|patch| patch.parse::<u64>().ok());
        patch
            .zip(release(version))
            .map(|(patch, built)| (built, patch))
    });
    let (built, patch) = versions.max()?;
    // A version that cannot be read is never taken as one that fits.
    let latest = crate::manifest::SDK.last().copied().unwrap_or_default();
    let version = format!("{}.{}.{patch}", built.0, built.1);
    let why = if release(latest).is_none_or(|latest| built > latest) {
        format!("built for SDK {version}, this HyScribe supports up to SDK {latest}")
    } else if release(sdk).is_none_or(|sdk_release| built > sdk_release) {
        format!("built for SDK {version}, the manifest declares SDK {sdk}")
    } else {
        return None;
    };
    Some(Fault::Refused(why))
}

/// Whether an import is the SDK's interface `interface`, any version.
pub(crate) fn of(name: &str, interface: &str) -> bool {
    sdk_import(name).is_some_and(|(named, _)| named == interface)
}

/// Whether an import is one of SDK `sdk`'s interfaces, any patch version.
pub(crate) fn of_sdk(name: &str, sdk: &str) -> bool {
    sdk_import(name).is_some_and(|(_, version)| {
        version
            .strip_prefix(sdk)
            .is_some_and(|patch| patch.starts_with('.'))
    })
}

impl Extension {
    /// The extension's own folder.
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Its slug.
    pub fn slug(&self) -> &str {
        &self.slug
    }

    /// Whether it was disabled since it loaded.
    pub fn disabled(&self) -> bool {
        self.disabled.load(Ordering::Relaxed)
    }

    /// Its fault record as it stands.
    pub fn record(&self) -> Record {
        self.record
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Its visitors' fault tally as it stands.
    pub(crate) fn visitors(&self) -> Tally {
        self.visitors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The hooks its `init` added.
    pub fn hooks(&self) -> &[Hook] {
        &self.registered.hooks
    }

    /// The post types it registered, with their arguments.
    pub fn post_types(&self) -> &[(String, Value)] {
        &self.registered.post_types
    }

    /// The post statuses it registered, with their arguments.
    pub fn post_statuses(&self) -> &[(String, Value)] {
        &self.registered.post_statuses
    }

    /// The taxonomies it registered.
    pub fn taxonomies(&self) -> &[Taxonomy] {
        &self.registered.taxonomies
    }

    /// The meta keys it registered.
    pub fn meta(&self) -> &[MetaKey] {
        &self.registered.meta
    }

    /// Its REST routes.
    pub fn routes(&self) -> &[Route] {
        &self.registered.routes
    }

    /// What its `init` registered of rules, post types, taxonomies, endpoints
    /// and tags, in the order registered, a name as often as it was.
    pub(crate) fn events(&self) -> impl Iterator<Item = Event<'_>> {
        let registered = &self.registered;
        let mut rules = registered.rules.iter();
        let (mut endpoints, mut tags) = (registered.endpoints.iter(), registered.tags.iter());
        registered.order.iter().filter_map(move |kind| match kind {
            Registered::Rule => rules.next().cloned().map(Rewritten::Rule).map(Event::Other),
            Registered::PostType(name, args) => Some(Event::PostType(name, args)),
            Registered::Taxonomy(taxonomy) => Some(Event::Taxonomy(taxonomy)),
            Registered::Support(name, feature, change) => {
                Some(Event::Support(name, feature, *change))
            }
            Registered::Endpoint => {
                let next = endpoints.next().cloned();
                next.map(Rewritten::Endpoint).map(Event::Other)
            }
            Registered::Tag => tags.next().cloned().map(Rewritten::Tag).map(Event::Other),
        })
    }

    /// The image sizes it added, in the order added.
    pub fn image_sizes(&self) -> &[AddedSize] {
        &self.registered.image_sizes
    }

    /// The block templates it registered, in the order registered.
    pub fn block_templates(&self) -> &[RegisteredTemplate] {
        &self.registered.block_templates
    }

    /// The block template parts it registered, in the order registered.
    pub fn block_template_parts(&self) -> &[RegisteredPart] {
        &self.registered.block_template_parts
    }

    /// The query vars it added.
    pub fn query_vars(&self) -> &[String] {
        &self.registered.query_vars
    }

    /// Whether the request `queried` is of a post type or taxonomy this
    /// extension registered, or of the page the administrator approved for
    /// one of its `[templates] pages` options.
    pub(crate) fn owns(&self, queried: &crate::request::Queried) -> bool {
        let post_type = queried.post_type.as_ref();
        let taxonomy = queried.taxonomy.as_ref();
        post_type.is_some_and(|name| {
            self.registered
                .post_types
                .iter()
                .any(|(own, _)| own == name)
        }) || taxonomy.is_some_and(|name| self.registered.taxonomy_positions.contains_key(name))
            || self.grants.takes_page(queried)
    }

    /// The widgets it registered, in the order registered.
    pub fn widgets(&self) -> &[Widget] {
        &self.registered.widgets
    }

    /// The page templates it added, in the order added.
    pub fn page_templates(&self) -> &[PageTemplate] {
        &self.registered.page_templates
    }

    /// Its shortcodes and their callbacks.
    pub fn shortcodes(&self) -> &[(String, u32)] {
        &self.registered.shortcodes
    }

    /// Its blocks.
    pub fn blocks(&self) -> &[Block] {
        &self.registered.blocks
    }

    /// Its admin pages, in the order added.
    pub fn pages(&self) -> &[AdminPage] {
        &self.registered.pages
    }

    /// Its dashboard widgets, in the order added.
    pub fn dashboard_widgets(&self) -> &[DashboardWidget] {
        &self.registered.dashboard_widgets
    }

    /// What it did to the meta boxes in `init`.
    pub(crate) fn meta_box_events(&self) -> &[BoxEvent] {
        &self.registered.meta_box_events
    }

    /// Its admin bar items, in the order added.
    pub fn bar_nodes(&self) -> &[BarNode] {
        &self.registered.bar_nodes
    }

    /// The menu entries it takes out of the menu.
    pub fn hidden_items(&self) -> &[(String, String)] {
        &self.registered.hidden_items
    }

    /// Its settings, in the order registered.
    pub fn settings(&self) -> &[Setting] {
        &self.registered.settings
    }

    /// A theme's template files.
    pub(crate) fn templates(&self) -> &[TemplateFile] {
        &self.registered.templates
    }

    /// A fresh instance in `phase`, its first call bounded by `budget`.
    pub(crate) fn instantiate(
        &self,
        engine: &Engine,
        phase: Phase,
        (budget, spent): (Times, Spent),
    ) -> (wasmtime::Store<State>, wasmtime::Result<Instance>) {
        let mut store = State::store(
            engine,
            (&self.grants, &self.slug),
            phase,
            self.limits.memory(),
            &self.clock,
        );
        store.data_mut().answers = (self.limits.db_rows(), self.limits.db_bytes());
        store.data_mut().room = self.limits.room();
        store.data_mut().declared = self.declared.clone();
        store.data_mut().constants = self.constants.clone();
        store.data_mut().folder = self.folder.clone();
        store.data_mut().page_status = self.page_status;
        store.data_mut().meter.adds_to(spent);
        begin(&mut store, budget);
        let instance = self.pre.instantiate(&mut store);
        (store, instance)
    }

    /// A theme's `render`.
    pub(crate) fn render(&self) -> Option<&ComponentExportIndex> {
        self.exports.render.as_ref()
    }

    /// The index of `invoke`.
    pub(crate) fn invoke(&self) -> &ComponentExportIndex {
        &self.exports.invoke
    }

    /// The index of a lifecycle export: none for `upgrade` and `uninstall`
    /// before SDK 0.7.
    pub(crate) fn lifecycle(&self, which: Lifecycle) -> Option<&ComponentExportIndex> {
        let schema = self.exports.schema.as_ref();
        match which {
            Lifecycle::Activate => Some(&self.exports.activate),
            Lifecycle::Deactivate => Some(&self.exports.deactivate),
            Lifecycle::Upgrade => schema.map(|(upgrade, _)| upgrade),
            Lifecycle::Uninstall => schema.map(|(_, uninstall)| uninstall),
        }
    }

    /// Counts a fault; three within ten minutes disable it. The record is
    /// rewritten under the extension's lock; a failed write is reported.
    pub(crate) fn count(&self, fault: Counted) -> Option<Fault> {
        let mut record = self.record.lock().unwrap_or_else(PoisonError::into_inner);
        if record.count(fault) {
            self.disabled.store(true, Ordering::Relaxed);
        }
        let written = faults::write(&self.folder, &record);
        written.err().map(|e| Fault::Unrecorded(e.to_string()))
    }

    /// Counts a fault in the request of someone who may not manage plugins,
    /// which never disables it: whether the log is told of this one, and a
    /// failed write.
    pub(crate) fn count_visitor(&self, fault: Counted) -> (bool, Option<Fault>) {
        let mut tally = self.visitors.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(due) = tally.count(fault) else {
            return (false, None);
        };
        let written = faults::write_visitors(&self.folder, &due);
        (
            true,
            written.err().map(|e| Fault::Unrecorded(e.to_string())),
        )
    }

    /// Whether the log is told of a fault at `at` in a visitor's request that
    /// does not count.
    pub(crate) fn tell_visitor(&self, at: u64) -> bool {
        let mut tally = self.visitors.lock().unwrap_or_else(PoisonError::into_inner);
        tally.tell(at)
    }
}

/// The active extensions, in load order, and each hook's callbacks across
/// them by priority, then in the order added, as WordPress runs them.
pub struct Extensions {
    pub(crate) list: Vec<Arc<Extension>>,
<<<<<<< HEAD
    pub(crate) pages: Vec<(usize, AdminPage)>,
=======
    /// Active extensions whose `init` failed, with their remembered deciding hooks.
    pub(crate) failed: Vec<Arc<FailedStart>>,
>>>>>>> gh-start-fails
    pub(crate) chains: BTreeMap<String, Vec<(usize, usize)>>,
    /// Each block type's place: the extension, then its `block_types`, the
    /// first registered of a name.
    pub(crate) block_names: BTreeMap<String, (usize, usize)>,
    /// `block_hooks` of the blocks: anchor, position, hooked block, in the
    /// order the blocks were registered.
    pub(crate) block_hooks: Vec<(String, String, String)>,
    /// Each widget's place: the extension, then its `registered.widgets`,
    /// the last registered of an `id_base`.
    pub(crate) widget_names: BTreeMap<String, (usize, usize)>,
    /// The tables of the active plugins, whose indexes one that is
    /// uninstalled leaves.
    pub(crate) others: Vec<Tables>,
    /// Whether an extension filters what post types and taxonomies are
    /// registered with.
    pub(crate) filters_types: bool,
}

/// Register each plugin's own pages first. An add-on can load before
/// the parent but cannot claim the parent's slug or one of its entries.
fn admin_pages(list: &[Arc<Extension>]) -> Vec<(usize, AdminPage)> {
    let mut tops = HashMap::new();
    let mut seen = HashSet::new();
    let mut active = Vec::new();
    let mut pending = Vec::new();
    for (ext, extension) in list.iter().enumerate() {
        for page in extension.pages() {
            if let Some(parent) = page.parent.as_deref()
                && !crate::calls::PARENTS.contains(&parent)
                && !parent.starts_with("edit.php?post_type=")
                && tops.get(parent) != Some(&ext)
            {
                pending.push((ext, parent, page));
                continue;
            }
            if seen.insert(page.slug.as_str()) {
                if page.parent.is_none() {
                    tops.insert(page.slug.as_str(), ext);
                }
                active.push((ext, page.clone()));
            }
        }
    }
    for (ext, parent, page) in pending {
        if tops.contains_key(parent) && seen.insert(page.slug.as_str()) {
            active.push((ext, page.clone()));
        }
    }
    active
}

impl Extensions {
    /// The active set, in the order the extensions load.
    pub fn new(list: Vec<Arc<Extension>>) -> Extensions {
        let mut chains: BTreeMap<String, Vec<(i32, usize, usize)>> = BTreeMap::new();
        for (ext, extension) in list.iter().enumerate() {
            for (n, hook) in extension.registered.hooks.iter().enumerate() {
                let chain = chains.entry(hook.hook.clone()).or_default();
                chain.push((hook.priority, ext, n));
            }
        }
        let mut hooks = chains.keys();
        let filters_types = hooks.any(|hook| registration_filter(hook).is_some());
        let chains = chains
            .into_iter()
            .map(|(hook, mut chain)| {
                chain.sort();
                (
                    hook,
                    chain.into_iter().map(|(_, ext, n)| (ext, n)).collect(),
                )
            })
            .collect();
        let mut block_names = BTreeMap::new();
        let mut block_hooks = Vec::new();
        for (ext, extension) in list.iter().enumerate() {
            for (n, block) in extension.block_types.iter().enumerate() {
                if block_names.contains_key(&block.name) {
                    continue;
                }
                block_names.insert(block.name.clone(), (ext, n));
                let hooks = block
                    .metadata
                    .get_str("blockHooks")
                    .and_then(Value::as_array);
                for (anchor, position) in hooks.unwrap_or_default() {
                    let (Key::String(anchor), Some(position)) = (anchor, position.as_bytes())
                    else {
                        continue;
                    };
                    let (anchor, position) = (utf8(anchor), utf8(position));
                    // `register_block_type_from_metadata()`: block.json's
                    // camel cased positions, none of which hooks a block
                    // to itself.
                    let position = position.as_deref().and_then(|position| match position {
                        "before" | "after" => Some(position),
                        "firstChild" => Some("first_child"),
                        "lastChild" => Some("last_child"),
                        _ => None,
                    });
                    let own = anchor.as_ref() == Some(&block.name);
                    if let (Some(anchor), Some(position), false) = (anchor, position, own) {
                        block_hooks.push((anchor, position.to_string(), block.name.clone()));
                    }
                }
            }
        }
        let mut widget_names = BTreeMap::new();
        for (ext, extension) in list.iter().enumerate() {
            for (n, widget) in extension.registered.widgets.iter().enumerate() {
                widget_names.insert(widget.id_base.clone(), (ext, n));
            }
        }
        Extensions {
            pages: admin_pages(&list),
            list,
            failed: Vec::new(),
            chains,
            block_names,
            block_hooks,
            widget_names,
            others: Vec::new(),
            filters_types,
        }
    }

    /// The extensions, in load order.
    #[cfg(test)]
    pub(crate) fn list(&self) -> &[Arc<Extension>] {
        &self.list
    }

    /// The block type `name` with its extension, that extension's place and
    /// the block it registered it with, the first registered of a name.
    pub(crate) fn block(&self, name: &str) -> Option<OwnBlock<'_>> {
        let place = self.block_names.get(name).copied();
        let found = place.and_then(|(ext, n)| self.list.get(ext).map(|e| (ext, &**e, n)));
        let found = found.and_then(|(ext, e, n)| e.block_types.get(n).map(|block| (ext, e, block)));
        found.and_then(|(ext, e, block)| {
            let registered = e.registered.blocks.get(block.index);
            registered.map(|registered| (ext, e, block, registered))
        })
    }

    /// The widget registered last as `id_base` with its extension and that
    /// extension's place.
    pub(crate) fn widget(&self, id_base: &str) -> Option<(usize, &Extension, &Widget)> {
        let place = self.widget_names.get(id_base).copied();
        let found = place.and_then(|(ext, n)| self.list.get(ext).map(|e| (ext, &**e, n)));
        found.and_then(|(ext, e, n)| e.registered.widgets.get(n).map(|widget| (ext, e, widget)))
    }

    /// Whether an extension whose `init` failed remembers `hook`.
    pub(crate) fn failed_has(&self, hook: &str) -> bool {
        self.failed.iter().any(|failed| failed.hooks.contains(hook))
    }

    /// The registration of a chain's entry.
    pub(crate) fn hook(&self, (ext, n): (usize, usize)) -> Option<&Hook> {
        let extension = self.list.get(ext);
        extension.and_then(|extension| extension.registered.hooks.get(n))
    }
}

fn utf8(bytes: &[u8]) -> Option<String> {
    String::from_utf8(bytes.to_vec()).ok()
}
