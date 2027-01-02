#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Writes docs/extensions/permissions.md: every call of the Rust SDK and the
manifest key it needs, read from the SDK's source and from the grant checks
of the host functions it calls.

  scripts/sdk-permissions.py           write the page
  scripts/sdk-permissions.py --check   exit 1 when the page is out of date

A grant check or a context read this script has no words for is an error, so
a new one cannot be left out of the page.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
HOST = ROOT / "crates/hyscribe-ext/src"
SDK = ROOT / "crates/hyscribe-sdk/src"
PAGE = ROOT / "docs/extensions/permissions.md"

# What each check of `Grants` asks for, in the manifest's keys.
KEYS = {
    "admin_script": "`[admin] scripts` for a script on an hs-admin screen, from SDK 0.10",
    "assign_taxonomy": "`[taxonomies] assign`",
    "bar_node": "`[admin] bar_nodes`",
    "block_template": "`[capabilities] block_templates`",
    "block_template_part": "`[capabilities] block_template_parts`",
    "change_post": "`[capabilities] change_posts` and `other_posts` for a type it did not register",
    "client": "`[request] client`",
    "comment_deletes": "`[comments] delete` and `types`",
    "comment_display": "`[comments] display`",
    "comment_marks": "`[comments] status` and `types`",
    "comment_status": "`[comments] status`",
    "comment_type": "`[comments] types`",
    "constant": "`[constants] read`",
    "cookie": "`[request] cookies`",
    "copy_from": "`[roles] copy_from`",
    "core_post": "`[capabilities] core_posts` for a page",
    "core_setting": "`[admin] core_settings` for a core screen",
    "hidden_item": "none for a menu it added, else `[admin] hidden_items`",
    "creates": "`[users] create`",
    "cron": "`[hooks] actions` or `sensitive`",
    "customers": "`[users] customers`",
    "deleted_customers": "`[users] delete_customers`",
    "dashboard_widget": "`[admin] dashboard_widgets`",
    "database": "`[database] own`, `read` or `write`",
    "database.alter": "`[database] alter`",
    "database.index": "`[database] indexes`",
    "database.own": "`[database] own`",
    "database.owns": "`[database] own`",
    "database.personal": "`[database] personal` for a post with a password",
    "editable_roles": "`[roles] editable`",
    "guest_nonces.is_empty": "`[capabilities] guest_nonces`",
    "hash_scheme": "`[capabilities] hash_schemes`",
    "hook": "`[hooks] actions`, `filters` or `sensitive`",
    "host": "`[http] hosts`, or `dynamic` and the owner's approval",
    "image_size": "`[capabilities] image_sizes`",
    "images": "`[capabilities] images`",
    "kept": "`[uploads] folders`",
    "kept_folder": "`[uploads] folders`",
    "loads_from": "`[assets] remote_hosts` or `remote_admin_hosts` for another site's file",
    "log_out": "`[users] log_out`",
    "login_write": "`[users] login_write`",
    "mail": "`[capabilities] mail`; `filesystem` and `[uploads] folders` for attachments",
    "meta": "`[meta] keys`",
    "meta_box": "`[admin] meta_boxes`",
    "meta_read": "`[meta] keys` or `read`",
    "option": "`[capabilities] options`",
    "option_read": "`[capabilities] options` or `[options] read`, but for the options every extension reads",
    "other_post": "`[capabilities] other_posts` for a type it did not register",
    "own_capability": "`[roles] capabilities`",
    "own_write": "`[users] own`",
    "owns_option": "`[capabilities] options` for a setting kept as an option",
    "post_status": "`[post_statuses] registers`",
    "post_type": "`[capabilities] post_types`",
    "post_write": "`[capabilities] post_writes`",
    "read_header": "`[headers] read`",
    "read_taxonomy": "`[taxonomies] read` or `write`",
    "redirects_to": "`[http] redirect_hosts` for another host, or `redirect_dynamic` and the owner's approval",
    "rest": "`[rest] namespaces`",
    "role": "`[roles] names`",
    "role_capability": "`[roles] capabilities` or `core_capabilities`",
    "salt_hmac": "`[capabilities] salt_hmac`",
    "render_blocks": "`[capabilities] render_blocks`",
    "sends": "`[headers] send`",
    "serve": "`[capabilities] serve_folders`",
    "sessions": "`[users] sessions`",
    "set_cookie": "`[request] set_cookies`",
    "shortcode": "`[hooks] shortcodes`",
    "sign_in": "`[users] sign_in`",
    "taxonomy": "`[taxonomies] write`",
    "template": "`[templates] own`",
    "theme_part": "`[templates] theme_part`",
    "transient": "`[transients] names` or `site`",
    "upload": "`[uploads] files` or `folders`",
    "upload_contents": "`[uploads] contents`",
    "upload_folder": "`[uploads] folders`",
    "upload_handlers": "`[uploads] handle`",
    "upload_public": "`[uploads] write` and `folders`",
    "upload_sideload": "`[uploads] sideload` and `folders`",
    "upload_target": "`[uploads] folders`",
    "user_capabilities": "`[users] capabilities`",
    "user_meta": "`[users] meta` for a user's",
    "user_write": "`[users] write`",
    "widget": "`[widgets] registers`",
}

