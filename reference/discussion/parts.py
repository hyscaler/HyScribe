# SPDX-License-Identifier: AGPL-3.0-or-later
#
# What reference/discussion/golden.sh keeps of an answer, a line each: the
# comment feed's link, the blocks of comments and what follows them, the parts of a feed
# that count comments, the embed's comments button, the posts list's counts
# and an error's message.
import re
import sys

text = sys.stdin.buffer.read().decode()
kept = []
for part in (
    r"<link rel=\"alternate\"[^>]*Comments Feed\"[^>]*>",
    r"<div[^>]*wp-block-(?:post-)?comments[\s\S]*?(?=</main>)",
    r"<comments>.*?</comments>",
    r"<wfw:commentRss>.*?</wfw:commentRss>",
    r"<slash:comments>.*?</slash:comments>",
    r"<link rel=\"replies\"[^>]*>",
    r"<thr:total>.*?</thr:total>",
    r"<link rel=\"alternate\" type=\"text/html\"[^>]*>",
    r"<div class=\"wp-embed-comments\">[\s\S]*?</div>",
    r"<div class=\"post-com-count-wrapper\">[\s\S]*?</div>",
    r"<div class=\"wp-die-message\">[\s\S]*?</div>",
):
    kept += re.findall(part, text)
sys.stdout.write("\n".join(kept))
