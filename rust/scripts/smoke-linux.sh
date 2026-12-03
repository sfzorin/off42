#!/usr/bin/env bash
# Headless smoke checks for the experimental Linux build.
# Usage: scripts/smoke-linux.sh BIN_DIR
# BIN_DIR holds PDF42, DOC42, XLS42, PPT42, IMG42, SCN42 and LBL42 (any case).
set -euo pipefail
bin_dir=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app() {
  local name=$1; shift
  if [ -x "$bin_dir/$name" ]; then "$bin_dir/$name" "$@"; else "$bin_dir/$(echo "$name" | tr 'A-Z' 'a-z')" "$@"; fi
}
expect() { grep -q -- "$1" || { echo "FAIL: expected '$1' ($2)"; exit 1; }; }

for a in PDF42 DOC42 XLS42 PPT42 IMG42 SCN42 LBL42; do
  app "$a" --version | expect "$a" "$a --version"
  app "$a" --formats > /dev/null
done

printf '# Heading\n\nLinux *preview* text.\n' > "$work/a.md"
app DOC42 --convert "$work/a.md" "$work/a.docx"
app DOC42 --convert "$work/a.md" "$work/a.odt"
app DOC42 --convert "$work/a.md" "$work/a.rtf"
app DOC42 --text "$work/a.docx" | expect "Linux preview text" "DOC42 DOCX round trip"
app DOC42 --text "$work/a.odt" | expect "Heading" "DOC42 ODT round trip"

printf 'name,value\nalpha,2\nbeta,=B2*21\n' > "$work/s.csv"
app XLS42 --convert "$work/s.csv" "$work/s.xlsx"
app XLS42 --convert "$work/s.xlsx" "$work/s.ods"
app XLS42 --table "$work/s.xlsx" | expect "42" "XLS42 formula through XLSX"
app XLS42 --table "$work/s.ods" | expect "beta" "XLS42 ODS round trip"

app IMG42 --convert "$here/crates/win42/fixtures/ocr-english.png" "$work/i.jpg"
app IMG42 --convert "$work/i.jpg" "$work/i.png"
app IMG42 --items "$work/i.png" | expect "Frame 1" "IMG42 JPEG/PNG round trip"

pdf="$here/apps/pdf42/fixtures/page-export.pdf"
app PDF42 --items "$pdf" | expect "Page 3" "PDF42 page list"
app PDF42 --convert "$pdf" "$work/copy.pdf"
app PDF42 --export 80 "$pdf" "$work/page.pdf"
app PDF42 --items "$work/page.pdf" | expect "Page 1" "PDF42 page extraction"
app PDF42 --export 81 "$pdf" "$work/pages.zip"
test -s "$work/pages.zip" || { echo "FAIL: PDF42 split ZIP"; exit 1; }

printf 'Name,Code\nAnn,000742\nBob,000743\n' > "$work/l.csv"
app LBL42 --convert "$work/l.csv" "$work/l.lbl42"
app LBL42 --text "$work/l.lbl42" | expect "000742" "LBL42 list keeps leading zeros"
app LBL42 --text "$work/l.lbl42" | expect "2 labels" "LBL42 label count"
app LBL42 --export 34 "$work/l.lbl42" "$work/l.pdf"
"$bin_dir/off42" info "$work/l.pdf" | expect "pages: 1" "LBL42 sheet PDF"
app LBL42 --export 35 "$work/l.lbl42" "$work/l.zpl"
expect '\^XA' "LBL42 printer file" < "$work/l.zpl"

cli="$bin_dir/off42"
"$cli" --version | expect "off42" "off42 --version"
"$cli" convert "$work/a.md" "$work/cli.docx"
"$cli" convert "$work/cli.docx" "$work/cli.pdf"
"$cli" text "$work/cli.pdf" | expect "Linux preview text" "off42 DOCX to PDF"
"$cli" convert "$work/s.csv" "$work/cli.ods"
"$cli" text "$work/cli.ods" | expect "42" "off42 CSV to ODS formula"
"$cli" pdf merge "$work/merged.pdf" "$pdf" "$work/cli.pdf"
"$cli" info "$work/merged.pdf" | expect "pages: 4" "off42 pdf merge"
"$cli" pdf extract "$work/merged.pdf" "4" "$work/last.pdf"
"$cli" text "$work/last.pdf" | expect "Heading" "off42 pdf extract"
"$cli" convert "$work/merged.pdf" "$work/merged.txt"
expect "Heading" "off42 PDF text export" < "$work/merged.txt"
"$cli" pdf compare "$work/cli.pdf" "$work/last.pdf" | expect "No differences" "off42 pdf compare"
"$cli" pdf extract "$work/merged.pdf" "1-2" "$work/split.zip" --split
test -s "$work/split.zip" || { echo "FAIL: off42 split ZIP"; exit 1; }
"$cli" barcode datamatrix "SN-0001" "$work/code.png"
"$cli" labels "$work/labels.pdf" --code code128 ITEM-0001 ITEM-0002
"$cli" info "$work/labels.pdf" | expect "pages: 1" "off42 labels"
"$cli" marks render ce "$work/ce.png"
"$cli" signature "Ann Lee" "$work/sig" --count 2 --seed 7
"$cli" stamp ru.simple "$work/stamp" --count 1 --seed 3
for f in code.png ce.png sig-1.png sig-2.png stamp-1.png; do
  test -s "$work/$f" || { echo "FAIL: off42 did not write $f"; exit 1; }
done

echo "Linux smoke checks passed"