# Fields and helpers that ask for nothing of the call by themselves.
NOTHING = {
    "clone", "guest_nonce", "init_read", "is_sensitive", "recurrences", "upload_folder_names",
    "users_flag", "plugin_file.clone", "plugin_file.as_deref",
}

# The context reads that need a permission. Reads of a post answer for the
# types an extension may read, which needs no key for a public type.
POSTS = "none for a public post type, else `[capabilities] post_types`"
TERMS = KEYS["read_taxonomy"]
PROFILES = "`[users] profiles`"
READS = {
    "WP_User_Query": "`[users] queries` or `served`, and `profiles`",
    "comment_form": KEYS["comment_display"],
    "comments_template": KEYS["comment_display"],
    "count_user_posts": PROFILES,
    "get_author_posts_url": PROFILES,
    "get_avatar_url": PROFILES,
    "get_bloginfo": "none, but `[options] read` for `admin_email`",
    "get_object_taxonomies": "lists those of " + TERMS,
    "get_permalink": POSTS,
    "get_post": KEYS["other_post"],
    "get_post_custom_keys": KEYS["other_post"],
    "get_post_field": POSTS,
    "get_post_type_archive_link": POSTS,
    "get_post_type_object": POSTS,
    "get_post_types": "lists the public types and those of `[capabilities] post_types`",
    "get_taxonomies": "lists those of " + TERMS,
    "get_taxonomy": TERMS,
    "get_term": TERMS,
    "get_term_by": TERMS,
    "get_term_children": TERMS,
    "get_term_link": TERMS,
    "get_terms": TERMS,
    "get_the_author_meta": PROFILES + ", `logins` for the sign in name and the registration date, `[users] meta` for its own keys",
    "get_the_excerpt": POSTS,
    "get_the_password_form": POSTS,
    "get_the_terms": TERMS,
    "get_user_by": PROFILES + ", `logins` by sign in name, `[database] personal` by email address",
    "get_user_meta": "`[users] meta`, or `profiles` for a profile's key",
    "get_users": PROFILES + ", and `queries` or `served` for users beyond the authors of published posts",
    "hmac_sha256_salt": KEYS["salt_hmac"],
    "is_taxonomy_hierarchical": TERMS,
    "paginate_comments_links": KEYS["comment_display"],
    "taxonomy_exists": TERMS,
    "the_author_meta": PROFILES + ", `logins` for the sign in name and the registration date, `[users] meta` for its own keys",
    "the_title_attribute": POSTS,
    "user_can": KEYS["user_capabilities"],
    "wp_list_comments": KEYS["comment_display"],
    "wp_get_current_user": "none for the ID and roles, `[users] profiles` and `logins` for the rest, `own_email` for the address",
}

