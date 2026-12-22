# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Run by reference/plugins/private-comments-golden.sh: prints what a page
# shows of comments, the text between each pair of MARKS in the page's
# order, pair by pair. `marks()` of
# crates/hyscribe-http/src/tests/private_comments.rs does the same to
# HyScribe's page.
import sys

MARKS = [
    (' id="comment-', '"'),
    (" id='comment-", "'"),
    (' id="li-comment-', '"'),
    ("<ul class='subsubsub'>", "</ul>"),
    ('<span class="displaying-num">', "</span>"),
    ('<li class="comment-count">', "</li>"),
    ('<span class="ab-label awaiting-mod', "</span>"),
    ('<span class="awaiting-mod', "</span></span>"),
    ('<span class="comment-count-', "</span>"),
]

page = open(sys.argv[1], encoding="utf-8").read()
for start, end in MARKS:
    for rest in page.split(start)[1:]:
        print(start + rest.split(end)[0])
