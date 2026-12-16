# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Run by reference/rewrite/pages-golden.sh: reads the page PHP answered
# from the file named by its argument and prints its SHA-256 without the
# RSD link, which the golden script takes out as reference/pages/ttd-body.py
# does (HyScribe sends no RSD tag, and the Rust test compares hashes of
# as_wordpress's page). A page with no body, as a redirect's, prints nothing.
import hashlib
import re
import sys

page = re.sub(rb"<link rel=\"EditURI\"[^\n]*?/>\n", b"", open(sys.argv[1], "rb").read())
# No users sitemap: HyScribe keeps authors out of it (docs/SECURITY_MODEL.md),
# and the Rust test takes the two entries out of PHP's page the same way.
for users in (
    b"<sitemap><loc>http://127.0.0.1:8081/?sitemap=users&amp;paged=1</loc></sitemap>",
    b"<sitemap><loc>http://127.0.0.1:8081/wp-sitemap-users-1.xml</loc></sitemap>",
):
    page = page.replace(users, b"")
print(hashlib.sha256(page).hexdigest() if page else "")