BOXES = "none, but `[admin] meta_boxes` while the editor saves meta boxes"
MARKS = {"comment_deletes", "comment_marks", "post_write"}
MARKED = KEYS["comment_marks"] + "; " + KEYS["post_write"]

# Calls whose keys depend on what they are given, said better by hand; the
# checks each reaches stand beside it, and a change of them is an error.
USER = "`[meta] keys`, or `[users] meta` for a user's"
WRITES = {"meta", "meta_read", "user_meta"}
SAID = {
    "admin add_settings_error": ({"option"}, "none for a group it registered, else `[capabilities] options`"),
    "admin register_setting": ({"option"}, "`[capabilities] options`"),
    "customize register_type_like": ({"admin_script"}, "none: core's templates are no script of its own"),
    "hooks chain": ({"hook"}, "none, but `[hooks] sensitive` for a sensitive hook"),
    "http host_approved": ({"host"}, "none"),
    "http host_pending": ({"dynamic_hosts", "host"}, "`[http] dynamic`"),
    "meta add": (WRITES, USER),
    "meta delete": (WRITES, USER),
    "meta get": (WRITES | {"post_type"}, "`[meta] keys` or `read`, or `[users] meta` for a user's"),
    "meta register": (WRITES, USER),
    "meta update": (WRITES, USER),
    "post_content the_content": ({"post_type"}, POSTS),
    "posts insert": (
        {"assign_taxonomy", "core_post", "meta", "other_post", "post_type", "post_write", "taxonomy"},
        "`[capabilities] post_types`, `core_posts` for a page in `activate` and `upgrade`, or `other_posts` for a type it did not register; "
        "`[meta] keys` and `[taxonomies] write` or `assign` for what the post carries; " + KEYS["post_write"],
    ),
    "query get_post": ({"post_type"}, POSTS),
    "query posts": (
        {"meta_read", "post_type", "read_taxonomy"},
        POSTS + "; `[meta] keys` or `read` and `[taxonomies] read` or `write` for what the query names",
    ),
    "headers request": ({"range", "read_header"}, "`[headers] read`; `Range` outside REST requests `[headers] range`"),
    "rewrite redirect_approved": ({"redirects_to"}, "none: false for a host not approved"),
    "comments spam": (MARKS, MARKED),
    "comments unspam": (MARKS, MARKED),
    "comments trash": (MARKS, MARKED + "; `trash` on a site without a trash also `[comments] delete`"),
    "comments untrash": (MARKS, MARKED),
    "admin add_meta_box": ({"meta_box"}, "`[admin] meta_boxes`"),
    "attachments thumbnail_id": ({"post_type"}, POSTS),
    "db query": ({"database", "scopes"}, "`[database] own`, `read` or `write`, and `personal` for personal data"),
    "main_query add_join": ({"database", "scopes"}, "`[database] own`, `read` or `write`"),
    "main_query add_where_children": ({"database", "post_type", "scopes"}, "`[database] own`, `read` or `write`; `[capabilities] post_types`"),
    "superglobals files": ({"meta_box"}, BOXES),
    "superglobals get": ({"meta_box"}, BOXES),
    "superglobals post": ({"meta_box"}, BOXES),
    "superglobals request": ({"meta_box"}, BOXES),
    "uploads sideload": (
        {"upload_handlers", "upload_sideload"},
        "`[uploads] sideload` and `folders`; `handle` with `visitors` where the person may not upload files",
    ),
}

