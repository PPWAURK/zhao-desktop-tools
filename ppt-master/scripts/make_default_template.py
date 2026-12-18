#!/usr/bin/env python3
"""Draws the template that ships with PPT Master, so that nobody needs their own to start.

    python make_default_template.py ../src-tauri/resources/default_template.pptx

Eleven finished pages in a sober red-and-cream style: cover, agenda, section title, bullet list,
two columns, three cards, four figures, four steps, key message, paragraph, closing. Every text is
an ordinary text box with an example text that template_tool.py replaces. No pictures, no
fonts to install: the theme's fonts are used.
"""

from __future__ import annotations

import sys
from pathlib import Path

from pptx import Presentation
from pptx.dml.color import RGBColor
from pptx.enum.shapes import MSO_SHAPE
from pptx.enum.text import MSO_ANCHOR, PP_ALIGN
from pptx.oxml.ns import qn
from pptx.util import Emu, Inches, Pt
from lxml import etree

RED = RGBColor(0xC0, 0x00, 0x00)
CREAM = RGBColor(0xFF, 0xD6, 0xA9)
SOFT = RGBColor(0xFF, 0xF4, 0xE8)
INK = RGBColor(0x2B, 0x2B, 0x2B)
GREY = RGBColor(0x6B, 0x6B, 0x6B)
WHITE = RGBColor(0xFF, 0xFF, 0xFF)
WIDTH, HEIGHT = Inches(13.333), Inches(7.5)
MARGIN = Inches(0.9)


def new_page(deck, name, background=WHITE):
    page = deck.slides.add_slide(deck.slide_layouts[6])
    page._element.find(qn("p:cSld")).set("name", name)
    fill = page.background.fill
    fill.solid()
    fill.fore_color.rgb = background
    return page


def rectangle(page, left, top, width, height, color, shape=MSO_SHAPE.RECTANGLE):
    item = page.shapes.add_shape(shape, left, top, width, height)
    item.fill.solid()
    item.fill.fore_color.rgb = color
    item.line.fill.background()
    item.shadow.inherit = False
    return item


def text(page, left, top, width, height, paragraphs, size, color=INK, bold=False, align=PP_ALIGN.LEFT,
         anchor=MSO_ANCHOR.TOP, bullets=False, spacing=0, label=None):
    """A text box with one paragraph per item; `bullets` gives each a round bullet."""
    box = page.shapes.add_textbox(left, top, width, height)
    if label:
        box.name = label
    frame = box.text_frame
    frame.word_wrap = True
    frame.vertical_anchor = anchor
    for position, line in enumerate(paragraphs if isinstance(paragraphs, list) else [paragraphs]):
        paragraph = frame.paragraphs[0] if position == 0 else frame.add_paragraph()
        paragraph.alignment = align
        if spacing:
            paragraph.space_after = Pt(spacing)
        run = paragraph.add_run()
        run.text = line
        run.font.size = Pt(size)
        run.font.bold = bold
        run.font.color.rgb = color
        if bullets:
            properties = paragraph._p.get_or_add_pPr()
            properties.set("marL", str(Inches(0.35)))
            properties.set("indent", str(-Inches(0.35)))
            colour = etree.SubElement(properties, qn("a:buClr"))
            etree.SubElement(colour, qn("a:srgbClr")).set("val", "C00000")
            etree.SubElement(properties, qn("a:buChar")).set("char", "•")
    return box


def title(page, label, subtitle=None, sub_label="Phrase sous le titre"):
    """The page title with a short red bar before it."""
    rectangle(page, MARGIN, Inches(0.95), Inches(0.12), Inches(0.75), RED)
    text(page, MARGIN + Inches(0.3), Inches(0.8), Inches(11), Inches(1.05), label, 34, INK, True, anchor=MSO_ANCHOR.MIDDLE, label="Titre de la page")
    if subtitle:
        text(page, MARGIN + Inches(0.3), Inches(1.7), Inches(11), Inches(0.5), subtitle, 16, GREY, label=sub_label)


