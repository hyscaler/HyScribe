# Writing a HyScribe plugin in Go

This guide builds one complete plugin, `hyscribe-hello-go`, from an empty folder to an installed, activated and tested extension. It has a content filter, a shortcode, a `wp_head` action, a style, a settings page, REST routes and a small table of its own, the same features as the [Rust plugin guide](../rust/plugins.md). Every code sample here is from that plugin, and every step was run: the plugin was built with TinyGo, packaged, installed into a HyScribe built from this repository over the default install fixture, activated, and each feature was checked over HTTP. The last section, [Themes in Go](#themes-in-go), covers a small classic theme built the same way. The full source is in the [appendix](#appendix-the-full-source-of-hyscribe-hello-go).

Go works, with caveats that are listed in [Limits of Go here](#15-limits-of-go-here). It needs no change to the host and no WASI shim, which is the main finding, so read the next section first. You should know how WordPress plugins work and a little Go. For the manifest, grants, limits, signing and debugging, which are the same for every language, this guide points at the Rust guide instead of repeating it.

## 1. How Go gets a component with no WASI

The host links no WASI. A component may import only `hyscribe:sdk` interfaces, and a component that imports anything under `wasi:` is refused at load. Most toolchains emit WASI imports, so each language needs a way around them. In Go the way is to not use the WASI targets at all:

- TinyGo's `wasip2` target needs the WASI worlds in the WIT it is given and imports `wasi:cli` and more. Handing it the SDK's `plugin` world fails at `wasm-tools component new` with `module requires an import interface named wasi:cli/environment`. Making that work would need a virtualization step (`wasi-virt`, composed with `wac`), which is the route other languages take
- TinyGo's `wasm-unknown` target produces a plain core module that imports nothing at all but what the program declares itself, here the SDK's functions. There is no WASI to virtualize, because nothing in the module asks for it
- The core module is lifted to a component with `wasm-tools component embed` and `wasm-tools component new`, against the SDK's WIT. That tool needs the module to export `cabi_realloc`, which the `wasip2` target provides and `wasm-unknown` does not, so the plugin exports its own (12 lines, in the appendix)

The result was checked three ways: `wasm-tools component wit extension.wasm` lists only `hyscribe:sdk/...` imports and the one export `hyscribe:sdk/guest@0.9.0`, `grep -ci wasi` over it prints `0`, and the host loaded it unchanged. `wac` and `wasi-virt` were not needed and are not used.

The price is the standard library: on `wasm-unknown` there is no `os`, no files, no `time` clock, no network and no goroutines, and `print` writes nowhere. A plugin has no use for them, because everything it may do is an SDK call and the host checks it against the manifest. Pure packages such as `strings`, `strconv`, `sort`, `unicode` and `encoding/json` work.

## 2. Prerequisites

Official releases, pinned. The checksums are the publishers'.

| Tool | Version | Source |
| --- | --- | --- |
| Go | 1.26.12 (TinyGo 0.45 needs Go 1.26 or newer) | go.dev/dl, `go1.26.12.linux-amd64.tar.gz`, SHA-256 `625e6b3f7170876645a980a9c5813c1bba8b3182ba2d06f002b8dcbb599b9f1f` |
| TinyGo | 0.45.0 | github.com/tinygo-org/tinygo releases, `tinygo0.45.0.linux-amd64.tar.gz`, SHA-256 `a8557e525b8b125b02ca52b6ece5ec3bd9bda8e6d9a04321a3b3a9c5c82bc8a8` |
| wasm-tools | 1.264.0 | github.com/bytecodealliance/wasm-tools releases, `wasm-tools-1.264.0-x86_64-linux.tar.gz`, SHA-256 `cd8f0476b2cf39b5ea938b1617cfd26b288323049ba623db111b49da718fd4a1` |
| wit-bindgen-go | `go.bytecodealliance.org` 0.7.0 with `cm` 0.3.0 | a `tool` line in `go.mod`, run as `go tool wit-bindgen-go`, fetched by the Go module proxy |
| `zip` | any | to package the `.hyx` |

- Download each archive into a folder of its own, check the checksum, then unpack, and put `go/bin`, `tinygo/bin` and the `wasm-tools` folder on `PATH`
- A HyScribe to try the plugin on: a [release archive](https://github.com/hyscaler/HyScribe/releases), or a checkout built with `cargo build --release -p hyscribe`. Its default install needs a MariaDB or MySQL database, see [docs/operators/install.md](../../operators/install.md)
- A checkout of this repository, whose `crates/hyscribe-ext/wit/sdk.wit` is the interface every language targets. The build script reads it through `HYSCRIBE_SRC`, so the plugin does not keep a copy

## 3. Create the module

```
hyscribe-hello-go/
  go.mod
  build.sh                 builds and packages the .hyx
  hyscribe.ext.toml        the manifest
  LICENSE
  main.go                  the plugin
  hs/hs.go                 a thin layer over the generated bindings
  hs/realloc.go            cabi_realloc
  text/text.go             pure functions, tested with go test
  text/text_test.go
  public/css/hello.css     files served from the package
  wit/sdk.wit              made by build.sh
  internal/                the generated bindings, made by build.sh
```

`go.mod`:

```
module example.com/hyscribe-hello-go

go 1.26

tool go.bytecodealliance.org/cmd/wit-bindgen-go

require go.bytecodealliance.org/cm v0.3.0
```

Run `go mod tidy` once. It adds the indirect requirements of the generator and writes `go.sum`. Only `cm`, the small component model runtime for Go (lists, options, results, variants), ends up in the component.

### The WIT, and one rename

`build.sh` copies `sdk.wit` from the checkout into `wit/`. It changes one name on the way, `set-404` to `set-not-found`, in the `rewrite` interface: wasm-tools 1.264 refuses `set-404` (`invalid character in identifier '4'`), as a segment of a name may not start with a digit. A component that does not import `rewrite`, as this one does not, is unaffected, since the imports in a component are the functions it calls. A Go plugin that needed to set a 404 would have to import it under its real name, so that is a finding for the SDK (section 16).

### Bindings

```
go tool wit-bindgen-go generate -o internal -p example.com/hyscribe-hello-go/internal ./wit --world hyscribe:sdk/theme
```

This writes one Go package per interface under `internal/hyscribe/sdk/`: `hooks`, `options`, `shortcodes`, `rest`, `admin`, `assets`, `db`, `context`, `clock`, `auth` and the rest, plus `guest`, whose `Exports` variable holds the functions the host calls. The `theme` world includes the `plugin` world, so one generated tree serves both; the world that matters is the one given to `wasm-tools component embed` at build time. Each interface function becomes a Go function with the WIT's types: `result<T, sdk-error>` is `cm.Result[...]`, `option<T>` is `cm.Option[T]`, `list<T>` is `cm.List[T]` and a `value` is a `cm.Tuple4[ValueKind, int64, float64, string]`.

## 4. A layer over the bindings

The generated functions are exact but verbose, so the plugin wraps the ones it uses in `hs/hs.go`, about 380 lines that any Go plugin can copy and grow. It gives WordPress's names and Go types: `hs.AddFilter`, `hs.AddShortcode`, `hs.GetOption`, `hs.Query` and so on, with `error` for failures. A `Value`, the PHP value that crosses the boundary, has constructors:

```go
type Value = types.Value

func Null() Value           { return Value{F0: types.ValueKindNull} }
func Bool(b bool) Value     { return Value{F0: types.ValueKindBoolean, F1: b2i(b)} }
func Int(n int64) Value     { return Value{F0: types.ValueKindInt, F1: n} }
func Text(s string) Value   { return Value{F0: types.ValueKindText, F3: s} }
func JSON(raw string) Value { return Value{F0: types.ValueKindJSON, F3: raw} }
```

A value is its kind and the one field that kind reads: `F1` for integers and booleans, `F2` for floats, `F3` for text and for arrays and objects as JSON. The error type the SDK returns is turned into Go's by one function:

```go
func Why(e types.SdkError) error {
	if s := e.Denied(); s != nil {
		return errors.New("denied: " + *s)
	}
	// Invalid and Failed the same way
}
```

### Callbacks are numbers

A fresh instance serves every request and never runs `init` again, so the host calls a callback by its number, not by a pointer. The plugin must therefore hand out the same numbers in every instance. In Go that is a constant list and a slice indexed by it, which is built by Go's package initialization, which runs in each instance:

```go
const (
	cbContent uint32 = iota
	cbHead
	cbEnqueue
	cbShortcode
	// one constant for every function the host may call back
)

func init() {
	hs.Export(hs.Plugin{
		Init:      register,
		Activate:  createTable,
		Upgrade:   func(string) error { return createTable() },
		Uninstall: uninstall,
		Callbacks: []hs.Callback{
			cbContent:   content,
			cbHead:      head,
			cbEnqueue:   enqueue,
			cbShortcode: shortcode,
		},
	})
}

func main() {}
```

`hs.Export` sets `guest.Exports`, the generated hook points for `init`, `activate`, `deactivate`, `invoke`, `upgrade` and `uninstall`; `invoke` looks the number up in `Callbacks` and calls it. Do not fill a map or a slice from inside `Init`: that runs once, in a different instance. `func main() {}` is required by Go and never runs.

`init` registers everything and is the only place to. The remaining optional exports are `Upgrade(previous)` and `Uninstall()` (section 10).

## 5. The manifest

`hyscribe.ext.toml` sits at the top of the package and is read strictly. Everything about its keys and grants is in [section 3 of the Rust guide](../rust/plugins.md#3-the-manifest) and in [docs/EXTENSIONS.md](../../EXTENSIONS.md#manifest); it does not depend on the language. The plugin's:

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello-go"
version = "0.1.0"
sdk = "0.9"
replaces = "hyscribe-hello-go/hyscribe-hello-go.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "AGPL-3.0-or-later"
name = "HyScribe Hello (Go)"
description = "A small example plugin written in Go: a content filter, a shortcode, a settings page, REST routes and a table."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello-go/"

[capabilities]
options = ["hello_greeting"]

[hooks]
actions = ["wp_head", "wp_enqueue_scripts"]
filters = ["the_content"]
shortcodes = ["hello"]

[rest]
namespaces = ["hello/v1"]

[database]
own = ["hello_log"]
```

Ask for the least that works: one option, three hooks, one shortcode, one REST namespace and one own table. A table belongs to one extension: installing a second plugin that names `hello_log` is refused (`hello_log is already hyscribe-hello-go's own table`).

## 6. Hooks

`hs.AddFilter` is `add_filter()` and `hs.AddAction` is `add_action()`, called in `init` with the hook, the callback's number, the priority and the number of accepted arguments:

```go
hs.AddFilter("the_content", cbContent, 20, 1)
hs.AddAction("wp_head", cbHead, 10, 0)
hs.AddAction("wp_enqueue_scripts", cbEnqueue, 10, 0)
```

A callback is `func(args []hs.Value) (hs.Value, error)`. A filter gets the value as its first argument and answers the new value:

```go
func content(args []hs.Value) (hs.Value, error) {
	if len(args) == 0 {
		return hs.Null(), nil
	}
	html := args[0].F3
	// An error (no page is being rendered, as in a feed) leaves the content as it is.
	if single, err := hs.Is("is_singular"); err != nil || !single {
		return hs.Text(html), nil
	}
	return hs.Text(html + note(greeting())), nil
}
```

- `hs.Is("is_singular")` is the conditional tag on the page being rendered; the rest of the conditional tags go through the same call
- An action that prints (`wp_head`, `wp_footer`, `wp_body_open`) prints the string its callback answers, where it runs. `head` answers `<meta name="hello-plugin-go" content="0.1.0">`
- A callback that answers an `error` is logged and the value stays as it was (see [debugging in the Rust guide](../rust/plugins.md#13-debugging))

Escape what you add. The SDK's `esc_html()` runs inside the Rust SDK; for Go the `text` package has the same job, with one simplification, that every `&` is escaped, so an entity already in the text is escaped too:

```go
var escaper = strings.NewReplacer("&", "&amp;", "<", "&lt;", ">", "&gt;", `"`, "&quot;", "'", "&#039;")

func EscHTML(s string) string { return escaper.Replace(s) }
```

For WordPress's own text functions, `hs.Get(name, args...)` reaches the host by their WordPress names, as the SDK's `context::get` does; the example's `hs.StripAllTags` is one.

### Page context on `template_redirect`

The page context answers on `template_redirect` as well, before any template renders, and in a REST request, over the request's main query as PHP answers there. On `template_redirect` the conditional tags (`is_embed()`, `is_singular()`, `is_404()` and the rest), the request URI, the locale and `is_user_logged_in()` are what PHP's are at that point, `get_the_ID()` is the main query's first post and `in_the_loop()` is false. In a REST request, which PHP serves before its main query runs, the conditional tags are false. Nothing enqueues or prints on `template_redirect`, and a database read that fails there fails its call, not the request. The hook goes in the manifest's `[hooks] actions`. Not wrapped as a call of its own: `hs.Is("is_embed")` is `context::conditional`, and `hs.Get("REQUEST_URI")` or `hs.Get("get_locale")` is `context::get`, in the generated `internal/hyscribe/sdk/context` package. Ending the request is `rewrite.Respond` from the generated `internal/hyscribe/sdk/rewrite` package, which `hs` does not wrap and which needs the `set-404` rename of section 3.

## 7. A shortcode

`hs.AddShortcode` is `add_shortcode`. The tag must be in the manifest's `[hooks] shortcodes`. The callback gets the attributes as JSON, the enclosed content and the tag. The standard library's `encoding/json` parses it:

```go
hs.AddShortcode("hello", cbShortcode)

func shortcode(args []hs.Value) (hs.Value, error) {
	name := "World"
	if len(args) > 0 {
		var atts map[string]any
		if json.Unmarshal([]byte(args[0].F3), &atts) == nil {
			if s, ok := atts["name"].(string); ok {
				name = s
			}
		}
	}
	return hs.Text(`<span class="hello-shortcode">Hello, ` + text.EscHTML(name) + `!</span>`), nil
}
```

A post containing `[hello name="Ada <b>"]` and `[hello]` renders:

```html
<span class="hello-shortcode">Hello, Ada &lt;b&gt;!</span>
<span class="hello-shortcode">Hello, World!</span>
```

## 8. Options and a settings page

`hs.GetOption` is `get_option()`: `ok` is false for an option that does not exist. `hs.UpdateOption` and `hs.DeleteOption` write, for names in `[capabilities] options`:

```go
func greeting() string {
	if v, ok, err := hs.GetOption(option); err == nil && ok && v.F3 != "" {
		return v.F3
	}
	return defaultGreeting
}
```

The settings API is registered in `init` with WordPress's names. The group is your own, never one of core's:

```go
hs.AddOptionsPage("HyScribe Hello (Go)", "HyScribe Hello (Go)", "manage_options", page, cbSettingsPage)
hs.RegisterSetting(group, option, `{"type":"string"}`, cbSanitize)
hs.AddSettingsSection("hello_main", "Greeting", cbSection, page)
hs.AddSettingsField(option, "Greeting", cbField, page, "hello_main", `{"label_for":"hello_greeting"}`)
```

The page callback answers the markup. `hs.SettingsFields` gives the host's hidden fields and nonce, and `hs.DoSettingsSections` prints the host's markup and runs your section and field callbacks where PHP calls them:

```go
func settingsPage([]hs.Value) (hs.Value, error) {
	fields, err := hs.SettingsFields(group)
	if err != nil {
		return hs.Null(), err
	}
	out := `<div class="wrap"><h1>HyScribe Hello (Go)</h1><form method="post" action="options.php">` +
		fields + hs.DoSettingsSections(page) +
		`<p class="submit"><input type="submit" name="submit" id="submit" class="button button-primary" value="Save Changes"></p>` +
		`</form></div>`
	return hs.Text(out), nil
}
```

`DoSettingsSections` is a small loop over the host's `sections` pieces, which are either markup or the number of one of your callbacks with its argument; see `hs/hs.go`. The page shows under Settings at `/hs-admin/options-general?page=hyscribe-hello-go`, and the host checks the capability before your callback runs. Saving works as the [Rust guide](../rust/plugins.md#6-options-and-a-settings-page) describes, and needs a HyScribe since v0.2.6: on v0.2.5 and earlier the save answers "The hello_settings options page is not in the allowed options list", and the REST route in section 9 saves the option instead.

### Options in `init` and cron

`hs.GetOption` is also served in `init`, where the host loads the package again once an option read there changes.

`hs` has no cron helpers; the `cron` package is generated in `internal/hyscribe/sdk/cron` and called as section 15 says. `cron` in `sdk.wit` has three functions: `schedule(timestamp, recurrence, hook, args)` (`wp_schedule_event()`, or `wp_schedule_single_event()` without a recurrence), `unschedule(hook, args)` (`wp_clear_scheduled_hook()`, answering the number of events removed) and `next(hook, args)` (`wp_next_scheduled()`). Wrappers in the style of `hs.RegisterSetting`:

```go
func Schedule(timestamp int64, recurrence, hook string, args ...Value) error {
	rec := cm.None[string]()
	if recurrence != "" {
		rec = cm.Some(recurrence)
	}
	r := cron.Schedule(timestamp, rec, hook, cm.ToList(args))
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func NextScheduled(hook string, args ...Value) (int64, bool) {
	next := cron.Next(hook, cm.ToList(args))
	if at := next.Some(); at != nil {
		return *at, true
	}
	return 0, false
}
```

They import `example.com/hyscribe-hello-go/internal/hyscribe/sdk/cron` beside the other generated packages. `Some` has a pointer receiver, so the `cm.Option` that `cron.Next` returns goes into a variable first; calling `.Some()` on the call itself does not compile. The hook must be in the manifest's `[hooks] actions` and must not be a core hook. The service's cron then fires each due event of that hook to the callback registered for it, in an action with no user, with the event's arguments, and counts the run against the extension's limits. A recurrence is one `wp_get_schedules()` knows (`hourly`, `twicedaily`, `daily`, `weekly`), the timestamp is in seconds, and a duplicate single event is left out without an error, as in PHP. The events are WordPress's own `cron` option, so switching back to PHP finds them.

## 9. REST routes

`hs.RegisterRoute` is `register_rest_route`, in a namespace the manifest grants. The permission callback is required and runs first:

```go
hs.RegisterRoute("hello/v1", "/greeting", []string{"GET"}, cbGreeting, cbOpen, "{}")
hs.RegisterRoute("hello/v1", "/greeting", []string{"POST"}, cbGreetingSet, cbCanManage,
	`{"greeting":{"type":"string","required":true}}`)
hs.RegisterRoute("hello/v1", "/log", []string{"GET"}, cbLogList, cbCanManage, "{}")
hs.RegisterRoute("hello/v1", "/log", []string{"POST"}, cbLogAdd, cbCanManage,
	`{"message":{"type":"string","required":true}}`)
```

- The path is a regex as in WordPress. The last argument is each argument's schema as JSON (`required`, `default`, `type`, `enum`, `minimum` and so on), checked before your callback runs, with WordPress's error shapes
- A callback is given the request as JSON: `method`, `route`, `params`, `content_type` and `body`. The example reads `params`
- `cbOpen` answers `hs.Bool(true)`, `cbCanManage` answers `hs.Bool(hs.Can("manage_options"))` for the REST API's user
- Answer with `hs.Response(status, dataJSON)` for `new WP_REST_Response`, and `hs.RestError(code, message, status)` for `new WP_Error`. Both build the JSON shape the host reads, `{"status":..,"headers":{},"data":..}` and `{"code":..,"message":..,"data":{"status":..}}`

```go
func greetingSet(args []hs.Value) (hs.Value, error) {
	p, err := params(args)
	if err != nil {
		return hs.Null(), err
	}
	raw, _ := p["greeting"].(string)
	clean := text.CleanGreeting(raw)
	if err := hs.UpdateOption(option, hs.Text(clean)); err != nil {
		return hs.Null(), err
	}
	return hs.Response(200, `{"greeting":`+text.JSONString(clean)+`}`), nil
}
```

On a site with plain permalinks, call it as `/index.php?rest_route=/hello/v1/greeting`.

## 10. Own tables, statements and the lifecycle

An extension keeps its own tables through the `db` interface, checked against `[database]` (ADR 0025). You create the table in `activate` (and `upgrade`) with `dbDelta()`, written as it expects, each field on a line of its own and two spaces after `PRIMARY KEY`:

```go
func createTable() error {
	name, err := hs.Table(table) // the prefix, then the name: wp_hello_log
	if err != nil {
		return err
	}
	collate, err := hs.CharsetCollate()
	if err != nil {
		return err
	}
	return hs.DBDelta("CREATE TABLE " + name + " (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n" +
		"  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n" +
		"  message varchar(200) NOT NULL DEFAULT '',\n  PRIMARY KEY  (id)\n) " + collate + ";")
}
```

A statement is its text and its values, kept apart as in `$wpdb->prepare()`, so a value never becomes SQL text. `hs.Query(sql, values...)` sends one statement and returns the rows (each a map of column to text) and the insert id:

```go
rows, _, err := hs.Query("SELECT id, created, message FROM "+name+" ORDER BY id DESC LIMIT %d", hs.Int(10))

_, id, err := hs.Query("INSERT INTO `"+name+"` (`created`, `message`) VALUES (%s, %s)", hs.Text(now), hs.Text(message))
```

Table names come from `hs.Table`, never from input. `hs.Query` is the Go layer's own: the Rust SDK's `$wpdb` helpers (`insert`, `update`, `get_results` and the checks `process_fields()` does against column lengths) are not ported. A statement that names a table or column outside the manifest is refused with an error; `dbDelta` runs only in `activate`, `upgrade` and `uninstall`; dropping a table only in `uninstall`.

| Export | When it runs | What the example does |
| --- | --- | --- |
| `Init` | Each time the package loads, once | Registers everything |
| `Activate` | Where PHP fires `activate_{$plugin}` | Creates the table with `dbDelta()` |
| `Deactivate` | Where PHP fires `deactivate_{$plugin}` | Nothing (it is left nil). Deactivation keeps tables and options |
| `Upgrade(previous)` | The first request a new version of an active plugin serves | Runs `dbDelta()` again |
| `Uninstall` | Before `hyscribe plugin delete` removes the files | Deletes the option and drops the table |

`hyscribe plugin delete hyscribe-hello-go --keep-data` skips `Uninstall`. An activation whose export fails leaves the plugin inactive.

## 11. Styles

`hs.EnqueueStyle` registers a style from the package's `public/`, enqueues it and adds an inline rule, on `wp_enqueue_scripts`:

```go
func enqueue([]hs.Value) (hs.Value, error) {
	return hs.Null(), hs.EnqueueStyle("hello-style", "css/hello.css", version, inlineCSS)
}
```

The page prints `<link rel='stylesheet' id='hello-style-css' ...>` and `<style id="hello-style-inline-css">`. The inline rule works.

## 12. Testing

The generated bindings declare the host's functions with `//go:wasmimport`, which only link inside WebAssembly, so a package that imports the SDK layer cannot be built natively. Keep the logic that does not call the host in a package that imports none of it, and test that with `go test`. In the example that is `text`: escaping, cleaning the greeting, cutting to a length and quoting JSON.

```go
func TestJSONStringRoundTrips(t *testing.T) {
	for _, s := range []string{"plain", "quote \" and \\ slash", "line\nbreak\ttab", "\x01 control", "é 日本"} {
		var back string
		if err := json.Unmarshal([]byte(JSONString(s)), &back); err != nil || back != s {
			t.Fatalf("%q came back as %q (%v)", s, back, err)
		}
	}
}
```

```
$ go test ./text
ok  	example.com/hyscribe-hello-go/text
```

There is no Go counterpart of the Rust SDK's in-memory test host, so everything that touches the host is checked against a running HyScribe, as in section 14. `go vet` and `gofmt` work on the plain packages too.

## 13. Build and package

`build.sh` does four things and packages the result:

```
HYSCRIBE_SRC=/path/to/hyscribe ./build.sh out
```

1. Copies the SDK's WIT into `wit/` with the one rename (section 3), and generates the bindings into `internal/`, both once
2. Compiles the core module, with no WASI:

   ```
   tinygo build -o core.wasm -target=wasm-unknown -gc=leaking -scheduler=none -buildmode=c-shared -no-debug .
   ```

   - `-target=wasm-unknown` imports nothing but the SDK's functions
   - `-buildmode=c-shared` makes a reactor: no `_start`, and an `_initialize` that runs Go's package initialization, which fills the callbacks table in every instance
   - `-gc=leaking` is a bump allocator that never frees. A fresh instance serves each request and goes with its memory, so the collector would only cost time. It is also what lets `cabi_realloc` hand out memory without pinning it
   - `-scheduler=none` removes goroutines, channels' blocking and timers, none of which a plugin has
   - `-no-debug` drops the DWARF
3. Lifts it to a component: `wasm-tools component embed wit core.wasm --world hyscribe:sdk/plugin -o embedded.wasm`, then `wasm-tools component new embedded.wasm -o extension.wasm`. `embed` records the world's types in the module, and `new` writes the canonical ABI's lifting and lowering around it
4. Zips the package. A `.hyx` is a zip with the manifest, the component and the files at the top, nothing else, exactly as in the [Rust guide](../rust/plugins.md#11-build-and-package):

```
$ HYSCRIBE_SRC=../hyscribe ./build.sh out
out/hyscribe-hello-go-0.1.0.hyx
$ unzip -l out/hyscribe-hello-go-0.1.0.hyx
      702  hyscribe.ext.toml
   224972  extension.wasm
    34780  LICENSE
      128  public/css/hello.css
$ wasm-tools component wit extension.wasm
  import hyscribe:sdk/types@0.9.0;
  import hyscribe:sdk/hooks@0.9.0;
  import hyscribe:sdk/options@0.9.0;
  import hyscribe:sdk/rest@0.9.0;
  import hyscribe:sdk/shortcodes@0.9.0;
  import hyscribe:sdk/assets@0.9.0;
  import hyscribe:sdk/auth@0.9.0;
  import hyscribe:sdk/admin@0.9.0;
  import hyscribe:sdk/clock@0.9.0;
  import hyscribe:sdk/context@0.9.0;
  import hyscribe:sdk/db@0.9.0;
  export hyscribe:sdk/guest@0.9.0;
```

The package differs from the Rust one only in `extension.wasm`. `-opt=z`, TinyGo's default, gave the smallest component (212,745 bytes of core module, against 222,011 for `-opt=s` and 260,672 for `-opt=2`).

### Size and speed against the Rust example

Both plugins were built from the sources in their guides (the Rust one with its table renamed, since a table belongs to one plugin), installed side by side into the same HyScribe and database, one active at a time, with the service restarted before each series. "None" is the site with neither plugin active. Two series each; the figures are the range.

| | Go | Rust | None |
| --- | --- | --- | --- |
| `extension.wasm` | 224,972 bytes | 161,766 bytes | |
| `.hyx` | 116,988 bytes | 74,829 bytes | |
| First request after a start (the component is compiled and loaded) | 198 to 199 ms | 182 to 184 ms | 59 to 60 ms |
| A single post, not cached, per request (five callbacks: filter, head, enqueue, two shortcodes) | 2.63 to 2.69 ms | 2.71 to 2.74 ms | 2.37 to 2.38 ms |
| `GET /hello/v1/greeting`, per request (permission and route callbacks) | 0.30 to 0.42 ms | 0.32 to 0.39 ms | 0.08 to 0.09 ms |

- The first request pays about 140 ms for Go against 123 ms for Rust, which fits a bigger module to compile; it does not repeat while the service runs
- Once loaded, the two cost the same per call, a few tenths of a millisecond a request. The host's instantiation and the SDK calls, not the language, dominate
- The Go component is 63,000 bytes larger. Most of it is the standard library's `encoding/json` and the `reflect` it needs; the theme in the last section, which parses no JSON, is 51,412 bytes. A plugin that builds and reads its few JSON shapes by hand would be much smaller

## 14. Install and activate

HyScribe needs a `.env` in its folder with the database and, for a login to work on a database that has no `wp-config.php` beside it, the eight keys and salts, and the file must be readable by its owner only (`chmod 600 .env`). See [the Rust guide](../rust/plugins.md#12-install-and-activate) for a minimal one. Then:

```
$ ./hyscribe plugin install --unsigned out/hyscribe-hello-go-0.1.0.hyx
Installed HyScribe Hello (Go) 0.1.0 into plugins/hyscribe-hello-go/, standing in for hyscribe-hello-go/hyscribe-hello-go.php, unsigned (no signature out/hyscribe-hello-go-0.1.0.hyx.minisig beside it).
It asks for:
  hooks: Hooks, its actions, filters and shortcodes
  ...
Decide its permissions with `hyscribe plugin grants hyscribe-hello-go` or on its Permissions screen, and activate it from the Plugins screen.
```

The package is read and its component loaded once with its grants and its `init` run, so a package that does not load changes nothing. Activate it on the Plugins screen, `/hs-admin/plugins`, as an administrator; deciding its permissions on the Permissions screen it opens writes `grants.txt` (ADR 0032), and activating adds the plugin to `active_plugins` and runs `Activate`, after which `wp_hello_log` exists. Signing, the browser install and deleting are the same as for any extension: [section 12 of the Rust guide](../rust/plugins.md#12-install-and-activate).

Without a browser, log in with curl at `/hs-login` (the form needs the cookie `hyscribe_test_cookie=WP Cookie check`), fetch `/hs-admin/plugins` and follow the Activate link, which carries a nonce. The administrator's REST nonce is in `wpApiSettings` on the dashboard.

### What was checked

With a post containing `[hello name="Ada <b>"] and [hello]` on a default install:

| Feature | Result |
| --- | --- |
| `the_content` filter | `<p class="hello-note">Hello from HyScribe</p>` after a single post's content, and not on the home page's list of posts |
| Shortcode | Escaped output as in section 7 |
| `wp_head` action | `<meta name="hello-plugin-go" content="0.1.0">` in the head |
| Style | `<link rel='stylesheet' id='hello-style-css' ...>` and the inline rule (the link answers 404, section 11) |
| `GET /hello/v1/greeting` as a visitor | `{"greeting":"Hello from HyScribe"}` |
| `POST /hello/v1/greeting` as the administrator, with the `X-WP-Nonce` | 200, saves the option, and the note on the post changes; as a visitor 401 `rest_forbidden` |
| `POST /hello/v1/log` with `{"message":"first <b>entry</b>"}` | `{"id":1}` with status 201; `{"message":"<i></i>"}` 400 `hello_empty`; a missing message 400 `rest_missing_callback_param` |
| `GET /hello/v1/log` as the administrator | `[{"id":1,"created":"2026-12-11 05:07:04","message":"first entry"}]`; as a visitor 401 |
| Settings page | Renders under Settings with the group's nonce, the section text and the field; saving through `options.php` answers 302 with `settings-updated=true` and the option holds the sanitized value |
| Deactivate, then `plugin delete` | Table and option dropped by `Uninstall` |
| Reinstalling over an installed version | Updates it |

## 15. Limits of Go here

- **Memory never comes back inside a call.** The collector is `leaking`, so a callback that allocates in a loop grows the instance until it reaches `memory_mib` (16 by default, see [the limits](../rust/plugins.md#limits)) and is faulted. Build strings once, and prefer a `strings.Builder` to repeated `+` in a loop. A request's instances are dropped afterwards, so nothing accumulates between requests
- **No goroutines, channels that block or timers.** `-scheduler=none`; a plugin has no use for them, and the host's `cron` is the way to run work later
- **No `os`, `time.Now`, files or sockets.** Use the SDK: `hs.CurrentTimeMySQL()` for the time, `http::send` for outbound requests, the `db` interface for data
- **`print` and `println` go nowhere.** Debug by returning an `error`: the host logs it with the extension, the callback number and the cause
- **Imports cost size.** `fmt`, `encoding/json` and anything that uses `reflect` add tens of kilobytes. `strings`, `strconv` and your own code are cheap
- **A panic is a fault, not a stack trace.** What the host does on one is the Rust guide's section on faults: not exercised here
- **No SDK test host.** See section 12
- **The helper layer is yours.** The `hs` package covers the calls in this guide. The rest of the SDK (`meta`, `transients`, `roles`, `http`, `mail`, `cron`, `rewrite`, `posts`, `dates` and so on) is generated in `internal/hyscribe/sdk/` and called the same way: a function, `cm` types, a `Why` on the error

## 16. Rough edges in the host and the SDK

These would make Go, and every other language, easier:

- `sdk.wit` does not parse with current wasm-tools because of `set-404` in `rewrite`. Renaming it to a name that starts with a letter, with the host's linker following, would let a Go plugin use `rewrite` and drop the rename in `build.sh`
- A host that offered a small WASI subset (clocks, random, a discarded stdout and stderr) would let `-target=wasip2` and other toolchains work without a virtualization step. Go does not need it, because `wasm-unknown` exists, but most of the other languages do
- A published `cabi_realloc` recipe, or a build mode in the SDK's docs for "no WASI at all", would save every language the discovery that `wasm-tools component new` wants it
- The `options.php` save of an extension's settings group is not in every build, as noted in the Rust guide

## 17. Troubleshooting

| Symptom | Cause and fix |
| --- | --- |
| `module does not export a function named cabi_realloc` | The module has no allocator export. `hs/realloc.go` must be compiled in, and every `main` package of the module imports `hs` |
| `invalid character in identifier '4'` | wasm-tools refuses `set-404` in the SDK's WIT. `build.sh` renames it; do the same if you build by hand |
| `failed to decode world from module` or `module requires an import interface named wasi:...` | The core module was built for a WASI target. Use `-target=wasm-unknown` |
| `go tool wit-bindgen-go` is not found | Add the `tool` line to `go.mod` and run `go mod tidy` |
| `error: ... .env has mode 664; it holds secrets and must be readable by its owner only` | `chmod 600 .env` |
| The component loads, a callback answers an error `no callback N` | The `Callbacks` slice is shorter than a number you registered, or it is filled in `Init`, which runs in another instance |
| The log says `Guest("failed: no page is being rendered")` | A context call such as `is_singular` ran where there is no page (a feed, a REST request). Treat the error as "no" as `content` does |
| Everything in the Rust guide's troubleshooting table | Manifest, grants and install errors are the same for every language: [section 15](../rust/plugins.md#15-troubleshooting) |

## Themes in Go

A classic theme is built the same way, from the same module, with the `theme` world of the SDK: the component exports `hyscribe:sdk/guest@0.9.0` and `hyscribe:sdk/theme-guest@0.9.0`, the latter with one function, `render(file)`, that returns the bytes of the template file the host picked. The example, `hyscribe-hello-classic-go`, is in the appendix, builds with `./build.sh theme out`, and was activated and rendered by a HyScribe built from this repository.

What a classic theme needs, in Go:

- **The exports.** `hs.ExportTheme(plugin, render)` is `hs.Export` plus the `render` export. `Init` registers the theme's hooks and lists its template files with `hs.ListTemplates("index.php", "single.php", "header.php", "footer.php")`; the host resolves WordPress's template hierarchy over that list, as `locate_template()` does over files
- **The manifest.** `kind = "theme"`, `id`, `sdk`, `compatibility`, `license`, the options it may use and the hooks it adds. No `replaces`, `name` or `description`: a theme's headers are in `public/style.css`, as PHP reads them. The theme's is [in the appendix](#appendix-the-full-source-of-hyscribe-hello-go); the full rules are in the [Rust theme guide](../rust/themes.md#what-a-package-holds)
- **Setup.** `functions.php` is a callback on `after_setup_theme`, which calls `hs.AddThemeSupport("title-tag", "")` and the other features by their WordPress names (the example adds `title-tag`, `post-thumbnails`, `automatic-feed-links` and `html5`)
- **Templates.** Each file is a Go function that asks the host for the page's pieces in the order PHP's file would call them and joins the strings. `hs.Print(name, args...)` runs a template tag and answers the bytes PHP prints: `wp_head`, `wp_footer`, `body_class`, `post_class`, `the_content`, `the_excerpt`, `get_permalink`, `get_the_title`, `home_url`, `get_bloginfo`. Tags that answer markup (`wp_head`, `the_content`) are printed as they are; tags that answer text (`get_the_title`, `get_permalink`) must be escaped, with `text.EscHTML` or `text.EscAttr`. Tags that need arguments take them as `hs.Text`: `home_url` with `"/"`, `get_bloginfo` with `"name"`. Without them the host answers `not served by this host yet`
- **The loop.** `hs.HavePosts()` and `hs.ThePost()` are `have_posts()` and `the_post()`
- **Header and footer.** `hs.Part(hs.Header)` and `hs.Part(hs.Footer)` are `get_header()` and `get_footer()`: they fire the actions and answer the file to render, found among the files the theme listed. The example's `framed` renders it around the body

The component of the theme is 51,412 bytes and its `.hyx` 36,312 bytes. Installing is the Rust theme guide's: `hyscribe plugin install` refuses a theme, so unpack the package into `themes/hyscribe-hello-classic-go/`, restart the service, and activate. The Themes screen of the build used here did not list the theme, so it was activated by hand as that guide describes: copy `hyscribe.ext.toml` to `approved.ext.toml` in the theme's folder, set the `template` and `stylesheet` options to the theme's id, flush the cache and run with `PAGE_CACHE=off` while developing. Then:

```
$ curl -s "http://127.0.0.1:18471/?p=1" | sed -n '/<body/,/<\/footer/p'
<body class="wp-singular post-template-default single single-post postid-1 single-format-standard wp-theme-hyscribe-hello-classic-go">
<header class="site-header"><a href="http://127.0.0.1:18471/">HyScribe Default Install</a></header>
<main>
<article class="post-1 post type-post status-publish format-standard hentry category-uncategorized">
<h1 class="entry-title">Hello world!</h1>
<div class="entry-content"><p>...</p>
</div>
</article>
</main>
<footer class="site-footer">Built with Go on HyScribe.</footer>
```

The theme's stylesheet answers 200 at `/wp-content/themes/hyscribe-hello-classic-go/style.css`, and the index template listed the post on the front page. What was not tried: menus, widget areas, the 404 and search templates, comments, a child theme and the Customizer. Their SDK calls are generated in `internal/hyscribe/sdk/` (`template`, `theme-setup`, `customize`) and would be called as `hs.Print` and `hs.AddThemeSupport` are. A block theme is only files and needs no language.

## Where to go next

- [Writing a plugin in Rust](../rust/plugins.md): the manifest, grants, limits, debugging, signing and install in full
- [Writing a theme in Rust](../rust/themes.md): the theme package, the hierarchy, supports and child themes
- [docs/EXTENSIONS.md](../../EXTENSIONS.md): every SDK call against its WordPress function
- [Writing extensions](../README.md): the other languages

## Appendix: the full source of hyscribe-hello-go

`build.sh` is shown in full below. `internal/` and `wit/` are generated, `go.sum` is made by `go mod tidy`, and `LICENSE` is the AGPL-3.0 text.

<details>
<summary>main.go</summary>

```go
// SPDX-License-Identifier: AGPL-3.0-or-later

// HyScribe Hello (Go): a content filter, a shortcode, a head action, a style,
// a settings page, REST routes and a small table of its own.
package main

import (
	"encoding/json"
	"strconv"
	"strings"

	"example.com/hyscribe-hello-go/hs"
	"example.com/hyscribe-hello-go/text"
)

const (
	option          = "hello_greeting"
	group           = "hello_settings"
	page            = "hyscribe-hello-go"
	table           = "hello_log"
	version         = "0.1.0"
	inlineCSS       = ".hello-note { border-left: 4px solid #2271b1; padding: 0.5em 1em; }"
	defaultGreeting = "Hello from HyScribe"
)

// The callback numbers. The table below is indexed by them and is the same in
// every instance of the component.
const (
	cbContent uint32 = iota
	cbHead
	cbEnqueue
	cbShortcode
	cbSettingsPage
	cbSection
	cbField
	cbSanitize
	cbGreeting
	cbGreetingSet
	cbLogList
	cbLogAdd
	cbOpen
	cbCanManage
)

func main() {}

func init() {
	hs.Export(hs.Plugin{
		Init:      register,
		Activate:  createTable,
		Upgrade:   func(string) error { return createTable() },
		Uninstall: uninstall,
		Callbacks: []hs.Callback{
			cbContent:      content,
			cbHead:         head,
			cbEnqueue:      enqueue,
			cbShortcode:    shortcode,
			cbSettingsPage: settingsPage,
			cbSection:      section,
			cbField:        field,
			cbSanitize:     sanitize,
			cbGreeting:     greetingRoute,
			cbGreetingSet:  greetingSet,
			cbLogList:      logList,
			cbLogAdd:       logAdd,
			cbOpen:         func([]hs.Value) (hs.Value, error) { return hs.Bool(true), nil },
			cbCanManage:    func([]hs.Value) (hs.Value, error) { return hs.Bool(hs.Can("manage_options")), nil },
		},
	})
}

func register() error {
	steps := []func() error{
		func() error { return hs.AddFilter("the_content", cbContent, 20, 1) },
		func() error { return hs.AddAction("wp_head", cbHead, 10, 0) },
		func() error { return hs.AddAction("wp_enqueue_scripts", cbEnqueue, 10, 0) },
		func() error { return hs.AddShortcode("hello", cbShortcode) },
		func() error {
			return hs.AddOptionsPage("HyScribe Hello (Go)", "HyScribe Hello (Go)", "manage_options", page, cbSettingsPage)
		},
		func() error { return hs.RegisterSetting(group, option, `{"type":"string"}`, cbSanitize) },
		func() error { return hs.AddSettingsSection("hello_main", "Greeting", cbSection, page) },
		func() error {
			return hs.AddSettingsField(option, "Greeting", cbField, page, "hello_main", `{"label_for":"hello_greeting"}`)
		},
		func() error {
			return hs.RegisterRoute("hello/v1", "/greeting", []string{"GET"}, cbGreeting, cbOpen, "{}")
		},
		func() error {
			return hs.RegisterRoute("hello/v1", "/greeting", []string{"POST"}, cbGreetingSet, cbCanManage,
				`{"greeting":{"type":"string","required":true}}`)
		},
		func() error {
			return hs.RegisterRoute("hello/v1", "/log", []string{"GET"}, cbLogList, cbCanManage, "{}")
		},
		func() error {
			return hs.RegisterRoute("hello/v1", "/log", []string{"POST"}, cbLogAdd, cbCanManage,
				`{"message":{"type":"string","required":true}}`)
		},
	}
	for _, step := range steps {
		if err := step(); err != nil {
			return err
		}
	}
	return nil
}

func greeting() string {
	if v, ok, err := hs.GetOption(option); err == nil && ok && v.F3 != "" {
		return v.F3
	}
	return defaultGreeting
}

func note(g string) string {
	return `<p class="hello-note">` + text.EscHTML(g) + `</p>`
}

func content(args []hs.Value) (hs.Value, error) {
	if len(args) == 0 {
		return hs.Null(), nil
	}
	html := args[0].F3
	// An error (no page is being rendered, as in a feed) leaves the content as it is.
	if single, err := hs.Is("is_singular"); err != nil || !single {
		return hs.Text(html), nil
	}
	return hs.Text(html + note(greeting())), nil
}

func head([]hs.Value) (hs.Value, error) {
	return hs.Text(`<meta name="hello-plugin-go" content="` + version + "\">\n"), nil
}

func enqueue([]hs.Value) (hs.Value, error) {
	return hs.Null(), hs.EnqueueStyle("hello-style", "css/hello.css", version, inlineCSS)
}

func shortcode(args []hs.Value) (hs.Value, error) {
	name := "World"
	if len(args) > 0 {
		var atts map[string]any
		if json.Unmarshal([]byte(args[0].F3), &atts) == nil {
			if s, ok := atts["name"].(string); ok {
				name = s
			}
		}
	}
	return hs.Text(`<span class="hello-shortcode">Hello, ` + text.EscHTML(name) + `!</span>`), nil
}

func settingsPage([]hs.Value) (hs.Value, error) {
	fields, err := hs.SettingsFields(group)
	if err != nil {
		return hs.Null(), err
	}
	out := `<div class="wrap"><h1>HyScribe Hello (Go)</h1><form method="post" action="options.php">` +
		fields + hs.DoSettingsSections(page) +
		`<p class="submit"><input type="submit" name="submit" id="submit" class="button button-primary" value="Save Changes"></p>` +
		`</form></div>`
	return hs.Text(out), nil
}

func section([]hs.Value) (hs.Value, error) {
	return hs.Text("<p>The note added below every post.</p>"), nil
}

func field([]hs.Value) (hs.Value, error) {
	return hs.Text(`<input type="text" class="regular-text" id="hello_greeting" name="hello_greeting" value="` +
		text.EscAttr(greeting()) + `">`), nil
}

func sanitize(args []hs.Value) (hs.Value, error) {
	if len(args) == 0 {
		return hs.Text(""), nil
	}
	return hs.Text(text.CleanGreeting(args[0].F3)), nil
}

type request struct {
	Params map[string]any `json:"params"`
}

func params(args []hs.Value) (map[string]any, error) {
	var r request
	if len(args) == 0 {
		return nil, errBadRequest
	}
	if err := json.Unmarshal([]byte(args[0].F3), &r); err != nil {
		return nil, err
	}
	return r.Params, nil
}

type reqError string

func (e reqError) Error() string { return string(e) }

const errBadRequest = reqError("a request is JSON")

func greetingRoute([]hs.Value) (hs.Value, error) {
	return hs.Response(200, `{"greeting":`+text.JSONString(greeting())+`}`), nil
}

func greetingSet(args []hs.Value) (hs.Value, error) {
	p, err := params(args)
	if err != nil {
		return hs.Null(), err
	}
	raw, _ := p["greeting"].(string)
	clean := text.CleanGreeting(raw)
	if err := hs.UpdateOption(option, hs.Text(clean)); err != nil {
		return hs.Null(), err
	}
	return hs.Response(200, `{"greeting":`+text.JSONString(clean)+`}`), nil
}

func createTable() error {
	name, err := hs.Table(table)
	if err != nil {
		return err
	}
	collate, err := hs.CharsetCollate()
	if err != nil {
		return err
	}
	return hs.DBDelta("CREATE TABLE " + name + " (\n  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,\n" +
		"  created datetime NOT NULL DEFAULT '0000-00-00 00:00:00',\n" +
		"  message varchar(200) NOT NULL DEFAULT '',\n  PRIMARY KEY  (id)\n) " + collate + ";")
}

func uninstall() error {
	if err := hs.DeleteOption(option); err != nil {
		return err
	}
	return hs.DropTable(table)
}

func logList([]hs.Value) (hs.Value, error) {
	name, err := hs.Table(table)
	if err != nil {
		return hs.Null(), err
	}
	rows, _, err := hs.Query("SELECT id, created, message FROM "+name+" ORDER BY id DESC LIMIT %d", hs.Int(10))
	if err != nil {
		return hs.Null(), err
	}
	items := make([]string, 0, len(rows))
	for _, r := range rows {
		items = append(items, `{"id":`+r["id"]+`,"created":`+text.JSONString(r["created"])+
			`,"message":`+text.JSONString(r["message"])+`}`)
	}
	return hs.Response(200, "["+strings.Join(items, ",")+"]"), nil
}

func logAdd(args []hs.Value) (hs.Value, error) {
	p, err := params(args)
	if err != nil {
		return hs.Null(), err
	}
	raw, _ := p["message"].(string)
	message, err := hs.StripAllTags(raw)
	if err != nil {
		return hs.Null(), err
	}
	message = text.Truncate(message, 200)
	if message == "" {
		return hs.RestError("hello_empty", "The message is empty.", 400), nil
	}
	name, err := hs.Table(table)
	if err != nil {
		return hs.Null(), err
	}
	now, err := hs.CurrentTimeMySQL()
	if err != nil {
		return hs.Null(), err
	}
	_, id, err := hs.Query("INSERT INTO `"+name+"` (`created`, `message`) VALUES (%s, %s)", hs.Text(now), hs.Text(message))
	if err != nil {
		return hs.Null(), err
	}
	return hs.Response(201, `{"id":`+strconv.FormatUint(id, 10)+`}`), nil
}
```

</details>

<details>
<summary>hs/hs.go</summary>

```go
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Package hs is a thin layer over the bindings wit-bindgen-go generates from
// the HyScribe SDK: WordPress's function names, Go types for values, and one
// table of callbacks.
package hs

import (
	"errors"
	"strconv"
	"strings"

	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/admin"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/assets"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/auth"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/clock"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/context"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/db"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/guest"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/hooks"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/options"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/rest"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/shortcodes"
	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/types"
	"example.com/hyscribe-hello-go/text"
	"go.bytecodealliance.org/cm"
)

// Value is a PHP value as it crosses the boundary.
type Value = types.Value

func Null() Value           { return Value{F0: types.ValueKindNull} }
func Bool(b bool) Value     { return Value{F0: types.ValueKindBoolean, F1: b2i(b)} }
func Int(n int64) Value     { return Value{F0: types.ValueKindInt, F1: n} }
func Text(s string) Value   { return Value{F0: types.ValueKindText, F3: s} }
func JSON(raw string) Value { return Value{F0: types.ValueKindJSON, F3: raw} }

func b2i(b bool) int64 {
	if b {
		return 1
	}
	return 0
}

// Callback is a function the host may call back, by its number.
type Callback func(args []Value) (Value, error)

// Plugin is what the component exports. Callbacks is indexed by the numbers
// the plugin passed to the add_* functions, so it must be the same in every
// instance: a fresh instance serves each request and never runs Init again.
type Plugin struct {
	Init       func() error
	Activate   func() error
	Deactivate func() error
	Upgrade    func(previous string) error
	Uninstall  func() error
	Callbacks  []Callback
}

var current Plugin

func result(err error) cm.Result[string, struct{}, string] {
	if err != nil {
		return cm.Err[cm.Result[string, struct{}, string]](err.Error())
	}
	return cm.OK[cm.Result[string, struct{}, string]](struct{}{})
}

func step(f func() error) func() cm.Result[string, struct{}, string] {
	return func() cm.Result[string, struct{}, string] {
		if f == nil {
			return result(nil)
		}
		return result(f())
	}
}

// Export wires the plugin to the component's exports. Call it from init().
func Export(p Plugin) {
	current = p
	guest.Exports.Init = func() cm.Result[string, struct{}, string] { return step(p.Init)() }
	guest.Exports.Activate = func() cm.Result[string, struct{}, string] { return step(p.Activate)() }
	guest.Exports.Deactivate = func() cm.Result[string, struct{}, string] { return step(p.Deactivate)() }
	guest.Exports.Uninstall = func() cm.Result[string, struct{}, string] { return step(p.Uninstall)() }
	guest.Exports.Upgrade = func(previous string) cm.Result[string, struct{}, string] {
		if p.Upgrade == nil {
			return result(nil)
		}
		return result(p.Upgrade(previous))
	}
	guest.Exports.Invoke = func(n uint32, args cm.List[Value]) cm.Result[guest.ValueShape, Value, string] {
		if int(n) >= len(p.Callbacks) {
			return cm.Err[cm.Result[guest.ValueShape, Value, string]]("no callback " + strconv.Itoa(int(n)))
		}
		v, err := p.Callbacks[n](args.Slice())
		if err != nil {
			return cm.Err[cm.Result[guest.ValueShape, Value, string]](err.Error())
		}
		return cm.OK[cm.Result[guest.ValueShape, Value, string]](v)
	}
}

// Why turns an SDK error into the text a callback's error carries.
func Why(e types.SdkError) error {
	if s := e.Denied(); s != nil {
		return errors.New("denied: " + *s)
	}
	if s := e.Invalid(); s != nil {
		return errors.New("invalid: " + *s)
	}
	if s := e.Failed(); s != nil {
		return errors.New("failed: " + *s)
	}
	return errors.New("unknown error")
}

// Hooks

func AddFilter(hook string, cb uint32, priority int32, accepted uint32) error {
	r := hooks.Add(hook, hooks.HookKindFilter, cb, priority, accepted)
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func AddAction(hook string, cb uint32, priority int32, accepted uint32) error {
	r := hooks.Add(hook, hooks.HookKindAction, cb, priority, accepted)
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func AddShortcode(tag string, cb uint32) error {
	r := shortcodes.Add(tag, cb)
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

// Options

// GetOption is get_option(): ok is false when the option does not exist.
func GetOption(name string) (v Value, ok bool, err error) {
	r := options.Get(name)
	if e := r.Err(); e != nil {
		return v, false, Why(*e)
	}
	o := r.OK()
	if some := o.Some(); some != nil {
		return *some, true, nil
	}
	return v, false, nil
}

func UpdateOption(name string, v Value) error {
	r := options.Update(name, v, cm.None[bool]())
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func DeleteOption(name string) error {
	r := options.Delete(name)
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

// Context

// Is answers a conditional tag such as is_singular.
func Is(name string) (bool, error) {
	r := context.Conditional(name, cm.ToList([]Value{}))
	if e := r.Err(); e != nil {
		return false, Why(*e)
	}
	return *r.OK(), nil
}

// Get answers a host function by its WordPress name.
func Get(name string, args ...Value) (Value, error) {
	r := context.Get(name, cm.ToList(args))
	if e := r.Err(); e != nil {
		return Value{}, Why(*e)
	}
	return *r.OK(), nil
}

func StripAllTags(s string) (string, error) {
	v, err := Get("wp_strip_all_tags", Text(s), Bool(true))
	return v.F3, err
}

// Auth

func Can(capability string) bool {
	return auth.UserCan(capability, cm.ToList([]Value{}))
}

// REST

func RegisterRoute(ns, path string, methods []string, cb, permission uint32, args string) error {
	r := rest.Register(rest.Route{
		Namespace: ns, Path: path, Methods: cm.ToList(methods),
		Callback: cb, Permission: permission, Args: args,
	})
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

// Response is new WP_REST_Response; data is JSON.
func Response(status int, data string) Value {
	return JSON(`{"status":` + strconv.Itoa(status) + `,"headers":{},"data":` + data + `}`)
}

// RestError is new WP_Error with a status.
func RestError(code, message string, status int) Value {
	return JSON(`{"code":` + text.JSONString(code) + `,"message":` + text.JSONString(message) +
		`,"data":{"status":` + strconv.Itoa(status) + `}}`)
}

// Assets

func EnqueueStyle(handle, src, version, inline string) error {
	a := assets.Asset{
		Kind: assets.AssetKindStyle, Handle: handle, Src: src,
		Deps: cm.ToList([]string{}), Version: cm.Some(version), Placement: "all",
	}
	if r := assets.Register(a); r.Err() != nil {
		return Why(*r.Err())
	}
	if r := assets.Enqueue(assets.AssetKindStyle, handle); r.Err() != nil {
		return Why(*r.Err())
	}
	if inline != "" {
		if r := assets.AddInline(assets.AssetKindStyle, handle, inline, false); r.Err() != nil {
			return Why(*r.Err())
		}
	}
	return nil
}

// Admin

func AddOptionsPage(pageTitle, menuTitle, capability, slug string, cb uint32) error {
	r := admin.AddPage(admin.Page{
		Parent: cm.Some("options-general.php"), PageTitle: pageTitle, MenuTitle: menuTitle,
		Capability: capability, Slug: slug, Callback: cb, Position: cm.None[int32](),
	})
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func RegisterSetting(group, name, args string, sanitize uint32) error {
	r := admin.RegisterSetting(group, name, args, cm.Some(sanitize))
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func AddSettingsSection(id, title string, cb uint32, page string) error {
	r := admin.AddSection(id, title, cm.Some(cb), page)
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func AddSettingsField(id, title string, cb uint32, page, section, args string) error {
	r := admin.AddField(id, title, cb, page, section, args)
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func SettingsFields(group string) (string, error) {
	r := admin.SettingsFields(group)
	if e := r.Err(); e != nil {
		return "", Why(*e)
	}
	return string(r.OK().Slice()), nil
}

// DoSettingsSections prints the host's markup and runs the plugin's own
// section and field callbacks where PHP calls them.
func DoSettingsSections(page string) string {
	var b strings.Builder
	for _, p := range admin.Sections(page).Slice() {
		if m := p.Markup(); m != nil {
			b.Write(m.Slice())
		} else if c := p.Call(); c != nil && int(c.F0) < len(current.Callbacks) {
			if v, err := current.Callbacks[c.F0]([]Value{JSON(c.F1)}); err == nil {
				b.WriteString(v.F3)
			}
		}
	}
	return b.String()
}

// Database

func Table(name string) (string, error) {
	r := db.Prefix()
	if e := r.Err(); e != nil {
		return "", Why(*e)
	}
	return *r.OK() + name, nil
}

func CharsetCollate() (string, error) {
	r := db.CharsetCollate()
	if e := r.Err(); e != nil {
		return "", Why(*e)
	}
	return *r.OK(), nil
}

func DBDelta(sql string) error {
	r := db.Delta(sql)
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

func DropTable(name string) error {
	r := db.DropTable(name)
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

// Row is a result row: column name to text, "" for NULL.
type Row map[string]string

// Query is $wpdb->prepare() and get_results() in one: the statement and its
// values stay apart, so a value never becomes SQL text. It returns the rows
// and the insert id.
func Query(sql string, args ...Value) ([]Row, uint64, error) {
	piece := db.Piece{F0: sql, F1: cm.Some(cm.ToList(args))}
	r := db.Query(cm.ToList([]db.Piece{piece}))
	if e := r.Err(); e != nil {
		return nil, 0, Why(*e)
	}
	a := r.OK()
	if msg := a.F5.Some(); msg != nil {
		return nil, 0, errors.New(*msg)
	}
	cols := a.F1.Slice()
	var rows []Row
	for _, raw := range a.F2.Slice() {
		row := Row{}
		for i, cell := range raw.Slice() {
			if v := cell.Some(); v != nil {
				row[cols[i]] = string(v.Slice())
			}
		}
		rows = append(rows, row)
	}
	return rows, a.F4, nil
}

// Clock

func CurrentTimeMySQL() (string, error) {
	r := clock.CurrentTime("mysql", true)
	if e := r.Err(); e != nil {
		return "", Why(*e)
	}
	return r.OK().F3, nil
}
```

</details>

<details>
<summary>hs/realloc.go</summary>

```go
// SPDX-License-Identifier: AGPL-3.0-or-later

package hs

import "unsafe"

// cabi_realloc is the allocator the canonical ABI calls to put arguments and
// results into the component's memory. The build uses -gc=leaking, which never
// frees: a fresh instance serves each request, so the memory goes with it.
//
//go:wasmexport cabi_realloc
func cabiRealloc(old unsafe.Pointer, oldSize, align, newSize uint32) unsafe.Pointer {
	if newSize == 0 {
		return unsafe.Pointer(uintptr(align))
	}
	fresh := make([]byte, newSize)
	if oldSize > 0 {
		copy(fresh, unsafe.Slice((*byte)(old), min(oldSize, newSize)))
	}
	return unsafe.Pointer(&fresh[0])
}
```

</details>

<details>
<summary>hs/theme.go</summary>

```go
// SPDX-License-Identifier: Apache-2.0 OR MIT

package hs

import (
	"strings"

	"example.com/hyscribe-hello-go/internal/hyscribe/sdk/template"
	themeguest "example.com/hyscribe-hello-go/internal/hyscribe/sdk/theme-guest"
	themesetup "example.com/hyscribe-hello-go/internal/hyscribe/sdk/theme-setup"
	"go.bytecodealliance.org/cm"
)

// ExportTheme is Export for a classic theme: it also exports render, which
// returns the bytes of the template file the host picked.
func ExportTheme(p Plugin, render func(file string) (string, error)) {
	Export(p)
	themeguest.Exports.Render = func(file string) cm.Result[cm.List[uint8], cm.List[uint8], string] {
		out, err := render(file)
		if err != nil {
			return cm.Err[cm.Result[cm.List[uint8], cm.List[uint8], string]](err.Error())
		}
		return cm.OK[cm.Result[cm.List[uint8], cm.List[uint8], string]](cm.ToList([]byte(out)))
	}
}

// ListTemplates tells the host which template files the theme has, in init.
func ListTemplates(files ...string) error {
	list := make([]themesetup.TemplateFile, 0, len(files))
	for _, f := range files {
		list = append(list, themesetup.TemplateFile{File: f, Name: cm.None[string](), PostTypes: cm.ToList([]string{})})
	}
	r := themesetup.Templates(cm.ToList(list))
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

// AddThemeSupport is add_theme_support(); args is a JSON value or empty.
func AddThemeSupport(feature, argsJSON string) error {
	var args []Value
	if argsJSON != "" {
		args = []Value{JSON(argsJSON)}
	}
	r := themesetup.AddSupport(feature, cm.ToList(args))
	if e := r.Err(); e != nil {
		return Why(*e)
	}
	return nil
}

// Print runs a template tag and answers the bytes PHP prints.
func Print(name string, args ...Value) (string, error) {
	r := template.Print(name, cm.ToList(args))
	if e := r.Err(); e != nil {
		return "", Why(*e)
	}
	return string(r.OK().Slice()), nil
}

// Tag is a conditional tag of the page being rendered.
func Tag(name string) (bool, error) {
	r := template.Conditional(name, cm.ToList([]Value{}))
	if e := r.Err(); e != nil {
		return false, Why(*e)
	}
	return *r.OK(), nil
}

func HavePosts() bool { return template.HavePosts() }
func ThePost()        { template.ThePost() }

// Part is get_header() and get_footer(): the file the theme listed that the
// host found, or "" when there is none.
func Part(kind template.PartKind) string {
	found := template.Part(kind, strings.ToLower(strings.TrimPrefix(kind.String(), "template-")), cm.None[string](), cm.ToList([]Value{}))
	if s := found.Some(); s != nil {
		return *s
	}
	return ""
}

const (
	Header = template.PartKindHeader
	Footer = template.PartKindFooter
)
```

</details>

<details>
<summary>text/text.go</summary>

```go
// SPDX-License-Identifier: AGPL-3.0-or-later

// Package text holds the plugin's pure functions. It imports nothing from the
// SDK, so go test runs it natively with no WebAssembly.
package text

import "strings"

var escaper = strings.NewReplacer("&", "&amp;", "<", "&lt;", ">", "&gt;", `"`, "&quot;", "'", "&#039;")

// EscHTML is esc_html(). The entity rules are simplified: every ampersand is
// escaped, so an existing entity is escaped too.
func EscHTML(s string) string { return escaper.Replace(s) }

// EscAttr is esc_attr(), with the same simplification.
func EscAttr(s string) string { return escaper.Replace(s) }

// CleanGreeting drops angle brackets, trims, and cuts to 80 characters.
func CleanGreeting(raw string) string {
	plain := strings.Map(func(r rune) rune {
		if r == '<' || r == '>' {
			return -1
		}
		return r
	}, raw)
	runes := []rune(strings.TrimSpace(plain))
	if len(runes) > 80 {
		runes = runes[:80]
	}
	return string(runes)
}

// Truncate cuts s to n characters.
func Truncate(s string, n int) string {
	if r := []rune(s); len(r) > n {
		return string(r[:n])
	}
	return s
}

// JSONString quotes s as a JSON string.
func JSONString(s string) string {
	var b strings.Builder
	b.WriteByte('"')
	for _, r := range s {
		switch {
		case r == '"' || r == '\\':
			b.WriteByte('\\')
			b.WriteRune(r)
		case r == '\n':
			b.WriteString(`\n`)
		case r == '\r':
			b.WriteString(`\r`)
		case r == '\t':
			b.WriteString(`\t`)
		case r < 0x20:
			b.WriteString(`\u00`)
			b.WriteByte("0123456789abcdef"[r>>4])
			b.WriteByte("0123456789abcdef"[r&15])
		default:
			b.WriteRune(r)
		}
	}
	b.WriteByte('"')
	return b.String()
}
```

</details>

<details>
<summary>text/text_test.go</summary>

```go
// SPDX-License-Identifier: AGPL-3.0-or-later

package text

import (
	"encoding/json"
	"strings"
	"testing"
)

func TestEscHTML(t *testing.T) {
	got := EscHTML(`<a href="x">Tom & 'Jerry'</a>`)
	want := `&lt;a href=&quot;x&quot;&gt;Tom &amp; &#039;Jerry&#039;&lt;/a&gt;`
	if got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}

func TestCleanGreeting(t *testing.T) {
	if got := CleanGreeting("  Hi <i>there</i>  "); got != "Hi ithere/i" {
		t.Fatalf("got %q", got)
	}
	if got := CleanGreeting(strings.Repeat("é", 100)); len([]rune(got)) != 80 {
		t.Fatalf("not cut to 80 characters: %d", len([]rune(got)))
	}
}

func TestJSONStringRoundTrips(t *testing.T) {
	for _, s := range []string{"plain", "quote \" and \\ slash", "line\nbreak\ttab", "\x01 control", "é 日本"} {
		var back string
		if err := json.Unmarshal([]byte(JSONString(s)), &back); err != nil || back != s {
			t.Fatalf("%q came back as %q (%v)", s, back, err)
		}
	}
}

func TestTruncate(t *testing.T) {
	if got := Truncate("héllo", 2); got != "hé" {
		t.Fatalf("got %q", got)
	}
}
```

</details>

<details>
<summary>hyscribe.ext.toml</summary>

```toml
[extension]
kind = "plugin"
id = "hyscribe-hello-go"
version = "0.1.0"
sdk = "0.9"
replaces = "hyscribe-hello-go/hyscribe-hello-go.php"
replaces_versions = ">=0.1"
compatibility = "full"
license = "AGPL-3.0-or-later"
name = "HyScribe Hello (Go)"
description = "A small example plugin written in Go: a content filter, a shortcode, a settings page, REST routes and a table."
author = "Example Author"
author_uri = "https://example.com/"
plugin_uri = "https://example.com/hyscribe-hello-go/"

[capabilities]
options = ["hello_greeting"]

[hooks]
actions = ["wp_head", "wp_enqueue_scripts"]
filters = ["the_content"]
shortcodes = ["hello"]

[rest]
namespaces = ["hello/v1"]

[database]
own = ["hello_log"]
```

</details>

<details>
<summary>go.mod</summary>

```go
module example.com/hyscribe-hello-go

go 1.26

tool go.bytecodealliance.org/cmd/wit-bindgen-go

require go.bytecodealliance.org/cm v0.3.0

require (
	github.com/coreos/go-semver v0.3.1 // indirect
	github.com/docker/libtrust v0.0.0-20160708172513-aabc10ec26b7 // indirect
	github.com/klauspost/compress v1.18.0 // indirect
	github.com/opencontainers/go-digest v1.0.0 // indirect
	github.com/regclient/regclient v0.8.3 // indirect
	github.com/sirupsen/logrus v1.9.3 // indirect
	github.com/tetratelabs/wazero v1.9.0 // indirect
	github.com/ulikunitz/xz v0.5.12 // indirect
	github.com/urfave/cli/v3 v3.3.3 // indirect
	go.bytecodealliance.org v0.7.0 // indirect
	golang.org/x/mod v0.24.0 // indirect
	golang.org/x/sys v0.33.0 // indirect
)
```

</details>

<details>
<summary>public/css/hello.css</summary>

```css
.hello-note { border-left: 4px solid #2271b1; padding: 0.5em 1em; background: #f6f7f7; }
.hello-shortcode { font-weight: 600; }
```

</details>

<details>
<summary>build.sh</summary>

```sh
#!/bin/sh
# Builds the example and packages it as <id>-<version>.hyx.
#   ./build.sh [out folder]          the plugin, hyscribe-hello-go
#   ./build.sh theme [out folder]    the classic theme, hyscribe-hello-classic-go
# Needs Go 1.26, TinyGo 0.45, wasm-tools 1.264 and zip on the PATH, and HYSCRIBE_SRC set
# to a HyScribe checkout (see the guide).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
dir=.
world=plugin
if [ "${1:-}" = theme ]; then
  shift
  dir=theme
  world=theme
fi
out=${1:-$PWD}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/$dir/hyscribe.ext.toml" | head -n 1)
id=$(sed -n 's/^id = "\(.*\)"/\1/p' "$here/$dir/hyscribe.ext.toml" | head -n 1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$here"

# 1. The SDK's WIT, from a HyScribe checkout (HYSCRIBE_SRC). One name is changed: current
#    wasm-tools refuse `set-404` in the `rewrite` interface, since a segment of a name cannot
#    start with a digit. A component that does not import `rewrite` is unaffected.
if [ ! -f wit/sdk.wit ]; then
  : "${HYSCRIBE_SRC:?set HYSCRIBE_SRC to a HyScribe checkout}"
  mkdir -p wit
  sed 's/set-404/set-not-found/' "$HYSCRIBE_SRC/crates/hyscribe-ext/wit/sdk.wit" > wit/sdk.wit
fi

# 2. Go bindings from the WIT, once. The theme world includes the plugin's.
[ -d internal ] || go tool wit-bindgen-go generate -o internal \
  -p example.com/hyscribe-hello-go/internal ./wit --world hyscribe:sdk/theme

# 3. A core module with no WASI imports: the wasm-unknown target, a leaking GC
#    (a fresh instance serves each request) and no scheduler.
tinygo build -o "$work/core.wasm" -target=wasm-unknown -gc=leaking -scheduler=none \
  -buildmode=c-shared -no-debug "./$dir"

# 4. The core module becomes a component of the SDK's world.
wasm-tools component embed wit "$work/core.wasm" --world "hyscribe:sdk/$world" -o "$work/embedded.wasm"
wasm-tools component new "$work/embedded.wasm" -o "$work/extension.wasm"

# 5. The package: the manifest, the component and the files, nothing else.
mkdir "$work/pkg"
cp "$dir/hyscribe.ext.toml" "$work/pkg/"
cp "$here/LICENSE" "$work/pkg/LICENSE"
cp "$work/extension.wasm" "$work/pkg/extension.wasm"
cp -r "$dir/public" "$work/pkg/public"
mkdir -p "$out"
hyx="$(cd "$out" && pwd)/$id-$version.hyx"
rm -f "$hyx"
(cd "$work/pkg" && zip -q -X -D -r "$hyx" hyscribe.ext.toml extension.wasm LICENSE public)
echo "$hyx"
sha256sum "$hyx" >&2
```

</details>

<details>
<summary>theme/main.go (the classic theme)</summary>

```go
// SPDX-License-Identifier: AGPL-3.0-or-later

// HyScribe Hello Classic (Go): a small classic theme whose templates are Go.
package main

import (
	"errors"

	"example.com/hyscribe-hello-go/hs"
	"example.com/hyscribe-hello-go/text"
)

const (
	cbSetup uint32 = iota
	cbStyles
)

func main() {}

func init() {
	hs.ExportTheme(hs.Plugin{
		Init: func() error {
			if err := hs.AddAction("after_setup_theme", cbSetup, 10, 0); err != nil {
				return err
			}
			if err := hs.AddAction("wp_enqueue_scripts", cbStyles, 10, 0); err != nil {
				return err
			}
			return hs.ListTemplates("index.php", "single.php", "header.php", "footer.php")
		},
		Callbacks: []hs.Callback{
			cbSetup: func([]hs.Value) (hs.Value, error) {
				for _, feature := range []string{"title-tag", "post-thumbnails", "automatic-feed-links"} {
					if err := hs.AddThemeSupport(feature, ""); err != nil {
						return hs.Null(), err
					}
				}
				return hs.Null(), hs.AddThemeSupport("html5", `["search-form","comment-form","comment-list","gallery","caption","style","script"]`)
			},
			cbStyles: func([]hs.Value) (hs.Value, error) {
				return hs.Null(), hs.EnqueueStyle("hello-go-style", "style.css", "0.1.0", "")
			},
		},
	}, render)
}

// render is called with the file the host picked from the template
// hierarchy, over the files init listed.
func render(file string) (string, error) {
	switch file {
	case "index.php":
		return framed(index)
	case "single.php":
		return framed(single)
	case "header.php":
		return header()
	case "footer.php":
		return footer()
	}
	return "", errors.New("no template " + file)
}

// framed is get_header(), the body and get_footer().
func framed(body func() (string, error)) (string, error) {
	out := ""
	if file := hs.Part(hs.Header); file != "" {
		h, err := render(file)
		if err != nil {
			return "", err
		}
		out += h
	}
	b, err := body()
	if err != nil {
		return "", err
	}
	out += b
	if file := hs.Part(hs.Footer); file != "" {
		f, err := render(file)
		if err != nil {
			return "", err
		}
		out += f
	}
	return out, nil
}

// tags runs template tags one after the other and stops at the first error.
type tags struct{ err error }

func (t *tags) print(name string, args ...string) string {
	if t.err != nil {
		return ""
	}
	values := make([]hs.Value, len(args))
	for i, a := range args {
		values[i] = hs.Text(a)
	}
	s, err := hs.Print(name, values...)
	t.err = err
	return s
}

func header() (string, error) {
	var t tags
	out := "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"UTF-8\" />\n" +
		"<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n" +
		t.print("wp_head") + "</head>\n<body " + t.print("body_class") + ">\n" + t.print("wp_body_open") +
		"<header class=\"site-header\"><a href=\"" + text.EscAttr(t.print("home_url", "/")) + "\">" +
		text.EscHTML(t.print("get_bloginfo", "name")) + "</a></header>\n<main>\n"
	return out, t.err
}

func footer() (string, error) {
	var t tags
	out := "</main>\n<footer class=\"site-footer\">Built with Go on HyScribe.</footer>\n" + t.print("wp_footer") + "</body>\n</html>\n"
	return out, t.err
}

func index() (string, error) {
	var t tags
	out := ""
	for hs.HavePosts() {
		hs.ThePost()
		out += "<article " + t.print("post_class") + ">\n<h2 class=\"entry-title\"><a href=\"" +
			text.EscAttr(t.print("get_permalink")) + "\">" + text.EscHTML(t.print("get_the_title")) +
			"</a></h2>\n<div class=\"entry-summary\">" + t.print("the_excerpt") + "</div>\n</article>\n"
	}
	if out == "" {
		out = "<p>Nothing here yet.</p>\n"
	}
	return out, t.err
}

func single() (string, error) {
	var t tags
	out := ""
	for hs.HavePosts() {
		hs.ThePost()
		out += "<article " + t.print("post_class") + ">\n<h1 class=\"entry-title\">" +
			text.EscHTML(t.print("get_the_title")) + "</h1>\n<div class=\"entry-content\">" +
			t.print("the_content") + "</div>\n</article>\n"
	}
	return out, t.err
}
```

</details>

<details>
<summary>theme/hyscribe.ext.toml</summary>

```toml
[extension]
kind = "theme"
id = "hyscribe-hello-classic-go"
version = "0.1.0"
sdk = "0.9"
compatibility = "full"
license = "AGPL-3.0-or-later"

[hooks]
actions = ["after_setup_theme", "wp_enqueue_scripts"]
```

</details>

<details>
<summary>theme/public/style.css</summary>

```css
/*
Theme Name: HyScribe Hello Classic (Go)
Description: A small classic theme for HyScribe, with its templates written in Go.
Author: Example Author
Version: 0.1.0
Requires at least: 7.0
Requires PHP: 8.1
License: AGPL-3.0-or-later
Text Domain: hyscribe-hello-classic-go
*/
body { font-family: Georgia, serif; margin: 2rem auto; max-width: 40rem; }
.site-header a { font-weight: 700; text-decoration: none; }
.site-footer { margin-top: 2rem; color: #50575e; }
```

</details>