# What a function asks for when it narrows the host call it makes, and the
# registrations an action takes too.
FUNCTIONS = {
    "context get": "the key of the read it names",
    "format wp_hash_scheme": KEYS["hash_scheme"],
    "hooks on_action": "`[hooks] actions`, or `sensitive` for a sensitive hook",
    "hooks on_filter": "`[hooks] filters`, or `sensitive` for a sensitive hook",
    "transients delete": "`[transients] names`",
    "transients delete_site": "`[transients] site`",
    "transients get": "`[transients] names`",
    "transients get_site": "`[transients] site`",
    "transients set": "`[transients] names`",
    "transients set_site": "`[transients] site`",
    "users add_user_meta": "`[users] meta`",
    "users delete_user_meta": "`[users] meta`",
    "users get_user_by_email": "`[users] profiles` and `[database] personal`",
    "users get_user_by_id": PROFILES,
    "users get_user_by_login": "`[users] profiles` and `logins`",
    "users get_user_by_slug": PROFILES,
    "users update_user_meta": "`[users] meta`",
    "wp wp_nonce_field": "none",
    "wp wp_referer_field": "none",
    "superglobals server": "none for `REQUEST_URI`, else `[request] client`",
}
WHEN = {
    "admin add_meta_box": "`init` or `add_meta_boxes`",
    "admin remove_meta_box": "`init` or `add_meta_boxes`",
    "block_patterns register": "`init`",
    "block_patterns unregister": "`init`",
    "block_patterns register_category": "`init`",
    "block_patterns unregister_category": "`init`",
    "db delta": "`activate`, `upgrade` or `uninstall`",
    "db drop": "`uninstall`",
}

FUNCTION = re.compile(r"^[ \t]*(?:pub(?:\([a-z]+\))? )?(?:const )?fn (\w+)", re.M)


def fail(why):
    sys.exit(f"sdk-permissions: {why}")


def block(text, start, pair="{}"):
    """The text from `start` to the end of the block it opens."""
    depth, at = 0, text.index(pair[0], start)
    for end in range(at, len(text)):
        depth += (text[end] == pair[0]) - (text[end] == pair[1])
        if depth == 0:
            return text[start : end + 1]
    fail(f"a block that does not end after {text[start:start + 60]!r}")


TOKEN = re.compile(r'//[^\n]*|r(#*)".*?"\1|"(?:\\.|[^"\\])*"|\'(?:\\.[^\']*|[^\'\\])\'', re.S)


def source(path):
    """A file's code: no comments, no tests, and no brackets in its strings."""
    text = TOKEN.sub(lambda t: "" if t[0].startswith("//") else re.sub(r"[{}()]", " ", t[0]), path.read_text())
    return text.split("#[cfg(test)]\nmod ")[0]


class Host:
    """The host's functions, the checks each reaches, and the linked calls."""

    def __init__(self):
        self.functions = {}
        files = {"": "calls.rs", "main_query": "calls/main_query.rs", "others": "calls/others.rs", "images": "images.rs"}
        for module, file in files.items():
            text = source(HOST / file)
            for found in FUNCTION.finditer(text):
                self.functions[module, found[1]] = block(text, found.start())
        self.calls = source(HOST / "calls.rs")
        self.linked = dict(self.links())

    def reached(self, module, code, seen):
        joined = re.sub(r"\s+", "", code)
        checks = set(re.findall(r"(?:grants|declared|\bg)\.([a-z_]+(?:\.[a-z_]+)?)", joined))
        # `if let Ok(..) = registering()` is a call made elsewhere as well.
        init = "registering()" in joined.replace("ifletOk(registered)=state.registering()", "")
        named = re.findall(r"(?:(\w+)::|(\bstate\s*\.\s*)|(?<![.\w]))(\w+)\(", code)
        named += [("", "", name) for name in re.findall(r"charged\(cx\.data_mut\(\), (\w+)\)", code)]
        for path, _, name in named:
            key = (path if (path, name) in self.functions else module, name)
            if path in ("self", "super", "") and key not in self.functions:
                key = ("", name)
            if path not in ("", "self", "super") and key[0] != path:
                continue
            if key in self.functions and key not in seen:
                seen.add(key)
                more, first = self.reached(key[0], self.functions[key], seen)
                checks |= more
                init |= first
        return checks, init

    def links(self):
        for table in re.finditer(r"interface!\(linker, \"([\w-]+)\", \d+, ", self.calls):
            body = block(self.calls, table.end())
            for entry in re.split(r"\n\s+func_\w+ ", body)[1:]:
                name = re.match(r'"([\w-]+)" => ', entry)
                call = f"{table[1]} {name[1]}".replace("-", "_")
                yield call, self.reached("", entry[name.end() :], set())

    def needs(self, call):
        """The permission of a linked call, and whether `init` alone makes it."""
        if call not in self.linked:
            fail(f"{call} is not linked by the host")
        checks, init = self.linked[call]
        checks = checks - NOTHING
        if call in SAID:
            expected, words = SAID[call]
            if checks != expected:
                fail(f"{call} now asks for {sorted(checks)}: say it again in SAID")
            return words, init
        unknown = checks - KEYS.keys()
        if unknown:
            fail(f"{call} asks for {sorted(unknown)}, which KEYS does not name")
        return "; ".join(KEYS[check] for check in sorted(checks)) or "none", init


