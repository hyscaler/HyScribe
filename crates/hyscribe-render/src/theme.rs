// SPDX-License-Identifier: AGPL-3.0-or-later

//! Block themes as data (docs/EXTENSIONS.md): templates, template parts and
//! patterns. The embedded themes, Twenty Twenty-Five (the default install's)
//! among them, are built in; each port lives in `themes/<slug>/`. A child
//! theme (`Template:` in its `style.css`) has only its own files: lookups go
//! to it first and then to its parent, as PHP's do.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use hyscribe_phpser::{Key, Value, is_empty_string, json_decode, wp_array_set};
use hyscribe_theme_json::{BlockType as Metadata, Sources};

use crate::formatting::sanitize_title;
use crate::registry::BlockType;
use crate::template_types::{allowed_area, areas_filtered, named_areas};
pub use hyscribe_theme_json::{GlobalStyles, THEME_SUPPORTS, ThemeSupport};

pub mod headers;

/// A theme port's data, embedded at build time from its folder in
/// `themes/` (build.rs).
#[derive(Debug)]
pub(crate) struct Data {
    slug: &'static str,
    /// Every file of the theme but its PHP, by path, with its content type.
    files: &'static [(&'static str, &'static str, &'static [u8])],
    /// The export's own files, which are not served.
    patterns: &'static [u8],
    registered: &'static [u8],
    styles: &'static [u8],
}

impl Data {
    /// One of the theme's files as the web server sends it from the
    /// theme's folder: its content type and bytes.
    fn file(&self, path: &str) -> Option<(&'static str, &'static [u8])> {
        self.files
            .iter()
            .find(|(name, _, _)| *name == path)
            .map(|(_, content_type, bytes)| (*content_type, *bytes))
    }

    /// The embedded theme this one is a child of: the one `Template` in its
    /// `style.css` names, when it names another.
    fn parent(&self) -> Option<&'static Data> {
        let template = header(self.style_css(), "Template");
        THEMES
            .iter()
            .find(|data| data.slug == template && data.slug != self.slug)
    }

    /// The text of the theme's `style.css`.
    fn style_css(&self) -> &'static str {
        let css = self.file("style.css").map_or(&[][..], |(_, bytes)| bytes);
        std::str::from_utf8(css).unwrap_or_default()
    }

    /// The names (without folder and extension) and contents of the theme's
    /// files in `folder` ending in `extension`.
    fn folder(
        &self,
        folder: &'static str,
        extension: &'static str,
    ) -> impl Iterator<Item = (&'static str, &'static [u8])> {
        self.files.iter().filter_map(move |(name, _, bytes)| {
            let rest = name.strip_prefix(folder)?.strip_prefix('/')?;
            Some((rest.strip_suffix(extension)?, *bytes))
        })
    }
}

include!(concat!(env!("OUT_DIR"), "/themes.rs"));

/// The theme the site falls back to, `WP_DEFAULT_THEME`.
pub const DEFAULT: &str = "ipsum";

/// The slugs of the embedded themes, in order.
pub fn slugs() -> impl Iterator<Item = &'static str> {
    THEMES.iter().map(|data| data.slug)
}

/// What the Themes screen lists of the embedded theme `slug` that its files
/// give, as `reference/rest/registered.php` exports it: `id`, `name`,
/// `description`, `author`, `authorAndUri`, `tags` and `version`.
pub fn screen_entry(slug: &str) -> Option<Value> {
    let data = THEMES.iter().find(|data| data.slug == slug)?;
    let registered = json_decode(data.registered).unwrap_or_default();
    registered.get_str("themes_screen").cloned()
}

/// The fields of the embedded theme `slug` that the themes route answers,
/// as `reference/rest/registered.php` exports them with the theme active.
pub fn rest_entry(slug: &str) -> Option<Vec<(Key, Value)>> {
    let data = THEMES.iter().find(|data| data.slug == slug)?;
    let registered = json_decode(data.registered).unwrap_or_default();
    registered
        .get_str("rest")
        .and_then(Value::as_array)
        .map(<[_]>::to_vec)
}

/// The template of the embedded theme `slug`, `get_template()`: its
/// parent's slug when it is a child theme, else its own.
pub fn template_of(slug: &str) -> Option<&'static str> {
    let data = THEMES.iter().find(|data| data.slug == slug)?;
    Some(data.parent().map_or(data.slug, |parent| parent.slug))
}

/// `WP_Theme::get( 'Name' )` for an embedded theme, or the stylesheet
/// when WordPress could not find the theme.
pub fn name_of(slug: &str) -> String {
    match THEMES.iter().find(|data| data.slug == slug) {
        Some(data) => header(data.style_css(), "Theme Name"),
        None => slug.to_owned(),
    }
}

/// `get_theme_mods()`. Only a missing or false option falls back to the
/// name used before 3.4. The admin moves it before the array check.
pub fn mods(
    stylesheet: &str,
    option: impl Fn(&str) -> Option<Vec<u8>>,
    header: impl FnOnce() -> String,
    migrate: impl FnOnce(&str),
) -> Value {
    let read = |name: &str| {
        option(name)
            .as_deref()
            .map_or(Value::Bool(false), crate::classic::unserialized)
    };
    let mut mods = read(&format!("theme_mods_{stylesheet}"));
    if mods == Value::Bool(false) {
        let name = match read("current_theme") {
            Value::Bool(false) => header(),
            name => String::from_utf8_lossy(&name.to_php_string()).into_owned(),
        };
        mods = read(&format!("mods_{name}"));
        if mods != Value::Bool(false) {
            migrate(&name);
        }
    }
    match mods {
        Value::Array(_) => mods,
        _ => Value::Array(Vec::new()),
    }
}

/// The `Theme Name` of the parent of the embedded child theme `slug`, none
/// for a theme that is no child.
pub fn parent_name(slug: &str) -> Option<String> {
    let data = THEMES.iter().find(|data| data.slug == slug)?;
    let parent = data.parent()?;
    Some(header(parent.style_css(), "Theme Name"))
}

/// The embedded theme `slug` names, or else the default, as WordPress
/// falls back to its default theme.
pub fn resolve(slug: &str) -> &'static str {
    slugs().find(|known| *known == slug).unwrap_or(DEFAULT)
}

