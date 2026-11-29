# Konvert

Desktopowy konwerter plików na Windows, macOS i Linux. Działa w pełni offline:
przeciągasz pliki, wybierasz format docelowy i klikasz **Konwertuj**.

Zbudowany na **Tauri 2** (interfejs React + TypeScript, rdzeń w Rust). Samą konwersję
wykonują sprawdzone, darmowe programy („silniki”), które Konvert wykrywa w systemie.

## Co już działa

- **Konwertuj:** przeciąganie i upuszczanie, kolejka wielu plików z postępem, anulowanie i ponawianie,
  format osobno dla każdego pliku albo jednym kliknięciem dla wszystkich, zapis obok oryginału
  lub do wybranego folderu bez nadpisywania
- **Ustawienia przy pliku:** rozdzielczość, przycinanie i maksymalny rozmiar wideo, jakość dźwięku,
  klatki z wideo co N sekund, rozmiar, waga i znak wodny zdjęć, usuwanie GPS i danych aparatu,
  odcienie szarości, zakres stron i DPI przy PDF → obrazy, PDF/A i limit MB przy → PDF
- **Narzędzia PDF:** łączenie, dzielenie, zmniejszanie, strony (obracanie, usuwanie, przestawianie
  przeciąganiem miniatur), hasło (dodaj i zdejmij), PDF/A-2b do urzędu
- **Tekst ze skanu (OCR):** podgląd rozpoznanego tekstu z zaznaczeniem niepewnych słów,
  poprawki przed zapisem, wynik jako Word, PDF z tekstem albo TXT (polski, angielski, niemiecki, ukraiński)
- **Zdjęcia hurtem:** miniatury, szacowany rozmiar po zmianie, zapis do folderu „Konvert” obok zdjęć
- **Zestawy:** gotowe ustawienia (np. „Zdjęcia na Allegro”, „Wideo na WhatsApp”, „Dokument do urzędu”,
  „Faktury do księgowej” łączące PDF w jeden) i własne zestawy zapisywane z kolejki
- **Menu Eksploratora Windows:** prawy przycisk na pliku → Konvert ▸ formaty, narzędzia i zestawy;
  konwersja w tle z powiadomieniem, bez otwierania okna (w Windows 11 pod „Pokaż więcej opcji”)
- jasny, ciemny i systemowy motyw, język polski i angielski, sprawdzanie aktualizacji

## Silniki i konwersje

| Silnik | Formaty |
|---|---|
| **FFmpeg** | audio: MP3, WAV, FLAC, AAC, M4A, OGG, OPUS, WMA, AIFF · wideo: MP4, MKV, AVI, MOV, WEBM, FLV, WMV, M4V, MPG, TS, 3GP · wideo → GIF · dźwięk z wideo |
| **ImageMagick** | JPG, PNG, WEBP, AVIF, HEIC, GIF, BMP, TIFF, ICO, SVG, PSD, TGA, RAW (CR2/NEF/ARW/DNG) → obrazy i PDF |
| **LibreOffice** | DOCX/DOC/ODT/RTF/TXT/HTML, XLSX/XLS/ODS/CSV, PPTX/PPT/ODP ↔ siebie nawzajem i → PDF |
| **pdf2docx** | PDF → DOCX/ODT/DOC: edytowalny dokument z akapitami, tabelami, obrazami i układem kolumn |
| **Pandoc** | Markdown, HTML, DOCX, ODT, EPUB, reStructuredText, LaTeX, Org, Jupyter, FB2, RTF |
| **Calibre** | EPUB, MOBI, AZW3, FB2 ↔ siebie nawzajem, → PDF/TXT/DOCX |
| **Poppler** | PDF → PNG/JPG/TIFF (każda strona osobno), PDF → TXT, miniatury stron |
| **qpdf** | łączenie, dzielenie, obracanie, usuwanie i przestawianie stron, hasła PDF |
| **Ghostscript** | zmniejszanie PDF, odcienie szarości, PDF/A-2b |
| **Tesseract OCR** | tekst ze skanów i zdjęć → DOCX, PDF z warstwą tekstu, TXT |
| **7-Zip** | ZIP, 7Z, RAR, TAR → ZIP, 7Z, TAR |
| **fontTools** | TTF, OTF, WOFF, WOFF2 ↔ siebie nawzajem |
| **FFmpeg (napisy)** | SRT, VTT, ASS ↔ siebie nawzajem, napisy z MKV/MP4 |
| **Wbudowany** | JSON ↔ YAML ↔ TOML, CSV ↔ JSON/YAML (bez żadnych programów) |

Razem blisko 680 par konwersji. Dla każdej pary rejestr wybiera najlepszy
**zainstalowany** silnik (np. DOCX → PDF przez LibreOffice, DOCX → Markdown przez Pandoc).
Formaty, które wymagają brakującego programu, są widoczne w menu z dopiskiem „wymaga: …”.

### Silniki w zestawie

Instalator dla **Windows** zawiera wszystkie silniki, więc użytkownik niczego nie
doinstalowuje. Aplikacja szuka programów w tej kolejności: silniki dołączone do
aplikacji (`<zasoby>/engines`), potem `PATH`, potem typowe miejsca instalacji.

Silniki do paczki pobiera `scripts/fetch-engines.ps1` (uruchamiany automatycznie w CI):

```powershell
pwsh ./scripts/fetch-engines.ps1        # do src-tauri/engines
```

