"""PDF -> DOCX dla Konvert (na bazie pdf2docx).

Użycie: pdf2docx convert <wejście.pdf> <wyjście.docx>

Względem samego pdf2docx:
* łączy wiersze akapitu spacją (PDF-y z przeglądarek i Worda nie mają spacji
  na końcu wiersza, przez co słowa się sklejały),
* poprawia atrybuty XML, których Word nie akceptuje (ułamkowe grubości
  obramowań, kolory z „#”),
* układ wielokolumnowy (np. pasek boczny w CV, nagłówek faktury) zapisuje jako
  niewidoczną tabelę zamiast sekcji z kolumnami prasowymi; sekcje z kolumnami
  rozjeżdżają się w LibreOffice, Google Docs i przy edycji w Wordzie,
* zamienia darmowe odpowiedniki czcionek z PDF-ów (Carlito, Liberation...) na
  czcionki o tych samych wymiarach dostępne w Windows (Calibri, Arial...), żeby
  w Wordzie tekst łamał się tak samo jak w PDF-ie,
* zwraca kod błędu, gdy konwersja się nie uda (pdf2docx domyślnie pomija strony).
"""

import os
import re
import shutil
import sys
import tempfile
import zipfile


def _patch_line_join():
    from pdf2docx.text.Line import Line

    original = Line.make_docx

    def make_docx(self, p):
        original(self, p)
        if self.line_break or not p.runs:
            return
        last = p.runs[-1]
        text = last.text
        if text and not text[-1].isspace() and text[-1] not in "-­/‐‑":
            last.text = text + " "

    Line.make_docx = make_docx

    from pdf2docx.common.share import TextAlignment
    from pdf2docx.text.TextBlock import TextBlock

    block_original = TextBlock.make_docx

    def size_of(line):
        sizes = [getattr(s, "size", 0) for s in line.spans if getattr(s, "text", "").strip()]
        return max(sizes) if sizes else 0

    def block_make_docx(self, p):
        lines = list(self.lines)
        for cur, nxt in zip(lines, lines[1:]):
            if cur.line_break:
                continue
            a, b = size_of(cur), size_of(nxt)
            next_row = nxt.bbox[1] >= cur.bbox[3] - 1
            # tytuł i tekst pod nim to osobne wiersze, nie jeden płynący akapit
            if next_row and a and b and max(a, b) / min(a, b) > 1.25:
                cur.line_break = 1
        if self.alignment == TextAlignment.LEFT:
            # wcięcie z prawej tylko przenosi tekst do nowej linii, gdy czcionka
            # u odbiorcy jest odrobinę szersza; szerokość wyznacza kolumna
            self.right_space = 0
        return block_original(self, p)

    TextBlock.make_docx = block_make_docx


def _patch_tables():
    from docx.enum.table import WD_ROW_HEIGHT
    from docx.shared import Pt
    from pdf2docx.table.Row import Row
    from pdf2docx.table.TableBlock import TableBlock

    row_original = Row.make_docx

    def row_make_docx(self, table, idx_row):
        row_original(self, table, idx_row)
        # „dokładna” wysokość ucina tekst, gdy u odbiorcy czcionka jest inna
        table.rows[idx_row].height_rule = WD_ROW_HEIGHT.AT_LEAST

    table_original = TableBlock.make_docx

    def table_make_docx(self, table):
        table_original(self, table)
        # pdf2docx ustawia tylko szerokości komórek; siatka tabeli zostaje równa,
        # a według niej układają tabelę LibreOffice i Word przy stałym układzie
        for j, column in enumerate(table.columns):
            for row in self._rows:
                cell = row._cells[j] if j < len(row._cells) else None
                if cell is not None and bool(cell) and cell.merged_cells[1] == 1:
                    x0, _, x1, _ = cell.bbox
                    column.width = Pt(x1 - x0)
                    break

    Row.make_docx = row_make_docx
    TableBlock.make_docx = table_make_docx


