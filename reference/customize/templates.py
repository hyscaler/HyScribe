#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Cuts the static JavaScript templates of the Customizer (panels, sections,
# controls, notifications and the theme details view) out of a page
# reference/customize/golden.sh kept, as PHP printed them, with the site
# title of the site icon's template as %title%, the Menus panel's screen
# options as %menu_columns% and %menu_nonce%, the locations of a menu as
# %menu_locations%, the kinds of items to add as %menu_items%, the number of
# the date control made for its template as %last_control% and the places of a
# theme's own types as %own_panels%, %own_sections% and %own_controls%:
#   python3 reference/customize/templates.py target/pages/customize/1.html \
#     > crates/hyscribe-admin/src/customize/templates.html
import sys

page = open(sys.argv[1], encoding="utf-8").read()
start_mark = '<div id="customize-preview" class="wp-full-overlay-main"></div>\n'
end_mark = '\t<script id="heartbeat-js-extra">'
start = page.index(start_mark) + len(start_mark)
end = page.index(end_mark)
text = page[start:end]


def cut(text, before, after, slot):
    assert text.count(before) == 1
    start = text.index(before) + len(before)
    return text[:start] + slot + text[text.index(after, start):]


text = cut(text, "<# print( '", "' ) #>", "%title%")
text = cut(text, "<legend>Show advanced menu properties</legend>\n\t\t", "\t\t</fieldset>", "%menu_columns%")
text = cut(text, 'name="screenoptionnonce" value="', '"', "%menu_nonce%")
text = cut(text, 'id="tmpl-customize-control-nav_menu_locations-content">\n\t\t\t\t\t', "</script>", "%menu_locations%")
text = cut(text, 'id="custom-menu-item-submit">\n\t\t\t\t\t\t<span class="spinner"></span>\n\t\t\t\t\t</span>\n\t\t\t\t</p>\n\t\t\t</div>\n\t\t</div>\n', '\t\t\t\t</div><!-- #available-menu-items -->', "%menu_items%")
text = cut(text, '"instanceNumber":', ",", "%last_control%")
# What a theme's own types print stands before what core prints after it.
for after, slot in (
    ("tmpl-customize-panel-nav_menus-content", "%own_panels%"),
    ("tmpl-customize-control-color-content", "%own_sections%"),
    ("tmpl-customize-control-nav_menu-content", "%own_controls%"),
):
    mark = '\t\t<script type="text/html" id="' + after + '">'
    assert text.count(mark) == 1
    text = text.replace(mark, slot + mark)
sys.stdout.write(text)

# The header image control's two templates come after the media templates
# on a page whose theme has a custom header (the c48tt1head variant):
#   python3 reference/customize/templates.py --header target/pages/customize/7.html \
#     > crates/hyscribe-admin/src/customize/header-templates.html
