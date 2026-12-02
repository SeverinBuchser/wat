# Renders the "wat" menu bar icons in SF Rounded, weight 600, into crates/wat/icons:
#   uv run --with pillow python assets/make_tray.py crates/wat/icons
# - tray.png: macOS, black on a 64px canvas. macOS scales the whole image to the bar height and
#   tints it as a template, so the padding sets the text size.
# - tray-linux-white.png and tray-linux-black.png: Linux, at real pixels. The panel doesn't tint
#   them, so the user picks one with `menu_bar_icon` in config.toml.
# The text is half the canvas height on both, so the icon looks the same.
import sys
from PIL import Image, ImageDraw, ImageFont
out = sys.argv[1]
f = ImageFont.truetype('/System/Library/Fonts/SFNSRounded.ttf', 400)
f.set_variation_by_axes([400, 600])  # GRAD default, Weight semibold
im = Image.new('L', (1400, 600)); ImageDraw.Draw(im).text((50, 50), 'wat', font=f, fill=255)
im = im.crop(im.getbbox())

def tray(name, height, colour):
    text = height // 2
    w = round(im.width * text / im.height)
    glyphs = im.resize((w, text), Image.LANCZOS)
    t = Image.new('RGBA', (w, height), (0, 0, 0, 0))
    t.paste(colour + (255,), (0, (height - text) // 2), glyphs)
    t.save(f'{out}/{name}')

tray('tray.png', 64, (0, 0, 0))
# 16px, the icon height of GNOME's AppIndicator extension. Under 1.5:1 it is drawn at that height.
tray('tray-linux-white.png', 16, (255, 255, 255))
tray('tray-linux-black.png', 16, (0, 0, 0))