def context_reads(host):
    """Every name `context.get` serves, checked against READS."""
    arms = re.findall(r'((?:"\w+"\s*\|?\s*)+)(?:if [^=]*)?=>', host.functions["", "read_grants"])
    asked = {name for arm in arms for name in re.findall(r'"(\w+)"', arm)}
    if asked - READS.keys():
        fail(f"READS does not name {sorted(asked - READS.keys())}")
    listed = re.search(r"const UNGRANTED: &\[&str\] = &\[(.*?)\];", host.calls, re.S)
    free = set(re.findall(r'"(\w+)"', listed[1]))
    own = set(re.findall(r'\("(\w+)"', host.functions["", "context_get"] + host.functions["", "context_value"]))
    return free | own | asked | READS.keys()


class Sdk:
    """The SDK's public functions, and the host calls each makes."""

    def __init__(self, host):
        self.host, self.modules, self.reads = host, {}, context_reads(host)
        text = source(SDK / "api.rs")
        for found in re.finditer(r"^pub mod (\w+) \{", text, re.M):
            self.modules[found[1]] = block(text, found.start())
        for path in sorted(SDK.glob("*.rs")) + sorted((SDK / "api").glob("*.rs")):
            if path.stem not in ("api", "guest", "lib", "sys", "test", "tests", "value"):
                self.modules[path.stem] = source(path)

    def functions(self, module):
        """Name, code and whether it is public, methods as `Type::name`."""
        text = self.modules[module]
        impls = [(m.start(), m.start() + len(block(text, m.start())), m[1]) for m in re.finditer(r"^ *impl(?:<[^>]*>)? (\w+)[^{\n]*\{", text, re.M)]
        for made in re.finditer(r"^ *(\w+)! \{", text, re.M):
            template = re.search(r"macro_rules! " + made[1] + r" \{", text)
            if not template:
                continue
            body = block(text, template.start())
            for name in re.findall(r"\b([a-z]\w*)(?=\s*(?:,|=>|\}))", block(text, made.start())):
                yield name, body[body.index("pub fn") :], True
        for found in FUNCTION.finditer(text):
            owner = next((name + "::" for start, end, name in impls if start < found.start() < end), "")
            yield owner + found[1], block(text, found.start()), found[0].lstrip().startswith("pub fn")

    def calls(self, module, code, seen):
        """The host calls `code` makes, through the SDK's own functions too."""
        text = self.modules[module]
        alias = {m[2] or "wit": m[1] for m in re.finditer(r"use crate::sys::(\w+)(?:::\{self)? as (\w+)", text)}
        found = {f"{alias[a]} {name}" for a, name in re.findall(r"\b(\w+)::(\w+)\(", code) if a in alias}
        found |= {f"{a} {name}" for a, name in re.findall(r"crate::sys::(\w+)::(\w+)\(", code)}
        strings = re.findall(r'"(\w+)"', code)
        if re.search(r"context::get\(|\btext\(|\bget\(", code):
            found |= {f"context.get {name}" for name in strings if name in self.reads}
        local = {name.split("::")[-1]: body for name, body, _ in self.functions(module)}
        code = re.sub(r"\bself\s*\.\s*", "", code)
        for path, name in re.findall(r"(?:\b(\w+)::|(?<![.:\w]))(\w+)\(", code):
            target = module if path in ("", "self", "Self", "super") else path
            if target not in self.modules:
                continue
            bodies = local if target == module else {n: b for n, b, _ in self.functions(target)}
            body = bodies.get(name)
            if body and (target, name) not in seen and (target, name) != ("context", "get"):
                seen.add((target, name))
                found |= self.calls(target, body, seen)
        return found

    def rows(self, module):
        for name, code, public in self.functions(module):
            if not public:
                continue
            made = self.calls(module, code, {(module, name)})
            words, init = [], False
            for call in sorted(made):
                if call.startswith("context.get "):
                    need, first = READS.get(call.split()[1], "none"), False
                elif call.startswith("context "):
                    need, first = "none", False
                else:
                    need, first = self.host.needs(call)
                init |= first
                if need != "none" and need not in words:
                    words.append(need)
            call = f"{module} {name}"
            when = WHEN.get(call, "`init`" if init else "")
            yield name, FUNCTIONS.get(call, "; ".join(words) or "none"), when


