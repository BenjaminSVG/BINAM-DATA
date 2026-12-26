#!/usr/bin/env python3
"""Genera los bitmap/ico del instalador NSIS de Binam Data (identidad Open Orbit).

Entradas (solo activos propios del proyecto, ver notes/63-identidad-visual.md):
  crates/binam-desktop/assets/icon.ico      -> installer/assets/binam.ico
  crates/binam/web/brand/icon-256.png       -> simbolo blanco sobre transparente
Paleta del manual: #111111 marca, #FFFFFF fondo, #101820 texto UI,
#71717A secundario, #10B981 acento.

Salidas en installer/assets/ (BMP de 24 bits, tamano 100% y variantes HiDPI
125/150/200% por si el .nsi las usa):
  header.bmp / header-125.bmp / header-150.bmp / header-200.bmp   150x57 @100%
  welcome.bmp / ...                                               164x314 @100%
  unwelcome.bmp / ...                                             164x314 @100%
  binam.ico    (copia del icono de la app)
  uninstall.ico (icono con insignia de desinstalacion)

Uso: python installer/generate-installer-art.py [--version X.Y.Z] [--contact RUTA.png]
Requiere Pillow. Sin dependencias de red ni texto de terceros.
"""
import argparse
import shutil
import sys
from pathlib import Path

try:
    from PIL import Image, ImageDraw, ImageFont
except ImportError:
    sys.exit("generate-installer-art.py necesita Pillow (python -m pip install pillow)")

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "installer" / "assets"
ICON_SRC = ROOT / "crates" / "binam-desktop" / "assets" / "icon.ico"
SYM_SRC = ROOT / "crates" / "binam" / "web" / "brand" / "icon-256.png"

# Paleta Open Orbit (notes/63)
INK = (17, 17, 17)          # #111111
UI_DARK = (16, 24, 32)      # #101820
WHITE = (255, 255, 255)
MUTED = (113, 113, 122)     # #71717A
ACCENT = (16, 185, 129)     # #10B981
PANEL_TOP = UI_DARK
PANEL_BOTTOM = (8, 12, 20)  # derivado mas oscuro del manual, para el degradado

HEADER_SIZE = (150, 57)
PANEL_SIZE = (164, 314)
SCALES = (1.0, 1.25, 1.5, 2.0)
SCALE_TAG = {1.0: "", 1.25: "-125", 1.5: "-150", 2.0: "-200"}


