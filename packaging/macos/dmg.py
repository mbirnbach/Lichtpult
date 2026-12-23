# How the window of the disk image looks. Used by dmg.sh through dmgbuild.
app = "target/Lichtwerk.app"
files = [app]
symlinks = {"Applications": "/Applications"}
icon = "assets/Lichtwerk.icns"
# dmgbuild also takes background@2x.png for sharp screens. Finder writes the names
# in black or white, depending on the Mac, so there are lighter plates behind them.
background = "packaging/macos/background.png"
format = "ULMO"
window_rect = ((240, 180), (768, 540))  # 512 and the title bar
default_view = "icon-view"
show_status_bar = show_tab_view = show_toolbar = show_pathbar = show_sidebar = False
icon_size = 128
text_size = 13
icon_locations = {"Lichtwerk.app": (200, 274), "Applications": (569, 274)}
