# Writing extensions

An extension is a plugin or a theme for HyScribe, packaged as a `.hyx` file and run as a sandboxed WebAssembly component. It stands in for one WordPress plugin or theme slug, so the `active_plugins` and `template`/`stylesheet` options keep their meaning, and the database stays usable by PHP WordPress if a site switches back.

Every extension talks to the host through one interface, the WIT package in [crates/hyscribe-ext/wit/sdk.wit](../../crates/hyscribe-ext/wit/sdk.wit) (HyScribe SDK 0.10; a manifest's `sdk` key may name any earlier version, which the host keeps linking). A language's SDK wraps that interface in the language's own idioms and WordPress's function names.

## Guides by language

| Language | Plugins | Themes |
| --- | --- | --- |
| Rust | [Your first plugin](rust/first-plugin.md), [Writing a plugin in Rust](rust/plugins.md) | [Writing a theme in Rust](rust/themes.md) |
| Ruby | [Writing a plugin in Ruby](ruby/plugins.md) | [Themes in Ruby](ruby/plugins.md#17-themes-in-ruby) |
| C and C++ | [Writing a plugin in C](c/plugins.md) | [Themes in C](c/plugins.md#17-themes-in-c) |
| JavaScript and TypeScript | [Writing a plugin in JavaScript](javascript/plugins.md) | [Themes in JavaScript](javascript/plugins.md#20-themes-in-javascript) |
| Go | [Writing a plugin in Go](go/plugins.md) | [Writing a theme in Go](go/themes.md) |
| PHP | [Writing a plugin in PHP](php/plugins.md) | [Themes in PHP](php/plugins.md#themes-in-php) |
| C# (experimental) | [Writing a plugin in C#](csharp/plugins.md) | [Themes in C#](csharp/plugins.md#themes-in-c) |
| Python (experimental) | [Writing a plugin in Python](python/plugins.md) | [Themes in Python](python/plugins.md#themes-in-python) |

The guides below for languages other than Rust were run against SDK 0.9, whose imports are named `hyscribe:sdk/<interface>@0.9.0`, and their manifests say `sdk = "0.9"`. A component's imports must be of the version its manifest names, so bindings made from a current `sdk.wit` (SDK 0.10, imports ending in `@0.10.0`) need `sdk = "0.10"`, and a guide's `@0.9.0` names become `@0.10.0`; keep both on the same version. Nothing a 0.9 guide uses was removed.

Other languages can target the same WIT interface; a language gets a row when its guide is tested end to end.

## Reference

- [permissions.md](permissions.md): the permission each SDK call needs, written from the source
- [docs/EXTENSIONS.md](../EXTENSIONS.md): the manifest, the SDK surface with its WordPress equivalents, the lifecycle and the grants
- [docs/PORTING.md](../PORTING.md): how existing WordPress plugins are ported
- [ADR 0022](../adr/0022-extension-host.md) (the host, limits and the package format), [ADR 0023](../adr/0023-classic-themes.md) (classic themes), [ADR 0024](../adr/0024-registry-and-package-signing.md) (the registry and package signing) and [ADR 0025](../adr/0025-database-access-for-extensions.md) (database access) and [ADR 0035](../adr/0035-extensions-extending-extensions.md) (add-ons)
