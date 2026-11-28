# Konvert

Desktopowy konwerter plików na Windows, macOS i Linux. Działa w pełni offline:
przeciągasz pliki, wybierasz format docelowy i klikasz **Konwertuj**.

Zbudowany na **Tauri 2** (interfejs React + TypeScript, rdzeń w Rust). Samą konwersję
wykonują sprawdzone, darmowe programy („silniki”), które Konvert wykrywa w systemie.

## Co już działa

- przeciąganie i upuszczanie plików, wybór z okna dialogowego, pliki z wiersza poleceń
- kolejka wielu plików naraz z postępem (procentowym dla audio i wideo), anulowanie i ponawianie
- wybór formatu osobno dla każdego pliku albo jednym kliknięciem dla wszystkich
- trzy poziomy jakości, zapis obok oryginału lub do wybranego folderu, bez nadpisywania istniejących plików
- panel silników: co jest zainstalowane, ile konwersji odblokowuje i skąd pobrać brakujące

## Silniki i konwersje

| Silnik | Formaty |
|---|---|
| **FFmpeg** | audio: MP3, WAV, FLAC, AAC, M4A, OGG, OPUS, WMA, AIFF · wideo: MP4, MKV, AVI, MOV, WEBM, FLV, WMV, M4V, MPG, TS, 3GP · wideo → GIF · dźwięk z wideo |
| **ImageMagick** | JPG, PNG, WEBP, AVIF, HEIC, GIF, BMP, TIFF, ICO, SVG, PSD, TGA, RAW (CR2/NEF/ARW/DNG) → obrazy i PDF |
| **LibreOffice** | DOCX/DOC/ODT/RTF/TXT/HTML, XLSX/XLS/ODS/CSV, PPTX/PPT/ODP ↔ siebie nawzajem i → PDF |
| **Pandoc** | Markdown, HTML, DOCX, ODT, EPUB, reStructuredText, LaTeX, Org, Jupyter, FB2, RTF |
| **Calibre** | EPUB, MOBI, AZW3, FB2 ↔ siebie nawzajem, → PDF/TXT/DOCX |
| **Poppler** | PDF → PNG/JPG/TIFF (każda strona osobno), PDF → TXT |
| **Wbudowany** | JSON ↔ YAML ↔ TOML, CSV ↔ JSON/YAML (bez żadnych programów) |

Razem blisko 700 par konwersji. Dla każdej pary rejestr wybiera najlepszy
**zainstalowany** silnik (np. DOCX → PDF przez LibreOffice, DOCX → Markdown przez Pandoc).
Formaty, które wymagają brakującego programu, są widoczne w menu z dopiskiem „wymaga: …”.

### Instalacja silników (na razie ręczna)

- **Windows:** `winget install Gyan.FFmpeg ImageMagick.ImageMagick TheDocumentFoundation.LibreOffice JohnMacFarlane.Pandoc calibre.calibre`
- **macOS:** `brew install ffmpeg imagemagick pandoc poppler && brew install --cask libreoffice calibre`
- **Linux (Debian/Ubuntu):** `sudo apt install ffmpeg imagemagick libreoffice pandoc calibre poppler-utils`

Po instalacji kliknij w aplikacji **Silniki → Wykryj ponownie**. Dołączanie silników
do instalatora jest w planach.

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

## Struktura

```
src/                     interfejs React (App.tsx, api.ts, labels.ts, types.ts)
src-tauri/src/
  formats.rs             katalog formatów i aliasy rozszerzeń
  engines/               silniki: trait Engine + ffmpeg, imagemagick, libreoffice, pandoc, calibre, poppler, data
  registry.rs            mapowanie (wejście → wyjście) na najlepszy dostępny silnik
  runner.rs              uruchamianie procesów, postęp, anulowanie
  jobs.rs                kolejka zadań z ograniczeniem równoległości i zdarzeniami „job-update”
  lib.rs                 komendy Tauri
src-tauri/tests/         testy prawdziwych konwersji
```

Nowy silnik to jeden plik w `engines/` z implementacją `Engine`
(`detect`, `conversions`, `score`, `plan`) i wpis w `all_engines()`.

## Plan

- dołączenie silników do instalatora (bez ręcznej instalacji)
- operacje na PDF: łączenie, dzielenie, kompresja (Ghostscript, qpdf), OCR (Tesseract), PDF/A
- PDF → DOCX wysokiej jakości, archiwa (7-Zip), czcionki, modele 3D
- XML, zaawansowane ustawienia per format (rozdzielczość, bitrate, przycinanie)
