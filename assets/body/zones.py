# Body zones of assets/body/male.png: 0 none, 1 head, 2 torso, 3 right arm, 4 left arm,
# 5 right leg, 6 left leg (the character's sides: its right is the viewer's left).
import sys
from PIL import Image
import numpy as np
from scipy import ndimage as nd
src, out, prev = sys.argv[1:4]
img = np.array(Image.open(src))
a = img[..., 3]
m = nd.binary_fill_holes(nd.binary_closing(a > 20, iterations=3))
H, W = m.shape
cx = 159.5
z = np.zeros((H, W), np.uint8)
yy, xx = np.mgrid[0:H, 0:W]
z[m] = 2
z[m & (yy < 122)] = 1
# Arms: below the armpit they are separate blobs; above, beyond a slanted shoulder line.
lab, n = nd.label(m & (yy >= 296))
for i in range(1, n + 1):
    xs = xx[lab == i]
    c = xs.mean()
    if c < 60: z[lab == i] = 3
    elif c > 260: z[lab == i] = 4
sh = 100 - (yy - 150) * (14 / 150)  # x of the shoulder line, 100 at y 150 .. 86 at y 300
band = m & (yy >= 122) & (yy < 300)
z[band & (xx < sh)] = 3
z[band & (xx > 2 * cx - sh)] = 4
# Legs: below a V from the hip joints down to the crotch.
legs = m & (z == 2) & (yy > 470 - 0.6 * np.abs(xx - cx))
z[legs & (xx < cx)] = 5
z[legs & (xx >= cx)] = 6
# Every visible pixel gets the zone of its nearest labeled pixel.
_, (iy, ix) = nd.distance_transform_edt(z == 0, return_indices=True)
full = z[iy, ix]
# Zones cover the whole silhouette (gaps included, for hovering) and every visible pixel.
full[(a == 0) & ~nd.binary_dilation(m, iterations=2)] = 0
Image.fromarray(full, 'L').save(out, optimize=True)
pal = np.array([[0,0,0],[255,80,80],[80,200,255],[255,200,60],[120,255,120],[200,120,255],[255,140,200]],np.uint8)
Image.fromarray(pal[full]).save(prev)
print(np.bincount(full.ravel(), minlength=7))
