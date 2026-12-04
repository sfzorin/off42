// Worksheet print pages use physical sheet addresses and points throughout. Only populated
// page bands are materialized, so a far-away cell does not create thousands of empty pages.
type Bounds = {
  top: number;
  left: number;
  bottom: number;
  right: number;
};
type Cell = [
  number,
  number,
  string,
  boolean,
  boolean,
  boolean
];
type Series = {
  name: string;
  points: [
    string,
    number | null
  ][];
};
type Chart = {
  kind: 'bar' | 'horizontal' | 'line' | 'scatter' | 'pie';
  title: string;
  series: Series[];
};
type Drawing = {
  row: number;
  col: number;
  x: number;
  y: number;
  w: number;
  h: number;
  object: {
    image?: string;
    chart?: Chart;
  };
};
type Paper = {
  paper_width_twips: number;
  paper_height_twips: number;
  margin_left_twips: number;
  margin_right_twips: number;
  margin_top_twips: number;
  margin_bottom_twips: number;
  fit_width: boolean;
  repeat_header_rows: number;
  row_breaks: number[];
};
export type PrintSheet = {
  areas: Bounds[];
  cells: Cell[];
  drawings: Drawing[];
  hiddenRows: number[];
  hiddenCols: number[];
  widths: [
    number,
    number
  ][];
  heights: [
    number,
    number
  ][];
  merges: Bounds[];
  settings: Paper;
};
const NS = 'http://www.w3.org/2000/svg';
function svg<K extends keyof SVGElementTagNameMap>(tag: K, attrs: Record<string, string | number> = {}) {
  const node = document.createElementNS(NS, tag);
  for (const [k, v] of Object.entries(attrs))
    node.setAttribute(k, String(v));
  return node;
}
function label(parent: SVGElement, x: number, y: number, text: string, size: number, attrs: Record<string, string | number> = {}) {
  const node = svg('text', { x, y, 'font-family': 'Arial, sans-serif', 'font-size': size, fill: '#202020', ...attrs });
  node.textContent = text;
  parent.append(node);
  return node;
}
const colors = ['#4472c4', '#ed7d31', '#70ad47', '#a64d79', '#5b9bd5', '#8064a2'];
function chartGraphic(chart: Chart, w: number, h: number) {
  const root = svg('svg', { width: w, height: h, viewBox: '0 0 480 270', preserveAspectRatio: 'none' });
  root.append(svg('rect', { width: 480, height: 270, fill: 'white', stroke: '#aaa' }));
  if (chart.title)
    label(root, 240, 23, chart.title, 16, { 'text-anchor': 'middle', 'font-weight': 'bold' });
  const left = 52, right = 460, top = 42, bottom = 212;
  const values = chart.series.flatMap(s => s.points.flatMap(([, n]) => n === null ? [] : [n]));
  const low = values.reduce((a, n) => Math.min(a, n), 0), high = values.reduce((a, n) => Math.max(a, n), 0);
  const span = high - low || 1;
  const scaleY = (n: number) => bottom - (bottom - top) * (n - low) / span;
  const scaleX = (n: number) => left + (right - left) * (n - low) / span;
  const count = Math.max(1, ...chart.series.map(s => s.points.length));
  const step = (right - left) / count, rows = (bottom - top) / count;
  if (chart.kind === 'pie') {
    const points = chart.series[0].points;
    const total = points.reduce((sum, [, n]) => sum + Math.max(0, n ?? 0), 0);
    if (chart.series.length !== 1 || !total || points.some(([, n]) => n !== null && n < 0))
      throw new Error('Cannot print this pie chart with its current values');
    let angle = -Math.PI / 2;
    points.forEach(([name, n], i) => {
      if (!n)
        return;
      const next = angle + 2 * Math.PI * n / total, middle = (angle + next) / 2;
      if (n === total)
        root.append(svg('circle', { cx: 240, cy: 132, r: 78, fill: colors[i % colors.length] }));
      else
        root.append(svg('path', { d: `M240 132 L${240 + 78 * Math.cos(angle)} ${132 + 78 * Math.sin(angle)} A78 78 0 ${next - angle > Math.PI ? 1 : 0} 1 ${240 + 78 * Math.cos(next)} ${132 + 78 * Math.sin(next)} Z`, fill: colors[i % colors.length] }));
      label(root, 240 + 92 * Math.cos(middle), 132 + 92 * Math.sin(middle), name, 10, { 'text-anchor': 'middle' });
      angle = next;
    });
  }
  else {
    const horizontal = chart.kind === 'horizontal';
    for (let tick = 0; tick <= 4; tick++) {
      const n = low + tick * span / 4, x = scaleX(n), y = scaleY(n);
      root.append(svg('line', { x1: horizontal ? x : left, x2: horizontal ? x : right, y1: horizontal ? top : y, y2: horizontal ? bottom : y, stroke: '#ddd' }));
      label(root, horizontal ? x : left - 5, horizontal ? bottom + 12 : y + 3, String(Number(n.toPrecision(4))), 9, { 'text-anchor': horizontal ? 'middle' : 'end' });
    }
    let xmin = Infinity, xmax = -Infinity;
    if (chart.kind === 'scatter')
      for (const series of chart.series)
        for (const [cat, n] of series.points) {
          if (n === null)
            continue;
          if (!cat.trim() || !Number.isFinite(Number(cat)))
            throw new Error('Cannot print a scatter chart with non-numeric X coordinates');
          xmin = Math.min(xmin, Number(cat));
          xmax = Math.max(xmax, Number(cat));
        }
    chart.series.forEach((s, si) => {
      const color = colors[si % colors.length];
      let path = '';
      s.points.forEach(([cat, n], i) => {
        const x = chart.kind === 'scatter' ? left + (Number(cat) - xmin) / (xmax - xmin || 1) * (right - left) : left + (i + .5) * step;
        if (si === 0 && i % Math.max(1, Math.ceil(count / 8)) === 0 && chart.kind !== 'scatter')
          label(root, horizontal ? left - 5 : x, horizontal ? top + (i + .5) * rows + 3 : bottom + 13, cat, 9, { 'text-anchor': horizontal ? 'end' : 'middle' });
        if (n === null) {
          if (path && chart.kind === 'line')
            root.append(svg('path', { d: path, fill: 'none', stroke: color, 'stroke-width': 2 }));
          path = '';
          return;
        }
        const y = scaleY(n);
        if (chart.kind === 'bar') {
          const bw = step * .75 / chart.series.length;
          root.append(svg('rect', { x: x - step * .375 + si * bw, y: Math.min(y, scaleY(0)), width: bw, height: Math.abs(y - scaleY(0)), fill: color }));
        }
        else if (horizontal) {
          const bh = rows * .75 / chart.series.length;
          root.append(svg('rect', { x: Math.min(scaleX(0), scaleX(n)), y: top + i * rows + rows * .125 + si * bh, width: Math.abs(scaleX(n) - scaleX(0)), height: bh, fill: color }));
        }
        else {
          path += (path ? ' L' : 'M') + x + ' ' + y;
          root.append(svg('circle', { cx: x, cy: y, r: 2.5, fill: color }));
        }
      });
      if (chart.kind === 'line' && path)
        root.append(svg('path', { d: path, fill: 'none', stroke: color, 'stroke-width': 2 }));
    });
    if (chart.kind === 'scatter' && Number.isFinite(xmin)) {
      label(root, left, bottom + 12, String(xmin), 9);
      label(root, right, bottom + 12, String(xmax), 9, { 'text-anchor': 'end' });
    }
  }
  let legendX = 18;
  chart.series.forEach((s, i) => {
    root.append(svg('rect', { x: legendX, y: 248, width: 10, height: 7, fill: colors[i % colors.length] }));
    label(root, legendX + 14, 255, s.name, 10);
    legendX += 24 + 6 * s.name.length;
  });
  return root;
}
type Axis = {
  sizes: Map<number, number>;
  hidden: Set<number>;
  standard: number;
  position: (i: number) => number;
};
function makeAxis(widths: [
  number,
  number
][], hiddenIndices: number[], standard: number): Axis {
  const sizes = new Map(widths), hidden = new Set(hiddenIndices);
  const indices = [...new Set([...sizes.keys(), ...hidden])].sort((a, b) => a - b);
  const deltas = [0];
  for (const i of indices)
    deltas.push(deltas.at(-1)! + (hidden.has(i) ? 0 : sizes.get(i)!) - standard);
  const position = (i: number) => {
    let lo = 0, hi = indices.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (indices[mid] < i)
        lo = mid + 1;
      else
        hi = mid;
    }
    return (i * standard + deltas[lo]) * .75;
  };
  return { sizes, hidden, standard, position };
}
const sizeAt = (axis: Axis, i: number) => axis.hidden.has(i) ? 0 : (axis.sizes.get(i) ?? axis.standard) * .75;
function extent(axis: Axis, first: number, n: number) {
  let i = first;
  while (n > sizeAt(axis, i) && i < 1048575) {
    n -= sizeAt(axis, i);
    i++;
  }
  return i;
}
const offset = (axis: Axis, start: number, end: number) => axis.position(end) - axis.position(start);
type Band = {
  start: number;
  end: number;
  origin: number;
  length: number;
};
function divide(axis: Axis, first: number, last: number, limit: number, scale: number, breaks: Set<number>) {
  const bands: Band[] = [];
  let origin = 0, length = 0, start = first;
  for (let i = first; i <= last; i++) {
    const n = sizeAt(axis, i) * scale;
    if (n > limit + .01)
      throw new Error('A worksheet row or column is larger than the printable page');
    if (length > 0 && (length + n > limit + .01 || breaks.has(i))) {
      bands.push({ start, end: i - 1, origin, length });
      origin += length;
      length = 0;
      start = i;
    }
    length += n;
  }
  if (length > 0)
    bands.push({ start, end: last, origin, length });
  return bands;
}
function bandAt(bands: Band[], index: number) {
  let lo = 0, hi = bands.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (bands[mid].end < index)
      lo = mid + 1;
    else
      hi = mid;
  }
  return lo;
}
function numeric(n: number) { if (!Number.isFinite(n) || n <= 0)
  throw new Error('Invalid worksheet paper dimensions'); return n; }