/// One of an embedded theme's files, as the web server sends it from the
/// theme's folder: its content type and bytes.
pub fn theme_file(slug: &str, path: &str) -> Option<(&'static str, &'static [u8])> {
    THEMES
        .iter()
        .find(|data| data.slug == slug)
        .and_then(|data| data.file(path))
}

/// The theme's style variations, `WP_Theme_JSON_Resolver::get_style_variations()`:
/// a package's as its folders hold them, an embedded theme's as compiled in.
pub(crate) fn style_variations(theme: &Theme) -> Vec<Value> {
    if let Some(package) = &theme.package {
        return variations_of((package.variations)());
    }
    let files = |data: &'static Data| {
        let styles = data.files.iter().filter(|(name, _, _)| is_variation(name));
        let styles = styles.map(|(name, _, bytes)| (format!("{}/{name}", data.slug), *bytes));
        styles.collect::<Vec<(String, &[u8])>>()
    };
    variations_of((files(theme.data), theme.parent.map_or_else(Vec::new, files)))
}

/// Whether `path`, in a theme's folder, is one of its style variations.
fn is_variation(path: &str) -> bool {
    path.starts_with("styles/") && path.ends_with(".json")
}

/// The variations of a theme's files that are not for a block type, and those
/// of its parent's that a child has no file of the same name for, in path
/// order, one without a title named for its file. A path starts with the
/// theme's slug, as PHP's start with its folder.
fn variations_of<B: AsRef<[u8]>>((mut found, parent): Files<B>) -> Vec<Value> {
    let base = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    let own: Vec<String> = found.iter().map(|(path, _)| base(path)).collect();
    let inherited = parent.into_iter();
    found.extend(inherited.filter(|(path, _)| !own.contains(&base(path))));
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let titled = |(path, bytes): (String, B)| {
        let mut variation = json_decode(bytes.as_ref())?;
        let untitled = variation.get_str("title").is_none_or(Value::is_empty);
        if let (true, Value::Array(fields)) = (untitled, &mut variation) {
            let title = base(&path);
            let title = title.strip_suffix(".json").unwrap_or(&title).into();
            fields.retain(|(key, _)| key.to_php_string() != b"title");
            fields.push((Key::String(b"title".to_vec()), Value::String(title)));
        }
        Some(variation)
    };
    let variations = found.into_iter().filter_map(titled);
    variations
        .filter(|variation| variation.get_str("blockTypes").is_none())
        .collect()
}

/// The scope of a block variation the inserter lists.
fn inserter() -> Value {
    let scope = Value::String(b"inserter".to_vec());
    Value::Array(vec![(Key::Int(0), scope)])
}

/// The files of a theme and those of its parent, by path from the themes
/// folder.
pub type Files<B> = (Vec<(String, B)>, Vec<(String, B)>);

/// What a theme package gives of the classic theme it serves (ADR 0023),
/// for the REST API and the editors to read as an embedded theme's.
pub struct Package {
    /// Its stylesheet.
    pub slug: String,
    /// Its template, its parent's stylesheet for a child theme.
    pub template: String,
    /// Its `style.css`, or as much of it as holds the headers.
    pub style: String,
    /// Its global styles, as [`classic_global_styles`] builds them.
    pub global: Arc<GlobalStyles>,
    /// `$_wp_theme_features`: what `get_theme_support()` answers of each
    /// feature it and core support.
    pub features: Vec<(String, Value)>,
    /// The post formats it supports.
    pub formats: Vec<&'static str>,
    /// Its page templates: each file, name and the post types it is for.
    pub templates: Vec<(String, String, Vec<String>)>,
    /// Reads the JSON files of its `styles` folder and its parent's.
    pub variations: ReadFiles,
    /// Reads the HTML files of its `parts` folder and its parent's.
    pub parts: ReadFiles,
    /// What its setup registered.
    pub registers: Registers,
}

/// What reads a package's files of a kind once they are asked for.
pub type ReadFiles = Box<dyn Fn() -> Files<Vec<u8>> + Send + Sync>;

/// What a classic theme registers for the editors, each list in its
/// registry's order.
#[derive(Clone, Debug, Default)]
pub struct Registers {
    /// Each block style's block and properties.
    pub block_styles: Vec<(String, Value)>,
    /// Each pattern's name and properties, its name among them.
    pub patterns: Vec<(String, Value)>,
    /// Each pattern category's name and properties, its name among them.
    pub categories: Vec<(String, Value)>,
}

/// What the active plugins register beside the theme and core, and take out
/// of the registries.
#[derive(Clone, Debug, Default)]
pub struct PluginPatterns {
    /// Each pattern's name and properties, its name among them.
    pub patterns: Vec<(String, Value)>,
    /// Each category's, as `patterns`.
    pub categories: Vec<(String, Value)>,
    /// The names of core's patterns taken out.
    pub removed: Vec<String>,
    /// The names of core's categories taken out.
    pub removed_categories: Vec<String>,
}

impl PluginPatterns {
    /// A plugin's pattern, as [`Theme::pattern_entry`].
    pub fn pattern(&self, slug: &[u8]) -> Option<&Value> {
        let mut known = self.patterns.iter();
        known
            .find(|(name, _)| name.as_bytes() == slug)
            .map(|(_, pattern)| pattern)
    }
}

/// What a [`Theme`] keeps of its package.
pub(crate) struct Packaged {
    style: String,
    features: Vec<(String, Value)>,
    templates: Vec<(String, String, Vec<String>)>,
    variations: ReadFiles,
    parts: ReadFiles,
    /// The parts read, a child's own first, each with its slug.
    read_parts: OnceLock<Vec<(String, Vec<u8>)>>,
}

impl Packaged {
    /// `get_block_templates_files( 'wp_template_part' )`: the child's parts by
    /// name, then those of its parent it has no file of the same name for.
    fn parts(&self) -> &[(String, Vec<u8>)] {
        self.read_parts.get_or_init(|| {
            let (mut own, mut parent) = (self.parts)();
            own.sort();
            parent.sort();
            parent.retain(|(slug, _)| !own.iter().any(|(known, _)| known == slug));
            own.extend(parent);
            own
        })
    }
}

