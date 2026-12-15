#!/usr/bin/env python3
"""Reads the pages of a PowerPoint template and builds a deck from copies of those pages.

A template here is an ordinary deck whose pages are finished designs (cover, agenda, a list of
five points...). A deck is made by copying some of those pages, in any order and as often as
needed, and replacing the text of the boxes that carry the content. Pictures, shapes, colours,
fonts, backgrounds, transitions and animations of a page are copied as they are.

    template_tool.py catalog   <template.pptx> <catalog.json>
    template_tool.py build     <template.pptx> <plan.json> <deck.pptx>
    template_tool.py thumbnail <picture> <thumbnail.json>

The plan is {"slides": [{"source": 3, "texts": {"57": "Title", "23": ["one", "two"]},
"pictures": {"12": "photo.jpg"}}]}: `source` is a page number of the template (from 1), `texts`
maps the id of a text box to its new text (one text, or a list of paragraphs) and `pictures` maps
the id of a photo place (a shape whose name starts with "Photo") to the picture that replaces it.
Every message for the user is one line in French.
"""

from __future__ import annotations

import copy
import json
import re
import sys
from pathlib import Path

from pptx import Presentation
from pptx.opc.constants import RELATIONSHIP_TYPE as RT

A = "http://schemas.openxmlformats.org/drawingml/2006/main"
P = "http://schemas.openxmlformats.org/presentationml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
NS = {"a": A, "p": P, "r": R}

DEFAULT_FONT_PT = 18.0
LINE_HEIGHT = 1.2
CJK_WIDTH = 1.0
LATIN_WIDTH = 0.55
INSET_X_EMU = 2 * 91440
INSET_Y_EMU = 2 * 45720
EMU_PER_PT = 12700
MAX_SAMPLE_CHARS = 60
# A shape named like this is a place for a picture the person chooses.
PHOTO_PREFIX = "photo"
PHOTO_MAX_PIXELS = 1800
PHOTO_JPEG_QUALITY = 88
PHOTO_THUMBNAIL_PIXELS = 400
# A text made only of a few digits is a number badge ("1", "2"...): it belongs to the design.
BADGE = re.compile(r"^\s*\d{1,3}\s*$")
SECTION_LIST_URI = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}"
# Relationships a copied page must not share with the original.
NOT_COPIED = {RT.NOTES_SLIDE, RT.SLIDE_LAYOUT}


class ToolError(Exception):
    """A problem the user can read."""


def tag(name: str) -> str:
    prefix, local = name.split(":")
    return "{%s}%s" % (NS[prefix], local)


def paragraph_text(paragraph) -> str:
    return "".join(t.text or "" for t in paragraph.iter(tag("a:t")))


def is_cjk(char: str) -> bool:
    return "⺀" <= char <= "鿿" or "가" <= char <= "힯" or "＀" <= char <= "￯"


def font_size_pt(paragraph) -> float:
    for run in paragraph.iter(tag("a:rPr")):
        if run.get("sz"):
            return int(run.get("sz")) / 100
    for end in paragraph.iter(tag("a:endParaRPr")):
        if end.get("sz"):
            return int(end.get("sz")) / 100
    return DEFAULT_FONT_PT


def walk_shapes(shapes):
    """Every shape of a page, including those inside groups."""
    for shape in shapes:
        yield shape
        if shape.shape_type is not None and shape.shape_type.name == "GROUP":
            yield from walk_shapes(shape.shapes)


def text_boxes(slide):
    for shape in walk_shapes(slide.shapes):
        if shape.has_text_frame and shape.text_frame.text.strip():
            yield shape


def capacities(shape, paragraphs: list) -> tuple[int, int]:
    """About how many characters fit in the box, from its size and the size of its text: as
    Latin text, and as Chinese, Japanese or Korean text (whose characters are about twice as wide)."""
    sample = "".join(paragraph_text(p) for p in paragraphs)
    cjk_share = sum(is_cjk(c) for c in sample) / max(1, len(sample))
    # The box holds its own example, whatever the script of it.
    latin = capacity(shape, paragraphs, LATIN_WIDTH, 0 if cjk_share > 0.5 else len(sample))
    cjk = capacity(shape, paragraphs, CJK_WIDTH, len(sample) if cjk_share > 0.5 else 0)
    return latin, cjk


