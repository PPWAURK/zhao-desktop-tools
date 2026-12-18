#!/usr/bin/env python3
"""Draws the ZHAO brand template from the brand folder's elements.

    python make_zhao_template.py <brand "Design" folder> <output.pptx>

About thirty-five finished pages in the brand's style: red #AB1E23 and a soft warm background, the logo,
the red and white folk-art motifs, the red and white brush calligraphy and the brand's brush
typeface (江西拙楷, to be installed on the computer that opens the deck). Only `ZHAO-元素element`
(logo, motifs, calligraphy) and an illustration at the folder's root are read; the menu designs are
not. Nothing from the folder is kept in the repository: the pictures are embedded in the output only.

The content pages are layouts (lists, columns, cards, figures, steps, portraits, quotes...) drawn
over backgrounds that each combine a large faint motif, red or white, with one or two faint brush
characters, so no two neighbouring pages look alike and any can follow any other.
"""

from __future__ import annotations

import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image
from pptx import Presentation
from pptx.dml.color import RGBColor
from pptx.enum.shapes import MSO_SHAPE
from pptx.enum.text import MSO_ANCHOR, PP_ALIGN
from pptx.opc.constants import RELATIONSHIP_TYPE as RT
from pptx.oxml.ns import qn
from pptx.util import Inches, Pt
from lxml import etree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from make_default_template import HEIGHT, MARGIN, WIDTH, new_page, rectangle, text  # noqa: E402

RED = RGBColor(0xAB, 0x1E, 0x23)
BROWN = RGBColor(0x7C, 0x2A, 0x1B)
SOFT_BROWN = RGBColor(0x9A, 0x5A, 0x4A)
BASE = RGBColor(0xF0, 0xEC, 0xE8)
CARD = RGBColor(0xF8, 0xF5, 0xF2)
SAND = RGBColor(0xE6, 0xD3, 0xB8)
WHITE = RGBColor(0xFF, 0xFF, 0xFF)
DEEP = "A00F0A"
GLOW = "FF9450"

FONT = "jiangxizhuokai"  # 江西拙楷, the brand's brush typeface: every text of the deck uses it
ELEMENTS = "ZHAO-元素element"
ART = ("20260529-153556.125-1.jpg",)

LOGO_PIXELS = 900
MOTIF_PIXELS = 700
CALLIGRAPHY_PIXELS = 700
ART_PIXELS = 1800
ART_QUALITY = 85
MIN_GLYPH_PIXELS = 40
MIN_GLYPH_GAP = 12

CHARACTER_ALPHA = 30
RED_MOTIF_ALPHA = 70
WHITE_MOTIF_ALPHA = 45
GHOST_ALPHA = 18
GHOST_CHARACTER_ALPHA = 12
FAINT_CHARACTER_ALPHA = 9
FAINT_RED_MOTIF_ALPHA = 11
FAINT_WHITE_MOTIF_ALPHA = 55

# The calligraphy pictures and which piece of each is kept: (picture number, position from the left).
GLYPH_SOURCES = {
    "撩": (18, 0), "咋": (18, 1), "咧": (18, 2),
    "福": (8, 0), "喜": (12, 0), "财": (16, 0), "發": (17, 0),
    "萬如": (26, 0), "事意": (26, 1),
}


def _runs(mask, min_length: int, min_gap: int) -> list[tuple[int, int]]:
    """The stretches of `mask` that are on, ignoring gaps shorter than `min_gap`."""
    found, start, last, gap = [], None, 0, 0
    for position, on in enumerate(mask):
        if on:
            start = position if start is None else start
            last, gap = position, 0
        elif start is not None:
            gap += 1
            if gap >= min_gap:
                found.append((start, last + 1))
                start = None
    if start is not None:
        found.append((start, last + 1))
    return [run for run in found if run[1] - run[0] >= min_length]