impl std::fmt::Debug for Packaged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Packaged")
            .field("templates", &self.templates)
            .finish_non_exhaustive()
    }
}

const CORE_THEME_JSON: &[u8] = include_bytes!("../../../wordpress/wp-includes/theme.json");
const REGISTERED_BLOCKS: &[u8] =
    include_bytes!("../../../wordpress/wp-includes/blocks/registered.json");

/// The style handles of the core blocks in the order the registry holds
/// them (dynamic blocks first), as a classic theme's late block styles are
/// printed, with no `-theme` handles; each once, where it is first named.
pub(crate) fn core_style_handles() -> &'static [String] {
    static HANDLES: OnceLock<Vec<String>> = OnceLock::new();
    HANDLES.get_or_init(|| {
        let blocks = registered_blocks(REGISTERED_BLOCKS);
        let core = blocks
            .iter()
            .filter(|block| block.name.starts_with("core/"));
        let mut seen = HashSet::new();
        let handles = core.flat_map(|block| style_handles(&block.name, &block.metadata, false));
        handles
            .filter(|handle| seen.insert(handle.clone()))
            .collect()
    })
}

/// A stylesheet of the theme's own files that it enqueues.
#[derive(Debug)]
pub(crate) struct OwnStyle {
    /// The block whose rendering enqueues it, `None` for `wp_enqueue_scripts`.
    pub(crate) block: Option<String>,
    pub(crate) handle: String,
    /// Its path in the folder of the theme named by `theme`.
    pub(crate) src: String,
    /// The slug of the theme whose folder has it: a child theme enqueues
    /// its parent's stylesheet from the parent's URL.
    pub(crate) theme: &'static str,
    pub(crate) css: &'static str,
    /// `ver`; `None` for the WordPress version.
    pub(crate) version: Option<String>,
}

/// A block theme, or the classic theme of a package.
#[derive(Debug)]
pub struct Theme {
    /// The theme's stylesheet, a child theme's own slug.
    pub(crate) slug: Cow<'static, str>,
    /// The theme's template, its parent's slug for a child theme.
    pub(crate) template: Cow<'static, str>,
    /// The package of a classic theme, which has no embedded data.
    pub(crate) package: Option<Packaged>,
    pub(crate) data: &'static Data,
    /// The theme this one is a child of.
    pub(crate) parent: Option<&'static Data>,
    pub(crate) templates: HashMap<&'static str, &'static [u8]>,
    pub(crate) parts: HashMap<&'static str, &'static [u8]>,
    /// The area of each template part, from `theme.json`.
    pub(crate) areas: HashMap<Vec<u8>, Vec<u8>>,
    pub(crate) patterns: HashMap<Vec<u8>, Vec<u8>>,
    /// Core and theme `theme.json` merged, as `wp_get_global_settings()`
    /// and `wp_get_global_styles()` read them.
    pub(crate) global: Arc<GlobalStyles>,
    /// The style handles each core block's `block.json` names, which
    /// rendering the block enqueues, then the theme's own for the block.
    pub(crate) style_handles: HashMap<String, Vec<String>>,
    /// The `inline_style` of each block style the theme registers, by
    /// block, which `enqueue_block_styles_assets()` adds to its stylesheet.
    pub(crate) inline_block_styles: Vec<(String, String)>,
    /// The stylesheets of its own files the theme enqueues.
    pub(crate) styles: Vec<OwnStyle>,
    pub(crate) post_formats: Vec<&'static str>,
    /// `registered.json` as decoded: what the theme registers.
    pub(crate) registered: Value,
    /// The block types its `block_type_metadata` filter changes, as the
    /// registry has them with the theme active.
    pub(crate) block_types: HashMap<String, BlockType>,
    /// `patterns.json` as decoded: each pattern's title, content, and its
    /// description and categories where it has them.
    pub(crate) pattern_data: Value,
    /// The theme's style variations as its files give them, decoded once.
    pub(crate) raw_variations: OnceLock<Vec<Value>>,
    /// The same, sanitized, built once.
    pub(crate) variations: OnceLock<Vec<Value>>,
    /// The editor's block scripts, which only the theme decides.
    pub(crate) block_scripts: OnceLock<[String; 3]>,
    /// The font faces the admin prints by site address and `with_theme`;
    /// a few, as an address comes from the site's options.
    pub(crate) admin_fonts: Mutex<Vec<(String, bool, Vec<u8>)>>,
}

/// The post formats WordPress knows, which `add_theme_support( 'post-formats' )`
/// can list.
pub const POST_FORMATS: [&str; 10] = [
    "standard", "aside", "audio", "chat", "gallery", "image", "link", "quote", "status", "video",
];

/// The default theme, Ipsum, as bundled with WordPress 7.2: what a site
/// without a theme of its own is served with.
pub fn default_theme() -> Theme {
    load(DEFAULT, None)
}

/// Twenty Twenty-Five, as bundled with WordPress 7.2: the theme of the sites
/// upgraded from 7.0 and 7.1.
pub fn twentytwentyfive() -> Theme {
    load("twentytwentyfive", None)
}

/// The theme `slug`, an embedded one or else the default as WordPress
/// falls back to it, with the site's global styles, `user` the content of
/// its `wp_global_styles` post if it has one.
pub fn load(slug: &str, user: Option<&[u8]>) -> Theme {
    with_user_styles(slug, user, &[])
}

/// A classic theme's global styles from its `theme.json`, if it has one,
/// its parent's (`parent_json`), the site's own (`user`) and its theme
/// supports (ADR 0023). A child without a `theme.json` of its own has its
/// parent's, and one with its own has it merged over its parent's.
pub fn classic_global_styles(
    (theme_json, parent_json): (Option<&[u8]>, Option<&[u8]>),
    user: Option<&[u8]>,
    support: ThemeSupport<'_>,
) -> GlobalStyles {
    let blocks = registered_blocks(REGISTERED_BLOCKS);
    let sources = Sources {
        core: CORE_THEME_JSON,
        blocks: &blocks,
        block_styles: &[],
        theme: theme_json.or(parent_json),
        parent_theme: theme_json.and(parent_json),
        theme_styles: &[],
        user,
    };
    GlobalStyles::resolve_classic(&sources, support)
}

