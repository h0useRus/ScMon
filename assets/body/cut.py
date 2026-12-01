# Cuts the biometrics figure out of its backdrop: python cut.py source.png male.png
# (then python zones.py male.png male_zones.png preview.png). Needs Pillow, numpy, scipy.
import sys
from PIL import Image
import numpy as np
src, out = sys.argv[1], sys.argv[2]
a = np.array(Image.open(src).convert('RGB')).astype(float)
edge = np.concatenate([a[:, :12], a[:, -12:]], axis=1)
bg = np.median(edge, axis=1)[:, None, :]
fg = (a - bg).clip(0)               # glow over the backdrop (additive)
fg[895:, :30] = 0                   # stray mark in the corner
fg[fg.max(2) < 6] = 0               # backdrop noise
al = fg.max(2) / 255.0
rgb = np.where(al[..., None] > 0, fg / np.maximum(al[..., None], 1e-6), 0).clip(0, 255)
img = np.dstack([rgb, al * 255]).round().astype(np.uint8)
ys, xs = np.where(img[..., 3] > 8)
m = 4
img = img[max(ys.min()-m,0):ys.max()+m+1, max(xs.min()-m,0):xs.max()+m+1]
Image.fromarray(img, 'RGBA').save(out, optimize=True)
print(img.shape)