class Assets:
    """The brand pictures, shrunk to the size they are drawn at, in a temporary folder."""

    def __init__(self, folder: Path, scratch: Path):
        self.folder, self.scratch = folder, scratch
        self._glyphs: dict[tuple[int, bool], list[Image.Image]] = {}

    def _shrunk(self, source: Path, pixels: int, name: str, jpeg: bool = False) -> str:
        if not source.is_file():
            raise SystemExit(f"Fichier introuvable : {source}")
        picture = Image.open(source)
        picture.thumbnail((pixels, pixels))
        target = self.scratch / (name + (".jpg" if jpeg else ".png"))
        if jpeg:
            picture.convert("RGB").save(target, quality=ART_QUALITY)
        else:
            picture.save(target, optimize=True)
        return str(target)

    def logo(self, file: str) -> str:
        return self._shrunk(self.folder / ELEMENTS / "logo" / file, LOGO_PIXELS, "logo-" + file.removesuffix(".png"))

    def motif(self, number: int, white: bool = False) -> str:
        color = "白色" if white else "红色"
        return self._shrunk(self.folder / ELEMENTS / "图案图形" / color / f"{number}.png", MOTIF_PIXELS, f"motif-{color}-{number}")

    def calligraphy(self, number: int, white: bool = False) -> str:
        color = "白色字体" if white else "红色字体"
        return self._shrunk(self.folder / ELEMENTS / "文字" / color / f"未标题-3-{number:02d}.png", CALLIGRAPHY_PIXELS, f"texte-{color}-{number}")

    def _pieces(self, number: int, white: bool) -> list[Image.Image]:
        """The characters (or vertical groups of them) of one calligraphy picture, left to right."""
        if (number, white) not in self._glyphs:
            color = "白色字体" if white else "红色字体"
            source = self.folder / ELEMENTS / "文字" / color / f"未标题-3-{number:02d}.png"
            sheet = Image.open(source).convert("RGBA")
            ink = np.array(sheet)[:, :, 3] > 30
            pieces = []
            for left, right in _runs(ink.any(axis=0), MIN_GLYPH_PIXELS, MIN_GLYPH_GAP):
                top, bottom = ink[:, left:right].any(axis=1).nonzero()[0][[0, -1]]
                pieces.append(sheet.crop((left, int(top), right, int(bottom) + 1)))
            self._glyphs[(number, white)] = pieces
        return self._glyphs[(number, white)]

    def glyph(self, name: str, white: bool = False) -> str:
        number, position = GLYPH_SOURCES[name]
        piece = self._pieces(number, white)[position].copy()
        piece.thumbnail((CALLIGRAPHY_PIXELS, CALLIGRAPHY_PIXELS))
        target = self.scratch / f"glyph-{name}-{int(white)}.png"
        piece.save(target, optimize=True)
        return str(target)

    def art(self, file: str) -> str:
        return self._shrunk(self.folder / file, ART_PIXELS, "art-" + file.rsplit(".", 1)[0], jpeg=True)


# ------------------------------------------------------------------------------------ drawing helpers


def gradient_xml(stops: tuple[str, ...], angle: int) -> etree._Element:
    """A fill that runs through the colours `stops`; angle 0 goes left to right, 90 top to bottom."""
    last = len(stops) - 1
    points = "".join(f'<a:gs pos="{round(100000 * n / last)}"><a:srgbClr val="{color}"/></a:gs>' for n, color in enumerate(stops))
    return etree.fromstring(
        '<a:gradFill xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" rotWithShape="1">'
        f'<a:gsLst>{points}</a:gsLst><a:lin ang="{angle * 60000}" scaled="0"/></a:gradFill>'
    )


def gradient_background(page, stops: tuple[str, ...] = (DEEP, GLOW), angle: int = 0) -> None:
    properties = page._element.find(qn("p:cSld")).find(qn("p:bg")).find(qn("p:bgPr"))
    solid = properties.find(qn("a:solidFill"))
    solid.addprevious(gradient_xml(stops, angle))
    properties.remove(solid)


def picture(page, path: str, left, top, width=None, height=None, alpha: int | None = None):
    """A picture of the given width or height (the other follows), optionally see-through (`alpha` in %)."""
    item = page.shapes.add_picture(path, left, top, width, height)
    if alpha is not None:
        blip = item._element.find(".//" + qn("a:blip"))
        etree.SubElement(blip, qn("a:alphaModFix")).set("amt", str(alpha * 1000))
    return item


def cover_picture(page, path: str, left, top, width, height):
    """A picture that fills the box, cropped on the sides or the top and bottom that do not fit."""
    item = page.shapes.add_picture(path, left, top, width, height)
    pixels_wide, pixels_high = item.image.size
    wide, target = pixels_wide / pixels_high, width / height
    if wide > target:
        item.crop_left = item.crop_right = (1 - target / wide) / 2
    else:
        item.crop_top = item.crop_bottom = (1 - wide / target) / 2
    return item


def inches(*values: float):
    return [Inches(value) for value in values]


# ------------------------------------------------------------------------------------ backgrounds