/// Twenty Twenty-Five with `user` as the site's global styles and `styles`
/// registered after its own block styles.
#[cfg(test)]
pub(crate) fn twentytwentyfive_with(user: &[u8], styles: &[(String, String)]) -> Theme {
    with_user_styles("twentytwentyfive", Some(user), styles)
}

fn with_user_styles(slug: &str, user: Option<&[u8]>, styles: &[(String, String)]) -> Theme {
    let slug = resolve(slug);
    let data = THEMES
        .iter()
        .find(|data| data.slug == slug)
        .unwrap_or(&THEMES[0]);
    let parent = data.parent();
    // `WP_Theme::get_file_path( 'theme.json' )`: the child's own file, else
    // its parent's, which a child's own is merged over.
    let own_json = data.file("theme.json").map(|(_, bytes)| bytes);
    let parent_json = parent.and_then(|parent| parent.file("theme.json").map(|(_, bytes)| bytes));
    let blocks = registered_blocks(REGISTERED_BLOCKS);
    let registered = block_styles(data.registered);
    let mut block_styles: Vec<(String, String)> = registered
        .iter()
        .map(|(block, name, _)| (block.clone(), name.clone()))
        .collect();
    block_styles.extend_from_slice(styles);
    let inline_block_styles = registered
        .into_iter()
        .filter(|(_, _, css)| !css.is_empty())
        .map(|(block, _, css)| (block, css))
        .collect();
    let own = own_styles(data, parent);
    let theme_styles = block_styles_support(data.registered);
    let mut style_handles = handles_of(&blocks, theme_styles);
    for style in &own {
        if let Some(block) = &style.block {
            style_handles
                .entry(block.clone())
                .or_default()
                .push(style.handle.clone());
        }
    }
    // The parent's files first, which the child's of the same name replace.
    let inherited = |folder| {
        parent
            .into_iter()
            .flat_map(move |p| p.folder(folder, ".html"))
    };
    let global = GlobalStyles::resolve(&Sources {
        core: CORE_THEME_JSON,
        blocks: &blocks,
        block_styles: &block_styles,
        theme: Some(own_json.or(parent_json).unwrap_or_default()),
        parent_theme: own_json.and(parent_json),
        theme_styles: &style_partials(data.styles),
        user,
    });
    Theme {
        slug: data.slug.into(),
        template: parent.map_or(data.slug, |parent| parent.slug).into(),
        package: None,
        data,
        parent,
        templates: inherited("templates")
            .chain(data.folder("templates", ".html"))
            .collect(),
        parts: inherited("parts")
            .chain(data.folder("parts", ".html"))
            .collect(),
        areas: part_areas(global.list("templateParts")),
        patterns: patterns(data.patterns),
        global: Arc::new(global),
        style_handles,
        inline_block_styles,
        styles: own,
        post_formats: post_formats(data.registered),
        registered: json_decode(data.registered).unwrap_or_default(),
        block_types: filtered_block_types(data.registered),
        pattern_data: json_decode(data.patterns).unwrap_or_default(),
        raw_variations: OnceLock::new(),
        variations: OnceLock::new(),
        block_scripts: OnceLock::new(),
        admin_fonts: Mutex::default(),
    }
}

/// The style handles of each of `blocks`, with their `-theme` handles where
/// the theme supports `wp-block-styles`.
fn handles_of(blocks: &[Metadata], theme_styles: bool) -> HashMap<String, Vec<String>> {
    let handles = blocks.iter().map(|block| {
        let handles = style_handles(&block.name, &block.metadata, theme_styles);
        (block.name.clone(), handles)
    });
    handles.collect()
}

/// The data of a theme that has none embedded.
static NONE: Data = Data {
    slug: "",
    files: &[],
    patterns: b"",
    registered: b"",
    styles: b"",
};

/// The classic theme of `package`: no block templates, and core's block
/// template types and part areas.
pub fn packaged(package: Package) -> Theme {
    static HANDLES: [OnceLock<HashMap<String, Vec<String>>>; 2] =
        [OnceLock::new(), OnceLock::new()];
    let theme_styles = package
        .features
        .iter()
        .any(|(known, _)| known == "wp-block-styles");
    let [plain, themed] = &HANDLES;
    let handles = if theme_styles { themed } else { plain };
    let handles =
        handles.get_or_init(|| handles_of(&registered_blocks(REGISTERED_BLOCKS), theme_styles));
    let mut style_handles = handles.clone();
    let mut inline_block_styles = Vec::new();
    for (block, style) in &package.registers.block_styles {
        let field = |name: &str| {
            let value = style.get_str(name).filter(|value| !value.is_empty())?;
            Some(String::from_utf8_lossy(&value.to_php_string()).into_owned())
        };
        inline_block_styles.extend(field("inline_style").map(|css| (block.clone(), css)));
        if let Some(handle) = field("style_handle") {
            style_handles.entry(block.clone()).or_default().push(handle);
        }
    }
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let list = |items: Vec<Value>| Value::Array((0..).map(Key::Int).zip(items).collect());
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let types = crate::template_types::default_slugs().map(|slug| {
        let (title, description) =
            crate::template_types::default_type(slug.as_bytes()).unwrap_or_default();
        Value::Array(vec![
            (key("title"), Value::String(title)),
            (key("description"), Value::String(description)),
            (key("slug"), text(&slug)),
        ])
    });
    let features = package.features.iter().map(|(feature, _)| text(feature));
    let Registers {
        block_styles,
        patterns,
        categories,
    } = package.registers;
    let block_styles = block_styles.into_iter();
    let block_styles = block_styles.map(|(block, style)| list(vec![text(&block), style]));
    let of = |registered: &[(String, Value)]| {
        list(registered.iter().map(|(_, item)| item.clone()).collect())
    };
    let markup = |(name, pattern): &(String, Value)| {
        let content = string(pattern, "content")?;
        Some((name.clone().into_bytes(), content.to_vec()))
    };
    Theme {
        slug: package.slug.into(),
        template: package.template.into(),
        data: &NONE,
        parent: None,
        templates: HashMap::new(),
        parts: HashMap::new(),
        areas: part_areas(package.global.list("templateParts")),
        patterns: patterns.iter().filter_map(markup).collect(),
        global: package.global,
        style_handles,
        inline_block_styles,
        styles: Vec::new(),
        post_formats: package.formats,
        registered: Value::Array(vec![
            (key("theme_features"), list(features.collect())),
            (key("block_styles"), list(block_styles.collect())),
            (key("pattern_categories"), of(&categories)),
            (key("patterns"), of(&patterns)),
            (
                key("rest"),
                Value::Array(vec![(key("default_template_types"), list(types.collect()))]),
            ),
        ]),
        block_types: HashMap::new(),
        pattern_data: Value::Array(
            patterns
                .into_iter()
                .map(|(name, pattern)| (Key::String(name.into_bytes()), pattern))
                .collect(),
        ),
        raw_variations: OnceLock::new(),
        variations: OnceLock::new(),
        block_scripts: OnceLock::new(),
        admin_fonts: Mutex::default(),
        package: Some(Packaged {
            style: package.style,
            features: package.features,
            templates: package.templates,
            variations: package.variations,
            parts: package.parts,
            read_parts: OnceLock::new(),
        }),
    }
}

