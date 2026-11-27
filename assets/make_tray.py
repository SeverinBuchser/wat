# Renders src-tauri/icons/tray.png (the "wat" menu bar icon) in bold SF Rounded:
#   uv run --with pillow python assets/make_tray.py src-tauri/icons
import sys
from PIL import Image, ImageDraw, ImageFont
out = sys.argv[1]
f = ImageFont.truetype('/System/Library/Fonts/SFNSRounded.ttf', 400)
f.set_variation_by_axes([400, 700])  # GRAD default, Weight bold
im = Image.new('L', (1400, 600)); ImageDraw.Draw(im).text((50, 50), 'wat', font=f, fill=255)
box = im.getbbox(); im = im.crop(box)
H, TEXT = 64, 40  # macOS scales the whole image to the bar height; the padding sets the text size
W = round(im.width * TEXT / im.height)
im = im.resize((W, TEXT), Image.LANCZOS)
t = Image.new('RGBA', (W, H), (0, 0, 0, 0)); t.paste((0, 0, 0, 255), (0, (H - TEXT) // 2), im); t.save(f'{out}/tray.png')
