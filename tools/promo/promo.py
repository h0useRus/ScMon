"""Composes the promo picture from the recorded panels: promo.py FILM_DIR OUT_DIR (see make.ps1)."""
import subprocess, sys
from pathlib import Path
import numpy as np
from PIL import Image, ImageDraw, ImageFont
import imageio_ffmpeg

F, OUT = Path(sys.argv[1]), Path(sys.argv[2])
HERE = Path(__file__).resolve().parent
LOGO = HERE / "../../site/img/made-by-the-community.png"
HEADLINE = "The dashboard wears your ship's colors"
# Tile size (half of FILM_CROP), frame rate, loop (LOOP_S in film.rs) and title card in seconds.
W, H, FPS, P, CARD = 487, 366, 12, 9.0, 1.2
N = int(P * FPS)
C = []
for line in (HERE / "ships.txt").read_text(encoding="utf-8").splitlines():
    if line and not line.startswith("#"):
        id, _, _, maker, ship, _ = line.split("|")
        color = tuple(int(v) for v in (F / f"{id}.color").read_text().split())
        C.append((id, "Default skin" if id == "default" else maker, ship, color))
ROWS = -(-len(C) // 4)
def font(n, s): return ImageFont.truetype(f"C:/Windows/Fonts/{n}.ttf", s)
bold, reg, big, bigb = font("segoeuib", 19), font("segoeui", 19), font("segoeuil", 46), font("segoeuib", 46)
M, G, CAP, TOP, FOOT = 24, 16, 48, 92, 84
SW, SH = 2*M + 4*W + 3*G, TOP + ROWS*(H+CAP) + FOOT
SW += SW % 2; SH += SH % 2
base = Image.new("RGB", (SW, SH), (6, 8, 11)); d = ImageDraw.Draw(base)
d.text((M, 16), "SC ", font=big, fill="white"); x = M + d.textlength("SC ", font=big)
d.text((x, 16), "Co-Pilot", font=bigb, fill="white")
d.text((SW-M, 48), HEADLINE, font=font("segoeui", 30), fill=(170,182,196), anchor="rm")
pos, tiles, cards = [], [], []
for n, (id, maker, ship, color) in enumerate(C):
    x, y = M + n%4*(W+G), TOP + n//4*(H+CAP); pos.append((x, y))
    d.text((x, y+H+6), maker, font=bold, fill="white")
    d.text((x + d.textlength(maker, font=bold) + 9, y+H+6), ship, font=reg, fill=(140,152,166))
    a = np.fromfile(F / f"{id}.rgb", np.uint8).reshape(-1, H, W, 3)
    t = np.array([float(v) for v in open(F / f"{id}.txt")])
    tiles.append(a[[int(np.abs(t - i/FPS).argmin()) for i in range(N)]])
    c = Image.new("RGB", (W, H), tuple(int(v*.05) for v in color)); q = ImageDraw.Draw(c)
    q.text((W/2, H/2-30), maker.upper(), font=font("segoeuib", 25), fill=color, anchor="mm")
    q.text((W/2, H/2+3), ship.upper(), font=font("segoeui", 16), fill="white", anchor="mm")
    cards.append(np.array(c))
fy = SH - FOOT/2 - 4
logo = Image.open(LOGO).convert("RGBA"); logo.thumbnail((64, 64))
base.paste(logo, (SW-M-logo.width, int(fy-logo.height/2)), logo)
d.text((M, fy), "Unofficial Star Citizen fan project. Shown with demo data.", font=font("segoeui", 22), fill=(125,137,150), anchor="lm")
base = np.array(base)
ff = imageio_ffmpeg.get_ffmpeg_exe()
enc = subprocess.Popen([ff,"-y","-loglevel","error","-f","rawvideo","-pix_fmt","rgb24","-s",f"{SW}x{SH}","-r",str(FPS),"-i","-",
  "-vf","scale=out_color_matrix=bt709:out_range=tv","-c:v","libx264","-preset","slow","-crf","17","-pix_fmt","yuv420p",
  "-colorspace","bt709","-color_primaries","bt709","-color_trc","bt709","-movflags","+faststart",
  "-r","24",f"{OUT}/skins.mp4"], stdin=subprocess.PIPE)
for f in range(N):
    out = base.copy()
    for n, (x, y) in enumerate(pos):
        i = (f + int((n * 0.618034 % 1) * N)) % N; s = i / FPS
        img = tiles[n][i]
        if s < CARD:
            c = cards[n].copy(); w = int(240 * min(s/0.9, 1)); y0 = H//2 + 26
            c[y0:y0+2, W//2-120:W//2-120+w] = C[n][3]
            k = min(max((s - 0.95) / 0.25, 0), 1)
            img = (c*(1-k) + img*k).astype(np.uint8)
        elif s > P - 0.25:
            k = (s - (P - 0.25)) / 0.25
            img = (img*(1-k) + cards[n]*k).astype(np.uint8)
        out[y:y+H, x:x+W] = img
    enc.stdin.write(out.tobytes())
enc.stdin.close()
if enc.wait():
    sys.exit("ffmpeg failed")
subprocess.run([ff,"-y","-loglevel","error","-i",f"{OUT}/skins.mp4","-vf",
  "fps=10,scale=1352:-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];"
  "[b][p]paletteuse=dither=none:diff_mode=rectangle","-loop","0",f"{OUT}/skins.gif"], check=True)
# The still: every tile live, warnings lit, STATUS and SHIP (from 4.95 s on, see film.rs) by turns.
out = base.copy()
for n, (x, y) in enumerate(pos): out[y:y+H, x:x+W] = tiles[n][int((3.6 + (n + n//4)%2*1.7 + n*0.01)*FPS)]
Image.fromarray(out).save(f"{OUT}/skins.png", optimize=True)
