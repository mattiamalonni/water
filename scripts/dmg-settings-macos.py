# dmgbuild settings for the Water installer disk image.
# Used by scripts/release-macos.sh:  dmgbuild -s scripts/dmg-settings-macos.py -D app=... -D background=... -D icon=...
import os

app_path = defines.get("app", "Water.app")  # noqa: F821 (provided by dmgbuild)
app_name = os.path.basename(app_path)

format = "UDZO"
filesystem = "HFS+"
files = [app_path]
symlinks = {"Applications": "/Applications"}

# Volume icon: the app's own droplet.
icon = defines.get("icon")  # noqa: F821
# Background drawn by `water --write-dmg-background` (an @2x file next to it is used on retina).
background = defines["background"]  # noqa: F821

# Plain Finder window: no toolbar, sidebar, path or status bar.
show_status_bar = False
show_tab_view = False
show_toolbar = False
show_pathbar = False
show_sidebar = False
default_view = "icon-view"
# 660x400 of artwork + 28 for the title bar.
window_rect = ((200, 120), (660, 428))

# Two big icons, placed to line up with the arrow in the background.
arrange_by = None
icon_size = 128
text_size = 13
icon_locations = {
    app_name: (170, 215),
    "Applications": (490, 215),
}
