# SPDX-License-Identifier: AGPL-3.0-or-later
#
# What reference/password-required/golden.sh keeps of a page, a part a line:
# a page's main element, an embed's class and excerpt, a feed's texts and
# replies, and in the admin the rows' classes, the counts and the excerpts.
import re
import sys

text = sys.stdin.buffer.read().decode()
kept = []
for part in (
    r"<main[\s\S]*?</main>",
    r"<div class=\"wp-embed [^>]*>",
    r"<div class=\"wp-embed-excerpt\">[\s\S]*?</div>",
    r"<description>[\s\S]*?</description>",
    r"<content:encoded>[\s\S]*?</content:encoded>",
    r"<summary[\s\S]*?</summary>",
    r"<content [\s\S]*?</content>",
    r"<tr id=[^>]*>",
    r"<div class=\"post-com-count-wrapper\">[\s\S]*?</div>",
    r"<span class=\"protected-post-excerpt\">[\s\S]*?</span>",
    r"<blockquote><p>[\s\S]*?</p>",
):
    kept += re.findall(part, text)
sys.stdout.write("\n".join(kept))
