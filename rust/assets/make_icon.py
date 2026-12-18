"""Draws the Exiluator icon: an "E" in pale lime on black whose middle arm is a cut gem,
standing on a rising price ladder. Writes exiluator.png (256 px) and exiluator.ico.

python make_icon.py   (needs Pillow)
"""
from pathlib import Path

from PIL import Image, ImageDraw

LIME = (216, 240, 143, 255)
DIM = (79, 88, 65, 255)
BG = (10, 11, 9, 255)
LINE = (37, 42, 29, 255)

S = 1024  # drawn large, then scaled down


def draw() -> Image.Image:
    im = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)
    # The tile, with a hairline frame inside it.
    d.rounded_rectangle((24, 24, S - 24, S - 24), radius=200, fill=BG)
    d.rounded_rectangle((70, 70, S - 70, S - 70), radius=160, outline=LINE, width=14)

    # The E: a stem, a top arm and a bottom arm.
    left, top, bottom = 250, 200, 720
    stem, arm = 104, 92
    d.rectangle((left, top, left + stem, bottom), fill=LIME)
    d.rectangle((left, top, 774, top + arm), fill=LIME)
    d.rectangle((left, bottom - arm, 774, bottom), fill=LIME)
    # The middle arm is a cut gem, pointing right: a table on top, a pavilion below.
    mid = (top + bottom) // 2
    g0, g1, tip, half = left + stem - 2, 600, 720, 62
    d.polygon([(g0, mid - half), (g1, mid - half), (tip, mid), (g1, mid + half), (g0, mid + half)], fill=LIME)
    # Facets: the girdle and two cuts meeting at the tip.
    d.line([(g0 + 150, mid), (tip - 6, mid)], fill=BG, width=12)
    d.line([(g1, mid - half), (g1 - 70, mid), (g1, mid + half)], fill=BG, width=12)

    # The ladder under it: five bars rising, the first lit.
    base, width, gap = 852, 86, 22
    heights = [44, 62, 80, 98, 116]
    x = left
    for i, h in enumerate(heights):
        d.rectangle((x, base - h, x + width, base), fill=LIME if i == 0 else DIM)
        x += width + gap
    return im


def main() -> None:
    here = Path(__file__).parent
    big = draw()
    big.resize((256, 256), Image.LANCZOS).save(here / "exiluator.png")
    sizes = [(16, 16), (20, 20), (24, 24), (32, 32), (40, 40), (48, 48), (64, 64), (128, 128), (256, 256)]
    big.resize((256, 256), Image.LANCZOS).save(here / "exiluator.ico", sizes=sizes)
    big.resize((512, 512), Image.LANCZOS).save(here / "exiluator-512.png")


if __name__ == "__main__":
    main()