def capacity(shape, paragraphs: list, width_factor: float, floor: int) -> int:
    size = max(font_size_pt(p) for p in paragraphs)
    sample = "".join(paragraph_text(p) for p in paragraphs)
    body = shape.text_frame._txBody.find(tag("a:bodyPr"))
    grows = body is not None and (
        body.find(tag("a:spAutoFit")) is not None or body.get("wrap") == "none"
    )
    width = max(0, shape.width - INSET_X_EMU) / EMU_PER_PT
    height = max(0, shape.height - INSET_Y_EMU) / EMU_PER_PT
    per_line = max(1, int(width / (size * width_factor)))
    lines = max(1, int(height / (size * LINE_HEIGHT)))
    sample_lines = len(paragraphs) + sum(len(paragraph_text(p)) // per_line for p in paragraphs)
    if grows:
        lines = max(lines, sample_lines + 1)
    return max(floor, per_line * max(lines, sample_lines))


def is_offscreen(shape, deck) -> bool:
    """Placed outside the page: used by a transition, never seen on its own. Boxes inside a group
    are positioned in the group's own space, so only the top level is judged."""
    if shape.left is None or shape.width is None:
        return False
    return shape.left + shape.width <= 0 or shape.left >= deck.slide_width or shape.top >= deck.slide_height


AUTO_NAME = re.compile(r"\d+$")


def readable_name(name: str) -> str:
    """The name someone gave a box. PowerPoint's own names end with a number ("Rectangle 52")."""
    name = (name or "").strip()
    return "" if not name or AUTO_NAME.search(name) else name


def describe_slot(shape, deck) -> dict | None:
    paragraphs = list(shape.text_frame._txBody.iter(tag("a:p")))
    filled = [p for p in paragraphs if paragraph_text(p).strip()]
    if not filled:
        return None
    texts = [paragraph_text(p).strip() for p in filled]
    if len(texts) == 1 and BADGE.match(texts[0]):
        return None
    spaced = len(paragraphs) > len(filled) and any(
        not paragraph_text(p).strip() for p in paragraphs[paragraphs.index(filled[0]) : paragraphs.index(filled[-1]) + 1]
    )
    latin, cjk = capacities(shape, filled)
    return {
        "id": shape.shape_id,
        "name": readable_name(shape.name),
        "sample": [t[:MAX_SAMPLE_CHARS] for t in texts[:6]],
        "paragraphs": len(texts),
        "spaced": spaced,
        "capacity": latin,
        "capacity_cjk": cjk,
        "offscreen": is_offscreen(shape, deck),
    }


def photo_places(slide) -> list[dict]:
    """The places on a page for a picture the person chooses: shapes (or pictures) named "Photo ..."."""
    places = []
    for shape in slide.shapes:
        if not shape.name.strip().lower().startswith(PHOTO_PREFIX) or shape.width is None or not shape.height:
            continue
        kind = shape.shape_type.name if shape.shape_type is not None else ""
        if kind not in ("AUTO_SHAPE", "PICTURE"):
            continue
        round_place = kind == "AUTO_SHAPE" and "OVAL" in str(shape.auto_shape_type)
        places.append({"id": shape.shape_id, "name": shape.name.strip(), "round": round_place, "ratio": round(shape.width / shape.height, 4)})
    return places


def count_pictures(slide) -> int:
    return sum(1 for s in walk_shapes(slide.shapes) if s.shape_type is not None and s.shape_type.name == "PICTURE")


# ------------------------------------------------------------------------- preview layout

PREVIEW_VERSION = 7
THUMBNAIL_PIXELS = 300
THUMBNAIL_QUALITY = 70
MAX_PICTURES = 80
PALETTE_COLOURS = 96
DEFAULT_SIZE_PT = 18.0


def rgb_of(color) -> str | None:
    """"RRGGBB" of a colour when it is a plain RGB value (a theme colour is not resolved)."""
    try:
        return str(color.rgb) if color.type is not None and color.rgb is not None else None
    except (AttributeError, TypeError, ValueError):
        return None


def gradient_of(properties) -> dict | None:
    """The gradient fill inside a shape's or a background's properties: its angle and colour stops."""
    fill = properties.find(tag("a:gradFill")) if properties is not None else None
    if fill is None:
        return None
    stops = [
        {"pos": int(stop.get("pos")) / 100000, "color": colour.get("val")}
        for stop in fill.iter(tag("a:gs"))
        if (colour := stop.find(tag("a:srgbClr"))) is not None
    ]
    line = fill.find(tag("a:lin"))
    angle = int(line.get("ang")) / 60000 if line is not None and line.get("ang") else 0
    return {"angle": angle, "stops": stops} if len(stops) >= 2 else None


def fill_of(shape) -> str | None:
    try:
        return rgb_of(shape.fill.fore_color) if shape.fill.type == 1 else None
    except (AttributeError, TypeError, ValueError, NotImplementedError):
        return None


def paragraph_look(paragraph, slide_width: int) -> dict:
    """What a paragraph looks like: size (as a share of the page width), colour, weight, alignment."""
    run = next(iter(paragraph.iter(tag("a:rPr"))), None)
    size = int(run.get("sz")) / 100 if run is not None and run.get("sz") else DEFAULT_SIZE_PT
    bold = run is not None and run.get("b") == "1"
    colour = None
    if run is not None:
        colour = next((c.get("val") for c in run.iter(tag("a:srgbClr"))), None)
    properties = paragraph.find(tag("a:pPr"))
    align = properties.get("algn") if properties is not None else None
    bullet = properties is not None and properties.find(tag("a:buChar")) is not None
    after = properties.find(tag("a:spcAft")) if properties is not None else None
    gap = 0.0
    if after is not None and after.find(tag("a:spcPts")) is not None:
        gap = int(after.find(tag("a:spcPts")).get("val")) / 100
    return {
        "size": round(size * EMU_PER_PT / slide_width * 100, 3),
        "bold": bold,
        "color": colour,
        "align": {"ctr": "center", "r": "right"}.get(align, "left"),
        "bullet": bullet,
        "gap": round(gap * EMU_PER_PT / slide_width * 100, 3),
    }


def thumbnail(shape, images: dict) -> str | None:
    """A small data URI of a picture (cropped as on the page), shared by pictures that are the same image."""
    import base64
    import hashlib
    import io

    from PIL import Image

    try:
        blob = shape.image.blob
        key = hashlib.sha1(blob).hexdigest()[:12] + "".join(f"{v:.3f}" for v in (shape.crop_left, shape.crop_top, shape.crop_right, shape.crop_bottom))
        if key not in images:
            if len(images) >= MAX_PICTURES:
                return None
            picture = Image.open(io.BytesIO(blob))
            width, height = picture.size
            picture = picture.crop((
                round(width * shape.crop_left), round(height * shape.crop_top),
                round(width * (1 - shape.crop_right)), round(height * (1 - shape.crop_bottom)),
            ))
            picture.thumbnail((THUMBNAIL_PIXELS, THUMBNAIL_PIXELS))
            out = io.BytesIO()
            if "A" in picture.getbands() or picture.mode == "P":
                picture.convert("RGBA").quantize(colors=PALETTE_COLOURS, method=Image.Quantize.FASTOCTREE).save(out, "PNG", optimize=True)
                mime = "image/png"
            else:
                picture.convert("RGB").save(out, "JPEG", quality=THUMBNAIL_QUALITY)
                mime = "image/jpeg"
            images[key] = f"data:{mime};base64," + base64.b64encode(out.getvalue()).decode("ascii")
        return key
    except Exception:  # an image PowerPoint can show but Pillow cannot read: drawn as a plain tile
        return None


def picture_opacity(shape) -> float:
    """1 for an ordinary picture; less when the picture is made see-through (a watermark)."""
    blip = shape._element.find(".//" + tag("a:blip"))
    fade = blip.find(tag("a:alphaModFix")) if blip is not None else None
    return int(fade.get("amt")) / 100000 if fade is not None and fade.get("amt") else 1.0


def preview_shape(shape, deck, images: dict) -> dict | None:
    if shape.left is None or shape.width is None or is_offscreen(shape, deck):
        return None
    kind = shape.shape_type.name if shape.shape_type is not None else ""
    if kind not in ("AUTO_SHAPE", "TEXT_BOX", "PICTURE"):
        return None
    width, height = deck.slide_width, deck.slide_height
    item = {
        "id": shape.shape_id,
        "kind": "picture" if kind == "PICTURE" else "text" if kind == "TEXT_BOX" else "shape",
        "x": round(shape.left / width, 5),
        "y": round(shape.top / height, 5),
        "w": round(shape.width / width, 5),
        "h": round(shape.height / height, 5),
        "fill": None if kind == "PICTURE" else fill_of(shape),
        "gradient": None if kind == "PICTURE" else gradient_of(shape._element.find(tag("p:spPr"))),
        "round": False,
    }
    if kind == "AUTO_SHAPE":
        name = str(shape.auto_shape_type)
        item["round"] = "OVAL" in name
    if kind == "PICTURE":
        item["image"] = thumbnail(shape, images)
        item["opacity"] = picture_opacity(shape)
    if kind != "PICTURE" and shape.has_text_frame and shape.text_frame.text.strip():
        body = shape.text_frame._txBody
        props = body.find(tag("a:bodyPr"))
        anchor = props.get("anchor") if props is not None else None
        item["anchor"] = {"ctr": "middle", "b": "bottom"}.get(anchor, "top")
        item["paragraphs"] = [
            {"text": paragraph_text(p), **paragraph_look(p, width)} for p in body.iter(tag("a:p"))
        ]
    return item


def theme_fonts(deck) -> list[str]:
    """The typefaces the deck's theme gives its text (Latin first, then East Asian), for the preview."""
    try:
        xml = deck.slide_master.part.part_related_by(RT.THEME).blob.decode("utf-8")
    except (KeyError, AttributeError, UnicodeDecodeError):
        return []
    found = []
    for part in ("minorFont", "majorFont"):
        block = re.search(r"<a:%s>(.*?)</a:%s>" % (part, part), xml, re.S)
        for script in ("latin", "ea"):
            match = re.search(r'<a:%s typeface="([^"]+)"' % script, block.group(1)) if block else None
            if match and match.group(1) not in found:
                found.append(match.group(1))
    return found


def slide_preview(slide, deck, images: dict) -> dict:
    background = None
    try:
        background = rgb_of(slide.background.fill.fore_color) if slide.background.fill.type == 1 else None
    except (AttributeError, TypeError, ValueError, NotImplementedError):
        pass
    background_properties = slide._element.find(tag("p:cSld")).find(tag("p:bg"))
    gradient = gradient_of(background_properties.find(tag("p:bgPr")) if background_properties is not None else None)
    shapes = [item for shape in slide.shapes if (item := preview_shape(shape, deck, images))]
    return {"ratio": round(deck.slide_height / deck.slide_width, 5), "background": background, "gradient": gradient, "fonts": theme_fonts(deck), "shapes": shapes}


def catalog(template: Path, out: Path) -> None:
    deck = Presentation(str(template))
    pages = []
    images: dict = {}  # the pictures' small copies, shared by every page that shows them
    for number, slide in enumerate(deck.slides, start=1):
        slots = [slot for shape in text_boxes(slide) if (slot := describe_slot(shape, deck))]
        pages.append(
            {
                "index": number,
                "name": readable_name(slide.name),
                "pictures": count_pictures(slide),
                "slots": slots,
                "photos": photo_places(slide),
                "layout": slide_preview(slide, deck, images),
            }
        )
    out.write_text(json.dumps({"version": PREVIEW_VERSION, "images": images, "slides": pages}, ensure_ascii=False), encoding="utf-8")
    print(f"{len(pages)} pages lues.")


# ----------------------------------------------------------------------------- building


def clone_slide(deck, source):
    """A new page at the end of the deck that looks exactly like `source`."""
    page = deck.slides.add_slide(source.slide_layout)
    for placeholder in list(page.shapes):
        placeholder._element.getparent().remove(placeholder._element)

    rid_map = {}
    for rid, rel in source.part.rels.items():
        if rel.reltype in NOT_COPIED:
            continue
        if rel.is_external:
            rid_map[rid] = page.part.rels.get_or_add_ext_rel(rel.reltype, rel.target_ref)
        else:
            rid_map[rid] = page.part.rels.get_or_add(rel.reltype, rel.target_part)

    source_c, page_c = source._element.find(tag("p:cSld")), page._element.find(tag("p:cSld"))
    background = source_c.find(tag("p:bg"))
    if background is not None:
        page_c.insert(0, copy.deepcopy(background))
    source_tree, page_tree = source_c.find(tag("p:spTree")), page_c.find(tag("p:spTree"))
    for child in source_tree:
        if child.tag not in (tag("p:nvGrpSpPr"), tag("p:grpSpPr")):
            page_tree.append(copy.deepcopy(child))

    anchor = page._element.find(tag("p:clrMapOvr"))
    for name in ("p:transition", "p:timing"):
        element = source._element.find(tag(name))
        if element is not None:
            copy_ = copy.deepcopy(element)
            (anchor if anchor is not None else page_c).addnext(copy_)
            anchor = copy_

    for element in page._element.iter():
        for key, value in list(element.attrib.items()):
            if key.startswith("{%s}" % R) and value in rid_map:
                element.set(key, rid_map[value])
    return page


def find_shape(page, shape_id: int):
    for shape in walk_shapes(page.shapes):
        if shape.shape_id == shape_id and shape.has_text_frame:
            return shape
    return None


def find_photo_place(page, shape_id: int):
    for shape in page.shapes:
        if shape.shape_id == shape_id and shape.name.strip().lower().startswith(PHOTO_PREFIX):
            return shape
    return None


def open_picture(path: Path):
    """A picture file, upright, or a readable error."""
    from PIL import Image, ImageOps

    try:
        with Image.open(path) as opened:
            opened.load()
            return ImageOps.exif_transpose(opened)
    except (OSError, ValueError, Image.DecompressionBombError) as error:
        raise ToolError(f"L'image « {path.name} » n'a pas pu être lue ({type(error).__name__}). Choisissez un fichier PNG, JPG ou WebP.") from error


def fitted_picture(path: Path, ratio: float, target: Path) -> Path:
    """The picture cut to the shape of its place (width over height = `ratio`) from its centre, at a size
    that keeps the deck light; written to `target` (PNG when it has transparency, else JPEG)."""
    picture = open_picture(path)
    width, height = picture.size
    if width / height > ratio:
        keep = round(height * ratio)
        left = (width - keep) // 2
        picture = picture.crop((left, 0, left + keep, height))
    else:
        keep = round(width / ratio)
        top = (height - keep) // 2
        picture = picture.crop((0, top, width, top + keep))
    picture.thumbnail((PHOTO_MAX_PIXELS, PHOTO_MAX_PIXELS))
    if "A" in picture.getbands() or picture.mode == "P":
        target = target.with_suffix(".png")
        picture.convert("RGBA").save(target, "PNG", optimize=True)
    else:
        target = target.with_suffix(".jpg")
        picture.convert("RGB").save(target, "JPEG", quality=PHOTO_JPEG_QUALITY)
    return target


def put_picture(page, place, path: Path, scratch: Path) -> None:
    """Replaces the photo place by the picture, at the same position, size, shape and depth."""
    from pptx.enum.shapes import MSO_SHAPE

    fitted = fitted_picture(path, place.width / place.height, scratch)
    added = page.shapes.add_picture(str(fitted), place.left, place.top, place.width, place.height)
    if place.shape_type is not None and place.shape_type.name == "AUTO_SHAPE" and "OVAL" in str(place.auto_shape_type):
        added.auto_shape_type = MSO_SHAPE.OVAL
    added.name = place.name
    place._element.addprevious(added._element)
    place._element.getparent().remove(place._element)


def thumbnail_of_file(path: Path, out: Path) -> None:
    """A small JPEG data URI of a picture, for the window's preview, written to `out` as JSON."""
    import base64
    import io

    picture = open_picture(path).convert("RGB")
    picture.thumbnail((PHOTO_THUMBNAIL_PIXELS, PHOTO_THUMBNAIL_PIXELS))
    buffer = io.BytesIO()
    picture.save(buffer, "JPEG", quality=75)
    uri = "data:image/jpeg;base64," + base64.b64encode(buffer.getvalue()).decode("ascii")
    out.write_text(json.dumps({"thumbnail": uri}), encoding="utf-8")


def set_text(shape, value) -> None:
    """Replaces the text of a box, keeping the look of its paragraphs (the first one's for the
    first item, and so on; the last one's for any further item)."""
    items = [value] if isinstance(value, str) else [str(v) for v in value]
    items = [i for i in items if i.strip()] or [""]
    body = shape.text_frame._txBody
    paragraphs = body.findall(tag("a:p"))
    filled = [p for p in paragraphs if paragraph_text(p).strip()]
    if not filled:
        raise ToolError("Une zone de texte du modèle est vide.")
    blank = next(
        (p for p in paragraphs[paragraphs.index(filled[0]) : paragraphs.index(filled[-1]) + 1] if not paragraph_text(p).strip()),
        None,
    )
    built = []
    for position, item in enumerate(items):
        if position and blank is not None:
            built.append(copy.deepcopy(blank))
        paragraph = copy.deepcopy(filled[min(position, len(filled) - 1)])
        runs = paragraph.findall(tag("a:r"))
        if not runs:
            raise ToolError("Une zone de texte du modèle n'a pas de texte à remplacer.")
        runs[0].find(tag("a:t")).text = item
        for extra in runs[1:] + paragraph.findall(tag("a:br")) + paragraph.findall(tag("a:fld")):
            paragraph.remove(extra)
        built.append(paragraph)
    for old in paragraphs:
        body.remove(old)
    for new in built:
        body.append(new)


def drop_section_list(deck) -> None:
    """The sections of the template name its old pages; they would be dangling after the build."""
    extensions = deck.part._element.find(tag("p:extLst"))
    if extensions is None:
        return
    for extension in list(extensions):
        if extension.get("uri") == SECTION_LIST_URI:
            extensions.remove(extension)


def build(template: Path, plan_file: Path, out: Path) -> None:
    plan = json.loads(plan_file.read_text(encoding="utf-8"))
    deck = Presentation(str(template))
    originals = list(deck.slides)
    wanted = plan.get("slides") or []
    if not wanted:
        raise ToolError("Le plan ne contient aucune page.")
    for number, entry in enumerate(wanted, start=1):
        index = entry.get("source")
        if not isinstance(index, int) or not 1 <= index <= len(originals):
            raise ToolError(f"Page {number} : la page {index} n'existe pas dans le modèle.")
        page = clone_slide(deck, originals[index - 1])
        for raw_id, value in (entry.get("texts") or {}).items():
            shape = find_shape(page, int(raw_id))
            if shape is None:
                raise ToolError(f"Page {number} : la zone {raw_id} n'existe pas sur la page {index} du modèle.")
            set_text(shape, value)
        for raw_id, picture_path in (entry.get("pictures") or {}).items():
            place = find_photo_place(page, int(raw_id))
            if place is None:
                raise ToolError(f"Page {number} : la place de photo {raw_id} n'existe pas sur la page {index} du modèle.")
            put_picture(page, place, Path(picture_path), out.parent / f"photo-{number}-{raw_id}")

    # Remove the template's own pages, whatever the plan did not use.
    id_list = deck.slides._sldIdLst
    for slide_id in list(id_list)[: len(originals)]:
        deck.part.drop_rel(slide_id.rId)
        id_list.remove(slide_id)
    drop_section_list(deck)
    deck.save(str(out))
    print(f"{len(wanted)} pages créées.")


def main(argv: list[str]) -> int:
    try:
        if len(argv) == 4 and argv[1] == "catalog":
            catalog(Path(argv[2]), Path(argv[3]))
        elif len(argv) == 5 and argv[1] == "build":
            build(Path(argv[2]), Path(argv[3]), Path(argv[4]))
        elif len(argv) == 4 and argv[1] == "thumbnail":
            thumbnail_of_file(Path(argv[2]), Path(argv[3]))
        else:
            raise ToolError("Usage : template_tool.py catalog|build|thumbnail ...")
    except ToolError as error:
        print(str(error))
        return 2
    except Exception as error:  # noqa: BLE001 - the user needs one readable line, not a traceback
        print(f"Le modèle n'a pas pu être lu ou rempli : {type(error).__name__}: {error}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
