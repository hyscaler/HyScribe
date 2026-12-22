// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block templates extensions register with `register_block_template()`,
//! kept as `WP_Block_Templates_Registry` keeps them: by their name,
//! `namespace//slug`, in the order registered, a lookup by slug taking the
//! first. Their number and size are bounded, as each is held in memory
//! for every request.

/// The most templates one extension registers.
pub const MAX_TEMPLATES: usize = 64;

/// The most bytes of one template's title, description, content and post
/// types together.
pub const MAX_SIZE: usize = 256 * 1024;

/// One `register_block_template( $template_name, $args )`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RegisteredTemplate {
    /// The namespace, `WP_Block_Template::$plugin`.
    pub plugin: String,
    /// The slug after the namespace.
    pub slug: String,
    /// `$args['title']`, the template's name when not given.
    pub title: Vec<u8>,
    /// `$args['description']`.
    pub description: Vec<u8>,
    /// `$args['content']`.
    pub content: Vec<u8>,
    /// `$args['post_types']`.
    pub post_types: Vec<String>,
    /// The name of the plugin that registered it, which the REST API's
    /// `author_text` shows.
    pub author: Vec<u8>,
}

impl RegisteredTemplate {
    /// `namespace//slug`.
    pub fn name(&self) -> String {
        format!("{}//{}", self.plugin, self.slug)
    }

    fn size(&self) -> usize {
        let types: usize = self.post_types.iter().map(String::len).sum();
        self.title.len() + self.description.len() + self.content.len() + types
    }
}

/// Why a registration is refused: PHP's `WP_Error` codes, then the host's
/// bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// `template_name_no_uppercase`.
    Uppercase,
    /// `template_no_prefix`.
    NoPrefix,
    /// `template_already_registered`.
    Registered,
    /// `template_not_registered`, of an unregistration.
    NotRegistered,
    /// More than [`MAX_TEMPLATES`].
    Count,
    /// Larger than [`MAX_SIZE`].
    Size,
}

impl Refused {
    /// Why, for the extension that asked.
    pub fn why(self) -> &'static str {
        match self {
            Refused::Uppercase => "Template names must not contain uppercase characters.",
            Refused::NoPrefix => {
                "Template names must contain a namespace prefix. Example: my-plugin//my-custom-template"
            }
            Refused::Registered => "The template is already registered.",
            Refused::NotRegistered => "The template is not registered.",
            Refused::Count => "an extension registers at most 64 block templates",
            Refused::Size => "a block template is at most 256 KiB",
        }
    }
}

/// `WP_Block_Templates_Registry::register()`'s checks of a name: no
/// uppercase letter, then `^[a-z0-9_\-]+//[a-z0-9_\-]+$`. The namespace
/// and the slug.
pub fn split(name: &str) -> Result<(&str, &str), Refused> {
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        return Err(Refused::Uppercase);
    }
    let word = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    };
    match name.split_once("//") {
        Some((namespace, slug)) if word(namespace) && word(slug) => Ok((namespace, slug)),
        _ => Err(Refused::NoPrefix),
    }
}

/// `register()` of `template` into one extension's `templates`.
pub fn register(
    templates: &mut Vec<RegisteredTemplate>,
    template: RegisteredTemplate,
) -> Result<(), Refused> {
    let name = template.name();
    if templates.iter().any(|known| known.name() == name) {
        return Err(Refused::Registered);
    }
    if templates.len() >= MAX_TEMPLATES {
        return Err(Refused::Count);
    }
    if template.size() > MAX_SIZE {
        return Err(Refused::Size);
    }
    templates.push(template);
    Ok(())
}

/// `unregister_block_template( $template_name )` from `templates`.
pub fn unregister(templates: &mut Vec<RegisteredTemplate>, name: &str) -> Result<(), Refused> {
    let at = templates.iter().position(|known| known.name() == name);
    let at = at.ok_or(Refused::NotRegistered)?;
    templates.remove(at);
    Ok(())
}

/// `get_by_slug( $template_slug )`: the first registered of that slug,
/// whatever its namespace.
pub fn by_slug<'a>(
    templates: &'a [RegisteredTemplate],
    slug: &[u8],
) -> Option<&'a RegisteredTemplate> {
    templates
        .iter()
        .find(|template| template.slug.as_bytes() == slug)
}

#[cfg(test)]
mod tests;