export async function printableSheet(sheet: PrintSheet, current: () => boolean) {
  const paper = sheet.settings, width = numeric(paper.paper_width_twips / 20), height = numeric(paper.paper_height_twips / 20);
  const ml = paper.margin_left_twips / 20, mt = paper.margin_top_twips / 20;
  const printableWidth = numeric(width - ml - paper.margin_right_twips / 20), printableHeight = numeric(height - mt - paper.margin_bottom_twips / 20);
  const row = makeAxis(sheet.heights, sheet.hiddenRows, 20);
  const col = makeAxis(sheet.widths, sheet.hiddenCols, 80);
  const natural: Bounds = { top: 0, left: 0, bottom: 0, right: 0 };
  for (const [r, c] of sheet.cells) {
    natural.bottom = Math.max(natural.bottom, r);
    natural.right = Math.max(natural.right, c);
  }
  for (const m of sheet.merges) {
    natural.bottom = Math.max(natural.bottom, m.bottom);
    natural.right = Math.max(natural.right, m.right);
  }
  for (const d of sheet.drawings) {
    natural.bottom = Math.max(natural.bottom, extent(row, d.row, d.y + d.h));
    natural.right = Math.max(natural.right, extent(col, d.col, d.x + d.w));
  }
  const measure = document.createElement('canvas').getContext('2d');
  const host = document.createElement('div');
  host.className = 'print-sheet';
  const style = document.createElement('style');
  style.textContent = `@media print { @page { size: ${width}pt ${height}pt; margin: 0 } }`;
  host.append(style);
  let total = 0;
  for (const a of sheet.areas.length ? sheet.areas : [natural]) {
    const scale = paper.fit_width ? Math.min(1, printableWidth / (offset(col, a.left, a.right + 1) || 1)) : 1;
    const headers = Math.min(paper.repeat_header_rows, a.bottom - a.top + 1);
    const headerHeight = offset(row, a.top, a.top + headers) * scale;
    if (headerHeight >= printableHeight)
      throw new Error('Repeated header rows exceed the printable page');
    const cols = divide(col, a.left, a.right, printableWidth, scale, new Set());
    const rows = divide(row, Math.min(a.top + headers, a.bottom + 1), a.bottom, printableHeight - headerHeight, scale, new Set(paper.row_breaks));
    if (!rows.length && headerHeight)
      rows.push({ start: a.top + headers, end: a.bottom, origin: 0, length: 0 });
    if (!rows.length || !cols.length)
      continue;
    const pages = new Map<number, {
      page: SVGSVGElement;
      cells: SVGGElement;
      drawings: SVGGElement;
    }>();
    const page = (ri: number, ci: number) => {
      const key = ri * cols.length + ci;
      let p = pages.get(key);
      if (p)
        return p;
      if (++total > 4096)
        throw new Error('Print job exceeds 4096 nonempty pages');
      const outer = svg('svg', { width: width + 'pt', height: height + 'pt', viewBox: `0 0 ${width} ${height}`, class: 'print-sheet-page' });
      const body = svg('svg', { x: ml, y: mt, width: cols[ci].length, height: rows[ri].length + headerHeight, overflow: 'hidden' });
      const cells = svg('g'), drawings = svg('g');
      body.append(cells, drawings);
      outer.append(body);
      p = { page: outer, cells, drawings };
      pages.set(key, p);
      return p;
    };
    const merges = new Map(sheet.merges.map(m => [m.top + ',' + m.left, m]));
    const drawCell = (cell: Cell, ri: number, ci: number, header: boolean) => {
      const [r, c, value, bold, italic, underline] = cell;
      const m = merges.get(r + ',' + c);
      if (m && (m.bottom > (header ? a.top + headers - 1 : rows[ri].end) || m.right > cols[ci].end))
        throw new Error('A page break or print area splits a merged range');
      const x = offset(col, cols[ci].start, c) * scale, y = header ? offset(row, a.top, r) * scale : headerHeight + offset(row, rows[ri].start, r) * scale;
      const w = offset(col, c, (m?.right ?? c) + 1) * scale, h = offset(row, r, (m?.bottom ?? r) + 1) * scale;
      const layer = page(ri, ci).cells;
      layer.append(svg('rect', { x, y, width: w, height: h, fill: 'white', stroke: '#bbb', 'stroke-width': .5 }));
      const box = svg('svg', { x: x + 1, y, width: Math.max(0, w - 2), height: h, overflow: 'hidden' });
      const lines = value.split(/\r?\n/);
      const font = Math.min(10 * scale, Math.max(3, h / lines.length * .85));
      if (measure)
        measure.font = (italic ? 'italic ' : '') + (bold ? 'bold ' : '') + font + 'px Arial';
      for (let i = 0; i < lines.length; i++) {
        const t = label(box, 1, (i + 1) * font, lines[i], font, { 'font-weight': bold ? 'bold' : 'normal', 'font-style': italic ? 'italic' : 'normal', 'text-decoration': underline ? 'underline' : 'none' });
        if (measure && measure.measureText(lines[i]).width > w - 3) {
          t.setAttribute('textLength', String(Math.max(1, w - 3)));
          t.setAttribute('lengthAdjust', 'spacingAndGlyphs');
        }
      }
      layer.append(box);
    };
    const headerCells: Cell[] = [];
    let processed = 0;
    for (const c of sheet.cells) {
      if (++processed % 1024 === 0) {
        await new Promise(resolve => setTimeout(resolve, 0));
        if (!current())
          return;
      }
      const [r, k] = c;
      if (r < a.top || r > a.bottom || k < a.left || k > a.right)
        continue;
      if (r < a.top + headers) {
        headerCells.push(c);
        continue;
      }
      drawCell(c, bandAt(rows, r), bandAt(cols, k), false);
    }
    for (const d of sheet.drawings) {
      const x = offset(col, a.left, d.col) * scale + d.x * scale, y = offset(row, a.top, d.row) * scale + d.y * scale;
      const w = d.w * scale, h = d.h * scale;
      for (const [ri, rb] of rows.entries()) {
        const pageY = rb.origin + headerHeight;
        const inHeader = d.row >= a.top && d.row < a.top + headers;
        const top = inHeader ? y : y - pageY + headerHeight;
        if (top + h <= 0 || top >= headerHeight + rb.length || (!inHeader && top + h <= headerHeight))
          continue;
        for (const [ci, cb] of cols.entries()) {
          if (x + w <= cb.origin || x >= cb.origin + cb.length)
            continue;
          const art = d.object.chart ? chartGraphic(d.object.chart, w, h) : svg('image', { width: w, height: h, href: d.object.image!, preserveAspectRatio: 'none' });
          const clip = svg('svg', { x: 0, y: inHeader ? 0 : headerHeight, width: cb.length, height: inHeader ? headerHeight : rb.length, overflow: 'hidden' });
          art.setAttribute('x', String(x - cb.origin));
          art.setAttribute('y', String(top - (inHeader ? 0 : headerHeight)));
          clip.append(art);
          page(ri, ci).drawings.append(clip);
        }
      }
    }
    for (const c of headerCells)
      page(0, bandAt(cols, c[1]));
    if (!pages.size)
      page(0, 0);
    for (const [key, p] of [...pages].sort(([a], [b]) => a - b)) {
      for (const c of headerCells)
        if (bandAt(cols, c[1]) === key % cols.length)
          drawCell(c, Math.floor(key / cols.length), key % cols.length, true);
      host.append(p.page);
    }
    if (total > 8)
      await new Promise(resolve => setTimeout(resolve, 0));
  }
  if (!total)
    throw new Error('There are no visible cells in the worksheet print area');
  // Load image data before opening the system print dialog.
  await Promise.all([...new Set(sheet.drawings.flatMap(d => d.object.image ? [d.object.image] : []))].map(async (src) => {
    const image = new Image();
    image.src = src;
    await image.decode();
  }));
  return host;
}
