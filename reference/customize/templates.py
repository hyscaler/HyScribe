#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Cuts the static JavaScript templates of the Customizer (panels, sections,
# controls, notifications and the theme details view) out of a page
# reference/customize/golden.sh kept, as PHP printed them, with the site
# title of the site icon's template as %title%:
#   python3 reference/customize/templates.py target/pages/customize/1.html \
#     > crates/hyscribe-admin/src/customize/templates.html
import sys

page = open(sys.argv[1], encoding="utf-8").read()
start_mark = '<div id="customize-preview" class="wp-full-overlay-main"></div>\n'
end_mark = '\t</script>\n\t<script id="wp-hooks-js"'
start = page.index(start_mark) + len(start_mark)
end = page.index(end_mark) + len('\t</script>\n')
text = page[start:end]
title = "<# print( 'HyScribe Default Install' ) #>"
assert text.count(title) == 1
sys.stdout.write(text.replace(title, "<# print( '%title%' ) #>"))

# The header image control's two templates come after the media templates
# on a page whose theme has a custom header (the c48tt1head variant):
#   python3 reference/customize/templates.py --header target/pages/customize/7.html \
#     > crates/hyscribe-admin/src/customize/header-templates.html
