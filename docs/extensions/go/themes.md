# Writing a HyScribe theme in Go

This guide builds a small classic theme, `hyscribe-hello-classic-go`, in Go. It shares its module, its `hs` layer over the bindings and its `build.sh` with the plugin of [Writing a HyScribe plugin in Go](plugins.md), so read that guide first: how Go gets a component with no WASI, the prerequisites, the module, the layer, testing, building and the limits of Go are all there. The full theme rules (the package, the hierarchy, supports and child themes) are in the [Rust theme guide](../rust/themes.md).

## A classic theme in Go

A classic theme is built the same way, from the same module, with the `theme` world of the SDK: the component exports `hyscribe:sdk/guest@0.9.0` and `hyscribe:sdk/theme-guest@0.9.0`, the latter with one function, `render(file)`, that returns the bytes of the template file the host picked. The example, `hyscribe-hello-classic-go`, is in the [appendix](#appendix-the-source-of-hyscribe-hello-classic-go), builds with `./build.sh theme out`, and was activated and rendered by a HyScribe built from this repository.

What a classic theme needs, in Go:

- **The exports.** `hs.ExportTheme(plugin, render)` is `hs.Export` plus the `render` export. `Init` registers the theme's hooks and lists its template files with `hs.ListTemplates("index.php", "single.php", "header.php", "footer.php")`; the host resolves WordPress's template hierarchy over that list, as `locate_template()` does over files
- **The manifest.** `kind = "theme"`, `id`, `sdk`, `compatibility`, `license`, the options it may use and the hooks it adds. No `replaces`, `name` or `description`: a theme's headers are in `public/style.css`, as PHP reads them. The theme's is [in the appendix](#appendix-the-source-of-hyscribe-hello-classic-go); the full rules are in the [Rust theme guide](../rust/themes.md#what-a-package-holds)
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

- [Writing a plugin in Go](plugins.md): the module, the `hs` layer (`hs/theme.go` included), `build.sh` and the limits of Go
- [Writing a theme in Rust](../rust/themes.md): the theme package, the hierarchy, supports and child themes
- [docs/EXTENSIONS.md](../../EXTENSIONS.md): every SDK call against its WordPress function
- [Writing extensions](../README.md): the other languages

## Appendix: the source of hyscribe-hello-classic-go

The theme lives in `theme/` of the plugin's module and is built with `./build.sh theme out`. The shared files (`hs/hs.go`, `hs/realloc.go`, `hs/theme.go`, `text/`, `go.mod` and `build.sh`) are in the [plugin guide's appendix](plugins.md#appendix-the-full-source-of-hyscribe-hello-go).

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
