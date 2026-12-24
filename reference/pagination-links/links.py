# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Run by reference/pagination-links/golden.sh: reads the page PHP answered
# from the file named by its argument and prints the addresses of its page
# links, one a line: every anchor whose class holds `page-numbers` or
# `wp-block-query-pagination` and the `canonical`, `next` and `prev` link
# tags, in the order the page has them. The Rust test reads a page the
# same way (crates/hyscribe-http/src/tests/pagination_links.rs).
import re
import sys

page = open(sys.argv[1], "rb").read().decode("utf-8", "replace")
out = []
for tag in re.finditer(r"<(a|link)\b[^>]*>", page):
    text = tag.group(0)
    href = re.search(r'\bhref="([^"]*)"', text)
    if not href:
        continue
    if tag.group(1) == "a":
        cls = re.search(r'\bclass="([^"]*)"', text)
        if cls and ("page-numbers" in cls.group(1) or "wp-block-query-pagination" in cls.group(1)):
            out.append(href.group(1))
    else:
        rel = re.search(r'\brel="([^"]*)"', text)
        if rel and rel.group(1) in ("canonical", "next", "prev"):
            out.append(rel.group(1) + " " + href.group(1))
print("\n".join(out))