def font(path: str, size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    for name in (path, Path(path).name):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            continue
    return ImageFont.load_default()


def bold(size: int):
    return font("arialbd.ttf", size)


def regular(size: int):
    return font("arial.ttf", size)


def symbol_white(size: int) -> Image.Image:
    """Simbolo Open Orbit en blanco sobre transparente (sacado del icono de app)."""
    im = Image.open(SYM_SRC).convert("RGBA")
    px = im.load()
    out = Image.new("RGBA", im.size, (0, 0, 0, 0))
    op = out.load()
    for y in range(im.height):
        for x in range(im.width):
            r, g, b, a = px[x, y]
            if a == 0:
                continue
            lum = (r * 299 + g * 587 + b * 114) // 1000
            # el simbolo es blanco sobre el cuadrado #111111: la luminancia separa ambos
            op[x, y] = (255, 255, 255, max(0, min(255, lum - 40) * 255 // 215))
    return out.resize((size, size), Image.LANCZOS)


def rounded(img: Image.Image, radius: int) -> Image.Image:
    mask = Image.new("L", img.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, img.size[0] - 1, img.size[1] - 1], radius, fill=255)
    img.putalpha(mask)
    return img


def app_icon(size: int) -> Image.Image:
    """Icono de aplicacion: cuadrado #111111 redondeado con simbolo blanco."""
    icon = Image.open(ICON_SRC)
    icon.load()
    icon = icon.convert("RGBA").resize((size, size), Image.LANCZOS)
    return rounded(icon, int(size * 0.22))


def vgrad(size, top, bottom) -> Image.Image:
    w, h = size
    img = Image.new("RGB", size)
    px = img.load()
    for y in range(h):
        t = y / max(1, h - 1)
        c = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
        for x in range(w):
            px[x, y] = c
    return img


def _text_h(draw, text, fnt) -> int:
    b = draw.textbbox((0, 0), text, font=fnt)
    return b[3] - b[1]


def draw_centered(draw, cx, y, text, fnt, fill, boxes=None, name=""):
    bbox = draw.textbbox((0, 0), text, font=fnt)
    x = cx - (bbox[2] - bbox[0]) / 2 - bbox[0]
    draw.text((x, y), text, font=fnt, fill=fill)
    if boxes is not None:
        boxes.append((name or text, (x + bbox[0], y + bbox[1], x + bbox[2], y + bbox[3])))
    return bbox[3] - bbox[1]


def draw_letterspaced(draw, cx, y, text, fnt, fill, spacing, boxes=None, name=""):
    widths = [draw.textlength(ch, font=fnt) for ch in text]
    total = sum(widths) + spacing * (len(text) - 1)
    x = cx - total / 2
    for ch, w in zip(text, widths):
        draw.text((x, y), ch, font=fnt, fill=fill)
        x += w + spacing
    bbox = draw.textbbox((0, 0), text, font=fnt)
    if boxes is not None:
        boxes.append((name or text, (cx - total / 2, y + bbox[1], cx + total / 2, y + bbox[3])))
    return bbox[3] - bbox[1]


def check_boxes(boxes, label):
    """Falla si dos cajas de texto se solapan (area de interseccion > 0)."""
    for i in range(len(boxes)):
        for j in range(i + 1, len(boxes)):
            (n1, a), (n2, b) = boxes[i], boxes[j]
            if a[0] < b[2] and b[0] < a[2] and a[1] < b[3] and b[1] < a[3]:
                raise SystemExit(f"SOLAPE de texto en {label}: {n1!r} {tuple(round(v, 1) for v in a)} vs {n2!r} {tuple(round(v, 1) for v in b)}")


def header_art(w: int, h: int, version: str) -> Image.Image:
    s = w / HEADER_SIZE[0]
    img = Image.new("RGB", (w, h), WHITE)
    d = ImageDraw.Draw(img)
    boxes = []
    isz = int(round(ICON_SIZE_HEADER * s))
    icon = app_icon(isz)
    img.paste(icon, (int(round(10 * s)), (h - isz) // 2), icon)
    x0 = int(round(10 * s)) + isz + int(round(8 * s))
    d.text((x0, int(round(12 * s))), "Binam Data", font=bold(int(round(15 * s))), fill=INK)
    b = d.textbbox((x0, int(round(12 * s))), "Binam Data", font=bold(int(round(15 * s))))
    boxes.append(("Binam Data", b))
    if version:
        y = int(round(33 * s))
        d.text((x0, y), f"v{version}", font=regular(int(round(9 * s))), fill=MUTED)
        boxes.append(("version", d.textbbox((x0, y), f"v{version}", font=regular(int(round(9 * s))))))
    check_boxes(boxes, f"header {w}x{h}")
    return img


ICON_SIZE_HEADER = 34


def panel_art(w: int, h: int, version: str, accent, bottom_text: str) -> Image.Image:
    s = w / PANEL_SIZE[0]
    img = vgrad((w, h), PANEL_TOP, PANEL_BOTTOM).convert("RGBA")
    d = ImageDraw.Draw(img)
    boxes = []
    pad = int(round(16 * s))
    # icono de aplicacion centrado arriba
    isz = int(round(64 * s))
    icon = app_icon(isz)
    img.paste(icon, (int(round((w - isz) / 2)), pad + int(round(6 * s))), icon)
    y = pad + isz + int(round(10 * s))
    y += draw_centered(d, w / 2, y, "Binam Data", bold(int(round(17 * s))), WHITE, boxes, "Binam Data")
    y += int(round(4 * s))
    desc_h = draw_letterspaced(d, w / 2, y, "BUSINESS INTELLIGENCE",
                               regular(int(round(7 * s))), MUTED,
                               int(round(1.6 * s)), boxes, "descriptor")
    content_bottom = y + desc_h
    # pie apilado de abajo arriba: version, texto opcional, filete de acento
    f_small = regular(int(round(8 * s)))
    gap = int(round(5 * s))
    cursor = h - pad
    if version:
        text = f"Version {version}"
        cursor -= _text_h(d, text, f_small)
        draw_centered(d, w / 2, cursor, text, f_small, MUTED, boxes, "version")
        cursor -= gap
    if bottom_text:
        cursor -= _text_h(d, bottom_text, f_small)
        draw_centered(d, w / 2, cursor, bottom_text, f_small, MUTED, boxes, "bottom_text")
        cursor -= gap
    line_top = cursor - int(round(2 * s))
    if line_top < content_bottom + gap:
        raise SystemExit(f"panel {w}x{h} sin espacio para el pie (line_top={line_top}, contenido hasta {content_bottom})")
    d.rectangle([pad, line_top, w - pad, line_top + int(round(2 * s))], fill=accent)
    check_boxes(boxes, f"panel {w}x{h}")
    return img.convert("RGB")


def uninstall_icon(size: int = 256) -> Image.Image:
    """Icono del desinstalador: marca Binam Data + insignia circular con una X."""
    base = app_icon(size)
    d = ImageDraw.Draw(base)
    r = int(size * 0.20)
    cx, cy = size - r - int(size * 0.04), size - r - int(size * 0.04)
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(113, 113, 122, 255),
              outline=WHITE, width=max(2, size // 64))
    k = int(r * 0.52)
    wdt = max(2, size // 32)
    d.line([cx - k, cy - k, cx + k, cy + k], fill=WHITE, width=wdt)
    d.line([cx - k, cy + k, cx + k, cy - k], fill=WHITE, width=wdt)
    return base


def save_bmps(render, base_size, stem: str):
    """Renderiza cada escala de forma nativa (texto nítido en HiDPI) y guarda el BMP."""
    w0, h0 = base_size
    for scale in SCALES:
        w, h = int(round(w0 * scale)), int(round(h0 * scale))
        render(w, h).convert("RGB").save(OUT / f"{stem}{SCALE_TAG[scale]}.bmp", "BMP")


def contact_sheet(paths, dest: Path):
    """Une todos los BMP generados en una imagen de contacto con etiquetas."""
    cells = []
    for p in paths:
        im = Image.open(p).convert("RGB")
        cells.append((p.name, im))
    label_h = 14
    cols = 4
    rows = (len(cells) + cols - 1) // cols
    cw = max(c[1].width for c in cells) + 16
    ch = max(c[1].height for c in cells) + label_h + 16
    sheet = Image.new("RGB", (cols * cw, rows * ch), (240, 240, 240))
    d = ImageDraw.Draw(sheet)
    f = font("arial.ttf", 11)
    for i, (name, im) in enumerate(cells):
        x = (i % cols) * cw + 8
        y = (i // cols) * ch + 8
        sheet.paste(im, (x, y))
        d.text((x, y + im.height + 2), name, font=f, fill=(30, 30, 30))
    sheet.save(dest)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", default="")
    ap.add_argument("--contact", default="")
    args = ap.parse_args()

    OUT.mkdir(parents=True, exist_ok=True)
    version = args.version

    shutil.copyfile(ICON_SRC, OUT / "binam.ico")

    sizes = [(s, s) for s in (16, 32, 48, 64, 128, 256)]
    big = uninstall_icon(256)
    big.save(OUT / "uninstall.ico", format="ICO", sizes=sizes)

    save_bmps(lambda w, h: header_art(w, h, version), HEADER_SIZE, "header")
    save_bmps(lambda w, h: panel_art(w, h, version, ACCENT, ""), PANEL_SIZE, "welcome")
    save_bmps(lambda w, h: panel_art(w, h, version, MUTED, "Desinstalar Binam Data"), PANEL_SIZE, "unwelcome")

    made = sorted(p for p in OUT.iterdir() if p.suffix in (".bmp", ".ico"))
    print(f"{len(made)} archivos en {OUT}")
    for p in made:
        print(" ", p.name, p.stat().st_size, "bytes")

    if args.contact:
        bmps = [p for p in made if p.suffix == ".bmp" and "-" not in p.stem]
        contact_sheet(bmps, Path(args.contact))
        print("contacto:", args.contact)


if __name__ == "__main__":
    main()
