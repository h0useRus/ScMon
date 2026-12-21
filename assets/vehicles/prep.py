"""Ship top views for ScCoPilot from the sccraftlab.com hologram images (one colour, all the
detail in the alpha): cropped to the ship, nose up, at most SIDE px, kept as the alpha alone in
32 levels (a grey PNG the app tints), plus names.tsv (display name -> image) from the site's list.

    python assets/vehicles/prep.py

The sources are the PNGs next to this script and image_urls.json (the site's image list); the
output goes to crates/sccopilot/assets/ships, embedded in ScCoPilot by its build.rs.
"""
import json, os, sys
import numpy as np
from PIL import Image

here = os.path.dirname(os.path.abspath(__file__))
src, urls, side = here, os.path.join(here, "image_urls.json"), 512
dst = os.path.join(here, "..", "..", "crates", "sccopilot", "assets", "ships")
os.makedirs(dst, exist_ok=True)
total = 0
for f in sorted(os.listdir(src)):
    if not f.endswith(".png"):
        continue
    im = np.array(Image.open(os.path.join(src, f)).convert("RGBA"))
    ys, xs = np.nonzero(im[:, :, 3] > 8)
    im = np.rot90(im[ys.min():ys.max() + 1, xs.min():xs.max() + 1], -1)
    im = Image.fromarray(np.ascontiguousarray(im), "RGBA")
    k = min(1.0, side / max(im.size))
    im = im.resize((max(1, round(im.width * k)), max(1, round(im.height * k))), Image.LANCZOS)
    a = np.asarray(im)[:, :, 3].astype(np.float32)
    a = (np.round(a / 255 * 31) * (255 / 31)).astype(np.uint8)
    out = os.path.join(dst, f)
    Image.fromarray(a, "L").save(out, optimize=True)
    total += os.path.getsize(out)
d = json.load(open(urls, encoding="utf-8"))
rows = []
for k, names in d.items():
    stem = k.rsplit("/", 1)[-1].removesuffix(".png")
    if os.path.exists(os.path.join(dst, stem + ".png")):
        rows += [f"{n}\t{stem}" for n in names]
open(os.path.join(dst, "names.tsv"), "w", encoding="utf-8", newline="\n").write(
    "# Display name (as the site lists it) <TAB> image\n" + "\n".join(sorted(set(rows))) + "\n")
print(sum(f.endswith(".png") for f in os.listdir(dst)), "images", total // 1024, "KiB", len(rows), "names")