/// `registered.json`'s `styles`: the stylesheets of the theme's files it
/// enqueues, with their contents; those the export marks `parent` are files
/// of the child's parent.
fn own_styles(data: &'static Data, parent: Option<&'static Data>) -> Vec<OwnStyle> {
    let root = json_decode(data.registered).unwrap_or_default();
    let text = |value: Option<&Value>| {
        let bytes = value.and_then(Value::as_bytes)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    };
    root.get_str("styles")
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|(_, style)| {
            let src = text(style.get_str("src"))?;
            let from = match style.get_str("parent") {
                Some(Value::Bool(true)) => parent.unwrap_or(data),
                _ => data,
            };
            let css = from.file(&src).map_or(&[][..], |(_, bytes)| bytes);
            Some(OwnStyle {
                block: text(style.get_str("block")),
                handle: text(style.get_str("handle"))?,
                css: std::str::from_utf8(css).unwrap_or_default(),
                version: text(style.get_str("ver")),
                theme: from.slug,
                src,
            })
        })
        .collect()
}

/// The block types a theme's `block_type_metadata` filter changes, each with
/// the `attributes` and `supports` the registry holds with the theme active.
fn filtered_block_types(registered: &[u8]) -> HashMap<String, BlockType> {
    let root = json_decode(registered).unwrap_or_default();
    let changed = root.get_str("block_types").and_then(Value::as_array);
    changed
        .unwrap_or_default()
        .iter()
        .filter_map(|(name, fields)| {
            let name = String::from_utf8_lossy(&name.to_php_string()).into_owned();
            let base = crate::registry::block_type(&name)?;
            Some((name, base.filtered(fields)))
        })
        .collect()
}

/// `registered.json`'s `block_styles_support`: whether `functions.php` adds
/// theme support for `wp-block-styles`.
fn block_styles_support(registered: &[u8]) -> bool {
    let root = json_decode(registered).unwrap_or_default();
    matches!(
        root.get_str("block_styles_support"),
        Some(Value::Bool(true))
    )
}

/// `registered.json`'s `post_formats`, the formats `functions.php` adds
/// theme support for.
fn post_formats(registered: &[u8]) -> Vec<&'static str> {
    let root = json_decode(registered).unwrap_or_default();
    let listed = root
        .get_str("post_formats")
        .and_then(Value::as_array)
        .unwrap_or_default();
    POST_FORMATS
        .into_iter()
        .filter(|format| {
            listed
                .iter()
                .any(|(_, listed)| listed.as_bytes() == Some(format.as_bytes()))
        })
        .collect()
}

/// A `style.css` header field, as `get_file_data()` reads it.
fn header(css: &str, name: &str) -> String {
    css.lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.trim_start_matches([' ', '\t', '*', '/', '#', '@'])
                .eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
        .unwrap_or_default()
}

/// The style handles a core block registers, as
/// `register_block_type_from_metadata()` does: `wp-block-<name>` first,
/// whatever `block.json` names there, then the other handles it lists. The
/// query block's own is left out: `render_block_core_query()` removes it
/// unless the query is interactive, which `Renderer::query` enqueues. A theme
/// with `wp-block-styles` support adds the block's `-theme` handle last.
fn style_handles(name: &str, metadata: &Value, theme_styles: bool) -> Vec<String> {
    let text = |handle: &Value| String::from_utf8_lossy(&handle.to_php_string()).into_owned();
    let mut handles = Vec::new();
    // A block registered without a block.json (the legacy post comments)
    // has no handle of its own, as its metadata names the handles of others.
    let from_file = metadata.get_str("apiVersion").is_some();
    if name != "core/query" && from_file {
        handles.push(format!("wp-block-{}", name.trim_start_matches("core/")));
    }
    if let Some(Value::Array(listed)) = metadata.get_str("style") {
        handles.extend(listed.iter().skip(1).map(|(_, handle)| text(handle)));
    }
    if theme_styles && from_file {
        handles.push(format!(
            "wp-block-{}-theme",
            name.trim_start_matches("core/")
        ));
    }
    handles
}

impl Theme {
    /// The theme's global settings and styles, without the site's own:
    /// `WP_Theme_JSON_Resolver::get_merged_data( 'theme' )`.
    pub fn global_styles(&self) -> &GlobalStyles {
        &self.global
    }

    /// `WP_Theme_JSON_Resolver::get_style_variations()`: the theme's style
    /// variations as raw data, each titled.
    pub fn style_variations(&self) -> &[Value] {
        self.variations.get_or_init(|| {
            self.raw_variations()
                .iter()
                .map(|variation| self.global.theme_json(variation.clone()))
                .collect()
        })
    }

    /// The variations as the theme's files give them.
    pub(crate) fn raw_variations(&self) -> &[Value] {
        self.raw_variations.get_or_init(|| style_variations(self))
    }

