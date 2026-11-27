# Regenerates assets/icon.png from the source artwork:
#   uv run --with pillow --with numpy --with scipy python assets/make_icons.py <source.jpg> <outdir>
#   npx tauri icon <outdir>/icon.png   # then the app icon set

import sys, numpy as np
from PIL import Image, ImageFilter
from scipy import ndimage as nd
src, out = sys.argv[1], sys.argv[2]
im = Image.open(src).convert('RGB')
im = im.filter(ImageFilter.MedianFilter(3))  # knock down JPEG noise before resampling
a = np.asarray(im).astype(int)
mx, mn = a.max(2), a.min(2)

# app icon: shape = everything that isn't the baked-in checkerboard
inside = ~((mn > 185) & (mx - mn < 22))
inside = nd.binary_opening(inside, iterations=3)
lab, _ = nd.label(inside); inside = lab == np.bincount(lab.ravel())[1:].argmax() + 1
inside = nd.binary_fill_holes(inside)
inside = nd.binary_erosion(inside, iterations=4)  # drop the light fringe at the edge
alpha = np.asarray(Image.fromarray((inside*255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(3)))
alpha = np.clip((alpha.astype(float) - 128) * 4 + 128, 0, 255).astype(np.uint8)
ys, xs = np.where(inside); y0, y1, x0, x1 = ys.min(), ys.max()+1, xs.min(), xs.max()+1
rgba = np.dstack([a, alpha]).astype(np.uint8)[y0:y1, x0:x1]
h, w = rgba.shape[:2]
side = round(max(h, w) * 1024 / 896)  # same 64px margin as the old icon.svg
canvas = Image.new('RGBA', (side, side))
canvas.paste(Image.fromarray(rgba), ((side-w)//2, (side-h)//2))
canvas.resize((1024, 1024), Image.LANCZOS).save(f'{out}/icon.png')