# Each background is a few layers drawn behind the text:
#   ("motif", number, white, left, top, height)   a large faint folk-art motif, red or white
#   ("glyph", character, left, top, height)       a large faint red brush character
#   ("accent", number, left, top, height)         a small solid red motif
# Sizes are in inches; the page is 13.33 x 7.5.
BACKGROUNDS: tuple[tuple[tuple, ...], ...] = (
    (("motif", 6, True, 3.4, 0.9, 5.9), ("glyph", "撩", 10.1, -0.5, 3.7), ("glyph", "咋", 10.4, 4.5, 3.6)),
    (("motif", 3, False, 7.4, 1.0, 6.4), ("glyph", "福", -0.5, 4.3, 3.6), ("glyph", "喜", 10.8, -0.4, 3.2), ("accent", 1, 11.9, 6.1, 0.95)),
    (("motif", 1, True, 6.2, 0.5, 6.5), ("glyph", "财", -0.4, -0.4, 3.2), ("glyph", "發", 9.5, 4.3, 3.6)),
    (("motif", 2, False, -0.9, 2.3, 6.8), ("glyph", "萬如", 10.2, -0.6, 4.4), ("glyph", "咧", 10.9, 4.8, 3.2)),
    (("motif", 5, True, 0.6, 0.3, 6.7), ("glyph", "事意", 10.6, 2.4, 5.2), ("accent", 4, 11.7, 0.5, 0.95)),
    (("motif", 4, False, 5.3, 2.1, 6.0), ("glyph", "萬如", -0.4, 3.6, 4.2), ("glyph", "撩", 10.4, -0.4, 3.2)),
    (("motif", 6, False, 6.6, 0.2, 7.0), ("glyph", "福", 0.1, 4.7, 3.2), ("accent", 2, 11.9, 6.15, 0.95)),
    (("motif", 3, True, -0.8, 1.2, 6.9), ("glyph", "發", 10.0, 0.0, 3.6), ("glyph", "咋", 10.9, 4.6, 3.1)),
)


def background(page, assets: Assets, index: int) -> None:
    for layer in BACKGROUNDS[index % len(BACKGROUNDS)]:
        kind = layer[0]
        if kind == "motif":
            _, number, white, left, top, height = layer
            alpha = FAINT_WHITE_MOTIF_ALPHA if white else FAINT_RED_MOTIF_ALPHA
            picture(page, assets.motif(number, white), *inches(left, top), height=Inches(height), alpha=alpha)
        elif kind == "glyph":
            _, character, left, top, height = layer
            picture(page, assets.glyph(character), *inches(left, top), height=Inches(height), alpha=FAINT_CHARACTER_ALPHA)
        else:
            _, number, left, top, height = layer
            picture(page, assets.motif(number), *inches(left, top), height=Inches(height), alpha=RED_MOTIF_ALPHA)


def content_page(deck, assets: Assets, name: str, index: int, ghosts: bool = True):
    page = new_page(deck, name, BASE)
    if ghosts:
        background(page, assets, index)
    return page