    /// `wp_is_block_theme()`: an embedded theme is one, a package's is not.
    pub fn is_block_theme(&self) -> bool {
        self.package.is_none()
    }

    /// `get_theme_support( $feature )` of a package's theme, an embedded one's
    /// being known by name only.
    pub fn support(&self, feature: &str) -> Option<&Value> {
        let package = self.package.as_ref()?;
        let found = package.features.iter().find(|(known, _)| known == feature);
        found.map(|(_, value)| value)
    }

    /// `current_theme_supports( 'block-templates' )`.
    pub fn has_block_templates(&self) -> bool {
        self.is_block_theme() || self.support("block-templates").is_some()
    }

    /// `current_theme_supports( 'post-thumbnails', $type )`: a list names
    /// the post types it is for, and every embedded theme has it for all.
    pub fn thumbnails_for(&self, post_type: &str) -> bool {
        if self.is_block_theme() {
            return true;
        }
        let Some(support) = self.support("post-thumbnails") else {
            return false;
        };
        let types = support.get(&Key::Int(0)).and_then(Value::as_array);
        types.is_none_or(|types| {
            let mut types = types.iter();
            types.any(|(_, known)| known.as_bytes() == Some(post_type.as_bytes()))
        })
    }

    /// The variations of the block type `name`, `core` those core registers
    /// under the default theme: the theme's own where it changes them. A
    /// classic theme's template parts are its files, and it has a post
    /// format link where it supports formats.
    pub fn block_variations(&self, name: &[u8], core: &Value) -> Value {
        if self.is_block_theme() {
            let mut themed = self.registered("block_variations").iter();
            let own = themed.find(|(block, _)| block.to_php_string() == name);
            if name == b"core/template-part" && areas_filtered() {
                return self.part_variations(core);
            }
            return own.map_or(core, |(_, own)| own).clone();
        }
        let named = |variation: &Value| {
            let name = variation.get_str("name").map(Value::to_php_string);
            name.unwrap_or_default()
        };
        let listed = core.as_array().unwrap_or_default().iter();
        let listed = listed.map(|(_, variation)| variation);
        let kept: Vec<Value> = match name {
            b"core/template-part" => return self.part_variations(core),
            b"core/navigation-link" if self.post_formats.is_empty() => listed
                .filter(|variation| named(variation) != b"post_format")
                .cloned()
                .collect(),
            _ => return core.clone(),
        };
        Value::Array((0..).map(Key::Int).zip(kept).collect())
    }

