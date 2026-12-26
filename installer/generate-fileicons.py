"""Generate the file icon kit with Python and Pillow.

Run python installer/generate-fileicons.py --contact D:/obi-build/fileicons/contacto.png
The authorized Open Orbit mark is read from web/brand/logo-invertido.svg.
"""

import argparse
from base64 import b64decode, b64encode
from io import BytesIO
from pathlib import Path
import struct
from xml.etree import ElementTree

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
BRAND = ROOT / "crates/binam/web/brand"
DESKTOP = ROOT / "crates/binam-desktop/assets/fileicons"
SIZES = (16, 32, 48, 64, 128, 256)
FORMATS = {
    "binam": ("BD", "#10b981", "#111111"),
    "theme": ("TEMA", "#773b70", "#ffffff"),
    "pbix": ("PBIX", "#305e87", "#ffffff"),
    "pbit": ("PBIT", "#634a9c", "#ffffff"),
    "pbip": ("PBIP", "#2e696b", "#ffffff"),
    "pbids": ("BIDS", "#984834", "#ffffff"),
    "pbiviz": ("VIZ", "#8d3864", "#ffffff"),
    "bim": ("BIM", "#535d84", "#ffffff"),
    "tmdl": ("TMDL", "#485e32", "#ffffff"),
    "csv": ("CSV", "#875421", "#ffffff"),
    "xlsx": ("XLSX", "#216447", "#ffffff"),
    "json": ("JSON", "#50505b", "#ffffff"),
}

# A small geometric lettering grid gives identical lettering in SVG and ICO.
GLYPHS = {
    "A": "010/101/111/101/101", "B": "110/101/110/101/110",
    "C": "011/100/100/100/011", "D": "110/101/101/101/110",
    "E": "111/100/110/100/111", "I": "111/010/010/010/111",
    "J": "001/001/001/101/010", "L": "100/100/100/100/111",
    "M": "101/111/111/101/101", "N": "101/111/111/111/101",
    "O": "010/101/101/101/010", "P": "110/101/110/100/100",
    "S": "011/100/010/001/110", "T": "111/010/010/010/010",
    "V": "101/101/101/101/010", "X": "101/101/010/101/101",
    "Z": "111/001/010/100/111",
}

PAGE = [(13, 2), (41, 2), (54, 15), (54, 60), (51, 63), (13, 63), (10, 60), (10, 5)]
PAPER = [(14, 4), (40, 4), (52, 16), (52, 59), (50, 61), (14, 61), (12, 59), (12, 6)]
FOLD = [(40, 4), (40, 16), (52, 16)]
BADGE = [(9, 22), (56, 22), (59, 25), (59, 53), (56, 56), (9, 56), (6, 53), (6, 25)]


def png(image):
    buffer = BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def orbit():
    image = ElementTree.parse(BRAND / "logo-invertido.svg").find("{*}image")
    data = b64decode(image.attrib["href"].split(",", 1)[1])
    alpha = Image.open(BytesIO(data)).convert("RGBA").getchannel("A")
    return alpha.crop(alpha.getbbox())


def artwork(label, color, ink, alpha):
    svg = ['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">']
    scale = 8
    canvas = Image.new("RGBA", (64 * scale, 64 * scale))
    draw = ImageDraw.Draw(canvas)
    for points, fill in (
        (PAGE, "#71717a"), (PAPER, "#ffffff"), (FOLD, "#d4d4d8"), (BADGE, color)
    ):
        polygon = " ".join(f"{x},{y}" for x, y in points)
        svg.append(f'  <polygon points="{polygon}" fill="{fill}"/>')
        draw.polygon([(x * scale, y * scale) for x, y in points], fill=fill)

    mark = Image.new("RGBA", alpha.size, ink)
    mark.putalpha(alpha)
    data = b64encode(png(mark)).decode("ascii")
    svg.append(f'  <image x="24" y="24" width="16" height="16" href="data:image/png;base64,{data}"/>')
    mark = mark.resize((16 * scale, 16 * scale), Image.Resampling.LANCZOS)
    canvas.alpha_composite(mark, (24 * scale, 24 * scale))

    cell = 2
    left = 32 - (len(label) * 4 - 1) * cell // 2
    lettering = []
    for index, letter in enumerate(label):
        for row, bits in enumerate(GLYPHS[letter].split("/")):
            for column, bit in enumerate(bits):
                if bit == "1":
                    x, y = left + (index * 4 + column) * cell, 43 + row * cell
                    lettering.append(f"M{x} {y}h{cell}v{cell}h-{cell}z")
                    draw.rectangle(
                        (x * scale, y * scale, (x + cell) * scale - 1, (y + cell) * scale - 1),
                        fill=ink,
                    )
    svg.append(f'  <path fill="{ink}" d="{"".join(lettering)}"/>')
    svg.append("</svg>")
    return "\n".join(svg) + "\n", canvas


def ico(frames):
    directory = bytearray(struct.pack("<HHH", 0, 1, len(frames)))
    offset = 6 + 16 * len(frames)
    for size, data in frames.items():
        dimension = size % 256
        directory.extend(struct.pack("<BBBBHHII", dimension, dimension, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    return directory + b"".join(frames.values())


def contact_sheet(images, output):
    sizes = (16, 32, 48, 256)
    row_height, panel_width = 274, 540
    sheet = Image.new("RGB", (panel_width * 2, 32 + row_height * len(images)), "#fafafa")
    draw = ImageDraw.Draw(sheet)
    draw.rectangle((panel_width, 0, sheet.width, sheet.height), fill="#101820")
    for col, (heading, ink) in enumerate((("Claro", "#101820"), ("Oscuro", "#ffffff"))):
        x = panel_width * col
        draw.text((x + 15, 10), heading, fill=ink)
        for size, at in zip(sizes, (105, 150, 198, 266)):
            draw.text((x + at, 10), f"{size} px", fill=ink)
        for row, (name, frames) in enumerate(images.items()):
            y = 32 + row_height * row
            draw.text((x + 15, y + 130), name, fill=ink)
            for size, at in zip(sizes, (105, 150, 198, 266)):
                image = frames[size]
                sheet.paste(image, (x + at, y + (row_height - size) // 2), image)
    output.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(output, optimize=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--contact", type=Path)
    args = parser.parse_args()
    web = BRAND / "files"
    for directory in (DESKTOP, web):
        directory.mkdir(parents=True, exist_ok=True)
    alpha = orbit()
    images = {}
    for name, (label, color, ink) in FORMATS.items():
        svg, canvas = artwork(label, color, ink, alpha)
        for directory in (DESKTOP, web):
            (directory / f"{name}.svg").write_text(svg, encoding="ascii", newline="\n")
        frames = {size: canvas.resize((size, size), Image.Resampling.LANCZOS) for size in SIZES}
        images[name] = frames
        encoded = {size: png(image) for size, image in frames.items()}
        for size, data in encoded.items():
            (DESKTOP / f"{name}-{size}.png").write_bytes(data)
        (DESKTOP / f"{name}.ico").write_bytes(ico(encoded))
    if args.contact:
        contact_sheet(images, args.contact)


if __name__ == "__main__":
    main()