def cover(deck):
    page = new_page(deck, "Couverture", SOFT)
    rectangle(page, 0, 0, Inches(0.5), HEIGHT, RED)
    rectangle(page, Inches(0.5), 0, Inches(0.18), HEIGHT, CREAM)
    text(page, Inches(1.5), Inches(2.1), Inches(10.5), Inches(1.7), "Titre de la présentation", 54, RED, True, anchor=MSO_ANCHOR.BOTTOM, label="Titre de la présentation")
    text(page, Inches(1.5), Inches(3.95), Inches(10.5), Inches(0.8), "Sous-titre ou contexte en une phrase", 24, INK, label="Sous-titre")
    rectangle(page, Inches(1.5), Inches(5.35), Inches(1.4), Inches(0.06), RED)
    text(page, Inches(1.5), Inches(5.55), Inches(8), Inches(0.9), ["Présenté par : Nom Prénom", "Date : JJ/MM/AAAA"], 16, GREY, label="Présentateur et date (une ligne chacun)")


def agenda(deck):
    page = new_page(deck, "Sommaire")
    title(page, "Sommaire")
    text(page, MARGIN + Inches(0.3), Inches(2.3), Inches(10.5), Inches(4.2),
         ["Premier point à aborder", "Deuxième point à aborder", "Troisième point à aborder", "Quatrième point à aborder", "Cinquième point à aborder"],
         26, INK, bullets=True, spacing=14, label="Les parties (une par ligne)")


def section(deck):
    page = new_page(deck, "Titre de partie", RED)
    rectangle(page, Inches(1.2), Inches(3.05), Inches(1.4), Inches(0.07), CREAM)
    text(page, Inches(1.2), Inches(1.6), Inches(10.9), Inches(1.4), "Titre de la partie", 48, WHITE, True, anchor=MSO_ANCHOR.BOTTOM, label="Titre de la partie")
    text(page, Inches(1.2), Inches(3.35), Inches(10.9), Inches(1.4), "Une phrase pour annoncer ce qui suit", 22, CREAM, label="Phrase d'introduction")


def bullets(deck):
    page = new_page(deck, "Liste de points")
    title(page, "Titre de la page", "Message principal en une ligne")
    text(page, MARGIN + Inches(0.3), Inches(2.55), Inches(11), Inches(4.2),
         ["Premier point, une idée par ligne", "Deuxième point avec un chiffre ou un fait", "Troisième point", "Quatrième point"],
         24, INK, bullets=True, spacing=12, label="Les points (un par ligne)")


def two_columns(deck):
    page = new_page(deck, "Deux colonnes")
    title(page, "Titre de la page")
    for index, left in enumerate((MARGIN, Inches(7.0))):
        rectangle(page, left, Inches(2.2), Inches(5.4), Inches(0.62), CREAM if index else RED)
        side = "droite" if index else "gauche"
        text(page, left + Inches(0.25), Inches(2.2), Inches(4.9), Inches(0.62), "Titre de la colonne", 20,
             INK if index else WHITE, True, anchor=MSO_ANCHOR.MIDDLE, label=f"Titre de la colonne {side}")
        text(page, left + Inches(0.1), Inches(3.1), Inches(5.2), Inches(3.5),
             ["Premier élément", "Deuxième élément", "Troisième élément"], 20, INK, bullets=True, spacing=10,
             label=f"Points de la colonne {side} (un par ligne)")


def three_cards(deck):
    page = new_page(deck, "Trois cartes")
    title(page, "Titre de la page")
    width, gap = Inches(3.55), Inches(0.4)
    for index, rank in enumerate(("première", "deuxième", "troisième")):
        left = MARGIN + index * (width + gap)
        rectangle(page, left, Inches(2.3), width, Inches(3.4), SOFT)
        rectangle(page, left, Inches(2.3), width, Inches(0.1), RED)
        text(page, left + Inches(0.25), Inches(2.6), width - Inches(0.5), Inches(0.7), "Titre", 24, RED, True, label=f"Titre de la {rank} carte")
        text(page, left + Inches(0.25), Inches(3.4), width - Inches(0.5), Inches(2.1),
             "Deux ou trois phrases qui expliquent ce point simplement.", 18, INK, label=f"Texte de la {rank} carte")


