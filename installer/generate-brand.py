"""Generate Binam Data brand assets from the authorized identity manual (Python + Pillow)."""
import argparse
from base64 import b64encode
from io import BytesIO
from pathlib import Path
import re
from urllib.parse import quote
from zipfile import ZipFile

from PIL import Image

SIZES = (16, 32, 48, 64, 128, 256)
ROOT = Path(__file__).resolve().parents[1]


def embedded_image(manual, number):
    return Image.open(BytesIO(manual.read(f"word/media/image{number}.png"))).convert("RGB")


def raster_svg(image, adaptive=False):
    png = BytesIO()
    image.save(png, format="PNG", optimize=True)
    width, height = image.size
    encoded = b64encode(png.getvalue()).decode("ascii")
    header = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">\n'
    bitmap = f'<image width="{width}" height="{height}" href="data:image/png;base64,{encoded}"/>'
    if adaptive:
        return (
            header
            + '  <style>rect{fill:#111111}@media(prefers-color-scheme:dark){rect{fill:#ffffff}}</style>\n'
            + f'  <mask id="symbol" style="mask-type:alpha">{bitmap}</mask>\n'
            + f'  <rect width="{width}" height="{height}" mask="url(#symbol)"/>\n</svg>\n'
        )
    return header + f'  {bitmap}\n</svg>\n'


def resize(image, size):
    return image.resize((size, size), Image.Resampling.LANCZOS)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manual", type=Path)
    args = parser.parse_args()

    desktop = ROOT / "crates/binam-desktop/assets"
    web = ROOT / "crates/binam/web"
    brand = web / "brand"
    brand.mkdir(exist_ok=True)

    with ZipFile(args.manual) as manual:
        principal = embedded_image(manual, 1)
        principal.save(brand / "logotipo.png", optimize=True)
        # Approved cover symbol on white. Recover edge coverage with #111111 as ink.
        coverage = principal.crop((62, 13, 312, 263)).convert("L")
        alpha = coverage.point(lambda value: max(0, round((255 - value) * 255 / 238)))
        for name, ink in (("logo", "#111111"), ("logo-invertido", "#ffffff")):
            symbol = Image.new("RGBA", alpha.size, ink)
            symbol.putalpha(alpha)
            # 32 units of protection at the original crop scale (at least D/8).
            protected = Image.new("RGBA", (314, 314))
            protected.paste(symbol, (32, 32))
            svg = raster_svg(protected)
            (brand / f"{name}.svg").write_text(svg, encoding="ascii")
            if name == "logo":
                favicon_symbol = protected
                (desktop / "logo.svg").write_text(svg, encoding="ascii")

        # Preserve the pixels of the application mockup. Remove the grey matte
        # around the rounded black tile, outside the white symbol's bounds.
        tile = embedded_image(manual, 5).crop((40, 35, 332, 327)).convert("RGBA")
        for y in range(tile.height):
            for x in range(tile.width):
                if 58 <= x < 233 and 58 <= y < 233:
                    continue
                value = tile.getpixel((x, y))[0]
                opacity = max(0, min(255, round((245 - value) * 255 / 228)))
                tile.putpixel((x, y), (17, 17, 17, opacity))

    for size in SIZES:
        resize(tile, size).save(brand / f"icon-{size}.png", optimize=True)
    resize(tile, 256).save(desktop / "logo256.png", optimize=True)
    (desktop / "icon64.rgba").write_bytes(resize(tile, 64).tobytes())
    tile.save(desktop / "icon.ico", sizes=[(s, s) for s in SIZES], bitmap_format="bmp")
    (brand / "favicon.svg").write_text(raster_svg(resize(favicon_symbol, 256), adaptive=True), encoding="ascii")

    # Binam Data serves a fixed set of embedded web files. The favicon stays inline.
    favicon = quote(raster_svg(resize(favicon_symbol, 32), adaptive=True), safe="")
    index = web / "index.html"
    source = index.read_bytes()
    replacement = f'<link rel="icon" type="image/svg+xml" href="data:image/svg+xml,{favicon}">'.encode("ascii")
    updated, count = re.subn(rb'<link rel="icon"[^>]*>', lambda _: replacement, source)
    if count != 1:
        raise ValueError("Expected exactly one favicon link in index.html")
    index.write_bytes(updated)


if __name__ == "__main__":
    main()
