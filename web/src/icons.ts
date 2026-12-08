// SVG icons on a 24-unit grid, drawn with the current text colour (no glyph or emoji icons anywhere in the UI),
// and the six app logos: a folded sheet in the app colour with a white glyph.

// Stroked line icons. `F:` marks a shape that is filled instead of stroked.
const ICONS: Record<string, string> = {
  menu: 'M4 7h16M4 12h16M4 17h16',
  search: 'M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14z M20 20l-3.5-3.5',
  globe: 'M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z M3 12h18 M12 3c2.5 2.8 3.7 5.8 3.7 9s-1.2 6.2-3.7 9c-2.5-2.8-3.7-5.8-3.7-9S9.5 5.8 12 3z',
  help: 'M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z M9.6 9.3a2.5 2.5 0 1 1 3.4 2.3c-.6.3-1 .8-1 1.5v.4 M12 17h.01',
  lock: 'M7 11h10a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2v-6a2 2 0 0 1 2-2z M8 11V8a4 4 0 0 1 8 0v3',
  download: 'M12 4v11 M7 10l5 5 5-5 M5 20h14',
  open: 'M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z M12 16v-6 M9.5 12.5 12 10l2.5 2.5',
  folder: 'M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  more: 'F:M12 3.2a1.8 1.8 0 1 0 0 3.6a1.8 1.8 0 1 0 0-3.6z M12 10.2a1.8 1.8 0 1 0 0 3.6a1.8 1.8 0 1 0 0-3.6z M12 17.2a1.8 1.8 0 1 0 0 3.6a1.8 1.8 0 1 0 0-3.6z',
  back: 'M19 12H5 M11 6l-6 6 6 6',
  check: 'M5 12.5l4.5 4.5L19 7.5',
  next: 'M9 6l6 6-6 6',
  prev: 'M15 6l-6 6 6 6',
  down: 'M6 9l6 6 6-6',
  up: 'M6 15l6-6 6 6',
  print: 'M7 9V3h10v6 M5 9h14a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4a2 2 0 0 1 2-2z M7 14h10v7H7z',
  info: 'M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z M12 11v6 M12 7.5h.01',
  close: 'M6 6l12 12 M18 6 6 18',
  plus: 'M12 5v14 M5 12h14',
  minus: 'M5 12h14',
  zoomIn: 'M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14z M20 20l-3.5-3.5 M8 11h6 M11 8v6',
  zoomOut: 'M11 4a7 7 0 1 0 0 14a7 7 0 1 0 0-14z M20 20l-3.5-3.5 M8 11h6',
  stats: 'M5 20V10 M10 20V4 M15 20v-7 M20 20v-4 M3 20h18',
  panel: 'M4 4h16a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1z M15 4v16',
  inspector: 'M4 5h16v14H4z M15 5v14 M17.5 9h0.01 M17.5 12h0.01',
  bookmark: 'M7 3h10v18l-5-4-5 4z',
  attach: 'M16 8l-6.5 6.5a2 2 0 0 0 2.8 2.8L19 10.6a4 4 0 0 0-5.7-5.7L6.6 11.6a6 6 0 0 0 8.5 8.5L20 15',
  field: 'M3 7h18v10H3z M7 10v4',
  warn: 'M12 3 22 20H2z M12 9v5 M12 17h.01',
  refresh: 'M20 8a8 8 0 1 0 .8 6 M20 3v5h-5',
  notes: 'M6 3h12v18H6z M9 8h6 M9 12h6 M9 16h4',
  chat: 'M20.5 13.5a4 4 0 0 1-4 4h-6L5 21v-4.2a4 4 0 0 1-2-3.5V7a4 4 0 0 1 4-4h9.5a4 4 0 0 1 4 4z M7.5 8.2h8.7 M7.5 12.3h5.8',
  flip: 'M12 2v20 M9 5 3 18h6z M15 5l6 13h-6z',
  picture: 'M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z M9 8a2 2 0 1 0 0 4a2 2 0 1 0 0-4z M21 16l-5-5-9 9',
  fullscreen: 'M4 9V4h5 M15 4h5v5 M20 15v5h-5 M9 20H4v-5',
  rename: 'M4 20h4L19 9l-4-4L4 16z M13.5 6.5l4 4',
  file: 'M6 3h8l4 4v14H6z M14 3v4h4',
  external: 'M14 4h6v6 M20 4l-9 9 M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5',
  list: 'M4 7h16 M4 12h16 M4 17h16',
  slides: 'M4 5h16v11H4z M9 20h6 M12 16v4',
  first: 'M7 6v12 M17 6l-6 6 6 6',
  last: 'M17 6v12 M7 6l6 6-6 6',
  qr: 'M4 4h6v6H4z M14 4h6v6h-6z M4 14h6v6H4z M14 14h2v2h-2z M18 18h2v2h-2z',
  // Editing (stage 2)
  newFile: 'M6 3h8l4 4v14H6z M14 3v4h4 M12 11v6 M9 14h6',
  undo: 'M9 14 4 9l5-5 M4 9h10.5a5.5 5.5 0 0 1 0 11H11',
  redo: 'M15 14l5-5-5-5 M20 9H9.5a5.5 5.5 0 0 0 0 11H13',
  bold: 'M7 5h5.5a3.5 3.5 0 0 1 0 7H7z M7 12h6.5a3.5 3.5 0 0 1 0 7H7z',
  italic: 'M10 4h8 M6 20h8 M14 4 10 20',
  underline: 'M7 4v6a5 5 0 0 0 10 0V4 M5 20h14',
  alignLeft: 'M4 6h16 M4 10h10 M4 14h16 M4 18h10',
  alignCenter: 'M4 6h16 M7 10h10 M4 14h16 M7 18h10',
  alignRight: 'M4 6h16 M10 10h10 M4 14h16 M10 18h10',
  alignJustify: 'M4 6h16 M4 10h16 M4 14h16 M4 18h16',
  bulletList: 'M9 6h11 M9 12h11 M9 18h11 M4 6h1 M4 12h1 M4 18h1',
  numberedList: 'M10 6h10 M10 12h10 M10 18h10 M4 4.5 5.5 4v5 M3.8 14.2a1.4 1.4 0 1 1 2.3 1.2L3.8 18.5h2.6',
  insertRow: 'M3 14h18v6H3z M12 3v8 M8 7h8',
  deleteRow: 'M3 14h18v6H3z M8 7h8',
  insertColumn: 'M14 3h6v18h-6z M3 12h8 M7 8v8',
  deleteColumn: 'M14 3h6v18h-6z M3 12h8',
  sortAsc: 'M7 4v16 M3 16l4 4 4-4 M14 6h3 M14 11h5 M14 16h7',
  sortDesc: 'M7 4v16 M3 16l4 4 4-4 M14 6h7 M14 11h5 M14 16h3',
  cut: 'M6 3a3 3 0 1 0 0 6a3 3 0 1 0 0-6z M6 15a3 3 0 1 0 0 6a3 3 0 1 0 0-6z M8.6 7.5 20 18 M8.6 16.5 20 6',
  copy: 'M9 9h11v11H9z M5 15H4V4h11v1',
  paste: 'M8 3h8v3H8z M6 5H5v16h14V5h-1 M9 12h6 M9 16h6',
  calendar: 'M4 6h16v14H4z M4 10h16 M8 3v5 M16 3v5',
  sheet: 'M5 3h14v18H5z M5 9h14 M5 15h14 M12 3v18',
  text: 'M5 6V5h14v1 M12 5v14 M9 19h6',
  frame: 'M5 5h14v14H5z',
  line: 'M5 19 19 5',
  mark: 'M12 3.5 21 19H3z M12 10v4 M12 16.5h.01',
  // Images markup and editing tools.
  pointer: 'M6 3l12 9-5.5 1.2L16 19.5 13.7 21l-3.4-6.3L6 18.5z',
  hand: 'M8 13V5.5a1.5 1.5 0 0 1 3 0V12 M11 11V4.5a1.5 1.5 0 0 1 3 0V12 M14 11.5V6a1.5 1.5 0 0 1 3 0v8c0 4-2.5 7-6.5 7-2.6 0-4.1-1.3-5.4-3.5L3.6 14a1.5 1.5 0 0 1 2.6-1.5L8 15',
  crop: 'M6 2v16h16 M2 6h16v16',
  pen: 'M4 20l1-4L16.5 4.5a2.1 2.1 0 0 1 3 3L8 19z M14.5 6.5l3 3',
  highlighter: 'M9 15l-4 4h6l1-1 M8.5 14.5 16 4l4 4-10.5 7.5z M4 21h16',
  eraser: 'M8 20h12 M4.6 15.4 13.4 6.6a2 2 0 0 1 2.8 0l3.2 3.2a2 2 0 0 1 0 2.8L12 20H8.6L4.6 16a.4.4 0 0 1 0-.6z M9 11l5.5 5.5',
  arrow: 'M5 19 19 5 M10 5h9v9',
  ellipse: 'M12 5c4.4 0 8 3.1 8 7s-3.6 7-8 7-8-3.1-8-7 3.6-7 8-7z',
  adjust: 'M4 7h9 M17 7h3 M15 4.5v5 M4 17h3 M11 17h9 M9 14.5v5',
  resize: 'M4 4h7 M4 4v7 M4 4l7 7 M20 20h-7 M20 20v-7 M20 20l-7-7',
  // PDF markup, signing and document tools.
  sign: 'M3 17c2.5-3 4-7 5.5-7S8 17 10 17s2.5-5 4-5 1 4 2.5 4 2-2 3.5-2 M3 21h18',
  stamp: 'M9 4h6l-1 7h4a2 2 0 0 1 2 2v3H4v-3a2 2 0 0 1 2-2h4z M5 20h14',
  strike: 'M5 12h14 M16 7.5A4 3 0 0 0 12 5c-2.2 0-4 1.2-4 3s2 2.6 4 3 M8.2 16.5A4 3 0 0 0 12 19c2.2 0 4-1.2 4-3',
  whiteout: 'M4 7h16v10H4z M8 11h8',
  redact: 'F:M3 8h18v8H3z',
  textBox: 'M4 5h16v14H4z M8 9h8 M12 9v7',
  compress: 'M12 3v6 M9 6l3 3 3-3 M12 21v-6 M9 18l3-3 3 3 M4 12h16',
  // Spreadsheets
  textColor: 'M7 16l5-12 5 12 M8.7 12h6.6 M5 20h14',
  fillColor: 'M5 11l7-7 7 7-7 7z M5 11h14 M20 15c0 1.2-.8 2-1.5 2s-1.5-.8-1.5-2c0-.8 1.5-2.5 1.5-2.5S20 14.2 20 15z M4 21h16',
  borderAll: 'M4 4h16v16H4z M12 4v16 M4 12h16',
  borderOuter: 'M4 4h16v16H4z',
  borderInside: 'M12 4v16 M4 12h16 M4 4h.01 M20 4h.01 M4 20h.01 M20 20h.01',
  borderTop: 'M4 4h16 M4 12h.01 M20 12h.01 M12 12h.01 M4 20h.01 M12 20h.01 M20 20h.01',
  borderBottom: 'M4 20h16 M4 4h.01 M12 4h.01 M20 4h.01 M4 12h.01 M12 12h.01 M20 12h.01',
  borderLeft: 'M4 4v16 M12 4h.01 M20 4h.01 M12 12h.01 M20 12h.01 M12 20h.01 M20 20h.01',
  borderRight: 'M20 4v16 M4 4h.01 M12 4h.01 M4 12h.01 M12 12h.01 M4 20h.01 M12 20h.01',
  borderNone: 'M4 4h.01 M12 4h.01 M20 4h.01 M4 12h.01 M12 12h.01 M20 12h.01 M4 20h.01 M12 20h.01 M20 20h.01',
  merge: 'M4 5h16v14H4z M7 12h10 M9 10l-2 2 2 2 M15 10l2 2-2 2',
  wrap: 'M4 6h16 M4 12h13a3 3 0 0 1 0 6h-4 M15 16l-2 2 2 2 M4 18h5',
  valignTop: 'M4 4h16 M12 20V8 M8 12l4-4 4 4',
  valignMiddle: 'M4 12h16 M12 3v5 M9 6l3 2 3-2 M12 21v-5 M9 18l3-2 3 2',
  valignBottom: 'M4 20h16 M12 4v12 M8 12l4 4 4-4',
  function: 'M14 4h-1.5A2.5 2.5 0 0 0 10 6.5V18a2.5 2.5 0 0 1-2.5 2.5H6 M7 11h7 M15 13l5 6 M20 13l-5 6',
  chart: 'M4 20h16 M7 16v-5 M11 16V6 M15 16v-7 M19 16v-3',
  filter: 'M4 5h16l-6 7v6l-4 2v-8z',
  link: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1 M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1',
  code: 'M8 7l-5 5 5 5 M16 7l5 5-5 5 M13.5 5l-3 14',
};