    /// `build_template_part_block_variations()` of a classic theme, or of any
    /// where the areas are filtered, `core` those under the default theme: an
    /// area is inserted by its name while no part of the theme is for it.
    fn part_variations(&self, core: &Value) -> Value {
        let list = |items: Vec<Value>| Value::Array((0..).map(Key::Int).zip(items).collect());
        let text = |text: &[u8]| Value::String(text.to_vec());
        let object = |fields: Vec<(&str, Value)>| {
            let fields = fields.into_iter();
            let fields = fields.map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value));
            Value::Array(fields.collect())
        };
        let served = self.has_block_templates() || self.support("block-template-parts").is_some();
        let slugs = self.file_slugs("part_files").into_iter();
        let titles = self.theme_json_list("templateParts");
        let defined = named_areas();
        let parts: Vec<(Vec<u8>, Vec<u8>)> = slugs
            .filter(|_| served)
            .filter_map(|slug| {
                let part = self.part(slug.as_bytes());
                part.map(|(_, area)| (slug.into_bytes(), allowed_area(area)))
            })
            .collect();
        let filtered = areas_filtered().then(|| {
            let shown = defined.iter().filter(|known| {
                ![&b"uncategorized"[..], b"navigation-overlay"].contains(&&known.area[..])
            });
            let shown = shown.map(|known| {
                object(vec![
                    ("name", text(&[b"area_", &known.area[..]].concat())),
                    ("title", text(&known.text("label"))),
                    ("description", text(&known.text("description"))),
                    ("attributes", object(vec![("area", text(&known.area))])),
                    ("scope", list(Vec::new())),
                    ("icon", text(&known.text("icon"))),
                ])
            });
            list(shown.collect())
        });
        let core = filtered.as_ref().unwrap_or(core);
        let areas = core.as_array().unwrap_or_default().iter();
        let areas = areas.filter_map(|(_, area)| {
            let name = string(area, "name")?.strip_prefix(b"area_")?;
            let filled = parts.iter().any(|(_, of)| of == name);
            let mut area = area.clone();
            let scope = if filled { list(Vec::new()) } else { inserter() };
            wp_array_set(&mut area, &["scope"], scope);
            Some(area)
        });
        let instances = parts.iter().map(|(slug, area)| {
            let title = titles
                .iter()
                .rfind(|part| string(part, "name") == Some(slug));
            let title = title.and_then(|part| string(part, "title"));
            let title = title.filter(|title| !is_empty_string(title));
            let attributes = object(vec![
                ("slug", text(slug)),
                ("theme", text(self.slug.as_bytes())),
                ("area", text(area)),
            ]);
            let hidden = area == b"navigation-overlay";
            let known = defined.iter().find(|known| known.area == *area);
            let icon = known.map(|known| known.text("icon")).unwrap_or_default();
            object(vec![
                (
                    "name",
                    text(&[b"instance_", &sanitize_title(slug)[..]].concat()),
                ),
                ("title", text(title.unwrap_or(slug))),
                // PHP's `$description || '&nbsp;'`, as the route's schema has it.
                ("description", text(b"1")),
                ("attributes", attributes.clone()),
                ("scope", if hidden { list(Vec::new()) } else { inserter() }),
                ("icon", text(&icon)),
                ("example", object(vec![("attributes", attributes)])),
            ])
        });
        list(areas.chain(instances).collect())
    }

    /// `wp_theme_has_theme_json()`.
    pub fn has_theme_json(&self) -> bool {
        !self.global.base_layout()
    }

    /// The list `name` of what the theme registers, as
    /// `reference/rest/registered.php` exports it: `block_styles`,
    /// `partial_styles`, `pattern_categories`, `patterns`, `rest`,
    /// `template_files` and `part_files`.
    pub fn registered(&self, name: &str) -> &[(Key, Value)] {
        let list = self.registered.get_str(name);
        list.and_then(Value::as_array).unwrap_or_default()
    }

    /// `get_default_block_template_types()` with the theme's
    /// `default_template_types` filter: each type's slug, title and
    /// description, in order, as the themes route gives them.
    pub fn default_template_types(&self) -> Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> {
        let text = |entry: &Value, name: &str| {
            entry
                .get_str(name)
                .map(Value::to_php_string)
                .unwrap_or_default()
        };
        let types = self
            .registered
            .get_path(&["rest", "default_template_types"]);
        types
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .map(|(_, entry)| {
                (
                    text(entry, "slug"),
                    text(entry, "title"),
                    text(entry, "description"),
                )
            })
            .collect()
    }

    /// The registered block type `name` with the theme active: the core
    /// registry's, as the theme's `block_type_metadata` filter changes it.
    pub fn block_type(&self, name: &str) -> Option<&BlockType> {
        self.block_types
            .get(name)
            .or_else(|| crate::registry::block_type(name))
    }

    /// A theme pattern as exported: its title, content, and its description
    /// and categories where it has them.
    pub fn pattern_entry(&self, slug: &[u8]) -> Option<&Value> {
        self.pattern_data.get(&Key::String(slug.to_vec()))
    }

    /// The stylesheets of the theme's own files that `wp_enqueue_block_style()`
    /// enqueues in the block editor: each one's handle, its path under the
    /// site's address, and its `ver` (empty for the WordPress version).
    pub fn editor_styles(&self) -> Vec<(&str, String, &str)> {
        let own = self.styles.iter().filter(|style| style.block.is_some());
        own.map(|style| {
            let src = format!("/wp-content/themes/{}/{}", style.theme, style.src);
            (
                style.handle.as_str(),
                src,
                style.version.as_deref().unwrap_or_default(),
            )
        })
        .collect()
    }

    /// The stylesheets the theme adds with `add_editor_style()`, as it names
    /// them: Ipsum's `style.css` and `assets/css/editor-style.css`.
    pub fn editor_style_files(&self) -> Vec<String> {
        let files = self.registered("editor_styles").iter();
        files
            .map(|(_, file)| String::from_utf8_lossy(&file.to_php_string()).into_owned())
            .collect()
    }

    /// `get_theme_file_path( $path )`'s file: the theme's own, else its
    /// parent's.
    pub fn file_bytes(&self, path: &str) -> Option<&'static [u8]> {
        let own = self.data.file(path);
        let found = own.or_else(|| self.parent.and_then(|parent| parent.file(path)));
        found.map(|(_, bytes)| bytes)
    }

    /// The post formats `functions.php` adds theme support for.
    pub fn post_formats(&self) -> &[&'static str] {
        &self.post_formats
    }

    /// `get_page_templates( null, $post_type )`: the slug and title of each
    /// of `theme.json`'s custom templates for `post_type`, by title.
    pub fn page_templates(&self, post_type: &str) -> Vec<(String, String)> {
        // A classic theme's are the files that name themselves templates.
        if let Some(package) = &self.package {
            let own = package.templates.iter();
            let own = own.filter(|(_, _, types)| types.iter().any(|named| named == post_type));
            return by_title(
                own.map(|(file, name, _)| (file.clone(), name.clone()))
                    .collect(),
            );
        }
        custom_templates(self.global.list("customTemplates"), post_type)
    }

    /// The list `name` of the theme's `theme.json` (a child's merged over
    /// its parent's), such as `customTemplates` or `templateParts`.
    pub fn theme_json_list(&self, name: &str) -> Vec<Value> {
        let list = self.global.list(name);
        list.iter().map(|(_, item)| item.clone()).collect()
    }

    /// The editor's block scripts, built by `build` the first time and the
    /// same after: they depend on the theme and the blocks, not the page.
    pub fn block_scripts(&self, build: impl FnOnce() -> [String; 3]) -> &[String; 3] {
        self.block_scripts.get_or_init(build)
    }

    /// The theme's `Theme Name` header.
    pub fn name(&self) -> String {
        self.header("Theme Name")
    }

    /// The header `name` of the theme's `style.css`, empty for none.
    pub fn header(&self, name: &str) -> String {
        header(self.style_css(), name)
    }

    /// The text of the theme's `style.css`.
    pub fn style_css(&self) -> &str {
        let package = self.package.as_ref();
        package.map_or_else(|| self.data.style_css(), |package| &package.style)
    }

    /// The theme's slug, its `stylesheet`.
    pub fn slug(&self) -> &str {
        &self.slug
    }

    /// The theme's `template`, `get_template()`: its parent's slug when it
    /// is a child theme, else its own.
    pub fn template_slug(&self) -> &str {
        &self.template
    }

    /// The URL of a file of the theme under the site at `siteurl`,
    /// `get_theme_file_uri()`: the child's file if it has one, else the
    /// template's.
    pub fn file_uri(&self, siteurl: &str, path: &str) -> String {
        let folder = match self.data.file(path) {
            Some(_) => &self.slug,
            None => &self.template,
        };
        format!("{siteurl}/wp-content/themes/{folder}/{path}")
    }

    /// The theme's `template_files` or `part_files`: the slugs of the
    /// child's own files in the order PHP lists them, then its parent's
    /// that the child has no file of the same name for.
    pub fn file_slugs(&self, list: &str) -> Vec<String> {
        if let Some(package) = self.package.as_ref().filter(|_| list == "part_files") {
            let parts = package.parts().iter();
            return parts.map(|(slug, _)| slug.clone()).collect();
        }
        let names = |registered: &Value| {
            let files = registered.get_str(list).and_then(Value::as_array);
            let files = files.unwrap_or_default().iter();
            let text = |(_, name): &(Key, Value)| {
                String::from_utf8_lossy(&name.to_php_string()).into_owned()
            };
            files.map(text).collect::<Vec<String>>()
        };
        let mut slugs = names(&self.registered);
        if let Some(parent) = self.parent {
            let inherited = names(&json_decode(parent.registered).unwrap_or_default());
            let new: Vec<String> = inherited
                .into_iter()
                .filter(|slug| !slugs.contains(slug))
                .collect();
            slugs.extend(new);
        }
        slugs
    }

    /// The first of `candidates` (template slugs in hierarchy order) the
    /// theme has, with its content.
    pub fn template(&self, candidates: &[String]) -> Option<(String, &[u8])> {
        candidates.iter().find_map(|slug| {
            self.templates
                .get(slug.as_str())
                .map(|content| (slug.clone(), *content))
        })
    }

    /// A template part's content and area (`uncategorized` when
    /// `theme.json` names none).
    pub fn part(&self, slug: &[u8]) -> Option<(&[u8], &[u8])> {
        let content = std::str::from_utf8(slug)
            .ok()
            .and_then(|slug| match &self.package {
                Some(package) => {
                    let mut parts = package.parts().iter();
                    parts
                        .find(|(known, _)| known == slug)
                        .map(|(_, part)| &part[..])
                }
                None => self.parts.get(slug).copied(),
            })?;
        let area = self
            .areas
            .get(slug)
            .map_or(&b"uncategorized"[..], Vec::as_slice);
        Some((content, area))
    }

    /// A registered pattern's block markup, as exported: its theme file URLs
    /// are those of the export's site (see [`under_site`]).
    pub fn pattern(&self, slug: &[u8]) -> Option<&[u8]> {
        self.patterns.get(slug).map(Vec::as_slice)
    }
}

