"""Génère l'icône NOVA (PNG 512 + ICO multi-tailles) sans dépendance réseau.

Usage : python desktop/assets/generate_icon.py  (nécessite Pillow)
"""
from __future__ import annotations

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
SIZE = 1024


def lerp(a: int, b: int, t: float) -> int:
    return int(round(a + (b - a) * t))


def make_icon() -> Image.Image:
    img = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    # Fond arrondi avec dégradé diagonale (#0B0D12 -> #121620)
    rounded = Image.new("L", (SIZE, SIZE), 0)
    ImageDraw.Draw(rounded).rounded_rectangle((24, 24, SIZE - 24, SIZE - 24), radius=230, fill=255)
    gradient = Image.new("RGBA", (SIZE, SIZE))
    gpx = gradient.load()
    for y in range(SIZE):
        for x in range(SIZE):
            t = (x + y) / (2 * SIZE)
            gpx[x, y] = (lerp(11, 24, t), lerp(13, 30, t), lerp(18, 46, t), 255)
    img.paste(gradient, (0, 0), rounded)

    # Halo lumineux discret
    glow = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse((120, 100, 660, 640), fill=(99, 102, 241, 105))
    gd.ellipse((420, 430, 920, 930), fill=(139, 92, 246, 95))
    glow = glow.filter(ImageFilter.GaussianBlur(120))
    img = Image.alpha_composite(img, Image.composite(glow, Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0)), rounded))

    draw = ImageDraw.Draw(img)

    # Bordure dégradée
    border = Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0))
    bd = ImageDraw.Draw(border)
    bd.rounded_rectangle((26, 26, SIZE - 26, SIZE - 26), radius=228, outline=(255, 255, 255, 255), width=18)
    bmask = Image.new("L", (SIZE, SIZE), 0)
    bd2 = ImageDraw.Draw(bmask)
    bd2.rounded_rectangle((26, 26, SIZE - 26, SIZE - 26), radius=228, outline=255, width=18)
    grad2 = Image.new("RGBA", (SIZE, SIZE))
    g2 = grad2.load()
    for y in range(SIZE):
        for x in range(SIZE):
            t = (x + y) / (2 * SIZE)
            g2[x, y] = (lerp(99, 139, t), lerp(102, 92, t), lerp(241, 246, t), 255)
    img = Image.alpha_composite(img, Image.composite(grad2, Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0)), bmask))
    draw = ImageDraw.Draw(img)

    # Lettre N stylisée en dégradé
    nmask = Image.new("L", (SIZE, SIZE), 0)
    nd = ImageDraw.Draw(nmask)
    stroke = 92
    left_x, right_x = 300, 724
    top_y, bottom_y = 280, 744
    # Barres verticales
    nd.rounded_rectangle((left_x - stroke // 2, top_y, left_x + stroke // 2, bottom_y), radius=46, fill=255)
    nd.rounded_rectangle((right_x - stroke // 2, top_y, right_x + stroke // 2, bottom_y), radius=46, fill=255)
    # Diagonale
    nd.line((left_x, top_y + 22, right_x, bottom_y - 22), fill=255, width=stroke)
    for cx, cy in ((left_x, top_y + 22), (right_x, bottom_y - 22)):
        nd.ellipse((cx - stroke // 2, cy - stroke // 2, cx + stroke // 2, cy + stroke // 2), fill=255)
    ngrad = Image.new("RGBA", (SIZE, SIZE))
    ng = ngrad.load()
    for y in range(SIZE):
        for x in range(SIZE):
            t = (x + (SIZE - y)) / (2 * SIZE)
            ng[x, y] = (lerp(129, 196, t), lerp(140, 181, t), lerp(248, 253, t), 255)
    img = Image.alpha_composite(img, Image.composite(ngrad, Image.new("RGBA", (SIZE, SIZE), (0, 0, 0, 0)), nmask))

    # Point lumineux (clin d'œil "étoile")
    draw = ImageDraw.Draw(img)
    draw.ellipse((678, 214, 766, 302), fill=(248, 250, 252, 255))
    draw.ellipse((700, 236, 744, 280), fill=(165, 180, 252, 255))

    return img.resize((512, 512), Image.LANCZOS)


def main() -> None:
    icon = make_icon()
    icon.save(HERE / "icon.png")
    ico_sizes = [(256, 256), (128, 128), (64, 64), (48, 48), (32, 32), (16, 16)]
    icon.save(HERE / "icon.ico", format="ICO", sizes=ico_sizes)
    # Copie pour l'interface Web (favicon PNG de secours / notifications)
    web_public = HERE.parents[1] / "frontend" / "public"
    if web_public.is_dir():
        icon.resize((192, 192), Image.LANCZOS).save(web_public / "icon-192.png")
    print("Icônes générées :", HERE / "icon.png", HERE / "icon.ico")


if __name__ == "__main__":
    main()