def _patch_columns():
    from docx.oxml import OxmlElement
    from docx.oxml.ns import qn
    from docx.shared import Pt
    from pdf2docx.common import constants
    from pdf2docx.common.docx import reset_paragraph_format
    from pdf2docx.layout.Sections import Sections

    def spacer(doc, height):
        p = doc.add_paragraph()
        line = min(height, 11)
        pf = reset_paragraph_format(p, line_spacing=Pt(max(line, constants.MIN_LINE_SPACING)))
        pf.space_after = Pt(max(height - line, 0))

    def zero_cell_margins(table):
        tbl_pr = table._tbl.tblPr
        mar = OxmlElement("w:tblCellMar")
        for side in ("top", "left", "bottom", "right"):
            el = OxmlElement(f"w:{side}")
            el.set(qn("w:w"), "0")
            el.set(qn("w:type"), "dxa")
            mar.append(el)
        tbl_pr.append(mar)

    def make_docx(self, doc):
        if not self:
            return
        n = len(doc.paragraphs)
        prev_bottom = None
        for section in self:
            cols = list(section)
            top = min(c.bbox[1] for c in cols)
            # pdf2docx mierzy odstęp od dołu OSTATNIEJ kolumny poprzedniej sekcji,
            # przez co pod krótką prawą kolumną robiła się duża dziura; liczymy
            # od najniższej kolumny
            if prev_bottom is None:
                before = section.before_space - (cols[0].bbox[1] - top)
            else:
                before = top - prev_bottom
            prev_bottom = max(c.bbox[3] for c in cols)
            if before > constants.MINOR_DIST:
                spacer(doc, before)
            if section.num_cols < 2:
                for column in cols:
                    column.make_docx(doc)
                continue
            table = doc.add_table(rows=1, cols=section.num_cols)
            table.autofit = False
            zero_cell_margins(table)
            last = section.num_cols - 1
            for i, column in enumerate(section):
                width = column.bbox[2] - column.bbox[0] + (section.space if i < last else 0)
                table.columns[i].width = Pt(width)
                cell = table.cell(0, i)
                cell.width = Pt(width)
                offset = column.bbox[1] - top
                if offset > 1:
                    spacer(cell, offset)
                column.make_docx(cell)
                # komórka startuje z pustym akapitem – usuń go, jeśli jest treść
                first = cell.paragraphs[0] if cell.paragraphs else None
                if first is not None and len(cell._tc) > 2 and not first.text and not first.runs:
                    first._p.getparent().remove(first._p)
            # dwie tabele obok siebie Word skleja; mały akapit je rozdziela
            p = doc.add_paragraph()
            reset_paragraph_format(p, Pt(constants.MIN_LINE_SPACING))
        if n < len(doc.paragraphs):
            for image in self.parent.float_images:
                image.make_docx(doc.paragraphs[n])

    Sections.make_docx = make_docx


_NUM_ATTR = re.compile(r'(w:(?:sz|w|space|val|before|after|line|left|right|firstLine|hanging))="(-?\d+\.\d+)"')
# Czcionki metrycznie zgodne: w Windows są te po prawej, LibreOffice i tak
# podstawia z powrotem odpowiedniki z lewej.
_FONT_MAP = {
    "carlito": "Calibri",
    "caladea": "Cambria",
    "liberation sans": "Arial",
    "liberation sans narrow": "Arial Narrow",
    "liberation serif": "Times New Roman",
    "liberation mono": "Courier New",
    "arimo": "Arial",
    "tinos": "Times New Roman",
    "cousine": "Courier New",
    "helvetica": "Arial",
    "times": "Times New Roman",
    "times-roman": "Times New Roman",
    "courier": "Courier New",
}
_FONT_ATTR = re.compile(r'(w:(?:ascii|hAnsi|eastAsia|cs))="([^"]*)"')


def _map_font(m):
    name = _FONT_MAP.get(m.group(2).strip().lower(), m.group(2))
    return f'{m.group(1)}="{name}"'


_COLOR_ATTR = re.compile(r'(w:(?:color|fill))="#([0-9A-Fa-f]{6})"')


def _sanitize(path):
    tmp = path + ".tmp"
    with zipfile.ZipFile(path) as zin, zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename.startswith("word/") and item.filename.endswith(".xml"):
                xml = data.decode("utf-8")
                xml = _NUM_ATTR.sub(lambda m: f'{m.group(1)}="{round(float(m.group(2)))}"', xml)
                xml = _COLOR_ATTR.sub(r'\1="\2"', xml)
                xml = _FONT_ATTR.sub(_map_font, xml)
                data = xml.encode("utf-8")
            zout.writestr(item, data)
    os.replace(tmp, path)


def convert(src, dst):
    from pdf2docx import Converter

    _patch_line_join()
    _patch_columns()
    _patch_tables()
    work = tempfile.mkdtemp(prefix="konvert-pdf2docx-")
    try:
        out = os.path.join(work, "out.docx")
        cv = Converter(src)
        try:
            if cv.fitz_doc.needs_pass:
                raise RuntimeError("PDF jest zabezpieczony hasłem")
            cv.convert(out, ignore_page_error=False, multi_processing=False)
        finally:
            cv.close()
        _sanitize(out)
        shutil.move(out, dst)
    finally:
        shutil.rmtree(work, ignore_errors=True)


def main(argv):
    if len(argv) != 4 or argv[1] != "convert":
        print("użycie: pdf2docx convert <wejście.pdf> <wyjście.docx>", file=sys.stderr)
        return 2
    try:
        convert(argv[2], argv[3])
    except Exception as e:  # komunikat trafia do Konvert jako treść błędu
        print(f"Błąd konwersji PDF: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    import logging

    logging.disable(logging.WARNING)
    sys.exit(main(sys.argv))