def title(page, label, subtitle=None, sub_label="Phrase sous le titre", width=8.6):
    text(page, MARGIN, Inches(0.5), Inches(width), Inches(1.1), label, 40, BROWN, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la page")
    if subtitle:
        text(page, MARGIN, Inches(1.6), Inches(width), Inches(0.5), subtitle, 18, SOFT_BROWN, label=sub_label)


def card(page, left, top, width, height):
    """A pale card with a red rule along its top edge."""
    rectangle(page, left, top, width, height, CARD)
    rectangle(page, left, top, width, Inches(0.08), RED)


def photo_place(page, left, top, width, height, name, shape=MSO_SHAPE.RECTANGLE):
    """A pale place for a picture. The app (and PowerPoint, with a picture fill) puts a photo there: any
    shape named "Photo ..." is offered as a place for a picture, cut to its shape."""
    place = rectangle(page, left, top, width, height, SAND, shape)
    place.name = name
    return place


def round_photo(page, left, top, size, label="Photo ronde"):
    return photo_place(page, left, top, size, size, label, MSO_SHAPE.OVAL)


def badge(page, left, top, size, number):
    item = rectangle(page, left, top, size, size, RED, MSO_SHAPE.OVAL)
    frame = item.text_frame
    frame.vertical_anchor = MSO_ANCHOR.MIDDLE
    paragraph = frame.paragraphs[0]
    paragraph.alignment = PP_ALIGN.CENTER
    run = paragraph.add_run()
    run.text = str(number)
    run.font.size, run.font.color.rgb = Pt(30 if size >= Inches(1) else 20), WHITE
    return item


ORDINALS = ("premier", "deuxième", "troisième", "quatrième", "cinquième", "sixième")

# ------------------------------------------------------------------------------------ festive pages


def festive_page(deck, assets, name, characters):
    """The red-to-orange page with large see-through brush characters behind (character, left, top, height)."""
    page = new_page(deck, name, RED)
    gradient_background(page)
    for character, left, top, height in characters:
        picture(page, assets.glyph(character), *inches(left, top), height=Inches(height), alpha=CHARACTER_ALPHA)
    return page


def cover(deck, assets, name, bg):
    page = festive_page(deck, assets, name, (("撩", 4.6, -0.5, 2.9), ("咧", 11.0, -0.4, 2.7), ("咋", 7.3, 5.2, 3.0)))
    picture(page, assets.motif(2, white=True), Inches(-0.7), Inches(3.9), height=Inches(4.6), alpha=GHOST_ALPHA)
    for number, top in ((1, 0.45), (2, 1.65), (4, 2.85)):
        picture(page, assets.motif(number), Inches(10.1), Inches(top), height=Inches(1.0), alpha=RED_MOTIF_ALPHA)
    picture(page, assets.logo("2-01.png"), Inches(0.9), Inches(0.5), width=Inches(3.2))
    text(page, Inches(0.9), Inches(1.85), Inches(9.0), Inches(3.8), "Titre de la présentation", 104, WHITE, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la présentation")
    text(page, Inches(0.9), Inches(5.7), Inches(9.0), Inches(0.6), "Sous-titre ou contexte en une phrase", 22, WHITE, label="Sous-titre")
    text(page, Inches(0.9), Inches(6.35), Inches(9), Inches(0.8), ["Présenté par : Nom Prénom", "Date : JJ/MM/AAAA"], 14, WHITE, label="Présentateur et date (une ligne chacun)")


def red_page(deck, assets, name, glyphs, motifs):
    """The solid red page of the brand: logo on top, white motifs in two corners, see-through white characters."""
    page = new_page(deck, name, RED)
    for character, left, top, height in glyphs:
        picture(page, assets.glyph(character, white=True), *inches(left, top), height=Inches(height), alpha=GHOST_CHARACTER_ALPHA)
    for number, left, top, height in motifs:
        picture(page, assets.motif(number, white=True), *inches(left, top), height=Inches(height), alpha=WHITE_MOTIF_ALPHA)
    picture(page, assets.logo("2-01.png"), Inches(4.87), Inches(0.5), width=Inches(3.6))
    return page


def cover_red(deck, assets, name, bg):
    page = red_page(deck, assets, name, (("撩", 0.2, 0.9, 3.2), ("咧", 9.8, 0.9, 3.4)), ((2, -0.6, 3.8, 4.2), (3, 10.3, 4.6, 3.4)))
    text(page, Inches(0.9), Inches(1.7), Inches(11.5), Inches(3.4), "Titre de la présentation", 104, WHITE, align=PP_ALIGN.CENTER, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la présentation")
    text(page, Inches(1.5), Inches(5.15), Inches(10.3), Inches(0.6), "Sous-titre ou contexte en une phrase", 22, WHITE, align=PP_ALIGN.CENTER, label="Sous-titre")
    text(page, Inches(1.5), Inches(5.95), Inches(10.3), Inches(0.9), ["Présenté par : Nom Prénom", "Date : JJ/MM/AAAA"], 14, WHITE, align=PP_ALIGN.CENTER, label="Présentateur et date (une ligne chacun)")


def section(deck, assets, name, bg):
    page = red_page(deck, assets, name, (("撩", 0.2, 0.6, 3.2), ("咋", 4.9, 3.7, 3.6), ("咧", 9.6, 0.5, 3.4)), ((1, -0.5, -0.5, 3.3), (3, 10.3, 4.4, 3.6)))
    text(page, Inches(0.9), Inches(1.9), Inches(11.5), Inches(3.2), "Titre de la partie", 110, WHITE, align=PP_ALIGN.CENTER, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la partie")
    text(page, Inches(1.5), Inches(5.3), Inches(10.3), Inches(1.2), "Une phrase pour annoncer ce qui suit", 22, WHITE, align=PP_ALIGN.CENTER, label="Phrase d'introduction")


def section_gradient(deck, assets, name, bg):
    page = festive_page(deck, assets, name, (("咋", 8.2, 0.3, 3.4), ("咧", 9.6, 4.2, 3.2)))
    picture(page, assets.motif(5), Inches(11.4), Inches(0.5), height=Inches(1.3), alpha=RED_MOTIF_ALPHA)
    text(page, Inches(1.2), Inches(1.5), Inches(8.0), Inches(2.0), "Titre de la partie", 80, WHITE, anchor=MSO_ANCHOR.BOTTOM, label="Titre de la partie")
    rectangle(page, Inches(1.2), Inches(3.7), Inches(1.4), Inches(0.07), SAND)
    text(page, Inches(1.2), Inches(4.0), Inches(7.2), Inches(1.6), "Une phrase pour annoncer ce qui suit", 22, WHITE, label="Phrase d'introduction")
    picture(page, assets.logo("3-01.png"), Inches(1.2), Inches(6.6), height=Inches(0.35))


def closing(deck, assets, name, bg):
    page = festive_page(deck, assets, name, (("撩", 3.6, -0.6, 3.0), ("咋", 6.6, 5.4, 3.0)))
    picture(page, assets.calligraphy(26, white=True), Inches(8.0), Inches(1.3), height=Inches(4.8))
    text(page, Inches(1.2), Inches(2.3), Inches(6.5), Inches(1.6), "Merci", 66, WHITE, anchor=MSO_ANCHOR.BOTTOM, label="Mot de fin")
    rectangle(page, Inches(1.2), Inches(4.15), Inches(1.4), Inches(0.07), SAND)
    text(page, Inches(1.2), Inches(4.45), Inches(6.5), Inches(1.4), ["Questions et échanges", "nom@exemple.com"], 22, WHITE, label="Contact (une ligne chacun)")
    picture(page, assets.logo("2-01.png"), Inches(1.2), Inches(6.0), height=Inches(0.9))


# ------------------------------------------------------------------------------------ content layouts


def agenda(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    text(page, MARGIN, Inches(2.2), Inches(4.8), Inches(2.6), "Sommaire", 54, BROWN, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la page")
    rectangle(page, Inches(5.75), Inches(1.5), Inches(0.05), Inches(4.5), RED)
    text(page, Inches(6.2), Inches(1.4), Inches(6.2), Inches(4.7),
         ["Premier point à aborder", "Deuxième point à aborder", "Troisième point à aborder", "Quatrième point à aborder", "Cinquième point à aborder"],
         26, BROWN, bullets=True, spacing=16, label="Les parties (une par ligne)")


def bullets(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page", "Message principal en une ligne")
    text(page, Inches(1.0), Inches(2.35), Inches(9.0), Inches(4.4),
         ["Premier point, une idée par ligne", "Deuxième point avec un chiffre ou un fait", "Troisième point", "Quatrième point"],
         24, BROWN, bullets=True, spacing=14, label="Les points (un par ligne)")


def portrait(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page", width=7.6)
    text(page, Inches(1.0), Inches(2.0), Inches(7.6), Inches(4.8),
         ["Premier point", "Deuxième point", "Troisième point", "Quatrième point", "Cinquième point"],
         22, BROWN, bullets=True, spacing=14, label="Les points (un par ligne)")
    text(page, Inches(9.0), Inches(0.6), Inches(3.8), Inches(1.0), "Fonction ou titre", 32, BROWN, align=PP_ALIGN.CENTER, anchor=MSO_ANCHOR.MIDDLE, label="Fonction ou titre")
    round_photo(page, Inches(9.45), Inches(1.95), Inches(2.9), "Photo du portrait")
    text(page, Inches(9.0), Inches(5.2), Inches(3.8), Inches(1.0), "Nom Prénom", 36, BROWN, align=PP_ALIGN.CENTER, anchor=MSO_ANCHOR.MIDDLE, label="Nom")


def people(count: int):
    """A page of `count` round photos, each with a name, a role and a short sentence."""

    def draw(deck, assets, name, bg):
        page = content_page(deck, assets, name, bg)
        title(page, "Titre de la page")
        gap = Inches(0.4)
        width = (WIDTH - 2 * MARGIN - (count - 1) * gap) // count
        size = Inches(2.3 if count == 2 else 1.9)
        for index in range(count):
            left = MARGIN + index * (width + gap)
            rank = ORDINALS[index]
            card(page, left, Inches(1.9), width, Inches(4.9))
            round_photo(page, left + (width - size) // 2, Inches(2.2), size, f"Photo du {rank} portrait")
            text(page, left + Inches(0.2), Inches(2.3) + size, width - Inches(0.4), Inches(0.7), "Nom Prénom", 28, BROWN, align=PP_ALIGN.CENTER, anchor=MSO_ANCHOR.MIDDLE, label=f"Nom du {rank}")
            text(page, left + Inches(0.2), Inches(3.0) + size, width - Inches(0.4), Inches(0.5), "Fonction", 18, RED, align=PP_ALIGN.CENTER, label=f"Fonction du {rank}")
            text(page, left + Inches(0.3), Inches(3.6) + size, width - Inches(0.6), Inches(1.2), "Une phrase pour le présenter.", 16, BROWN, align=PP_ALIGN.CENTER, label=f"Phrase du {rank}")

    return draw


def two_columns(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page")
    for index, left in enumerate((MARGIN, Inches(7.0))):
        side = "droite" if index else "gauche"
        rectangle(page, left, Inches(2.0), Inches(5.4), Inches(4.6), CARD)
        text(page, left + Inches(0.3), Inches(2.15), Inches(4.8), Inches(0.8), "Titre de la colonne", 26, BROWN, anchor=MSO_ANCHOR.MIDDLE, label=f"Titre de la colonne {side}")
        rectangle(page, left + Inches(0.3), Inches(3.0), Inches(1.0), Inches(0.05), RED)
        text(page, left + Inches(0.2), Inches(3.3), Inches(5.0), Inches(3.2),
             ["Premier élément", "Deuxième élément", "Troisième élément"], 20, BROWN, bullets=True, spacing=10,
             label=f"Points de la colonne {side} (un par ligne)")


def before_after(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page")
    for index, (left, heading, kind) in enumerate(((MARGIN, "Avant", "l'avant"), (Inches(7.35), "Après", "l'après"))):
        card(page, left, Inches(2.0), Inches(5.1), Inches(4.6))
        text(page, left + Inches(0.3), Inches(2.2), Inches(4.5), Inches(0.9), heading, 36, RED if index else BROWN, anchor=MSO_ANCHOR.MIDDLE, label=f"Titre de {kind}")
        text(page, left + Inches(0.2), Inches(3.25), Inches(4.7), Inches(3.2), ["Premier point", "Deuxième point", "Troisième point"], 20, BROWN, bullets=True, spacing=10, label=f"Points de {kind} (un par ligne)")
    rectangle(page, Inches(6.2), Inches(4.0), Inches(0.9), Inches(0.7), RED, MSO_SHAPE.RIGHT_ARROW)


def three_cards(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page")
    width, gap = Inches(3.55), Inches(0.4)
    for index, (rank, motif) in enumerate((("première", 2), ("deuxième", 3), ("troisième", 5))):
        left = MARGIN + index * (width + gap)
        card(page, left, Inches(2.1), width, Inches(4.5))
        picture(page, assets.motif(motif), left + width - Inches(1.05), Inches(2.45), height=Inches(0.8), alpha=RED_MOTIF_ALPHA)
        text(page, left + Inches(0.25), Inches(3.4), width - Inches(0.5), Inches(0.8), "Titre", 28, BROWN, label=f"Titre de la {rank} carte")
        text(page, left + Inches(0.25), Inches(4.25), width - Inches(0.5), Inches(2.2),
             "Deux ou trois phrases qui expliquent ce point simplement.", 18, BROWN, label=f"Texte de la {rank} carte")


def six_points(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page")
    width, height, gap = Inches(3.55), Inches(2.25), Inches(0.35)
    for index in range(6):
        left = MARGIN + (index % 3) * (width + gap)
        top = Inches(1.85) + (index // 3) * (height + gap)
        rank = ORDINALS[index]
        card(page, left, top, width, height)
        text(page, left + Inches(0.25), top + Inches(0.2), width - Inches(0.5), Inches(0.6), "Titre", 24, BROWN, label=f"Titre du {rank} point")
        text(page, left + Inches(0.25), top + Inches(0.85), width - Inches(0.5), height - Inches(1.0), "Une phrase courte.", 16, BROWN, label=f"Texte du {rank} point")


def figures(count: int):
    """`count` large figures, each over a short caption."""

    def draw(deck, assets, name, bg):
        page = content_page(deck, assets, name, bg)
        title(page, "Chiffres clés")
        gap = Inches(0.35)
        width = (WIDTH - 2 * MARGIN - (count - 1) * gap) // count
        for index in range(count):
            left = MARGIN + index * (width + gap)
            rank = ORDINALS[index]
            card(page, left, Inches(2.2), width, Inches(4.2))
            text(page, left, Inches(2.7), width, Inches(1.5), "00 %", 54 if count == 4 else 66, RED, False, PP_ALIGN.CENTER, MSO_ANCHOR.MIDDLE, label=f"{rank.capitalize()} chiffre")
            rectangle(page, left + width // 2 - Inches(0.4), Inches(4.4), Inches(0.8), Inches(0.05), SAND)
            text(page, left + Inches(0.2), Inches(4.6), width - Inches(0.4), Inches(1.6), "Ce que mesure ce chiffre", 18, BROWN, align=PP_ALIGN.CENTER, label=f"Légende du {rank} chiffre")

    return draw


def four_steps(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Étapes")
    width, gap = Inches(2.6), Inches(0.35)
    rectangle(page, MARGIN, Inches(3.04), 4 * width + 3 * gap, Inches(0.05), SAND)
    for index in range(4):
        left = MARGIN + index * (width + gap)
        rank = ORDINALS[index]
        badge(page, left, Inches(2.5), Inches(1.15), index + 1)
        text(page, left, Inches(3.95), width, Inches(0.7), "Étape", 26, BROWN, label=f"Titre de la {rank} étape")
        text(page, left, Inches(4.7), width, Inches(1.9), "Ce qui se passe à cette étape, en une phrase.", 18, BROWN, label=f"Texte de la {rank} étape")


def roadmap(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Feuille de route")
    width = (WIDTH - 2 * MARGIN) // 5
    rectangle(page, MARGIN, Inches(3.58), width * 5, Inches(0.05), RED)
    for index in range(5):
        left = MARGIN + index * width
        rank = ORDINALS[index]
        text(page, left, Inches(2.5), width - Inches(0.2), Inches(0.8), "Mois", 26, RED, label=f"Date du {rank} jalon")
        rectangle(page, left, Inches(3.4), Inches(0.4), Inches(0.4), RED, MSO_SHAPE.OVAL)
        text(page, left, Inches(4.1), width - Inches(0.25), Inches(2.4), "Ce qui est livré.", 17, BROWN, label=f"Texte du {rank} jalon")


def top_five(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page")
    for index in range(5):
        top = Inches(1.85) + index * Inches(0.98)
        badge(page, MARGIN, top, Inches(0.75), index + 1)
        text(page, MARGIN + Inches(1.1), top, Inches(8.8), Inches(0.75), "Élément à retenir", 26, BROWN, anchor=MSO_ANCHOR.MIDDLE, label=f"Ligne {index + 1}")
        rectangle(page, MARGIN + Inches(1.1), top + Inches(0.85), Inches(8.8), Inches(0.015), SAND)


def key_message(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    rectangle(page, Inches(1.2), Inches(2.0), Inches(0.12), Inches(3.4), RED)
    text(page, Inches(1.7), Inches(1.9), Inches(8.2), Inches(3.6), "Le message à retenir, en une ou deux phrases.", 44, BROWN, anchor=MSO_ANCHOR.MIDDLE, label="Le message")
    text(page, Inches(1.7), Inches(5.7), Inches(8.2), Inches(0.6), "Source ou précision", 16, SOFT_BROWN, label="Source ou précision")


def quote(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    text(page, Inches(1.2), Inches(1.0), Inches(9.6), Inches(3.6), "Une phrase marquante, prononcée par une personne de l'équipe.", 38, BROWN, anchor=MSO_ANCHOR.MIDDLE, label="La citation")
    rectangle(page, Inches(1.2), Inches(4.9), Inches(1.2), Inches(0.06), RED)
    round_photo(page, Inches(1.2), Inches(5.2), Inches(1.4), "Photo de la personne")
    text(page, Inches(2.9), Inches(5.25), Inches(7.0), Inches(0.7), "Nom Prénom", 28, BROWN, anchor=MSO_ANCHOR.MIDDLE, label="Nom")
    text(page, Inches(2.9), Inches(5.95), Inches(7.0), Inches(0.6), "Fonction", 18, RED, label="Fonction")


def paragraph_page(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page")
    text(page, Inches(1.0), Inches(2.2), Inches(9.2), Inches(4.4),
         "Un texte continu de quelques phrases. Il sert à expliquer un contexte, à résumer une situation ou à développer une idée qui ne se réduit pas à une liste de points.",
         22, BROWN, label="Le texte")


def free_page(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page")


def illustrated(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg, ghosts=False)
    cover_picture(page, assets.art(ART[0]), 0, 0, Inches(5.6), HEIGHT).name = "Photo à gauche"
    rectangle(page, Inches(5.6), 0, Inches(0.12), HEIGHT, RED)
    text(page, Inches(6.5), Inches(1.0), Inches(6.0), Inches(1.3), "Titre de la page", 36, BROWN, anchor=MSO_ANCHOR.BOTTOM, label="Titre de la page")
    rectangle(page, Inches(6.5), Inches(2.5), Inches(1.2), Inches(0.06), RED)
    text(page, Inches(6.5), Inches(2.8), Inches(6.0), Inches(3.8),
         "Un texte de quelques phrases, à côté de l'illustration.", 20, BROWN, label="Le texte")


def text_and_photo(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page", width=5.8)
    text(page, MARGIN, Inches(2.2), Inches(5.6), Inches(4.4), ["Premier point", "Deuxième point", "Troisième point"], 22, BROWN, bullets=True, spacing=14, label="Les points (un par ligne)")
    photo_place(page, Inches(6.9), Inches(0.9), Inches(5.6), Inches(5.6), "Photo à droite")
    rectangle(page, Inches(6.9), Inches(6.5), Inches(5.6), Inches(0.08), RED)


def photos(count: int):
    """`count` photos side by side, each with a name and a short caption."""

    def draw(deck, assets, name, bg):
        page = content_page(deck, assets, name, bg)
        title(page, "Titre de la page")
        gap = Inches(0.4)
        width = (WIDTH - 2 * MARGIN - (count - 1) * gap) // count
        height = Inches(3.3 if count == 2 else 3.0)
        for index in range(count):
            left = MARGIN + index * (width + gap)
            rank = ORDINALS[index]
            photo_place(page, left, Inches(1.85), width, height, f"Photo {index + 1}")
            rectangle(page, left, Inches(1.85) + height, width, Inches(0.08), RED)
            text(page, left, Inches(2.1) + height, width, Inches(0.6), "Légende", 24, BROWN, label=f"Titre de la {rank} légende")
            text(page, left, Inches(2.75) + height, width, Inches(1.0), "Une phrase pour décrire la photo.", 16, BROWN, label=f"Texte de la {rank} légende")

    return draw


def big_photo(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    title(page, "Titre de la page")
    photo_place(page, MARGIN, Inches(1.8), WIDTH - 2 * MARGIN, Inches(4.2), "Photo principale")
    rectangle(page, MARGIN, Inches(6.0), WIDTH - 2 * MARGIN, Inches(0.08), RED)
    text(page, MARGIN, Inches(6.25), WIDTH - 2 * MARGIN, Inches(0.7), "Légende de la photo", 18, BROWN, label="Légende")


def mosaic(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg, ghosts=False)
    photo_place(page, Inches(0.9), Inches(0.9), Inches(5.6), Inches(5.7), "Photo principale")
    text(page, Inches(7.0), Inches(0.8), Inches(5.4), Inches(1.3), "Titre de la page", 36, BROWN, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la page")
    photo_place(page, Inches(7.0), Inches(2.3), Inches(2.6), Inches(2.6), "Photo de gauche")
    photo_place(page, Inches(9.8), Inches(2.3), Inches(2.6), Inches(2.6), "Photo de droite")
    rectangle(page, Inches(7.0), Inches(5.1), Inches(1.2), Inches(0.06), RED)
    text(page, Inches(7.0), Inches(5.3), Inches(5.4), Inches(1.4), "Un texte de quelques phrases.", 18, BROWN, label="Le texte")


def photo_full(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg, ghosts=False)
    photo_place(page, 0, 0, WIDTH, HEIGHT, "Photo pleine page")
    rectangle(page, 0, Inches(5.0), Inches(9.0), Inches(1.9), RED)
    text(page, Inches(0.9), Inches(5.05), Inches(7.8), Inches(1.1), "Titre de la page", 40, WHITE, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la page")
    text(page, Inches(0.9), Inches(6.1), Inches(7.8), Inches(0.6), "Phrase sous le titre", 18, WHITE, label="Phrase sous le titre")


def round_message(deck, assets, name, bg):
    page = content_page(deck, assets, name, bg)
    round_photo(page, Inches(1.2), Inches(1.4), Inches(4.6), "Photo ronde")
    text(page, Inches(6.5), Inches(1.3), Inches(5.9), Inches(1.2), "Titre de la page", 36, BROWN, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la page")
    rectangle(page, Inches(6.5), Inches(2.65), Inches(1.2), Inches(0.06), RED)
    text(page, Inches(6.5), Inches(2.95), Inches(5.9), Inches(3.4), "Un texte de quelques phrases, à côté de la photo ronde.", 20, BROWN, label="Le texte")


# (layout, page name, background). The name is what the person filling the deck sees.
PAGES = (
    (cover, "Couverture", 0),
    (cover_red, "Couverture rouge", 0),
    (section, "Titre de partie", 0),
    (section_gradient, "Titre de partie en dégradé", 0),
    (agenda, "Sommaire", 1),
    (bullets, "Liste de points", 0),
    (bullets, "Liste de points, variante", 3),
    (portrait, "Liste et portrait", 2),
    (people(2), "Deux portraits", 4),
    (people(3), "Trois portraits", 5),
    (two_columns, "Deux colonnes", 6),
    (before_after, "Avant et après", 7),
    (three_cards, "Trois cartes", 1),
    (six_points, "Six points", 2),
    (figures(4), "Chiffres clés", 3),
    (figures(3), "Trois chiffres", 4),
    (four_steps, "Quatre étapes", 5),
    (roadmap, "Feuille de route", 6),
    (top_five, "Cinq points numérotés", 7),
    (key_message, "Message clé", 0),
    (quote, "Citation", 1),
    (paragraph_page, "Texte libre", 2),
    (paragraph_page, "Texte libre, variante", 5),
    (free_page, "Page libre", 3),
    (free_page, "Page libre, variante 2", 4),
    (free_page, "Page libre, variante 3", 6),
    (illustrated, "Image et texte", 0),
    (text_and_photo, "Texte et photo", 2),
    (photos(2), "Deux photos", 3),
    (photos(3), "Trois photos", 6),
    (big_photo, "Grande photo", 4),
    (mosaic, "Mosaïque de photos", 0),
    (photo_full, "Photo pleine page", 0),
    (round_message, "Portrait et message", 7),
    (closing, "Fin", 0),
)


def set_theme_fonts(deck) -> None:
    """The brush font for all text, Latin and Chinese, so that boxes added in PowerPoint match."""
    theme = deck.slide_master.part.part_related_by(RT.THEME)
    xml = theme.blob.decode("utf-8")
    xml = xml.replace('<a:latin typeface="Calibri"/>', f'<a:latin typeface="{FONT}"/>')
    xml = xml.replace('<a:ea typeface=""/>', f'<a:ea typeface="{FONT}"/>')
    theme._blob = xml.encode("utf-8")


def unbold(deck) -> None:
    """The brush font is already heavy: PowerPoint's fake bold would smear it."""
    for page in deck.slides:
        for shape in page.shapes:
            if shape.has_text_frame:
                for paragraph in shape.text_frame.paragraphs:
                    for run in paragraph.runs:
                        run.font.bold = False


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print("Usage : make_zhao_template.py <dossier Design de la marque> <sortie.pptx>")
        return 2
    folder, target = Path(argv[1]), Path(argv[2])
    if not (folder / ELEMENTS).is_dir():
        print(f"Le dossier « {ELEMENTS} » est introuvable dans {folder}")
        return 2
    deck = Presentation()
    deck.slide_width, deck.slide_height = WIDTH, HEIGHT
    set_theme_fonts(deck)
    with tempfile.TemporaryDirectory() as scratch:
        assets = Assets(folder, Path(scratch))
        for draw, name, background_index in PAGES:
            draw(deck, assets, name, background_index)
        unbold(deck)
        target.parent.mkdir(parents=True, exist_ok=True)
        deck.save(target)
    print(f"{len(PAGES)} pages écrites dans {target}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