/// The content URL the theme export ran under, which PHP printed the URLs of
/// the theme's files with.
const EXPORTED_CONTENT_URL: &[u8] = b"http://127.0.0.1:8081/wp-content";

/// An exported pattern's markup with its theme file URLs under the content
/// URL of the site at `siteurl`, as `get_theme_file_uri()` prints them.
pub fn under_site(content: &[u8], siteurl: &[u8]) -> Vec<u8> {
    let own = [siteurl, b"/wp-content"].concat();
    crate::template::replace(content, EXPORTED_CONTENT_URL, &own)
}

/// `registered.json`: each registered core block's `block.json`, in
/// registration order.
fn registered_blocks(json: &[u8]) -> Vec<Metadata> {
    let root = json_decode(json).unwrap_or_default();
    root.as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|(_, entry)| {
            let name = entry.get(&Key::Int(0)).and_then(Value::as_bytes)?;
            let metadata = json_decode(entry.get(&Key::Int(1)).and_then(Value::as_bytes)?)?;
            Some(Metadata {
                name: String::from_utf8_lossy(name).into_owned(),
                metadata,
            })
        })
        .collect()
}

/// `registered.json`'s `block_styles`: the block styles registered with
/// the theme, by block and style name, with their `inline_style`.
fn block_styles(json: &[u8]) -> Vec<(String, String, String)> {
    let root = json_decode(json).unwrap_or_default();
    let text = |value: Option<&Value>| {
        let bytes = value.and_then(Value::as_bytes)?;
        Some(String::from_utf8_lossy(bytes).into_owned())
    };
    root.get_str("block_styles")
        .and_then(Value::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|(_, entry)| {
            let block = text(entry.get(&Key::Int(0)))?;
            let style = entry.get(&Key::Int(1))?;
            let css = text(style.get_str("inline_style")).unwrap_or_default();
            Some((block, text(style.get_str("name"))?, css))
        })
        .collect()
}

/// `styles.json`: the theme's style partials that name block types, file
/// name to contents.
fn style_partials(json: &[u8]) -> Vec<(String, Vec<u8>)> {
    let root = json_decode(json).unwrap_or_default();
    root.as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|(key, contents)| match key {
            Key::String(name) => Some((
                String::from_utf8_lossy(name).into_owned(),
                contents.as_bytes()?.to_vec(),
            )),
            Key::Int(_) => None,
        })
        .collect()
}

/// The string at `key` of a decoded JSON object.
fn string<'v>(value: &'v Value, key: &str) -> Option<&'v [u8]> {
    value.get_str(key).and_then(Value::as_bytes)
}

/// The custom templates of `theme.json`'s `customTemplates` list for
/// `post_type`, by title.
fn custom_templates(custom: &[(Key, Value)], post_type: &str) -> Vec<(String, String)> {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let templates: Vec<(String, String)> = custom
        .iter()
        .filter(|(_, template)| match template.get_str("postTypes") {
            Some(Value::Array(types)) => types
                .iter()
                .any(|(_, name)| name.as_bytes() == Some(post_type.as_bytes())),
            _ => post_type == "page",
        })
        .filter_map(|(_, template)| {
            let name = string(template, "name")?;
            Some((text(name), text(string(template, "title").unwrap_or(name))))
        })
        .collect();
    by_title(templates)
}

/// `templates`, each a slug and its title, as the page template dropdowns
/// list them: `array_flip()` keeps the last template of a title; `ksort()`
/// compares numeric titles as numbers.
pub(crate) fn by_title(templates: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut kept: Vec<(String, String)> = Vec::new();
    for template in templates.into_iter().rev() {
        if !kept.iter().any(|(_, title)| *title == template.1) {
            kept.push(template);
        }
    }
    let number = |title: &str| {
        let value = Value::String(title.as_bytes().to_vec());
        value.is_numeric().then(|| value.to_float())
    };
    kept.sort_by(|a, b| match (number(&a.1), number(&b.1)) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        _ => a.1.cmp(&b.1),
    });
    kept
}

/// `templateParts` in `theme.json`: part name to area.
fn part_areas(parts: &[(Key, Value)]) -> HashMap<Vec<u8>, Vec<u8>> {
    parts
        .iter()
        .filter_map(|(_, part)| {
            Some((
                string(part, "name")?.to_vec(),
                string(part, "area")?.to_vec(),
            ))
        })
        .collect()
}

/// `patterns.json` from the theme export: slug to content.
fn patterns(json: &[u8]) -> HashMap<Vec<u8>, Vec<u8>> {
    let root = json_decode(json).unwrap_or(Value::Null);
    root.as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|(key, pattern)| match key {
            Key::String(slug) => Some((slug.clone(), string(pattern, "content")?.to_vec())),
            Key::Int(_) => None,
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests;