def open_options():
    """The options every extension reads, from the host's own list."""
    grants = (ROOT / "crates/hyscribe-ext/src/grants.rs").read_text()
    return re.findall(r'"(\w+)"', block(grants, grants.index("const OPEN_OPTIONS") + 30, "[]").split("=")[-1])


def page():
    sdk = Sdk(Host())
    out = [
        "# The permission each SDK call needs",
        "",
        "This page is written by `scripts/sdk-permissions.py` from the SDK's source and the host's checks. Do not edit it: change the script or the code and run it again.",
        "",
        "Each function of `hyscribe_sdk` stands here with the keys of `hyscribe.ext.toml` it needs, which [Plugins and themes](../EXTENSIONS.md#manifest) describes. Keys separated by `;` are each asked for when the call touches what they name.",
        "",
        "- A call the manifest has no key for answers `SdkError::Denied`. An `init` that returns that error refuses the package. A key the administrator refused is withheld instead: a registration is left out and `init` goes on, any other call answers `Denied`",
        "- A key is not always enough: a call that acts for a person also checks what that person may do. The function's own documentation says so",
        "- [Some options](#options) are read by every extension without a key",
        "- `[capabilities] post_writes` is asked for in a request alone (a REST route, a page, an hs-admin screen), not in `activate`, `upgrade` and the other actions of the Plugins screen, nor in a cron event",
        "- `Only in` names where a call is taken when it is not taken everywhere: `init` for a registration, or an export of the plugin",
        "- With `[init] reads`, `init` may also call `transients::get` and run a `SELECT` on the extension's own tables",
        "- `template`, `theme` and `customize` are a classic theme's, built with the SDK's `theme` feature",
    ]
    for module in sorted(sdk.modules):
        rows = list(sdk.rows(module))
        if not rows:
            continue
        out += ["", f"## `{module}`", ""]
        free = [f"`{name}`" for name, need, when in rows if need == "none" and not when]
        rows = [row for row in rows if row[1] != "none" or row[2]]
        if free:
            out += ["No key: " + ", ".join(free) + "."] + [""] * bool(rows)
        if rows:
            out += ["| Call | Manifest key | Only in |", "| --- | --- | --- |"]
            out += [f"| `{name}` | {need} | {when} |".replace("|  |", "| |") for name, need, when in rows]
        if module == "options":
            names = ", ".join(f"`{name}`" for name in open_options())
            out += ["", f"Read without a key, as every page of a site shows them: {names}."]
    return "\n".join(out) + "\n"


def main():
    text = page()
    if sys.argv[1:] == ["--check"]:
        if not PAGE.is_file() or PAGE.read_text() != text:
            fail(f"{PAGE.relative_to(ROOT)} is out of date: run scripts/sdk-permissions.py")
        return
    if sys.argv[1:]:
        fail("takes --check or nothing")
    PAGE.write_text(text)


main()
