# Writing extensions

An extension is a plugin or a theme for HyScribe, packaged as a `.hyx` file and run as a sandboxed WebAssembly component. It stands in for one WordPress plugin or theme slug, so the `active_plugins` and `template`/`stylesheet` options keep their meaning, and the database stays usable by PHP WordPress if a site switches back.

Every extension talks to the host through one interface, the WIT package in [crates/hyscribe-ext/wit/sdk.wit](../../crates/hyscribe-ext/wit/sdk.wit) (HyScribe SDK 0.10). A language's SDK wraps that interface in the language's own idioms and WordPress's function names.

## Guides by language

| Language | Plugins | Themes |
| --- | --- | --- |
| Rust | [Writing a plugin in Rust](rust/plugins.md) | [Writing a theme in Rust](rust/themes.md) |
| Ruby | [Writing a plugin in Ruby](ruby/plugins.md) | [Themes in Ruby](ruby/plugins.md#17-themes-in-ruby) |
| C and C++ | [Writing a plugin in C](c/plugins.md) | [Themes in C](c/plugins.md#17-themes-in-c) |
| JavaScript and TypeScript | [Writing a plugin in JavaScript](javascript/plugins.md) | [Themes in JavaScript](javascript/plugins.md#20-themes-in-javascript) |
| Go | [Writing a plugin in Go](go/plugins.md) | [Themes in Go](go/plugins.md#themes-in-go) |
| PHP | [Writing a plugin in PHP](php/plugins.md) | [Themes in PHP](php/plugins.md#themes-in-php) |
| C# (experimental) | [Writing a plugin in C#](csharp/plugins.md) | [Themes in C#](csharp/plugins.md#themes-in-c) |
| Python (experimental) | [Writing a plugin in Python](python/plugins.md) | [Themes in Python](python/plugins.md#themes-in-python) |

Other languages can target the same WIT interface; a language gets a row when its guide is tested end to end.

## Reference

- [docs/EXTENSIONS.md](../EXTENSIONS.md): the manifest, the SDK surface with its WordPress equivalents, the lifecycle and the grants
- [docs/PORTING.md](../PORTING.md): how existing WordPress plugins are ported
- [ADR 0022](../adr/0022-extension-host.md) (the host, limits and the package format), [ADR 0023](../adr/0023-classic-themes.md) (classic themes), [ADR 0024](../adr/0024-registry-and-package-signing.md) (the registry and package signing) and [ADR 0025](../adr/0025-database-access-for-extensions.md) (database access)