const NS = 'http://www.w3.org/2000/svg';

export function icon(name: string, className = 'icon'): SVGSVGElement {
  const svg = document.createElementNS(NS, 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('class', className);
  svg.setAttribute('aria-hidden', 'true');
  const spec = ICONS[name] ?? ICONS.file;
  const path = document.createElementNS(NS, 'path');
  if (spec.startsWith('F:')) {
    svg.setAttribute('fill', 'currentColor');
    path.setAttribute('d', spec.slice(2));
  } else {
    svg.setAttribute('fill', 'none');
    svg.setAttribute('stroke', 'currentColor');
    svg.setAttribute('stroke-width', '1.8');
    svg.setAttribute('stroke-linecap', 'round');
    svg.setAttribute('stroke-linejoin', 'round');
    path.setAttribute('d', spec);
  }
  svg.append(path);
  return svg;
}

// App logos are the same icons the desktop apps use: drawn once by scripts/make_icon.swift and exported by
// scripts/export-app-icons.sh to public/app-icons (64 and 128 px, for 1× to 4× displays at bar sizes).
const LOGOS: Record<string, string> = {
  doc: 'doc42',
  xls: 'xls42',
  img: 'img42',
  ppt: 'ppt42',
  pdf: 'pdf42',
  labels: 'lbl42',
  signatures: 'sig42',
};

export function appLogo(app: string, size = 28): HTMLImageElement {
  const logo = LOGOS[app] ?? LOGOS.doc;
  const img = document.createElement('img');
  const base = `${import.meta.env.BASE_URL}app-icons/${logo}`;
  img.src = `${base}-64.png`;
  img.srcset = `${base}-64.png 64w, ${base}-128.png 128w`;
  img.sizes = `${size}px`;
  img.width = size;
  img.height = size;
  img.alt = '';
  img.decoding = 'async';
  img.draggable = false;
  img.className = 'app-logo';
  img.setAttribute('aria-hidden', 'true');
  return img;
}

/** Fills every `[data-icon]` placeholder below `root` with its icon (`[data-logo]` with an app logo). */
export function placeIcons(root: ParentNode = document) {
  root.querySelectorAll<HTMLElement>('[data-icon]').forEach((node) => {
    if (!node.firstChild) node.append(icon(node.dataset.icon!));
  });
  root.querySelectorAll<HTMLElement>('[data-logo]').forEach((node) => {
    if (!node.firstChild) node.append(appLogo(node.dataset.logo!, Number(node.dataset.size) || 28));
  });
}
