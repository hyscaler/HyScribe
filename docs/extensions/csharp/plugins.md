# Writing a HyScribe plugin in C#

This guide builds one complete plugin in C#, `hyscribe-hello-csharp`, from an empty folder to an installed, activated and tested extension. It mirrors the [Rust guide](../rust/plugins.md): a content filter, a shortcode, a `wp_head` action, an option, a settings page, REST routes and a small table of its own. Every step was run: the plugin was compiled to a WebAssembly component with .NET's NativeAOT-LLVM through componentize-dotnet, packaged, installed with `hyscribe plugin install --unsigned` into a HyScribe built from this repository over the default install fixture, activated, and each feature was checked over HTTP. The full source is in the [appendix](#appendix-the-full-source).

**Status: experimental.** It works, with costs a Rust plugin does not have: the component needs the 64 MiB memory ceiling, it is ten times the size of the Rust example, every request that runs it pays about 17 ms of .NET runtime start, and the toolchain is a preview. Read [Size and speed](#13-size-and-speed) before choosing C# for a plugin that runs on every page.

You should know how WordPress plugins work and some C#. There is no HyScribe SDK package for .NET: you generate C# bindings from the SDK's WIT file and add a small helper layer that gives the calls WordPress's names. This guide writes that layer, `Sdk.cs`, and you can copy it.

## 1. Prerequisites

- The .NET 10 SDK (the example used 10.0.405, from Microsoft's archive, checked against its published SHA-512)
- componentize-dotnet, the Bytecode Alliance's NuGet package `BytecodeAlliance.Componentize.DotNet.Wasm.SDK`, here `0.8.0-preview00011`, with the NativeAOT-LLVM compiler package `runtime.linux-x64.microsoft.dotnet.ilcompiler.llvm` `10.0.0-rc.1.26306.1` from the `dotnet-experimental` feed. The first build downloads wasi-sdk 29 into `~/.wasi-sdk`. It builds on Linux and Windows x64; the compiler package has no macOS build
- [WASI-Virt](https://github.com/bytecodealliance/WASI-Virt) (`wasi-virt`), which is not released on crates.io: `cargo install --git https://github.com/bytecodealliance/WASI-Virt --rev bca61c27499d2c290b5431cfcff013737b3ba01d wasi-virt`
- `wac` 0.12.1: `cargo install --locked wac-cli@0.12.1`
- `wasm-tools`, which componentize-dotnet ships (1.251.0, in the package's `tools/linux-x64/`); put it on your `PATH`
- Rust with the `wasm32-unknown-unknown` target, for a 20 KiB stub component (section 11). This is the one piece of Rust; once built, the stub can be reused as a file
- `zip`, and a HyScribe to try the plugin on, as in the [Rust guide](../rust/plugins.md#1-prerequisites)

## 2. Create the project

```
hyscribe-hello-csharp/
  HyscribeHello.csproj
  nuget.config              the dotnet-experimental feed
  hyscribe.ext.toml         the manifest
  LICENSE
  build.sh                  builds, composes and packages the .hyx
  wit/sdk.wit               a copy of crates/hyscribe-ext/wit/sdk.wit
  Sdk.cs                    the helper layer
  Hello.cs                  the plugin
  Guest.cs                  the component's exports
  stub/                     the WASI stub (section 11)
```

`dotnet new install BytecodeAlliance.Componentize.DotNet.Templates::0.8.0-preview00011` and `dotnet new componentize.wasi.lib` give a starting project and its `nuget.config`. Change the `.csproj` to point at the SDK's WIT file and the `plugin` world:

```xml
<PropertyGroup>
  <OutputType>Library</OutputType>
  <TargetFramework>net10.0</TargetFramework>
  <ImplicitUsings>enable</ImplicitUsings>
  <Nullable>enable</Nullable>
  <RuntimeIdentifier>wasi-wasm</RuntimeIdentifier>
  <UseAppHost>false</UseAppHost>
  <PublishTrimmed>true</PublishTrimmed>
  <InvariantGlobalization>true</InvariantGlobalization>
  <SelfContained>true</SelfContained>
  <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
</PropertyGroup>

<ItemGroup>
  <PackageReference Include="BytecodeAlliance.Componentize.DotNet.Wasm.SDK" Version="0.8.0-preview00011" />
  <PackageReference Include="runtime.linux-x64.microsoft.dotnet.ilcompiler.llvm" Version="10.0.0-rc.1.26306.1" />
</ItemGroup>

<ItemGroup>
  <Wit Update="wit/sdk.wit" World="plugin" />
</ItemGroup>
```

- `dotnet build -c Release` runs wit-bindgen 0.58 over `sdk.wit`, compiles with NativeAOT-LLVM and links a component, `bin/Release/net10.0/wasi-wasm/native/HyscribeHello.wasm`. Use `dotnet build`, not `dotnet publish`: publish fails in this package version with a circular target dependency
- `InvariantGlobalization` keeps ICU out; `PublishTrimmed` lets the compiler drop what is not used
- The generated C# is in `obj/Release/net10.0/wasi-wasm/wit_bindgen/`. Each imported interface is an `I<Name>Imports` interface with static methods (`IOptionsImports.Get`, `IHooksImports.Add`), in the namespace `PluginWorld.wit.Imports.hyscribe.sdk.v0_8_0`. The `guest` export is `IGuestExports`, which you implement in a class named `GuestExportsImpl`
- A `value` from the WIT is the tuple `(ValueKind, long, double, string)`. A `result<T, sdk-error>` is the return value, and an error is thrown as `WitException<SdkError>`. An `option<T>` is `T?`

### The helper layer

The bindings are complete but low level. `Sdk.cs` gives the example's calls WordPress's names, as the Rust SDK does:

```csharp
public delegate Value Callback(List<Value> args);

public static class Wp
{
    public static void AddFilter(string hook, Callback callback, int priority = 10, uint acceptedArgs = 1) =>
        IHooksImports.Add(hook, IHooksImports.HookKind.FILTER, Callbacks.Id(callback), priority, acceptedArgs);

    public static Value? GetOption(string name) => IOptionsImports.Get(name);
    // AddAction, AddShortcode, UpdateOption, IsSingular, RegisterRestRoute,
    // RestResponse, AddOptionsPage, RegisterSetting, EscHtml and the rest: see the appendix
}
```

with `using Value = (PluginWorld.wit.Imports.hyscribe.sdk.v0_8_0.ITypesImports.ValueKind, long, double, string);` at the top of each file, and `Php.Text(...)`, `Php.Json(...)`, `Php.Bool(...)` and `Php.Null` to make values.

### Callbacks by number

The host calls a callback by the number `init` gave it, on a fresh instance that never ran `init`. So the numbers must be the same in every instance: they come from a fixed table built in a static initializer, never from a list `init` fills.

```csharp
public static readonly Callback[] All =
[
    Content, Head, Shortcode, SettingsPage, Section, Field, Sanitize,
    Greeting, GreetingSet, LogList, LogAdd, Open, CanManage,
];
```

`Callbacks.Id(callback)` is the callback's index in the table, and `GuestExportsImpl`'s static constructor installs the table, so both `init` and every later `invoke` see the same one:

```csharp
public class GuestExportsImpl : IGuestExports
{
    static GuestExportsImpl() => Callbacks.Table = Hello.All;

    public static void Init() => Run(Hello.Init);
    public static void Activate() => Run(Hello.CreateTable);
    public static void Deactivate() { }
    public static Value Invoke(uint callback, List<Value> args) => Run(() => Callbacks.Invoke(callback, args));
    public static void Upgrade(string previousVersion) => Run(Hello.CreateTable);
    public static void Uninstall() => Run(Hello.Uninstall);
}
```

`Run` turns every exception into `WitException<string>`, the `Err` of the export's `result`, so a mistake is a line in the log rather than a trap. An exception that escapes an export is a trap, which counts as a fault (section 12).

## 3. The manifest

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello-csharp"
version = "0.1.0"
sdk = "0.9"
replaces = "hyscribe-hello-csharp/hyscribe-hello-csharp.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "AGPL-3.0-or-later"
name = "HyScribe Hello C#"
description = "The example plugin in C#: a content filter, a shortcode, a head tag, a settings page, REST routes and a table."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello-csharp/"

[capabilities]
options = ["hello_csharp_greeting"]

[hooks]
actions = ["wp_head"]
filters = ["the_content"]
shortcodes = ["hello_cs"]

[rest]
namespaces = ["hello-cs/v1"]

[database]
own = ["hello_csharp_log"]

[limits]
memory_mib = 64
```

The keys are those of the [Rust guide's manifest](../rust/plugins.md#3-the-manifest), with one addition a C# plugin cannot do without:

- `[limits] memory_mib = 64`, the ceiling. .NET's garbage collector sets up its heap when the runtime starts, and below 64 MiB that fails: at the default 16, and at 24, 32 and 48, the component traps in `init` while the runtime starts (`RhFailFast` from `ReversePInvokeAttachOrTrapThread`, or a trap under `GCHeap::Initialize`). Setting `System.GC.HeapHardLimit` or `System.GC.Gen0Size` in the project did not lower it

## 4. Hooks

`Wp.AddFilter` is `add_filter` and `Wp.AddAction` is `add_action`, called in `init`:

```csharp
public static void Init()
{
    Wp.AddFilter("the_content", Content, 20, 1);
    Wp.AddAction("wp_head", Head, 10, 0);
    Wp.AddShortcode("hello_cs", Shortcode);
    // the settings page and the REST routes follow
}
```

A callback takes the arguments as a `List<Value>` and answers a `Value`. A filter answers the new value; an action that prints (`wp_head`) answers the text it prints:

```csharp
static Value Content(List<Value> args)
{
    if (args.Count == 0 || args[0].AsText() is not string html) return Php.Null;
    return Wp.IsSingular() ? Php.Text(html + Note(GreetingText())) : Php.Text(html);
}

static Value Head(List<Value> _) => Php.Text("<meta name=\"hello-csharp-plugin\" content=\"0.1.0\">\n");

public static string Note(string greeting) => $"<p class=\"hello-cs-note\">{Wp.EscHtml(greeting)}</p>";
```

- `Wp.IsSingular()` is `IContextImports.Conditional("is_singular", [])`, `is_singular()` on the page being rendered
- `Wp.EscHtml` is a port of `esc_html()` in C#, which keeps an entity already in the text as WordPress does. The host does not offer `esc_html` through `context.get`; the Rust SDK also escapes in the guest
- The other hook calls (`remove`, `chain` and `run-step` for `apply_filters`, `remove-core`) are in `IHooksImports` with the same meaning as in the Rust guide

### Page context on `template_redirect`

The page context answers on `template_redirect` as well, before any template renders, and in a REST request, over the request's main query as PHP answers there. On `template_redirect` the conditional tags (`is_embed()`, `is_singular()`, `is_404()` and the rest), the request URI, the locale and `is_user_logged_in()` are what PHP's are at that point, `get_the_ID()` is the main query's first post and `in_the_loop()` is false. In a REST request, which PHP serves before its main query runs, the conditional tags are false and `get_the_ID()` is the post being prepared. What is enqueued on `template_redirect` prints on the page that follows; nothing prints there itself, and a database read that fails there fails its call, not the request. The hook goes in the manifest's `[hooks] actions`. Not wrapped as a call of its own: `IContextImports.Conditional("is_embed", [])` and `IContextImports.Get("REQUEST_URI", [])` are the WIT imports, as `Wp.IsSingular()` uses the first. Ending the request is `IRewriteImports.Respond`, which `Sdk.cs` does not wrap.

## 5. A shortcode

`Wp.AddShortcode` is `add_shortcode`; the tag must be in `[hooks] shortcodes`. The attributes arrive as JSON, read here with `System.Text.Json`'s `JsonDocument`, which needs no reflection and works under NativeAOT:

```csharp
static Value Shortcode(List<Value> args)
{
    var name = args.Count > 0 && args[0].AsJson() is string atts ? NameOf(atts) : null;
    return Php.Text($"<span class=\"hello-cs-shortcode\">Hello, {Wp.EscHtml(name ?? "World")}!</span>");
}

public static string? NameOf(string atts)
{
    using var doc = JsonDocument.Parse(atts);
    return doc.RootElement.ValueKind == JsonValueKind.Object
        && doc.RootElement.TryGetProperty("name", out var name)
        && name.ValueKind == JsonValueKind.String ? name.GetString() : null;
}
```

A shortcode without attributes gets `[]`, which is why the root's kind is checked. `[hello_cs name="Ada <b>"] and [hello_cs]` rendered:

```html
<span class="hello-cs-shortcode">Hello, Ada &lt;b&gt;!</span> and <span class="hello-cs-shortcode">Hello, World!</span>
```

`JsonSerializer` with reflection is not available under trimming and NativeAOT; use `JsonDocument`, `Utf8JsonWriter`, or a source generated `JsonSerializerContext`.

## 6. Options and a settings page

`Wp.GetOption` answers `null` for an option that does not exist:

```csharp
public static string GreetingText() =>
    Wp.GetOption(Option)?.AsText() is { Length: > 0 } text ? text : DefaultGreeting;
```

The settings API, registered in `init`:

```csharp
Wp.AddOptionsPage("HyScribe Hello C#", "HyScribe Hello C#", "manage_options", Page, SettingsPage);
Wp.RegisterSetting(Group, Option, "{\"type\":\"string\"}", Sanitize);
Wp.AddSettingsSection("hello_main", "Greeting", Section, Page);
Wp.AddSettingsField(Option, "Greeting", Field, Page, "hello_main", "{\"label_for\":\"hello_csharp_greeting\"}");
```

`AddOptionsPage` is `IAdminImports.AddPage` with `options-general.php` as the parent. The page callback builds the form from the host's pieces:

```csharp
static Value SettingsPage(List<Value> _)
{
    var page = new StringBuilder("<div class=\"wrap\"><h1>HyScribe Hello C#</h1><form method=\"post\" action=\"options.php\">");
    page.Append(Wp.SettingsFields(Group));
    page.Append(Wp.DoSettingsSections(Page));
    page.Append(Wp.SubmitButton);
    page.Append("</form></div>");
    return Php.Text(page.ToString());
}
```

`Wp.DoSettingsSections` walks `IAdminImports.Sections(page)`: a `Markup` piece is the host's markup, a `Call` piece is one of your own section or field callbacks, which the helper runs with its argument and prints, as the Rust SDK's `do_settings_sections` does.

The page rendered at `/hs-admin/options-general?page=hyscribe-hello-csharp` with the group's hidden fields and nonce, the section text and the field holding the escaped option value. Saving the form through `options.php` answered "The hello_csharp_settings options page is not in the allowed options list." on the HyScribe this was tested on, the same limit the Rust guide notes; the REST route of section 7 saves the option instead.

### Options in `init` and cron

`Wp.GetOption` is also served in `init`, where the host loads the package again once an option read there changes.

`Sdk.cs` has no cron helpers; the generated `ICronImports` has the calls. `cron` in `sdk.wit` has three functions: `schedule(timestamp, recurrence, hook, args)` (`wp_schedule_event()`, or `wp_schedule_single_event()` without a recurrence), `unschedule(hook, args)` (`wp_clear_scheduled_hook()`, answering the number of events removed) and `next(hook, args)` (`wp_next_scheduled()`). In the style of the helper layer:

```csharp
public static void Schedule(long timestamp, string? recurrence, string hook, List<Value>? args = null) =>
    ICronImports.Schedule(timestamp, recurrence, hook, args ?? []);

public static long? NextScheduled(string hook, List<Value>? args = null) =>
    ICronImports.Next(hook, args ?? []);
```

The hook must be in the manifest's `[hooks] actions` and must not be a core hook. The service's cron then fires each due event of that hook to the callback registered for it, in an action with no user, with the event's arguments, and counts the run against the extension's limits. A recurrence is one `wp_get_schedules()` knows (`hourly`, `twicedaily`, `daily`, `weekly`), the timestamp is in seconds, and a duplicate single event is left out without an error, as in PHP. The events are WordPress's own `cron` option, so switching back to PHP finds them.

## 7. REST routes

```csharp
const string ns = "hello-cs/v1";
Wp.RegisterRestRoute(ns, "/greeting", ["GET"], Greeting, Open);
Wp.RegisterRestRoute(ns, "/greeting", ["POST"], GreetingSet, CanManage, "{\"greeting\":{\"type\":\"string\",\"required\":true}}");
Wp.RegisterRestRoute(ns, "/log", ["GET"], LogList, CanManage);
Wp.RegisterRestRoute(ns, "/log", ["POST"], LogAdd, CanManage, "{\"message\":{\"type\":\"string\",\"required\":true}}");
```

- The permission callback is required and runs first. `Open` answers `Php.Bool(true)`; `CanManage` answers `Wp.CurrentUserCan("manage_options")`
- The request arrives as one JSON value with `method`, `route`, `params`, `content_type` and `body`. The example's `Param` helper reads `params.<name>` with `JsonDocument`
- `Wp.RestResponse(status, dataJson)` is `new WP_REST_Response`, the JSON object `{"status":..,"headers":{},"data":..}`; `Wp.RestError(code, message, status)` is `new WP_Error`. `Wp.JsonString` makes a JSON string literal

```csharp
static Value Greeting(List<Value> _) =>
    Wp.RestResponse(200, $"{{\"greeting\":{Wp.JsonString(GreetingText())}}}");

static Value GreetingSet(List<Value> args)
{
    var clean = CleanGreeting(Param(args, "greeting"));
    Wp.UpdateOption(Option, Php.Text(clean));
    return Wp.RestResponse(200, $"{{\"greeting\":{Wp.JsonString(clean)}}}");
}
```

## 8. Own tables and the lifecycle

The table is created in `activate` and `upgrade` with `dbDelta()`, `IDbImports.Delta`, written as `dbDelta()` expects:

```csharp
public static void CreateTable()
{
    var table = Db.Table(TableName);
    var collate = IDbImports.CharsetCollate();
    IDbImports.Delta(
        $"CREATE TABLE {table} (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n" +
        "  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n" +
        $"  message varchar(200) NOT NULL DEFAULT '',\n  PRIMARY KEY  (id)\n) {collate};");
}
```

Statements go through `IDbImports.Query`, which takes `$wpdb->prepare()`'s query and values apart, so a value never becomes SQL text. `Db.Query(sql, params Value[] args)` in the helper wraps it and answers the rows as dictionaries, the rows affected, the insert id and `last_error`:

```csharp
var (rows, _, _, error) = Db.Query($"SELECT id, created, message FROM {Db.Table(TableName)} ORDER BY id DESC LIMIT %d", Php.Int(10));

var (_, _, insertId, error) = Db.Query(
    $"INSERT INTO `{Db.Table(TableName)}` (`created`, `message`) VALUES (%s, %s)", Php.Text(now), Php.Text(message));
```

The helper has no `insert` or `update` with format arrays as the Rust `Db` has (they check each value against the column's charset and length first); a prepared `INSERT` is what `$wpdb->insert()` sends. The table name comes from `Db.Table`, never from input.

| Export | What the example does |
| --- | --- |
| `Init` | Registers the hooks, shortcode, page, setting and routes |
| `Activate` | Creates the table |
| `Deactivate` | Nothing |
| `Upgrade(previous)` | Creates the table again (`dbDelta()` changes only what differs) |
| `Uninstall` | Deletes the option and drops the table (`IDbImports.DropTable`) |

## 9. Scripts and styles

The example has no stylesheet. `IAssetsImports.Register`, `Enqueue` and `AddInline` take the same arguments as in the [Rust guide's section 9](../rust/plugins.md#9-scripts-and-styles), with `IAssetsImports.Asset` as the record. They were not exercised from C#.

## 10. Testing

There is no test host for C#. The generated bindings call WebAssembly imports, so code that calls them runs only inside HyScribe; the example was tested end to end, over HTTP (section 12). Keep logic that needs no host call (`CleanGreeting`, `NameOf`, `Wp.EscHtml`, `Wp.JsonString`) in plain static methods, and test them from an ordinary `net10.0` xUnit or NUnit project that includes those files. A fake of the `I*Imports` calls, as the Rust SDK's `test::Host` is, would need the bindings generated behind an interface; wit-bindgen's C# generator does not do that today.

## 11. Build and package

### The WASI problem

The host links no WASI: a component may import only `hyscribe:sdk` interfaces. What componentize-dotnet builds imports eighteen WASI interfaces besides the SDK's: `wasi:cli/*` (environment, exit, stdio, terminals), `wasi:filesystem`, `wasi:io`, both clocks and `wasi:random`. .NET's runtime really calls three of them in a plugin: the monotonic clock when the garbage collector starts, and random bytes the first time an object needs a hash code (`ConditionalWeakTable`, `ArrayPool`, string interpolation all reach it). The rest is linked but not called.

What was tried:

| Approach | Result |
| --- | --- |
| wasi-virt alone, everything denied, stdio ignored | Every WASI import gone, but the runtime traps: wasi-virt's denied clock and random answer `unreachable` |
| wasi-virt with clocks and random passed through | The component imports `wasi:clocks` and `wasi:random`, which the host refuses |
| A stub component for the clocks and random, plugged in with `wac plug`, then wasi-virt for the rest | **Works.** The final component imports only `hyscribe:sdk` |

The stub is a small Rust component (`stub/` in the example, 19 KiB) that exports `wasi:clocks/monotonic-clock`, `wasi:clocks/wall-clock` and `wasi:random/random` and imports `hyscribe:sdk/clock`:

- the monotonic clock is a counter that rises 1 µs a reading. Durations measured with `Stopwatch` are meaningless; nothing else depends on it
- the wall clock is the host's `clock.time`, the request's time in seconds (0 in `init`, where the host has none). Use `Wp.CurrentTime` for dates you store, as the example does
- random bytes come from splitmix64 seeded from that time. **They are not secret.** .NET seeds its hash codes from them, which is all the plugin needs. `RandomNumberGenerator`, `Guid.NewGuid()`, `Random.Shared` and anything else that draws randomness get predictable values. For a token use `IAuthImports.CreateNonce`; never make a secret in the component
- `subscribe-instant` and `subscribe-duration` trap: a plugin cannot sleep or wait

The stub's WIT files are the WASI packages the .NET component imports, as `wasm-tools component wit --out-dir stub/witdump bin/Release/net10.0/wasi-wasm/native/HyscribeHello.wasm` writes them (`clocks.wit`, `io.wit`, `random.wit` from its `deps/`), with the full `sdk.wit` beside them. Its world:

```wit
package hyscribe:wasi-stub;

world wasi-stub {
    import hyscribe:sdk/clock@0.9.0;
    export wasi:clocks/monotonic-clock@0.2.6;
    export wasi:clocks/wall-clock@0.2.6;
    export wasi:random/random@0.2.6;
}
```

### build.sh

```sh
dotnet build "$here/HyscribeHello.csproj" -c Release --nologo -v q >&2

(cd "$here/stub" && cargo build --quiet --release --locked --target wasm32-unknown-unknown \
  --target-dir "$here/stub/target") >&2
wasm-tools component new "$here/stub/target/wasm32-unknown-unknown/release/wasi_stub.wasm" -o "$work/stub.wasm"
wac plug "$here/bin/Release/net10.0/wasi-wasm/native/HyscribeHello.wasm" --plug "$work/stub.wasm" -o "$work/plugged.wasm"
wasi-virt --stdio=ignore -o "$work/virt.wasm" "$work/plugged.wasm" >&2
wasm-tools strip --all -o "$work/extension.wasm" "$work/virt.wasm"
if wasm-tools component wit "$work/extension.wasm" | grep -q 'import wasi:'; then
  echo "the component still imports WASI" >&2
  exit 1
fi
```

1. `dotnet build` makes the component
2. `wac plug` wires the stub's three exports into the component's imports
3. `wasi-virt --stdio=ignore` composes a virtual WASI for what is left: no files (no preopens), no environment variables, exit denied, stdin empty, stdout and stderr discarded. `Console.WriteLine` goes nowhere
4. `wasm-tools strip --all` drops the DWARF and the names, 4.3 MB down to 1.6 MB
5. The check refuses a component that still imports WASI, which the host would refuse at install

The package is then zipped as the Rust guide's is: `hyscribe.ext.toml`, `extension.wasm` and `LICENSE` at the top, `zip -X -D`, named `<id>-<version>.hyx`. The whole script is in the appendix.

```
$ ./build.sh out
out/hyscribe-hello-csharp-0.1.0.hyx
e7e117ddbb3fea5b68399def4c3b5e2fa7e65ab350b7bd5d4a8e1d83c821742e  out/hyscribe-hello-csharp-0.1.0.hyx
$ unzip -l out/hyscribe-hello-csharp-0.1.0.hyx
      740  hyscribe.ext.toml
  1640579  extension.wasm
    34780  LICENSE
$ wasm-tools component wit extension.wasm | grep -E '^  (import|export)'
  import hyscribe:sdk/types@0.9.0;
  import hyscribe:sdk/hooks@0.9.0;
  import hyscribe:sdk/options@0.9.0;
  import hyscribe:sdk/rest@0.9.0;
  import hyscribe:sdk/shortcodes@0.9.0;
  import hyscribe:sdk/auth@0.9.0;
  import hyscribe:sdk/admin@0.9.0;
  import hyscribe:sdk/clock@0.9.0;
  import hyscribe:sdk/context@0.9.0;
  import hyscribe:sdk/db@0.9.0;
  export hyscribe:sdk/guest@0.9.0;
```

The component imports only the SDK interfaces the code calls: the trimmer drops the bindings of the rest.

## 12. Install, activate and check

Installing, activating, signing and removing are the same as for a Rust plugin; see the [Rust guide's section 12](../rust/plugins.md#12-install-and-activate) for the `.env` and the details.

```
$ ./hyscribe plugin install --unsigned out/hyscribe-hello-csharp-0.1.0.hyx
Installed HyScribe Hello C# 0.1.0 into plugins/hyscribe-hello-csharp/, standing in for hyscribe-hello-csharp/hyscribe-hello-csharp.php, unsigned (no signature out/hyscribe-hello-csharp-0.1.0.hyx.minisig beside it).
It asks for:
  hooks: Hooks, its actions, filters and shortcodes
  ...
Decide its permissions with `hyscribe plugin grants hyscribe-hello-csharp` or on its Permissions screen, and activate it from the Plugins screen.
```

The install loads the component and runs `init`, so a component that traps while .NET starts is refused here with the trap's backtrace, and nothing is installed. Activate it on `/hs-admin/plugins`; the activation request, which runs `activate` and creates the table, took 1.1 s.

### What was checked

With a post containing `[hello_cs name="Ada <b>"] and [hello_cs]` on the default install fixture:

| Feature | Result |
| --- | --- |
| `the_content` filter | `<p class="hello-cs-note">Hello from C#</p>` after a single post's content, not on the home page's list |
| Shortcode | Escaped as in section 5, on the post and on the home page |
| `wp_head` action | `<meta name="hello-csharp-plugin" content="0.1.0">` in the head |
| Activation | `wp_hello_csharp_log` created by `dbDelta()`, with the site's collation |
| `GET /hello-cs/v1/greeting` as a visitor | `{"greeting":"Hello from C#"}` |
| `POST /hello-cs/v1/greeting` as the administrator with `X-WP-Nonce` | 200 `{"greeting":"bHi\/b & welcome"}` for `  <b>Hi</b> & welcome `; the note then printed `bHi/b &amp; welcome`; as a visitor 401 `rest_forbidden` |
| `POST /hello-cs/v1/log` | `{"message":"first <b>entry</b>"}` 201 `{"id":1}`; `<i></i>` 400 `hello_empty`; `{}` 400 `rest_missing_callback_param` |
| `GET /hello-cs/v1/log` | `[{"id":1,"created":"2026-12-11 05:01:28","message":"first entry"}]` as the administrator; 401 as a visitor |
| Settings page | Rendered under Settings with the group's nonce and the escaped value; the `options.php` save is the limit in section 6 |
| `plugin delete` while active | Refused: `hyscribe-hello-csharp is active: deactivate it from the Plugins screen first` |
| Deactivate, then `plugin delete` | `uninstall` dropped the table and deleted the option |

### Debugging

Errors show up as for a Rust plugin ([Rust guide, section 13](../rust/plugins.md#13-debugging)). A trap's backtrace names .NET's own functions (`S_P_CoreLib_System_...`, `HyscribeHello_HyScribe_Wp__RestResponse`), which helps. While the example was being built, the first page views trapped in the random stub's absence; three traps in ten minutes disabled the plugin (`load None: Disabled` in the log, `disabled` in `plugins/<id>/faults.txt`). Deactivating and activating it again on the Plugins screen cleared it.

## 13. Size and speed

Measured on the same machine and HyScribe build, the release binary over the fixture on MariaDB, each figure the best of ten requests with `curl`, against the Rust example of the [Rust guide](../rust/plugins.md) built from its appendix:

| | No plugin | Rust example | C# example |
| --- | --- | --- | --- |
| Component | | 158 KiB | 1.6 MiB (4.1 MiB before `strip`) |
| `.hyx` | | | 561 KiB |
| First request after a restart | 61 ms | 180 ms | 1.18 s |
| A single post, page cache bypassed (3 to 4 callbacks) | 3.0 ms | 3.7 ms | 26.4 ms |
| `GET /greeting` (2 callbacks) | | 0.8 ms | 18.3 ms |

- The first request after a restart compiles the component; for C# that is about 1.1 s of added time, paid once per process
- Each request runs a fresh instance, and .NET's runtime starts in it: about 17 ms before the first callback, then about 1 ms a callback. A page cached by HyScribe's page cache costs nothing extra
- 64 MiB of memory is reserved for each instance that runs (section 3)

C# suits a plugin that runs on admin pages, REST routes or cron, more than one on every front end page.

## 14. Security rules

The [Rust guide's rules](../rust/plugins.md#14-security-rules-for-authors) apply as they are: escape what you print (`Wp.EscHtml`, `Wp.EscAttr`), validate in the route's `args` schema and sanitize in the callback, check capabilities in the permission callback, prepared statements only, ask for the least. For C# in particular:

- No randomness in the component is secret (section 11). Make tokens with `IAuthImports.CreateNonce` and check them with `VerifyNonce`
- Catch every exception at the export boundary, as `GuestExportsImpl.Run` does, so a bad input is a logged error and not a counted fault
- `unsafe` is allowed in the project only because the generated bindings need it. Keep your own code free of it

## 15. Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| Install: `the component does not load: Trap(... RhFailFast ... ReversePInvokeAttachOrTrapThread ...)` | The runtime could not start: set `[limits] memory_mib = 64` |
| Install: a trap under `monotonic_clock_now` or `random_get_random_bytes` | The stub was not plugged in, so wasi-virt's denying clock or random ran |
| Install: refused for a `wasi:*` import | The component still imports WASI; run `wasm-tools component wit extension.wasm` and compose what is left |
| `error MSB4006: There is a circular dependency ... "Publish"` | Use `dotnet build`, not `dotnet publish` |
| `CS0246: The type or namespace name 'List<>' could not be found` | Keep `<ImplicitUsings>enable</ImplicitUsings>` |
| `does not implement interface member 'IGuestExports.Invoke'` | The value type is the tuple `(ValueKind, long, double, string)`; alias it with `using Value = ...` |
| A callback's change does not show, and the log says `Disabled` | Three faults disabled it; fix the cause, then deactivate and activate it |
| A JSON call fails only in the component | Reflection based `JsonSerializer` is trimmed away; use `JsonDocument` or source generation |

## Themes in C#

A classic theme in C# was built and rendered pages; it is a minimal one. The theme world adds `template`, `theme-setup` and `customize` to the imports and `theme-guest` to the exports. In the `.csproj`, generate for the `theme` world:

```xml
<Wit Update="wit/sdk.wit" World="theme" />
```

The bindings then live in the `ThemeWorld` namespace, and the component implements two exports: `GuestExportsImpl` (the plugin lifecycle) and `ThemeGuestExportsImpl`, whose `Render(file)` answers the bytes of the template file the host picked. `init` lists the template files with `IThemeSetupImports.Templates`:

```csharp
public class GuestExportsImpl : IGuestExports
{
    public static void Init() => IThemeSetupImports.Templates([new IThemeSetupImports.TemplateFile("index.php", null, [])]);
    // Activate, Deactivate, Invoke, Upgrade, Uninstall: nothing for this theme
}

public class ThemeGuestExportsImpl : IThemeGuestExports
{
    static string Html(string name) => Encoding.UTF8.GetString(ITemplateImports.Print(name, []));

    public static byte[] Render(string file)
    {
        var page = new StringBuilder("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"UTF-8\">\n");
        page.Append(Html("wp_head")).Append("</head>\n<body ").Append(Html("body_class")).Append(">\n<main>\n");
        while (ITemplateImports.HavePosts())
        {
            ITemplateImports.ThePost();
            page.Append("<article ").Append(Html("post_class")).Append(">\n<h2><a href=\"")
                .Append(Text("get_permalink")).Append("\">").Append(Text("get_the_title")).Append("</a></h2>\n")
                .Append(Html("the_content")).Append("</article>\n");
        }
        page.Append("</main>\n").Append(Html("wp_footer")).Append("</body>\n</html>\n");
        return Encoding.UTF8.GetBytes(page.ToString());
    }
}
```

- `ITemplateImports.Print(name, args)` answers the bytes the host prints for a template tag: markup (`wp_head`, `body_class`, `post_class`, `the_content`, `wp_footer`) is printed as it is, text (`get_the_title`, `get_permalink`, `home_url`, `get_bloginfo`) is escaped by the theme (`Text` in the example escapes it)
- `HavePosts()` and `ThePost()` are the loop; `ITemplateImports.Conditional` the conditional tags; `Part` answers the file `get_header()`, `get_footer()` or `get_template_part()` picks among the files the theme listed
- The manifest is a theme's (`kind = "theme"`, no `replaces`, no name or author keys), with `[limits] memory_mib = 64` as for a plugin; the name and author are in `public/style.css`'s header comment, as the [Rust theme guide](../rust/themes.md#stylecss) shows
- `build.sh` is the plugin's with the project name and id changed and `public/` added to the zip. The same stub and wasi-virt composition applies

### What was checked

The theme package (a 1.04 MiB component; this one does not use `System.Text.Json`) was unpacked into `themes/hyscribe-hello-csharp-classic/` and activated by hand, as the [Rust theme guide](../rust/themes.md#activate) describes when the Themes screen does not list it, which it did not here: `approved.ext.toml` copied from the manifest, `template` and `stylesheet` set, `hyscribe cache flush`. Then:

- the front page listed both posts through the loop, each title linked to its permalink
- a single post printed `<body class="wp-singular post-template-default single single-post postid-4 ... wp-theme-hyscribe-hello-csharp-classic">`, its `post_class`, its title and `the_content` with the active plugins' filters applied, between core's `wp_head` and `wp_footer` output
- a page with the theme answered in about 24 ms, the same runtime start cost as a plugin

Not tried from C#: several template files and the hierarchy beyond `index.php`, `get_header()` and template parts, menus, widget areas, theme supports in `after_setup_theme`, theme mods, the Customizer and child themes. The calls exist in the bindings (`ITemplateImports`, `IThemeSetupImports`, `ICustomizeImports`) with the same meaning as in the [Rust theme guide](../rust/themes.md); expect them to work as the plugin calls did, but they are untested. The theme's full source is in the appendix.

## Appendix: the full source

`HyscribeHello.csproj` and `hyscribe.ext.toml` are in sections 2 and 3, and `wit/sdk.wit` is a copy of [crates/hyscribe-ext/wit/sdk.wit](../../../crates/hyscribe-ext/wit/sdk.wit). `nuget.config` is the one `dotnet new componentize.wasi.lib` writes, with the `dotnet-experimental` feed (`https://pkgs.dev.azure.com/dnceng/public/_packaging/dotnet-experimental/nuget/v3/index.json`) and nuget.org. The stub's `wit/deps/` holds `clocks.wit`, `io.wit` and `random.wit` as `wasm-tools component wit --out-dir` writes them from the .NET component (section 11), and a copy of `sdk.wit`.

<details>
<summary>Sdk.cs</summary>

```csharp
// SPDX-License-Identifier: AGPL-3.0-or-later
// A small helper layer over the bindings wit-bindgen generates from sdk.wit:
// WordPress's names for the calls the example uses, PHP values, callbacks by
// number and the JSON a REST answer is.

using System.Text;
using PluginWorld;
using PluginWorld.wit.Imports.hyscribe.sdk.v0_8_0;
using Kind = PluginWorld.wit.Imports.hyscribe.sdk.v0_8_0.ITypesImports.ValueKind;
using Value = (PluginWorld.wit.Imports.hyscribe.sdk.v0_8_0.ITypesImports.ValueKind, long, double, string);

namespace HyScribe;

/// A callback the host may call: a hook, shortcode, REST route or admin page.
public delegate Value Callback(List<Value> args);

/// PHP values as they cross the interface: (kind, integer, float, text).
public static class Php
{
    public static Value Null => (Kind.NULL, 0, 0, "");
    public static Value Bool(bool b) => (Kind.BOOLEAN, b ? 1 : 0, 0, "");
    public static Value Int(long i) => (Kind.INT, i, 0, "");
    public static Value Text(string s) => (Kind.TEXT, 0, 0, s);
    public static Value Json(string s) => (Kind.JSON, 0, 0, s);

    /// The string of a text value, or null for any other kind.
    public static string? AsText(this Value v) => v.Item1 == Kind.TEXT ? v.Item4 : null;

    /// The JSON of an array or object value, or null.
    public static string? AsJson(this Value v) => v.Item1 == Kind.JSON ? v.Item4 : null;
}

/// Callbacks by number. The host keeps the number `init` registered and
/// calls it on a fresh instance, so the table must be the same in every
/// instance: build it once, in a static initializer, never in `init`.
public static class Callbacks
{
    public static Callback[] Table = [];

    public static uint Id(Callback callback)
    {
        var at = Array.IndexOf(Table, callback);
        return at >= 0 ? (uint)at : throw new ArgumentException("a callback missing from the table");
    }

    public static Value Invoke(uint id, List<Value> args) =>
        id < Table.Length ? Table[id](args) : throw new WitException<string>("no callback " + id, 0);
}

/// WordPress's functions under their own names.
public static class Wp
{
    public static void AddFilter(string hook, Callback callback, int priority = 10, uint acceptedArgs = 1) =>
        IHooksImports.Add(hook, IHooksImports.HookKind.FILTER, Callbacks.Id(callback), priority, acceptedArgs);

    public static void AddAction(string hook, Callback callback, int priority = 10, uint acceptedArgs = 1) =>
        IHooksImports.Add(hook, IHooksImports.HookKind.ACTION, Callbacks.Id(callback), priority, acceptedArgs);

    public static void AddShortcode(string tag, Callback callback) =>
        IShortcodesImports.Add(tag, Callbacks.Id(callback));

    /// `get_option()`: null for an option that does not exist.
    public static Value? GetOption(string name) => IOptionsImports.Get(name);

    public static bool UpdateOption(string name, Value value) => IOptionsImports.Update(name, value, null);

    public static bool DeleteOption(string name) => IOptionsImports.Delete(name);

    public static bool IsSingular() => IContextImports.Conditional("is_singular", []);

    public static bool CurrentUserCan(string capability) => IAuthImports.UserCan(capability, []);

    public static string CurrentTime(string type, bool gmt) =>
        IClockImports.CurrentTime(type, gmt).AsText() ?? "";

    public static string WpStripAllTags(string text, bool removeBreaks) =>
        IContextImports.Get("wp_strip_all_tags", [Php.Text(text), Php.Bool(removeBreaks)]).AsText() ?? "";

    public static void RegisterRestRoute(string ns, string path, string[] methods, Callback callback, Callback permission, string args = "{}") =>
        IRestImports.Register(new IRestImports.Route(ns, path, [.. methods], Callbacks.Id(callback), Callbacks.Id(permission), args));

    /// `new WP_REST_Response( $data, $status )`, `data` already JSON.
    public static Value RestResponse(int status, string data) =>
        Php.Json($"{{\"status\":{status},\"headers\":{{}},\"data\":{data}}}");

    /// `new WP_Error( $code, $message, array( 'status' => $status ) )`.
    public static Value RestError(string code, string message, int status) =>
        Php.Json($"{{\"code\":{JsonString(code)},\"message\":{JsonString(message)},\"data\":{{\"status\":{status}}}}}");

    public static void AddOptionsPage(string pageTitle, string menuTitle, string capability, string slug, Callback callback) =>
        IAdminImports.AddPage(new IAdminImports.Page("options-general.php", pageTitle, menuTitle, capability, slug, Callbacks.Id(callback), "", null));

    public static void RegisterSetting(string group, string option, string args, Callback? sanitize) =>
        IAdminImports.RegisterSetting(group, option, args, sanitize is null ? null : Callbacks.Id(sanitize));

    public static void AddSettingsSection(string id, string title, Callback? callback, string page) =>
        IAdminImports.AddSection(id, title, callback is null ? null : Callbacks.Id(callback), page);

    public static void AddSettingsField(string id, string title, Callback callback, string page, string section, string args) =>
        IAdminImports.AddField(id, title, Callbacks.Id(callback), page, section, args);

    public static string SettingsFields(string group) => Encoding.UTF8.GetString(IAdminImports.SettingsFields(group));

    /// `do_settings_sections()`: the host's markup, with this plugin's own
    /// section and field callbacks run in place.
    public static string DoSettingsSections(string page)
    {
        var printed = new StringBuilder();
        foreach (var piece in IAdminImports.Sections(page))
        {
            if (piece.Tag == IAdminImports.Piece.Tags.Markup)
            {
                printed.Append(Encoding.UTF8.GetString(piece.AsMarkup));
            }
            else
            {
                var (callback, arg) = piece.AsCall;
                printed.Append(Callbacks.Invoke(callback, [Php.Json(arg)]).AsText());
            }
        }
        return printed.ToString();
    }

    public const string SubmitButton = "<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Save Changes\"  /></p>";

    /// Whether an entity (`&amp;`, `&#38;`, `&#x26;`) starts at `at`.
    static bool EntityAt(string text, int at)
    {
        var i = at + 1;
        Func<char, bool> part = char.IsAsciiLetterOrDigit;
        if (i < text.Length && text[i] == '#')
        {
            i++;
            part = char.IsAsciiDigit;
            if (i < text.Length && (text[i] == 'x' || text[i] == 'X'))
            {
                i++;
                part = char.IsAsciiHexDigit;
            }
        }
        else if (i >= text.Length || !char.IsAsciiLetter(text[i]))
        {
            return false;
        }
        var start = i;
        while (i < text.Length && part(text[i])) i++;
        return i > start && i < text.Length && text[i] == ';';
    }

    /// `esc_html()`: an entity already in the text is kept, as WordPress keeps it.
    public static string EscHtml(string text)
    {
        var out_ = new StringBuilder(text.Length);
        for (var i = 0; i < text.Length; i++)
        {
            var c = text[i];
            switch (c)
            {
                case '<': out_.Append("&lt;"); break;
                case '>': out_.Append("&gt;"); break;
                case '"': out_.Append("&quot;"); break;
                case '\'': out_.Append("&#039;"); break;
                case '&':
                    out_.Append(EntityAt(text, i) ? "&" : "&amp;");
                    break;
                default: out_.Append(c); break;
            }
        }
        return out_.ToString();
    }

    public static string EscAttr(string text) => EscHtml(text);

    /// A JSON string literal.
    public static string JsonString(string s)
    {
        var b = new StringBuilder(s.Length + 2).Append('"');
        foreach (var c in s)
        {
            switch (c)
            {
                case '"': b.Append("\\\""); break;
                case '\\': b.Append("\\\\"); break;
                case '\n': b.Append("\\n"); break;
                case '\r': b.Append("\\r"); break;
                case '\t': b.Append("\\t"); break;
                default:
                    if (c < 0x20) b.Append($"\\u{(int)c:x4}");
                    else b.Append(c);
                    break;
            }
        }
        return b.Append('"').ToString();
    }

    /// The text of an SDK error, for the log line the host writes.
    public static string Why(WitException e) => e.Value switch
    {
        ITypesImports.SdkError err when err.Tag == ITypesImports.SdkError.Tags.Denied => "denied: " + err.AsDenied,
        ITypesImports.SdkError err when err.Tag == ITypesImports.SdkError.Tags.Invalid => "invalid: " + err.AsInvalid,
        ITypesImports.SdkError err => "failed: " + err.AsFailed,
        var other => other.ToString() ?? "error",
    };
}

/// `$wpdb` for the plugin's own tables: prepared statements only.
public static class Db
{
    public static string Table(string name) => IDbImports.Prefix() + name;

    /// `$wpdb->query( $wpdb->prepare( $sql, ...$args ) )`: the rows, each a
    /// map of column to text (null for NULL), the rows affected, the
    /// insert id, and the server's error, if any.
    public static (List<Dictionary<string, string?>> Rows, ulong Affected, ulong InsertId, string? Error) Query(string sql, params Value[] args)
    {
        var (_, columns, rows, affected, insertId, error) = IDbImports.Query([(sql, args.Length == 0 ? null : [.. args])]);
        var mapped = new List<Dictionary<string, string?>>(rows.Count);
        foreach (var row in rows)
        {
            var map = new Dictionary<string, string?>(columns.Count);
            for (var i = 0; i < columns.Count; i++)
            {
                map[columns[i]] = row[i] is null ? null : Encoding.UTF8.GetString(row[i]!);
            }
            mapped.Add(map);
        }
        return (mapped, affected, insertId, error);
    }
}
```

</details>

<details>
<summary>Hello.cs</summary>

```csharp
// SPDX-License-Identifier: AGPL-3.0-or-later
// HyScribe Hello in C#: a content filter, a shortcode, a head action, a
// settings page, REST routes and a small table, as one example plugin.

using System.Text;
using System.Text.Json;
using HyScribe;
using PluginWorld.wit.Imports.hyscribe.sdk.v0_8_0;
using Value = (PluginWorld.wit.Imports.hyscribe.sdk.v0_8_0.ITypesImports.ValueKind, long, double, string);

namespace HyscribeHello;

public static class Hello
{
    public const string Option = "hello_csharp_greeting";
    public const string Group = "hello_csharp_settings";
    public const string Page = "hyscribe-hello-csharp";
    public const string TableName = "hello_csharp_log";
    public const string DefaultGreeting = "Hello from C#";

    /// Every callback, in a fixed order: its index is its number.
    public static readonly Callback[] All =
    [
        Content, Head, Shortcode, SettingsPage, Section, Field, Sanitize,
        Greeting, GreetingSet, LogList, LogAdd, Open, CanManage,
    ];

    public static void Init()
    {
        Wp.AddFilter("the_content", Content, 20, 1);
        Wp.AddAction("wp_head", Head, 10, 0);
        Wp.AddShortcode("hello_cs", Shortcode);

        Wp.AddOptionsPage("HyScribe Hello C#", "HyScribe Hello C#", "manage_options", Page, SettingsPage);
        Wp.RegisterSetting(Group, Option, "{\"type\":\"string\"}", Sanitize);
        Wp.AddSettingsSection("hello_main", "Greeting", Section, Page);
        Wp.AddSettingsField(Option, "Greeting", Field, Page, "hello_main", "{\"label_for\":\"hello_csharp_greeting\"}");

        const string ns = "hello-cs/v1";
        Wp.RegisterRestRoute(ns, "/greeting", ["GET"], Greeting, Open);
        Wp.RegisterRestRoute(ns, "/greeting", ["POST"], GreetingSet, CanManage, "{\"greeting\":{\"type\":\"string\",\"required\":true}}");
        Wp.RegisterRestRoute(ns, "/log", ["GET"], LogList, CanManage);
        Wp.RegisterRestRoute(ns, "/log", ["POST"], LogAdd, CanManage, "{\"message\":{\"type\":\"string\",\"required\":true}}");
    }

    public static void CreateTable()
    {
        var table = Db.Table(TableName);
        var collate = IDbImports.CharsetCollate();
        IDbImports.Delta(
            $"CREATE TABLE {table} (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n" +
            "  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n" +
            $"  message varchar(200) NOT NULL DEFAULT '',\n  PRIMARY KEY  (id)\n) {collate};");
    }

    public static void Uninstall()
    {
        Wp.DeleteOption(Option);
        IDbImports.DropTable(TableName);
    }

    /// The greeting the site owner saved, or the default.
    public static string GreetingText() =>
        Wp.GetOption(Option)?.AsText() is { Length: > 0 } text ? text : DefaultGreeting;

    /// What the settings field saves: no angle brackets, at most 80 characters.
    public static string CleanGreeting(string raw)
    {
        var plain = new string(raw.Where(c => c != '<' && c != '>').ToArray()).Trim();
        return plain.Length > 80 ? plain[..80] : plain;
    }

    public static string Note(string greeting) => $"<p class=\"hello-cs-note\">{Wp.EscHtml(greeting)}</p>";

    static Value Content(List<Value> args)
    {
        if (args.Count == 0 || args[0].AsText() is not string html) return Php.Null;
        return Wp.IsSingular() ? Php.Text(html + Note(GreetingText())) : Php.Text(html);
    }

    static Value Head(List<Value> _) => Php.Text("<meta name=\"hello-csharp-plugin\" content=\"0.1.0\">\n");

    /// `[hello_cs name="World"]`: the attributes arrive as JSON.
    static Value Shortcode(List<Value> args)
    {
        var name = args.Count > 0 && args[0].AsJson() is string atts ? NameOf(atts) : null;
        return Php.Text($"<span class=\"hello-cs-shortcode\">Hello, {Wp.EscHtml(name ?? "World")}!</span>");
    }

    /// The `name` attribute of a shortcode's attributes, as JSON.
    public static string? NameOf(string atts)
    {
        using var doc = JsonDocument.Parse(atts);
        return doc.RootElement.ValueKind == JsonValueKind.Object
            && doc.RootElement.TryGetProperty("name", out var name)
            && name.ValueKind == JsonValueKind.String ? name.GetString() : null;
    }

    static Value SettingsPage(List<Value> _)
    {
        var page = new StringBuilder("<div class=\"wrap\"><h1>HyScribe Hello C#</h1><form method=\"post\" action=\"options.php\">");
        page.Append(Wp.SettingsFields(Group));
        page.Append(Wp.DoSettingsSections(Page));
        page.Append(Wp.SubmitButton);
        page.Append("</form></div>");
        return Php.Text(page.ToString());
    }

    static Value Section(List<Value> _) => Php.Text("<p>The note added below every post.</p>");

    static Value Field(List<Value> _) => Php.Text(
        $"<input type=\"text\" class=\"regular-text\" id=\"hello_csharp_greeting\" name=\"hello_csharp_greeting\" value=\"{Wp.EscAttr(GreetingText())}\">");

    static Value Sanitize(List<Value> args) =>
        Php.Text(args.Count > 0 && args[0].AsText() is string raw ? CleanGreeting(raw) : "");

    static Value Open(List<Value> _) => Php.Bool(true);

    static Value CanManage(List<Value> _) => Php.Bool(Wp.CurrentUserCan("manage_options"));

    static Value Greeting(List<Value> _) =>
        Wp.RestResponse(200, $"{{\"greeting\":{Wp.JsonString(GreetingText())}}}");

    /// A request's parameter as text, from the JSON the host hands a route.
    static string Param(List<Value> args, string name)
    {
        if (args.Count == 0 || args[0].AsJson() is not string request) return "";
        using var doc = JsonDocument.Parse(request);
        return doc.RootElement.TryGetProperty("params", out var p)
            && p.TryGetProperty(name, out var v)
            && v.ValueKind == JsonValueKind.String ? v.GetString() ?? "" : "";
    }

    static Value GreetingSet(List<Value> args)
    {
        var clean = CleanGreeting(Param(args, "greeting"));
        Wp.UpdateOption(Option, Php.Text(clean));
        return Wp.RestResponse(200, $"{{\"greeting\":{Wp.JsonString(clean)}}}");
    }

    static Value LogList(List<Value> _)
    {
        var (rows, _, _, error) = Db.Query($"SELECT id, created, message FROM {Db.Table(TableName)} ORDER BY id DESC LIMIT %d", Php.Int(10));
        if (error is not null) return Wp.RestError("hello_db", error, 500);
        var items = rows.Select(r =>
            $"{{\"id\":{r["id"]},\"created\":{Wp.JsonString(r["created"] ?? "")},\"message\":{Wp.JsonString(r["message"] ?? "")}}}");
        return Wp.RestResponse(200, "[" + string.Join(",", items) + "]");
    }

    static Value LogAdd(List<Value> args)
    {
        var message = Wp.WpStripAllTags(Param(args, "message"), true);
        if (message.Length > 200) message = message[..200];
        if (message.Length == 0) return Wp.RestError("hello_empty", "The message is empty.", 400);
        var now = Wp.CurrentTime("mysql", true);
        var (_, _, insertId, error) = Db.Query(
            $"INSERT INTO `{Db.Table(TableName)}` (`created`, `message`) VALUES (%s, %s)", Php.Text(now), Php.Text(message));
        return error is null ? Wp.RestResponse(201, $"{{\"id\":{insertId}}}") : Wp.RestError("hello_db", error, 500);
    }
}
```

</details>

<details>
<summary>Guest.cs</summary>

```csharp
// SPDX-License-Identifier: AGPL-3.0-or-later
// The component's exports: the `guest` interface of sdk.wit, which the
// generated bindings call as `GuestExportsImpl`. Every exception becomes the
// error string the host logs, so a mistake is a logged error, not a trap.

using HyScribe;
using HyscribeHello;
using Value = (PluginWorld.wit.Imports.hyscribe.sdk.v0_8_0.ITypesImports.ValueKind, long, double, string);

namespace PluginWorld.wit.Exports.hyscribe.sdk.v0_8_0;

public class GuestExportsImpl : IGuestExports
{
    static GuestExportsImpl() => Callbacks.Table = Hello.All;

    static T Run<T>(Func<T> body)
    {
        try
        {
            return body();
        }
        catch (WitException<string>)
        {
            throw;
        }
        catch (WitException e)
        {
            throw new WitException<string>(Wp.Why(e), 0);
        }
        catch (Exception e)
        {
            throw new WitException<string>(e.GetType().Name + ": " + e.Message, 0);
        }
    }

    static void Run(Action body) => Run(() => { body(); return 0; });

    public static void Init() => Run(Hello.Init);

    public static void Activate() => Run(Hello.CreateTable);

    public static void Deactivate() { }

    public static Value Invoke(uint callback, List<Value> args) => Run(() => Callbacks.Invoke(callback, args));

    public static void Upgrade(string previousVersion) => Run(Hello.CreateTable);

    public static void Uninstall() => Run(Hello.Uninstall);
}
```

</details>

<details>
<summary>build.sh</summary>

```sh
#!/bin/sh
# Builds hyscribe-hello-csharp and packages it as hyscribe-hello-csharp-<version>.hyx.
#   ./build.sh [out folder]    (the current folder by default)
# Needs: the .NET 10 SDK, wasi-virt, wac, wasm-tools, cargo with the
# wasm32-unknown-unknown target (for the stub), and zip.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$PWD}
id=hyscribe-hello-csharp
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/hyscribe.ext.toml" | head -n 1)

dotnet build "$here/HyscribeHello.csproj" -c Release --nologo -v q >&2

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# The component imports WASI; the host links none. First the stub answers
# the clocks and random bytes .NET's runtime reads, then wasi-virt composes
# a virtual WASI for the rest: no files, environment or exit, stdin empty,
# stdout and stderr discarded. What is left imports only hyscribe:sdk.
(cd "$here/stub" && cargo build --quiet --release --locked --target wasm32-unknown-unknown \
  --target-dir "$here/stub/target") >&2
wasm-tools component new "$here/stub/target/wasm32-unknown-unknown/release/wasi_stub.wasm" -o "$work/stub.wasm"
wac plug "$here/bin/Release/net10.0/wasi-wasm/native/HyscribeHello.wasm" --plug "$work/stub.wasm" -o "$work/plugged.wasm"
wasi-virt --stdio=ignore -o "$work/virt.wasm" "$work/plugged.wasm" >&2
# DWARF and names are most of the size; the host needs neither.
wasm-tools strip --all -o "$work/extension.wasm" "$work/virt.wasm"
if wasm-tools component wit "$work/extension.wasm" | grep -q 'import wasi:'; then
  echo "the component still imports WASI" >&2
  exit 1
fi
cp "$here/hyscribe.ext.toml" "$here/LICENSE" "$work/"

mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
# No folder entries and no extra attributes: only the files.
(cd "$work" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE)
echo "$hyx"
sha256sum "$hyx" >&2
```

</details>

<details>
<summary>stub/Cargo.toml</summary>

```toml
[package]
name = "wasi-stub"
version = "0.1.0"
edition = "2024"
license = "AGPL-3.0-or-later"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
wit-bindgen = { version = "=0.64.0", default-features = false, features = ["macros", "realloc"] }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true

[workspace]
```

</details>

<details>
<summary>stub/wit/world.wit</summary>

```wit
package hyscribe:wasi-stub;

/// The WASI clocks and random bytes .NET's runtime reads, which the host
/// does not link: the time is the request's, the monotonic clock only counts
/// up, and the bytes are a seeded generator's, not a secure source.
world wasi-stub {
    import hyscribe:sdk/clock@0.9.0;
    export wasi:clocks/monotonic-clock@0.2.6;
    export wasi:clocks/wall-clock@0.2.6;
    export wasi:random/random@0.2.6;
}
```

</details>

<details>
<summary>stub/src/lib.rs</summary>

```rust
// SPDX-License-Identifier: AGPL-3.0-or-later
//! WASI's clocks and random bytes for a component the host links no WASI
//! for: the wall clock is HyScribe's `clock.time`, the monotonic clock a
//! counter that only goes up, and the random bytes splitmix64's, seeded from
//! the time. They are not secret: .NET draws its hash code seeds from them,
//! and nothing that must be unguessable may. Waiting on a clock traps.

use core::sync::atomic::{AtomicU64, Ordering};

wit_bindgen::generate!({
    world: "wasi-stub",
    path: "wit",
    generate_all,
});

use exports::wasi::clocks::{monotonic_clock, wall_clock};
use exports::wasi::random::random;
use hyscribe::sdk::clock;
use wasi::io::poll::Pollable;

static TICKS: AtomicU64 = AtomicU64::new(0);
static STATE: AtomicU64 = AtomicU64::new(0);

struct Stub;

/// The request's time in seconds, 0 where the host has none (in `init`).
fn seconds() -> u64 {
    clock::time().map_or(0, |t| u64::try_from(t).unwrap_or(0))
}

impl monotonic_clock::Guest for Stub {
    fn now() -> u64 {
        // A microsecond a reading: strictly increasing, never real time.
        TICKS.fetch_add(1_000, Ordering::Relaxed) + 1_000
    }
    fn subscribe_instant(_when: u64) -> Pollable {
        unreachable!("waiting is not offered")
    }
    fn subscribe_duration(_when: u64) -> Pollable {
        unreachable!("waiting is not offered")
    }
}

impl wall_clock::Guest for Stub {
    fn now() -> wall_clock::Datetime {
        wall_clock::Datetime { seconds: seconds(), nanoseconds: 0 }
    }
}

/// splitmix64's next value; the first call seeds it from the time.
fn next() -> u64 {
    if STATE.load(Ordering::Relaxed) == 0 {
        STATE.store(seconds() ^ 0x5851_f42d_4c95_7f2d, Ordering::Relaxed);
    }
    let mut z = STATE.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed).wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

impl random::Guest for Stub {
    fn get_random_bytes(len: u64) -> Vec<u8> {
        let len = usize::try_from(len).unwrap_or(0).min(1 << 16);
        let mut bytes = Vec::with_capacity(len + 8);
        while bytes.len() < len {
            bytes.extend_from_slice(&next().to_le_bytes());
        }
        bytes.truncate(len);
        bytes
    }
}

export!(Stub);
```

</details>

<details>
<summary>Theme: HyscribeTheme.csproj</summary>

```xml
<Project Sdk="Microsoft.NET.Sdk">

  <PropertyGroup>
    <OutputType>Library</OutputType>
    <TargetFramework>net10.0</TargetFramework>
    <RootNamespace>HyscribeTheme</RootNamespace>
    <ImplicitUsings>enable</ImplicitUsings>
    <Nullable>enable</Nullable>
    <RuntimeIdentifier>wasi-wasm</RuntimeIdentifier>
    <UseAppHost>false</UseAppHost>
    <PublishTrimmed>true</PublishTrimmed>
    <InvariantGlobalization>true</InvariantGlobalization>
    <SelfContained>true</SelfContained>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
  </PropertyGroup>

  <ItemGroup>
    <PackageReference Include="BytecodeAlliance.Componentize.DotNet.Wasm.SDK" Version="0.8.0-preview00011" />
    <PackageReference Include="runtime.linux-x64.microsoft.dotnet.ilcompiler.llvm" Version="10.0.0-rc.1.26306.1" />
  </ItemGroup>

  <ItemGroup>
    <Wit Update="wit/sdk.wit" World="theme" />
  </ItemGroup>

</Project>
```

</details>

<details>
<summary>Theme: hyscribe.ext.toml</summary>

```toml
[extension]
kind = "theme"
id = "hyscribe-hello-csharp-classic"
version = "0.1.0"
sdk = "0.9"
compatibility = "full"
license = "AGPL-3.0-or-later"

[limits]
memory_mib = 64
```

</details>

<details>
<summary>Theme: public/style.css</summary>

```css
/*
Theme Name: HyScribe Hello C# Classic
Author: Example Author
Description: A minimal classic theme whose template is a C# component.
Version: 0.1.0
Requires at least: 7.0
License: AGPL-3.0-or-later
Text Domain: hyscribe-hello-csharp-classic
*/
body { font-family: system-ui, sans-serif; max-width: 40rem; margin: 2rem auto; }
```

</details>

<details>
<summary>Theme: Theme.cs</summary>

```csharp
// SPDX-License-Identifier: AGPL-3.0-or-later
// HyScribe Hello C# Classic: one template file, index.php, that runs the loop.

using System.Text;
using ThemeWorld;
using ThemeWorld.wit.Imports.hyscribe.sdk.v0_8_0;
using Value = (ThemeWorld.wit.Imports.hyscribe.sdk.v0_8_0.ITypesImports.ValueKind, long, double, string);

namespace ThemeWorld.wit.Exports.hyscribe.sdk.v0_8_0;

public class GuestExportsImpl : IGuestExports
{
    /// Lists the template files; the host picks one by the hierarchy and calls `Render`.
    public static void Init() => IThemeSetupImports.Templates([new IThemeSetupImports.TemplateFile("index.php", null, [])]);
    public static void Activate() { }
    public static void Deactivate() { }
    public static Value Invoke(uint callback, List<Value> args) => throw new WitException<string>("no callbacks", 0);
    public static void Upgrade(string previousVersion) { }
    public static void Uninstall() { }
}

public class ThemeGuestExportsImpl : IThemeGuestExports
{
    /// Markup the host printed (`wp_head`, `body_class`, `the_content`): printed as it is.
    static string Html(string name) => Encoding.UTF8.GetString(ITemplateImports.Print(name, []));

    /// Text the host answered (`get_the_title`, `get_bloginfo`): escaped here.
    static string Text(string name, params Value[] args) => Esc(Encoding.UTF8.GetString(ITemplateImports.Print(name, [.. args])));

    static string Esc(string s) => s.Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;").Replace("\"", "&quot;").Replace("'", "&#039;");

    public static byte[] Render(string file)
    {
        try
        {
            var page = new StringBuilder();
            page.Append("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"UTF-8\">\n");
            page.Append(Html("wp_head"));
            page.Append("</head>\n<body ").Append(Html("body_class")).Append(">\n");
            page.Append("<header><a class=\"site-title\" href=\"").Append(Text("home_url")).Append("\">")
                .Append(Text("get_bloginfo", (ITypesImports.ValueKind.TEXT, 0, 0, "name"))).Append("</a></header>\n<main>\n");
            while (ITemplateImports.HavePosts())
            {
                ITemplateImports.ThePost();
                page.Append("<article ").Append(Html("post_class")).Append(">\n<h2><a href=\"")
                    .Append(Text("get_permalink")).Append("\">").Append(Text("get_the_title")).Append("</a></h2>\n")
                    .Append(Html("the_content")).Append("</article>\n");
            }
            page.Append("</main>\n<footer>Rendered by a C# component.</footer>\n");
            page.Append(Html("wp_footer"));
            page.Append("</body>\n</html>\n");
            return Encoding.UTF8.GetBytes(page.ToString());
        }
        catch (WitException e)
        {
            throw new WitException<string>(e.Value?.ToString() ?? "error", 0);
        }
        catch (Exception e)
        {
            throw new WitException<string>(e.GetType().Name + ": " + e.Message, 0);
        }
    }
}
```

</details>

The theme's `build.sh` is the plugin's with `HyscribeHello` changed to `HyscribeTheme`, the id to `hyscribe-hello-csharp-classic`, and `public/` copied into the package and added to the `zip` line; its `stub/` is the plugin's.
