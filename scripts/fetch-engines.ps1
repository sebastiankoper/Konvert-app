<#
.SYNOPSIS
  Pobiera silniki konwersji dla Windows do src-tauri/engines, skąd trafiają do instalatora.

.DESCRIPTION
  Układ katalogu wynikowego (tego oczekuje aplikacja, zob. engines/*.rs):
    engines/ffmpeg/ffmpeg.exe
    engines/imagemagick/magick.exe
    engines/pandoc/pandoc.exe
    engines/poppler/pdftoppm.exe, pdftotext.exe
    engines/libreoffice/program/soffice.com
    engines/pdf2docx/pdf2docx.exe       (PDF -> Word; budowany z scripts/pdf2docx_konvert.py przez PyInstaller)
    engines/calibre/ebook-convert.exe   (e-booki, Kindle; pomiń przez -SkipCalibre)
    engines/tesseract/tesseract.exe     (OCR) + tessdata: pol, eng, deu, ukr (modele „best”)
    engines/ghostscript/bin/gswin64c.exe + iccprofiles/srgb.icc (zmniejszanie PDF, PDF/A)
    engines/qpdf/bin/qpdf.exe           (łączenie, dzielenie, strony, hasła PDF)
    engines/7zip/7z.exe, 7z.dll         (archiwa ZIP, 7Z, RAR, TAR)
    engines/fonttools/fonts-konvert.exe (czcionki; budowany z scripts/fonts_konvert.py przez PyInstaller)

  Instalator NSIS używa własnego szablonu bez kompresji „solid” (src-tauri/windows/installer.nsi),
  dlatego silniki mogą razem zajmować ponad 2 GB.

  Uruchom przed `npm run tauri build` na Windows:
    pwsh ./scripts/fetch-engines.ps1
#>
param(
  [string]$Dest = (Join-Path $PSScriptRoot '..\src-tauri\engines'),
  [switch]$SkipLibreOffice,
  [switch]$SkipCalibre,
  [switch]$Force
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # przyspiesza Invoke-WebRequest

$Dest = [IO.Path]::GetFullPath($Dest)
$Tmp = Join-Path ([IO.Path]::GetTempPath()) 'konvert-engines'
New-Item -ItemType Directory -Force -Path $Dest, $Tmp | Out-Null

$Headers = @{ 'User-Agent' = 'konvert-build' }
if ($env:GITHUB_TOKEN) { $Headers.Authorization = "Bearer $env:GITHUB_TOKEN" }

function Get-GitHubAsset([string]$Repo, [string]$Pattern) {
  $rel = Invoke-RestMethod "https://api.github.com/repos/$Repo/releases/latest" -Headers $Headers
  $asset = $rel.assets | Where-Object { $_.name -match $Pattern } | Select-Object -First 1
  if (-not $asset) { throw "Nie znaleziono pliku pasującego do '$Pattern' w $Repo ($($rel.tag_name))" }
  Write-Host "  $Repo $($rel.tag_name): $($asset.name)"
  return $asset.browser_download_url
}

function Save-File([string]$Url, [string]$Name) {
  $out = Join-Path $Tmp $Name
  if (-not (Test-Path $out)) {
    Write-Host "  pobieram $Url"
    Invoke-WebRequest -Uri $Url -OutFile $out -Headers @{ 'User-Agent' = 'konvert-build' } -MaximumRetryCount 3 -RetryIntervalSec 5
  }
  return $out
}

function Expand-Any([string]$Archive, [string]$To) {
  if (Test-Path $To) { Remove-Item -Recurse -Force $To }
  New-Item -ItemType Directory -Force -Path $To | Out-Null
  if ($Archive -match '\.zip$') {
    Expand-Archive -Path $Archive -DestinationPath $To -Force
  } else {
    & 7z x -y "-o$To" $Archive | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "7z nie rozpakował $Archive" }
  }
}

# Instalacja administracyjna MSI = samo rozpakowanie plików, bez instalowania w systemie.
function Expand-Msi([string]$Msi, [string]$To) {
  if (Test-Path $To) { Remove-Item -Recurse -Force $To }
  $p = Start-Process msiexec.exe -ArgumentList @('/a', "`"$Msi`"", '/qn', "TARGETDIR=`"$To`"") -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "msiexec /a zakończył się kodem $($p.ExitCode) dla $Msi" }
}

function Find-File([string]$Root, [string]$Name) {
  $f = Get-ChildItem -Path $Root -Recurse -Filter $Name -File | Select-Object -First 1
  if (-not $f) { throw "Nie znaleziono $Name w $Root" }
  return $f
}

function Engine-Done([string]$Name, [string]$Check) {
  return (-not $Force) -and (Test-Path (Join-Path $Dest "$Name\$Check"))
}

function Copy-Dir([string]$From, [string]$Name) {
  $target = Join-Path $Dest $Name
  if (Test-Path $target) { Remove-Item -Recurse -Force $target }
  New-Item -ItemType Directory -Force -Path $target | Out-Null
  Copy-Item -Path (Join-Path $From '*') -Destination $target -Recurse -Force
  return $target
}

# --- FFmpeg (audio/wideo) ---------------------------------------------------
if (-not (Engine-Done 'ffmpeg' 'ffmpeg.exe')) {
  Write-Host 'FFmpeg'
  $zip = Save-File 'https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip' 'ffmpeg.zip'
  Expand-Any $zip "$Tmp\ffmpeg"
  $exe = Find-File "$Tmp\ffmpeg" 'ffmpeg.exe'
  $t = Join-Path $Dest 'ffmpeg'
  New-Item -ItemType Directory -Force -Path $t | Out-Null
  Copy-Item $exe.FullName $t -Force
  Get-ChildItem "$Tmp\ffmpeg" -Recurse -Filter 'LICENSE*' | Select-Object -First 1 | Copy-Item -Destination $t
}

# --- ImageMagick (obrazy) ---------------------------------------------------
if (-not (Engine-Done 'imagemagick' 'magick.exe')) {
  Write-Host 'ImageMagick'
  $url = $null
  try {
    $page = Invoke-WebRequest 'https://imagemagick.org/archive/binaries/' -UseBasicParsing -Headers @{ 'User-Agent' = 'konvert-build' }
    $names = [regex]::Matches($page.Content, 'ImageMagick-7[0-9.\-]+-portable-Q16-x64\.zip') | ForEach-Object Value | Sort-Object -Unique
    if ($names) {
      $latest = $names | Sort-Object { [version](($_ -replace '^ImageMagick-', '' -replace '-portable.*$', '') -replace '-', '.') } | Select-Object -Last 1
      $url = "https://imagemagick.org/archive/binaries/$latest"
    }
  } catch { Write-Host "  imagemagick.org niedostępne: $_" }
  if (-not $url) { $url = Get-GitHubAsset 'ImageMagick/ImageMagick' 'portable-Q16-x64\.(zip|7z)$' }
  $arc = Save-File $url ("imagemagick" + [IO.Path]::GetExtension($url))
  Expand-Any $arc "$Tmp\imagemagick"
  $exe = Find-File "$Tmp\imagemagick" 'magick.exe'
  $t = Copy-Dir $exe.DirectoryName 'imagemagick'
  # Wersja przenośna zawiera własne ffmpeg.exe (~100 MB); mamy osobny FFmpeg.
  # Pozostałe programy (convert, identify...) to osobne wejścia; Konvert woła tylko magick.exe.
  foreach ($x in @('ffmpeg', 'compare', 'composite', 'conjure', 'convert', 'identify', 'mogrify', 'montage', 'stream', 'IMDisplay', 'dcraw', 'hp2xx')) {
    Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $t "$x.exe")
  }
}

# --- Pandoc (Markdown, HTML, LaTeX...) --------------------------------------
if (-not (Engine-Done 'pandoc' 'pandoc.exe')) {
  Write-Host 'Pandoc'
  $zip = Save-File (Get-GitHubAsset 'jgm/pandoc' 'windows-x86_64\.zip$') 'pandoc.zip'
  Expand-Any $zip "$Tmp\pandoc"
  $exe = Find-File "$Tmp\pandoc" 'pandoc.exe'
  Copy-Dir $exe.DirectoryName 'pandoc' | Out-Null
}

# --- Poppler (PDF -> obrazy/tekst) ------------------------------------------
if (-not (Engine-Done 'poppler' 'pdftoppm.exe')) {
  Write-Host 'Poppler'
  $zip = Save-File (Get-GitHubAsset 'oschwartz10612/poppler-windows' '^Release-.*\.zip$') 'poppler.zip'
  Expand-Any $zip "$Tmp\poppler"
  $exe = Find-File "$Tmp\poppler" 'pdftoppm.exe'
  Copy-Dir $exe.DirectoryName 'poppler' | Out-Null
}

# --- LibreOffice (dokumenty, arkusze, prezentacje) --------------------------
if (-not $SkipLibreOffice -and -not (Engine-Done 'libreoffice' 'program\soffice.com')) {
  Write-Host 'LibreOffice'
  $base = 'https://download.documentfoundation.org/libreoffice/stable/'
  $listing = (Invoke-WebRequest $base -UseBasicParsing -Headers @{ 'User-Agent' = 'konvert-build' }).Content
  $ver = [regex]::Matches($listing, 'href="(\d+\.\d+\.\d+)/"') | ForEach-Object { $_.Groups[1].Value } |
    Sort-Object { [version]$_ } | Select-Object -Last 1
  if (-not $ver) { throw 'Nie ustalono wersji LibreOffice' }
  Write-Host "  wersja $ver"
  $msi = Save-File "$base$ver/win/x86_64/LibreOffice_${ver}_Win_x86-64.msi" 'libreoffice.msi'
  Expand-Msi $msi "$Tmp\lo"
  $com = Find-File "$Tmp\lo" 'soffice.com'
  $root = Split-Path $com.DirectoryName -Parent     # katalog nad program\
  $t = Copy-Dir $root 'libreoffice'
  # Do konwersji w trybie headless nie są potrzebne: kopia MSI, pomoc, galeria,
  # szablony, słowniki, kreatory ani większość motywów ikon.
  Get-ChildItem $t -Filter '*.msi' -File | Remove-Item -Force
  foreach ($junk in @('help', 'readmes', 'share\gallery', 'share\template', 'share\extensions',
                      'share\autotext', 'share\wizards', 'share\wordbook', 'program\wizards')) {
    $p = Join-Path $t $junk
    if (Test-Path $p) { Remove-Item -Recurse -Force $p }
  }
  Get-ChildItem (Join-Path $t 'share\config') -Filter 'images_*.zip' -File -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -ne 'images_colibre.zip' } | Remove-Item -Force
}

# --- pdf2docx (PDF -> Word) -------------------------------------------------
# Budowany lokalnie: Python + pdf2docx + nakładka Konvert spakowane PyInstallerem
# do samodzielnego katalogu (użytkownik nie potrzebuje Pythona).
if (-not (Engine-Done 'pdf2docx' 'pdf2docx.exe')) {
  Write-Host 'pdf2docx'
  $py = (Get-Command python -ErrorAction Stop).Source
  $venv = Join-Path $Tmp 'pdf2docx-venv'
  if (Test-Path $venv) { Remove-Item -Recurse -Force $venv }
  & $py -m venv $venv
  if ($LASTEXITCODE -ne 0) { throw 'python -m venv nie powiódł się' }
  $vpy = Join-Path $venv 'Scripts\python.exe'
  & $vpy -m pip install --quiet --disable-pip-version-check -r (Join-Path $PSScriptRoot 'pdf2docx-requirements.txt')
  if ($LASTEXITCODE -ne 0) { throw 'pip install pdf2docx nie powiódł się' }
  $build = Join-Path $Tmp 'pdf2docx-build'
  & $vpy -m PyInstaller --noconfirm --clean --onedir --console --name pdf2docx `
    --distpath (Join-Path $build 'dist') --workpath (Join-Path $build 'work') --specpath $build `
    --collect-submodules pdf2docx --exclude-module tkinter --exclude-module matplotlib `
    --exclude-module onnxruntime --exclude-module pymupdf4llm --exclude-module pymupdf_layout `
    --exclude-module pymupdf.layout --exclude-module networkx --exclude-module sympy --exclude-module pandas `
    (Join-Path $PSScriptRoot 'pdf2docx_konvert.py')
  if ($LASTEXITCODE -ne 0) { throw 'PyInstaller nie zbudował pdf2docx' }
  $t = Copy-Dir (Join-Path $build 'dist\pdf2docx') 'pdf2docx'
  # OpenCV dołącza własne FFmpeg do wideo (~30 MB); pdf2docx używa tylko obrazów
  Get-ChildItem $t -Recurse -File -Filter 'opencv_videoio_ffmpeg*.dll' | Remove-Item -Force
  Write-Host '  największe pliki:'
  Get-ChildItem $t -Recurse -File | Sort-Object Length -Descending | Select-Object -First 8 |
    ForEach-Object { Write-Host ("    {0,7:N1} MB  {1}" -f ($_.Length / 1MB), $_.FullName.Substring($t.Length)) }
  # licencje: pdf2docx (MIT), PyMuPDF (AGPL), OpenCV (Apache 2.0) i reszta
  $lic = Join-Path $t 'licencje'
  New-Item -ItemType Directory -Force -Path $lic | Out-Null
  Get-ChildItem (Join-Path $venv 'Lib\site-packages') -Directory -Filter '*.dist-info' | ForEach-Object {
    $name = $_.Name -replace '\.dist-info$', ''
    Get-ChildItem $_.FullName -Recurse -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE)' } |
      ForEach-Object { Copy-Item $_.FullName (Join-Path $lic "$name-$($_.Name)") -Force }
  }
  # próba: bez argumentów program kończy się kodem 2 i komunikatem o użyciu
  & (Join-Path $t 'pdf2docx.exe') 2>$null
  if ($LASTEXITCODE -ne 2) { throw "pdf2docx.exe nie uruchamia się (kod $LASTEXITCODE)" }
}

# --- Tesseract OCR (tekst ze skanu) -----------------------------------------
# Instalator UB Mannheim (NSIS) rozpakowany 7-Zipem; modele językowe „best” z tesseract-ocr/tessdata_best.
if (-not (Engine-Done 'tesseract' 'tessdata\pol.traineddata')) {
  Write-Host 'Tesseract OCR'
  $url = $null
  try { $url = Get-GitHubAsset 'UB-Mannheim/tesseract' 'w64-setup.*\.exe$' } catch { Write-Host "  GitHub: $_" }
  if (-not $url) {
    $base = 'https://digi.bib.uni-mannheim.de/tesseract/'
    $listing = (Invoke-WebRequest $base -UseBasicParsing -Headers @{ 'User-Agent' = 'konvert-build' }).Content
    $name = [regex]::Matches($listing, 'tesseract-ocr-w64-setup-5[\w.\-]+\.exe') | ForEach-Object Value | Sort-Object -Unique | Select-Object -Last 1
    if (-not $name) { throw 'Nie znaleziono instalatora Tesseract' }
    $url = "$base$name"
  }
  $exe = Save-File $url 'tesseract-setup.exe'
  Expand-Any $exe "$Tmp\tesseract"
  $bin = Find-File "$Tmp\tesseract" 'tesseract.exe'
  $t = Copy-Dir $bin.DirectoryName 'tesseract'
  foreach ($junk in @('$PLUGINSDIR', 'doc', 'uninstall.exe')) {
    $p = Join-Path $t $junk
    if (Test-Path $p) { Remove-Item -Recurse -Force $p }
  }
  $td = Join-Path $t 'tessdata'
  New-Item -ItemType Directory -Force -Path $td | Out-Null
  # konfiguracja „tsv” jest potrzebna do podglądu OCR
  if (-not (Test-Path (Join-Path $td 'configs\tsv'))) { throw 'Brak tessdata\configs\tsv w paczce Tesseract' }
  foreach ($lang in @('pol', 'eng', 'deu', 'ukr')) {
    $f = Save-File "https://github.com/tesseract-ocr/tessdata_best/raw/main/$lang.traineddata" "$lang.traineddata"
    Copy-Item $f (Join-Path $td "$lang.traineddata") -Force
  }
  # osd (wykrywanie orientacji) zostaje z instalatora; pozostałe języki usuwamy
  Get-ChildItem $td -Filter '*.traineddata' -File | Where-Object { $_.BaseName -notin @('pol', 'eng', 'deu', 'ukr', 'osd') } | Remove-Item -Force
  & (Join-Path $t 'tesseract.exe') --tessdata-dir $td --list-langs
  if ($LASTEXITCODE -ne 0) { throw 'tesseract.exe nie uruchamia się' }
}

# --- Ghostscript (zmniejszanie PDF, PDF/A) ----------------------------------
if (-not (Engine-Done 'ghostscript' 'bin\gswin64c.exe')) {
  Write-Host 'Ghostscript'
  $exe = Save-File (Get-GitHubAsset 'ArtifexSoftware/ghostpdl-downloads' '^gs\d+w64\.exe$') 'ghostscript-setup.exe'
  Expand-Any $exe "$Tmp\gs"
  $bin = Find-File "$Tmp\gs" 'gswin64c.exe'
  $root = Split-Path $bin.DirectoryName -Parent     # katalog nad bin\
  $t = Copy-Dir $root 'ghostscript'
  foreach ($junk in @('$PLUGINSDIR', 'doc', 'examples', 'uninstgs.exe', 'bin\gswin64.exe')) {
    $p = Join-Path $t $junk
    if (Test-Path $p) { Remove-Item -Recurse -Force $p }
  }
  # profil sRGB do PDF/A (find_srgb_icc szuka ghostscript\iccprofiles\srgb.icc)
  $icc = Join-Path $t 'iccprofiles\srgb.icc'
  if (-not (Test-Path $icc)) {
    $found = Get-ChildItem $t -Recurse -File -Filter 'srgb.icc' | Select-Object -First 1
    if (-not $found) { throw 'Brak profilu srgb.icc w paczce Ghostscript' }
    New-Item -ItemType Directory -Force -Path (Split-Path $icc) | Out-Null
    Copy-Item $found.FullName $icc
  }
}

# --- qpdf (łączenie, dzielenie, strony, hasła) ------------------------------
if (-not (Engine-Done 'qpdf' 'bin\qpdf.exe')) {
  Write-Host 'qpdf'
  $zip = Save-File (Get-GitHubAsset 'qpdf/qpdf' 'msvc64\.zip$') 'qpdf.zip'
  Expand-Any $zip "$Tmp\qpdf"
  $bin = Find-File "$Tmp\qpdf" 'qpdf.exe'
  $t = Copy-Dir (Split-Path $bin.DirectoryName -Parent) 'qpdf'
  foreach ($junk in @('include', 'lib', 'doc')) {
    $p = Join-Path $t $junk
    if (Test-Path $p) { Remove-Item -Recurse -Force $p }
  }
}

# --- 7-Zip (archiwa) --------------------------------------------------------
if (-not (Engine-Done '7zip' '7z.exe')) {
  Write-Host '7-Zip'
  $exe = Save-File (Get-GitHubAsset 'ip7z/7zip' '^7z\d+-x64\.exe$') '7zip-setup.exe'
  Expand-Any $exe "$Tmp\7zip"
  $t = Join-Path $Dest '7zip'
  if (Test-Path $t) { Remove-Item -Recurse -Force $t }
  New-Item -ItemType Directory -Force -Path $t | Out-Null
  foreach ($f in @('7z.exe', '7z.dll', 'License.txt')) {
    Copy-Item (Find-File "$Tmp\7zip" $f).FullName $t
  }
  & (Join-Path $t '7z.exe') i | Select-String -Pattern 'Rar5' | Select-Object -First 1
}

# --- fonts-konvert (czcionki) -----------------------------------------------
if (-not (Engine-Done 'fonttools' 'fonts-konvert.exe')) {
  Write-Host 'fonts-konvert (fontTools)'
  $py = (Get-Command python -ErrorAction Stop).Source
  $venv = Join-Path $Tmp 'fonts-venv'
  if (Test-Path $venv) { Remove-Item -Recurse -Force $venv }
  & $py -m venv $venv
  if ($LASTEXITCODE -ne 0) { throw 'python -m venv nie powiódł się' }
  $vpy = Join-Path $venv 'Scripts\python.exe'
  & $vpy -m pip install --quiet --disable-pip-version-check -r (Join-Path $PSScriptRoot 'fonts-requirements.txt')
  if ($LASTEXITCODE -ne 0) { throw 'pip install fonttools nie powiódł się' }
  $build = Join-Path $Tmp 'fonts-build'
  & $vpy -m PyInstaller --noconfirm --clean --onedir --console --name fonts-konvert `
    --distpath (Join-Path $build 'dist') --workpath (Join-Path $build 'work') --specpath $build `
    --collect-submodules fontTools --exclude-module tkinter `
    (Join-Path $PSScriptRoot 'fonts_konvert.py')
  if ($LASTEXITCODE -ne 0) { throw 'PyInstaller nie zbudował fonts-konvert' }
  $t = Copy-Dir (Join-Path $build 'dist\fonts-konvert') 'fonttools'
  $lic = Join-Path $t 'licencje'
  New-Item -ItemType Directory -Force -Path $lic | Out-Null
  Get-ChildItem (Join-Path $venv 'Lib\site-packages') -Directory -Filter '*.dist-info' | ForEach-Object {
    $name = $_.Name -replace '\.dist-info$', ''
    Get-ChildItem $_.FullName -Recurse -File | Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE)' } |
      ForEach-Object { Copy-Item $_.FullName (Join-Path $lic "$name-$($_.Name)") -Force }
  }
  & (Join-Path $t 'fonts-konvert.exe') 2>$null
  if ($LASTEXITCODE -ne 2) { throw "fonts-konvert.exe nie uruchamia się (kod $LASTEXITCODE)" }
}

# --- Calibre (e-booki) ------------------------------------------------------
if (-not $SkipCalibre -and -not (Engine-Done 'calibre' 'ebook-convert.exe')) {
  Write-Host 'Calibre'
  # Instalatory Calibre są w wydaniach na GitHubie; serwer calibre-ebook.com jako zapas.
  try {
    $url = Get-GitHubAsset 'kovidgoyal/calibre' '^calibre-64bit-[\d.]+\.msi$'
  } catch {
    $rel = Invoke-RestMethod 'https://api.github.com/repos/kovidgoyal/calibre/releases/latest' -Headers $Headers
    $ver = $rel.tag_name.TrimStart('v')
    $url = "https://download.calibre-ebook.com/$ver/calibre-64bit-$ver.msi"
  }
  $msi = Save-File $url 'calibre.msi'
  Expand-Msi $msi "$Tmp\calibre"
  $exe = Find-File "$Tmp\calibre" 'ebook-convert.exe'
  Copy-Dir $exe.DirectoryName 'calibre' | Out-Null
}

# --- Podsumowanie -----------------------------------------------------------
Write-Host ''
Write-Host "Silniki w $Dest"
$total = 0
Get-ChildItem $Dest -Directory | ForEach-Object {
  $mb = [math]::Round(((Get-ChildItem $_.FullName -Recurse -File | Measure-Object Length -Sum).Sum / 1MB), 1)
  $total += $mb
  Write-Host ("  {0,-12} {1,8} MB" -f $_.Name, $mb)
}
Write-Host ("  {0,-12} {1,8} MB" -f 'RAZEM', $total)
# Szablon NSIS kompresuje pliki osobno, więc limit 2 GB dotyczy skompresowanego instalatora, nie silników.

# Szybki test, czy programy się uruchamiają
& (Join-Path $Dest 'ffmpeg\ffmpeg.exe') -hide_banner -version | Select-Object -First 1
& (Join-Path $Dest 'imagemagick\magick.exe') -version | Select-Object -First 1
& (Join-Path $Dest 'pandoc\pandoc.exe') --version | Select-Object -First 1
& (Join-Path $Dest 'poppler\pdftoppm.exe') -v 2>&1 | Select-Object -First 1
& (Join-Path $Dest 'ghostscript\bin\gswin64c.exe') --version
& (Join-Path $Dest 'qpdf\bin\qpdf.exe') --version | Select-Object -First 1
& (Join-Path $Dest 'tesseract\tesseract.exe') --version 2>&1 | Select-Object -First 1

# pdftoppm -v kończy się kodem różnym od 0, a to nie jest błąd
exit 0
