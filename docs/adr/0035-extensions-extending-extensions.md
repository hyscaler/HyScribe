# 0035: Extensions that extend extensions

- Status: Accepted (2026-12-30)
- Date: 2026-12-24

## Context

WordPress add-ons extend a plugin by handing it code: `wpcf7_add_form_tag( 'stars', $callback )` for Contact Form 7, `$widgets_manager->register( new My_Widget() )` for Elementor, `ET_Builder_Module` subclasses for Divi. Plugins share one PHP process, so the parent calls the add-on's function or object directly. A WebAssembly component cannot do that: no callable or object crosses the boundary (ADR 0022), and an extension is never entered while it runs.

The question (issue 109) is whether a port of an add-on needs something new from the host, such as named entry points one extension calls in another through the host, or whether the hooks that already cross between extensions are enough.

## What exists

Hooks cross between extensions as plain values (booleans, numbers, strings, PHP arrays and objects as JSON), and an extension may fire any hook name with `hooks::filter` and `hooks::fire`, and ask `hooks::has_filter` whether anyone answers (ADR 0022). Each of these is already bounded and granted:

- The callee names the hook in its manifest, `[hooks] filters` or `actions`, which the administrator approves on its Permissions screen (ADR 0032). A hook the manifest does not name cannot be attached to, and one of the sensitive hooks needs its own grant from the caller too
- The callee runs in its own instance under its own grants and limits (`call_ms`, `request_ms`, memory), as it runs for any hook. The caller's grants never travel with the call, and the callee's never reach the caller: the answer is a value, and the host takes it as the next value of the chain
- What the caller hands over is what the callee may read. The host additionally leaves out what a callee's grants do not read of users, options and meta, where a hook carries them (`told`), and never hands over a secret (ADR 0022, ADR 0032)
- A chain runs the callee in a step of the caller's call: an extension is never entered twice, so a callee that fires a hook the caller (or any extension already running) listens on does not run that extension again. A loop between two extensions therefore ends at the first repeat, and the depth is at most the number of extensions, each under its own budget and the request's
- A fault in the callee (trap, timeout, memory, an answer that does not decode) leaves the value as it was, ends that extension's part of the request, is reported with the callee's slug, the hook and the callback, and counts towards disabling the callee (3 in 10 minutes). The caller's page stays whole

## Decision

Nothing is added to the host or the WIT for this. A parent's port exposes its extension points as filters named after the component, with data in and markup or data out, and an add-on's port attaches to them. `hyscribe-ext`'s tests do it with the test extension as the parent and a second small extension as the add-on (`crates/hyscribe-ext/guest/addon`, `an_add_on_extends_its_parent_through_hooks`).

### Shapes

Contact Form 7's `wpcf7_add_form_tag( 'stars', $callback )`:

- The parent's port asks `has_filter( "hs_form_tag_render_stars" )` when it meets `[stars name]` in a form, and applies `hs_form_tag_render_stars` with an empty string, the tag's name and its options as JSON. The callback in the add-on answers the markup. A tag nobody answers for is the parent's own business, as in Contact Form 7
- The add-on lists `hs_form_tag_render_stars` under `[hooks] filters`, plus one filter for each further step it takes part in (`hs_form_tag_validate_stars`, `hs_form_tag_mail_stars`), each a name the parent's port documents as its contract

Elementor's `$widgets_manager->register( new My_Widget() )`:

- The parent's port asks `has_filter( "hs_widget_render_banner" )`, builds the control list by applying `hs_widget_controls_banner` to its own list (the add-on appends its controls and answers the list as JSON), and renders by applying `hs_widget_render_banner` with the widget's settings as JSON
- Divi's module subclasses are the same shape, one filter for each method of the class that the parent calls (`fields`, `render`)

A port of an add-on is written against the HyScribe port of its parent, and the parent's port documents its hooks as an API. The original PHP add-on still works on switch back, since PHP runs the original plugins.

### Discovery at request time

`hooks::chain` is refused in `init`, so a parent cannot ask who answers while it registers what it hosts at `init`. A parent registers one shortcode, block or REST route that dispatches by name at request time (the render callback applies the named filter), instead of one registration for each add-on component. This covers the two shapes above. A parent that needs the add-on's component names before any request can have the add-on answer a list filter (`hs_widgets`) at request time and cache it in its own transient.

### What the hooks cannot do

- A callback, closure or object does not cross: an add-on that passes a callable to its parent in PHP passes a name here, and the parent applies the filter of that name. A component the parent builds by calling methods on the add-on's object (`$widget->add_control()`) becomes data the add-on answers
- Two add-ons answering the same filter both run, by priority, and the later answer replaces the earlier; the parent cannot tell who answered. Where that matters the parent includes the add-on's id in the name or reads a registry the add-ons fill through an answer to a list filter
- The log names the callee (slug, hook, callback) and not the caller; the hook name carries the parent's prefix, which is enough to find the parent

### The smallest addition, if the hooks are one day not enough

Not proposed. If a case appears that needs more than a filter per component (a typed signature, or an entry point the administrator grants apart from the hook), the smallest shape would be named entry points an extension exports and another calls through the host, granted like a hook (`[exports] names` for the callee, `[imports] names` for the caller, each approved), run in bounded time and depth (the call rules above), each side under its own grants with no borrowing:

```wit
interface components {
    use types.{value, sdk-error};
    /// Calls the entry point `name` of the extension `extension`; the callee's
    /// `guest.invoke` answers, under the callee's own grants and budget.
    call: func(extension: string, name: string, args: list<value>) -> result<value, sdk-error>;
}
```

It would add nothing the filters lack but a name checked against the callee's manifest and a log line naming both sides. SDK 0.9 is frozen, so it belongs to a later SDK and an ADR of its own.

## Consequences

- Add-ons of form, page builder and photo feed plugins can be ported against a parent's port with no host change, within the limits above
- Each parent's port has to document its hooks, as its PHP API was documented; they become the contract between ports, versioned with the parent
- The cost of each call is a nested instance call under the callee's budget; a page of many components pays for each, as a page of many shortcodes does