def four_figures(deck):
    page = new_page(deck, "Chiffres clés")
    title(page, "Chiffres clés")
    width, gap = Inches(2.6), Inches(0.35)
    for index, rank in enumerate(("premier", "deuxième", "troisième", "quatrième")):
        left = MARGIN + index * (width + gap)
        rectangle(page, left, Inches(2.5), width, Inches(3.6), SOFT)
        text(page, left, Inches(2.85), width, Inches(1.3), "00 %", 48, RED, True, PP_ALIGN.CENTER, MSO_ANCHOR.MIDDLE, label=f"{rank.capitalize()} chiffre")
        rectangle(page, left + Inches(0.9), Inches(4.3), Inches(0.8), Inches(0.05), CREAM)
        text(page, left + Inches(0.2), Inches(4.5), width - Inches(0.4), Inches(1.4), "Ce que mesure ce chiffre", 18, INK, align=PP_ALIGN.CENTER, label=f"Légende du {rank} chiffre")


def four_steps(deck):
    page = new_page(deck, "Quatre étapes")
    title(page, "Étapes")
    width, gap = Inches(2.6), Inches(0.35)
    rectangle(page, MARGIN, Inches(3.04), 4 * width + 3 * gap, Inches(0.05), CREAM)
    for index, rank in enumerate(("première", "deuxième", "troisième", "quatrième")):
        left = MARGIN + index * (width + gap)
        badge = rectangle(page, left, Inches(2.5), Inches(1.15), Inches(1.15), RED, MSO_SHAPE.OVAL)
        frame = badge.text_frame
        frame.vertical_anchor = MSO_ANCHOR.MIDDLE
        paragraph = frame.paragraphs[0]
        paragraph.alignment = PP_ALIGN.CENTER
        run = paragraph.add_run()
        run.text = str(index + 1)
        run.font.size, run.font.bold, run.font.color.rgb = Pt(32), True, WHITE
        text(page, left, Inches(3.95), width, Inches(0.6), "Étape", 22, RED, True, label=f"Titre de la {rank} étape")
        text(page, left, Inches(4.6), width, Inches(1.8), "Ce qui se passe à cette étape, en une phrase.", 17, INK, label=f"Texte de la {rank} étape")


def key_message(deck):
    page = new_page(deck, "Message clé", SOFT)
    rectangle(page, Inches(1.2), Inches(2.1), Inches(0.14), Inches(3.3), RED)
    text(page, Inches(1.7), Inches(2.0), Inches(10.4), Inches(3.5), "Le message à retenir, en une ou deux phrases.", 40, INK, True, anchor=MSO_ANCHOR.MIDDLE, label="Le message")
    text(page, Inches(1.7), Inches(5.7), Inches(10.4), Inches(0.6), "Source ou précision", 16, GREY, label="Source ou précision")


def paragraph_page(deck):
    page = new_page(deck, "Texte libre")
    title(page, "Titre de la page")
    text(page, MARGIN + Inches(0.3), Inches(2.3), Inches(10.9), Inches(4.4),
         "Un texte continu de quelques phrases. Il sert à expliquer un contexte, à résumer une situation ou à développer une idée qui ne se réduit pas à une liste de points.",
         22, INK, label="Le texte")


def closing(deck):
    page = new_page(deck, "Fin", RED)
    text(page, Inches(1.2), Inches(2.3), Inches(10.9), Inches(1.6), "Merci", 66, WHITE, True, anchor=MSO_ANCHOR.BOTTOM, label="Mot de fin")
    rectangle(page, Inches(1.2), Inches(4.15), Inches(1.4), Inches(0.07), CREAM)
    text(page, Inches(1.2), Inches(4.45), Inches(10.9), Inches(1.4), ["Questions et échanges", "nom@exemple.com"], 22, CREAM, label="Contact (une ligne chacun)")


PAGES = (cover, agenda, section, bullets, two_columns, three_cards, four_figures, four_steps, key_message, paragraph_page, closing)


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("Usage : make_default_template.py <sortie.pptx>")
        return 2
    deck = Presentation()
    deck.slide_width, deck.slide_height = WIDTH, HEIGHT
    for draw in PAGES:
        draw(deck)
    Path(argv[1]).parent.mkdir(parents=True, exist_ok=True)
    deck.save(argv[1])
    print(f"{len(PAGES)} pages écrites dans {argv[1]}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