Na macOS i Linux silniki są na razie wykrywane w systemie:

- **macOS:** `brew install ffmpeg imagemagick pandoc poppler qpdf ghostscript tesseract tesseract-lang sevenzip && brew install --cask libreoffice calibre`
- **Linux (Debian/Ubuntu):** `sudo apt install ffmpeg imagemagick libreoffice pandoc calibre poppler-utils qpdf ghostscript tesseract-ocr tesseract-ocr-pol p7zip-full`
- **Czcionki:** `pip install -r scripts/fonts-requirements.txt` i skrypt `fonts-konvert` w `PATH`,
  który uruchamia `python scripts/fonts_konvert.py "$@"`
- **PDF → Word:** `pip install -r scripts/pdf2docx-requirements.txt` i skrypt `pdf2docx-konvert`
  w `PATH`, który uruchamia `python scripts/pdf2docx_konvert.py "$@"`

W Windows pdf2docx jest budowany przez `fetch-engines.ps1` (PyInstaller) razem
z nakładką `scripts/pdf2docx_konvert.py`, która poprawia łączenie wierszy,
tabele i układ wielokolumnowy, tak żeby dokument wyglądał jak PDF także
w LibreOffice i Google Docs.

Instalator Windows używa własnego szablonu NSIS (`src-tauri/windows/installer.nsi`)
bez kompresji „solid”, bo silniki zajmują razem ponad 2 GB. Przy odinstalowaniu
usuwa też menu Eksploratora (`src-tauri/windows/hooks.nsh`).

Dołączone programy są niezależnymi narzędziami na własnych licencjach (m.in. GPL dla
FFmpeg, Pandoc, Poppler i Calibre, AGPL dla Ghostscript, Apache 2.0 dla qpdf i Tesseract,
LGPL dla 7-Zip, MIT dla fontTools, MPL dla LibreOffice, licencja ImageMagick); ich
licencje leżą w odpowiednich katalogach `engines/`. pdf2docx (MIT) korzysta
z PyMuPDF na licencji AGPL, zgodnej z otwartym kodem Konvert.

## Prywatność

Konwersja odbywa się w całości na komputerze użytkownika: pliki nigdy nie są
wysyłane do sieci. Jedyne połączenie, które aplikacja nawiązuje sama, to
sprawdzenie aktualizacji (pobranie `latest.json` z wydań na GitHubie, bez żadnych
danych o plikach). Można je wyłączyć opcją „Sprawdzaj przy uruchomieniu”.
Pandoc z paczki działa w trybie `--sandbox`, więc nie pobiera obrazków z adresów URL.

## Uruchomienie dla programisty

Wymagania: Node.js 20+, Rust (stable) oraz [zależności systemowe Tauri](https://tauri.app/start/prerequisites/).

```bash
npm install
npm run tauri dev      # aplikacja w trybie deweloperskim
npm run tauri build    # instalator dla bieżącego systemu
```

Testy rdzenia (testy prawdziwych konwersji są pomijane, gdy brak danego silnika):

```bash
cd src-tauri && cargo test
```

Test **wszystkich** par konwersji z kontrolą jakości (obraz podobny do oryginału,
dźwięk o właściwej długości i nie cichy, tekst z polskimi znakami zachowany,
strony nie są puste, PDF → Word wygląda jak oryginał). Raport trafia do
`src-tauri/target/konvert-matrix.txt`; CI uruchamia go na Linuksie i na Windows
z silnikami z instalatora:

```bash
cd src-tauri && cargo test --test all_pairs -- --ignored --nocapture
KONVERT_PAIRS="pdf>docx,png>*" cargo test --test all_pairs -- --ignored   # tylko wybrane
```

## Struktura

```
src/                     interfejs React (App.tsx, views/, i18n.ts z tekstami PL i EN, api.ts, types.ts)
src-tauri/src/
  formats.rs             katalog formatów i aliasy rozszerzeń
  engines/               silniki: trait Engine + ffmpeg, imagemagick, libreoffice, pandoc, pdf2docx, calibre,
                         poppler, sevenzip, fonts, data; tools.rs: narzędzia PDF (qpdf, Ghostscript) i OCR
  settings.rs            ustawienia i zestawy (JSON w katalogu konfiguracji)
  shell_menu.rs, cli.rs  menu Eksploratora Windows i wywołania z wiersza poleceń
  previews.rs            miniatury PDF i zdjęć, podgląd OCR, szacowanie rozmiaru
  registry.rs            mapowanie (wejście → wyjście) na najlepszy dostępny silnik
  runner.rs              uruchamianie procesów, postęp, anulowanie
  jobs.rs                kolejka zadań z ograniczeniem równoległości i zdarzeniami „job-update”
  lib.rs                 komendy Tauri
src-tauri/tests/         testy prawdziwych konwersji (all_pairs.rs: wszystkie pary, features.rs: narzędzia i ustawienia)
```

Nowy silnik to jeden plik w `engines/` z implementacją `Engine`
(`detect`, `conversions`, `score`, `plan`) i wpis w `all_engines()`.

## Plan

- silniki w zestawie także dla macOS i Linux
- podpisany instalator (Smart App Control w Windows 11 blokuje niepodpisane programy)
- obserwowany folder (automatyczna konwersja nowych plików)
- modele 3D, XML, OCR skanów przy PDF → Word
