# Generates MENGAYING app icons (PNG + ICO) using Pillow.
import math
import os

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
ICONS = os.path.join(HERE, "..", "src-tauri", "icons")
os.makedirs(ICONS, exist_ok=True)


def make(size: int) -> Image.Image:
    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # rounded-square gradient background: indigo -> violet -> magenta
    grad = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    gp = grad.load()
    for y in range(size):
        for x in range(size):
            t = (x + y) / (2 * size)
            r = int(48 + (124 - 48) * t)
            g = int(63 + (58 - 63) * t)
            b = int(159 + (237 - 159) * t)
            gp[x, y] = (r, g, b, 255)
    radius = size // 5
    mask = Image.new("L", (size, size), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle([0, 0, size - 1, size - 1], radius=radius, fill=255)
    img.paste(grad, (0, 0), mask)
    # letter M
    font_size = int(size * 0.62)
    try:
        font = ImageFont.load_default(size=font_size)
    except TypeError:  # very old Pillow
        font = ImageFont.load_default()
    text = "M"
    bbox = d.textbbox((0, 0), text, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    pos = ((size - tw) / 2 - bbox[0], (size - th) / 2 - bbox[1])
    d.text(pos, text, font=font, fill=(255, 255, 255, 255))
    return img


def main() -> None:
    make(512).save(os.path.join(ICONS, "icon.png"))
    make(32).save(os.path.join(ICONS, "32x32.png"))
    make(128).save(os.path.join(ICONS, "128x128.png"))
    make(256).save(os.path.join(ICONS, "128x128@2x.png"))
    make(256).save(
        os.path.join(ICONS, "icon.ico"),
        sizes=[(256, 256), (128, 128), (64, 64), (48, 48), (32, 32), (16, 16)],
    )
    print("icons generated in", ICONS)


if __name__ == "__main__":
    main()
