"""Draws the digits of Drake's HUD font for the scan reader (crates/scmon/src/scan/digits.txt).

Our own drawings, no pictures from the game. The game blurs its digits and lights them up until
they grow, so each is drawn at several strengths. Needs numpy:

    python tools/scan/drake.py >> crates/scmon/src/scan/digits.txt   (after removing the old ones)
"""

import numpy as np

DIGITS = {
    0: ".####. ##..## ##..## ##..## ##..## ##..## ##..## ##..## .####.",
    1: "####.. ####.. ..##.. ..##.. ..##.. ..##.. ..##.. ..##.. ######",
    2: ".####. ###### ##..## ....## ..#### .####. ##.... ##.... ###### ######",
    3: ".####. ##..## ....## ....## ..###. ....## ....## ##..## .####.",
    4: "...##. ..###. ..###. .####. .#.##. ##.##. ###### ...##. ...##.",
    5: "###### ##.... ##.... #####. ....## ....## ##..## ##..## .####.",
    6: ".####. ##..## ##.... #####. ##..## ##..## ##..## ##..## .####.",
    7: "###### ....## ....## ...##. ...##. ..###. ..##.. ..##.. .###..",
    8: ".####. ##..## ##..## ##..## .####. ##..## ##..## ##..## .####.",
    9: ".####. ##..## ##..## ##..## ###### .##### ....## ....## ##..## .####.",
}
SCALE = 4
BLUR = 2.5
STRENGTHS = (1.2, 1.6, 2.2, 3.0)
INK = 0.6


def blur(a):
    r = int(3 * BLUR + 1)
    k = np.exp(-(np.arange(-r, r + 1) ** 2) / (2 * BLUR * BLUR))
    k /= k.sum()
    a = np.pad(a, r)
    for axis in (0, 1):
        a = np.apply_along_axis(lambda v: np.convolve(v, k, "same"), axis, a)
    return a


def draw(rows, strength):
    a = np.array([[c == "#" for c in r] for r in rows.split()], float)
    b = np.clip(blur(a.repeat(SCALE, 0).repeat(SCALE, 1)) * strength, 0, 1)
    ys, xs = np.where((b >= INK).any(1))[0], np.where((b >= INK).any(0))[0]
    b = b[ys[0] : ys[-1] + 1, xs[0] : xs[-1] + 1]
    # Half the size is enough for the reader's coarse grid.
    h, w = b.shape[0] // 2, b.shape[1] // 2
    return (b[: 2 * h, : 2 * w].reshape(h, 2, w, 2).mean((1, 3)) * 255).round().astype(np.uint8)


for digit, rows in DIGITS.items():
    for s in STRENGTHS:
        p = draw(rows, s)
        print(digit, p.shape[1], p.shape[0], p.tobytes().hex(), "drake")
