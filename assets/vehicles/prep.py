"""Ship views (top, side, front) for ScCoPilot from Hullprint's holograms (hullprint/, grey,
see-through) and top views from sccraftlab.com's for the vehicles Hullprint has none of (the PNGs here: one colour, all the
detail in the alpha, nose left): cropped to the ship and kept as one brightness (a grey WebP the
app tints), plus names.tsv (display name -> image) and info.tsv (role, career, size, crew and the
dimensions that agree with the model's shape).

    python assets/vehicles/prep.py            (needs numpy and Pillow)

The output goes to crates/scmon/assets/ships, embedded in ScMon by its build.rs.
"""
import itertools, json, math, os
import numpy as np
from PIL import Image

here = os.path.dirname(os.path.abspath(__file__))
hull = os.path.join(here, "hullprint")
dst = os.path.join(here, "..", "..", "crates", "scmon", "assets", "ships")
# sccraftlab's image names that Hullprint calls differently.
OTHER = {"aegs_hammerhead_gs": "aegs_hammerhead", "anvl_pisces": "anvl_c8_pisces",
         "grin_mxc": "grin_mdc", "krig_l22_alpha_wolf": "krig_l22_alphawolf"}


def crop(im):
    ys, xs = np.nonzero(im[:, :, 3] > 8)
    return im[ys.min():ys.max() + 1, xs.min():xs.max() + 1].astype(np.float32)


def hologram(path):
    """The shading stretched over the whole range: the renders are all of middle greys."""
    im = crop(np.array(Image.open(path).convert("RGBA")))
    grey, alpha = im[:, :, :3].mean(2), im[:, :, 3] / 255
    solid = alpha > 0.5
    lo, hi = np.percentile(grey[solid], [2, 98])
    v = np.clip((grey - lo) / max(hi - lo, 1), 0, 1)
    return (0.22 + 0.78 * v ** 1.2) * np.clip(alpha / np.median(alpha[solid]), 0, 1)


def flat(path):
    return np.rot90(crop(np.array(Image.open(path).convert("RGBA")))[:, :, 3] / 255, -1)


def save(images, folder):
    os.makedirs(folder, exist_ok=True)
    for f in os.listdir(folder):
        if f.endswith((".png", ".webp")):
            os.remove(os.path.join(folder, f))
    total = 0
    for stem, v in images.items():
        im = Image.fromarray((v * 255).round().astype(np.uint8), "L")
        im.thumbnail((512, 512), Image.LANCZOS)
        out = os.path.join(folder, stem + ".webp")
        im.save(out, quality=80, method=6)
        total += os.path.getsize(out)
    print(len(images), os.path.basename(os.path.normpath(folder)), total // 1024, "KiB")


def views(view):
    folder = os.path.join(hull, view)
    return {f[:-5].lower(): hologram(os.path.join(folder, f)) for f in os.listdir(folder) if f.endswith(".webp")}


# In another order, by hand: length, width, height as places in the list's own.
ORDER = {"DRAK_Caterpillar": (2, 1, 0), "DRAK_Golem_OX": (1, 0, 2), "ORIG_X1_Force": (1, 0, 2)}


def dimensions(name, ship, top, side, shared):
    """Length, width, height; None for each one the model's shape contradicts. The list has some
    in another order, and boxes of a whole size class in place of a vehicle's own."""
    if ship["ground"] or min(ship["dims"]) <= 0:
        return [None] * 3
    wide, high = top.shape[1] / top.shape[0], side.shape[0] / side.shape[1]
    off = lambda d: (abs(math.log(d[1] / d[0] / wide)), abs(math.log(d[2] / d[0] / high)))
    fits = lambda d: sum(o <= 0.35 for o in off(d))
    own = tuple(ship["dims"])
    best = max(itertools.permutations(own), key=lambda d: (fits(d), -sum(off(d))))
    # Another order only if it fits altogether: folded wings or legs spoil a single measure.
    if name in ORDER:
        best = tuple(own[i] for i in ORDER[name])
    elif fits(own) == 2 or fits(best) < 2 or name == "MISC_Freelancer_MAX":
        best = own
    ok = [o <= 0.35 for o in off(best)]
    if not any(ok) or (not all(ok) and len(shared[own]) > 1):
        return [None] * 3
    return [best[0]] + [d if o else None for d, o in zip(best[1:], ok)]


images, sides, fronts = views("top"), views("side"), views("front")
for f in os.listdir(here):
    if f.endswith(".png") and f[:-4] not in images:
        images[f[:-4]] = flat(os.path.join(here, f))
save(images, dst)
save(sides, os.path.join(dst, "side"))
save(fronts, os.path.join(dst, "front"))

ships = json.load(open(os.path.join(hull, "ships.json"), encoding="utf-8"))["ships"]
shared = {}
for s in ships.values():
    shared.setdefault(tuple(s["dims"]), set()).add(s["family"])
rows, none, part = [], [], []
for i, s in sorted(ships.items(), key=lambda x: x[0].lower()):
    d = dimensions(i, s, images[i.lower()], sides[i.lower()], shared)
    if not s["ground"] and None in d:
        (none if d[0] is None else part).append(i)
    rows.append([i.lower(), s["role"], s["career"], s["size"], s["crew"]] + ["" if x is None else f"{x:.1f}".removesuffix(".0") for x in d])
# Those Hullprint has none of: facts without images.
lacking = [l.rstrip("\n").split("\t") for l in open(os.path.join(here, "more.tsv"), encoding="utf-8") if not l.startswith("#")]
lacking = [r for r in lacking if r[0].lower() not in images]
rows = sorted(rows + [[r[0].lower()] + r[2:] for r in lacking], key=lambda r: r[0])
with open(os.path.join(dst, "info.tsv"), "w", encoding="utf-8", newline="\n") as f:
    f.write("# Image <TAB> role <TAB> career <TAB> size <TAB> crew <TAB> length <TAB> width <TAB> height, m\n"
            + "".join("\t".join(map(str, r)) + "\n" for r in rows))
print("no dimensions:", *none)
print("some:", *part)

names = {s["name"]: i.lower() for i, s in ships.items()}
known = dict(names)
# sccraftlab's list has more names (editions of the same hull).
for url, more in json.load(open(os.path.join(here, "image_urls.json"), encoding="utf-8")).items():
    stem = url.rsplit("/", 1)[-1].removesuffix(".png")
    stem = OTHER.get(stem, stem)
    if stem not in images:
        stem = min((s for s in images if s.startswith(stem + "_")), key=lambda s: (len(s), s), default=None)
    for n in more if stem else []:
        # An edition is its own variant's ("C1 Spirit Wikelo Special"), not the group's.
        own = max((k for k in known if (n.replace("HM6 ", "") + " ").startswith(k + " ")), key=len, default=None)
        names.setdefault(n, known[own] if own else stem)
for r in lacking:
    names.setdefault(r[1], r[0].lower())
with open(os.path.join(dst, "names.tsv"), "w", encoding="utf-8", newline="\n") as f:
    f.write("# Display name <TAB> image\n" + "".join(f"{n}\t{s}\n" for n, s in sorted(names.items())))
print(len(names), "names")
