off42 — Linux preview (experimental)

Contents: off42 (command line) and PDF42, DOC42, XLS42, PPT42, IMG42, SCN42, LBL42 (experimental windows). Unsigned.
Needs glibc; the windows also need OpenGL and an X11 or Wayland session.

  ./off42 --help                          all commands
  ./off42 convert report.docx report.pdf  documents, sheets, slides, images; plain-layout PDF
  ./off42 text book.xlsx                  text of documents, sheets, slides and PDF
  ./off42 pdf merge all.pdf a.pdf b.pdf   also: pdf extract IN 1,3-5 OUT [--split], pdf compare OLD NEW
  ./off42 convert scan.pdf scan.docx      PDF text to TXT, RTF, HTML or DOCX (text only)
  ./off42 labels sheet.pdf --code qr A-1 A-2   also: barcode, marks, signature, stamp

Run an app:            ./DOC42 [file]
Install for this user: ./install.sh   (copies to ~/.local/opt/off42, adds menu entries and ~/.local/bin links)

The window is a simple shared front end: page/sheet/slide list, document text or cell table, image preview,
a bundled PDFium viewer, a Commands menu, Export (file actions) and Save As (the format follows the file extension).

PDF42 shows PDF pages offline and exports selected pages to a ZIP of PNG or JPEG images. Keep libpdfium.so next to the executables.
DOC42 displays styled paragraphs, headings, tables and pictures. Click editable text in a paragraph or table cell to change it.
LBL42 makes labels: pick a finished label or the sheet you have, fill it once, from a list (CSV/XLSX) or with
numbers, then save an A4 PDF or a file for a label printer. In XLS42, Production → Create Labels… opens the
selected range in LBL42 (keep both executables in the same folder).
For scanner capture in SCN42, install scanimage (sane-utils on Debian/Ubuntu) and the SANE backend for your device.
Choose Source and select your scanner's flatbed or feeder. From Scanner adds the acquired pages to the project.
You can also open a scanned image and use Recognize Text with an installed Tesseract executable and language pack.
Save the scan project to keep the recognized words, or choose File → Save as → Export PDF to create a searchable PDF.

App command line (every app):
  --convert IN OUT     open IN and save OUT, e.g. DOC42 --convert notes.md notes.docx
  --text FILE          print document text
  --items FILE         print pages, sheets, slides or frames
  --table FILE         print the sheet as tab-separated values (XLS42)
  --export ID IN OUT   run an import/export action listed by --formats
  --formats, --commands, --help, --version

Not available on Linux yet: paginated document editing, WYSIWYG text formatting, rulers, printing,
OCR and text extraction in the PDF42 window (use off42), signing with
system certificates, and the Windows settings dialogs used by many commands. These report "requires
Windows" or are missing. PDF text in off42 is plain text without styles or positions (lopdf, not PDFium).
Shared settings live in $XDG_DATA_HOME/off42 (or ~/.local/share/off42).
