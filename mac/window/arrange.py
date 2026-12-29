"""Writes the file in which the Finder keeps how a window looks: arrange.py <opened disk image> <result>.
Needs `pip install ds_store mac_alias`. Only draw.sh runs this, when the design changes."""
import sys
from ds_store import DSStore
from mac_alias import Alias

volume, result = sys.argv[1:]
window = {
    "ShowStatusBar": False, "ShowToolbar": False, "ShowTabView": False, "ShowPathbar": False, "ShowSidebar": False,
    "ContainerShowSidebar": False, "WindowBounds": "{{240, 160}, {660, 502}}",  # 32 of it is the title bar
}
icons = {
    "viewOptionsVersion": 1, "arrangeBy": "none", "iconSize": 104.0, "textSize": 13.0, "labelOnBottom": True,
    "gridOffsetX": 0.0, "gridOffsetY": 0.0, "gridSpacing": 100.0, "showIconPreview": False, "showItemInfo": False,
    "scrollPositionX": 0.0, "scrollPositionY": 0.0, "backgroundType": 2,
    "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
    "backgroundImageAlias": Alias.for_file(volume + "/.background/window.tiff").to_bytes(),
}
with DSStore.open(result, "w+") as store:
    store["."]["bwsp"] = window
    store["."]["icvp"] = icons
    store["."]["vSrn"] = ("long", 1)
    store["Abrakeydabra.app"]["Iloc"] = (180, 122)
    store["Applications"]["Iloc"] = (480, 122)
