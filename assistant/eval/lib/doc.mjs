// In-memory document model and executor for assistant/tools/document.json.
// Mirrors doc42-core's RichDocument shape: paragraphs with stable ids, a paragraph style and styled runs.

export const STYLES = ['normal', 'heading1', 'heading2', 'heading3', 'bullet_list', 'numbered_list'];
const MARKS = ['bold', 'italic', 'underline'];

export function makeDoc(paragraphs) {
  // paragraphs: [{style?, text} | {style?, runs:[{text,bold?,...}]}]
  let id = 0;
  return {
    kind: 'document',
    nextId: 0,
    paragraphs: paragraphs.map((p) => ({
      id: (id += 1),
      style: p.style || 'normal',
      runs: p.runs ? p.runs.map((r) => ({ ...r })) : [{ text: p.text }],
    })),
  };
}

export const textOf = (p) => p.runs.map((r) => r.text).join('');

function chars(p) {
  const out = [];
  for (const r of p.runs) {
    for (const ch of r.text) out.push({ ch, bold: !!r.bold, italic: !!r.italic, underline: !!r.underline, color: r.color });
  }
  return out;
}
function fromChars(cs) {
  const runs = [];
  for (const c of cs) {
    const last = runs[runs.length - 1];
    if (last && last.color === c.color && MARKS.every((m) => !!last[m] === c[m])) last.text += c.ch;
    else {
      const r = { text: c.ch };
      for (const m of MARKS) if (c[m]) r[m] = true;
      if (c.color) r.color = c.color;
      runs.push(r);
    }
  }
  return runs.length ? runs : [{ text: '' }];
}
// Offsets are in code points so they match what the model sees in JSON.
const cpLen = (s) => [...s].length;
function findAll(hay, needle, matchCase) {
  const h = [...(matchCase ? hay : hay.toLowerCase())];
  const n = [...(matchCase ? needle : needle.toLowerCase())];
  const out = [];
  for (let i = 0; i + n.length <= h.length; ) {
    let ok = true;
    for (let j = 0; j < n.length; j++) if (h[i + j] !== n[j]) { ok = false; break; }
    if (ok) { out.push(i); i += n.length; } else i++;
  }
  return out;
}

class ToolError extends Error {}
export { ToolError };

function maxId(doc) { return doc.paragraphs.reduce((m, p) => Math.max(m, p.id), 0); }
function para(doc, id) {
  const p = doc.paragraphs.find((x) => x.id === id);
  if (!p) throw new ToolError(`paragraph ${id} not found; call get_outline for current ids`);
  return p;
}

function formatting(p) {
  const spans = [];
  let pos = 0;
  for (const r of p.runs) {
    const n = cpLen(r.text);
    const marks = MARKS.filter((m) => r[m]);
    if ((marks.length || r.color) && n) {
      const span = { start: pos, end: pos + n };
      for (const m of marks) span[m] = true;
      if (r.color) span.color = r.color;
      spans.push(span);
    }
    pos += n;
  }
  return spans;
}

export function outline(doc) {
  return {
    paragraphs: doc.paragraphs.map((p) => {
      const t = [...textOf(p)];
      return { id: p.id, style: p.style, length: t.length, text: t.length > 100 ? t.slice(0, 100).join('') + '…' : t.join('') };
    }),
  };
}

// Edit a character range in the same stable-id paragraph fixture the graders inspect.
function editText(doc, from, to, text, marks = {}) {
  const locate = point => {
    const p = para(doc, point.id);
    if (point.offset < 0 || point.offset > cpLen(textOf(p))) throw new ToolError('position outside paragraph');
    return doc.paragraphs.indexOf(p);
  };
  let start = locate(from), end = locate(to);
  if (start > end || (start === end && from.offset > to.offset)) {
    [start, end] = [end, start];
    [from, to] = [to, from];
  }
  const first = doc.paragraphs[start], last = doc.paragraphs[end];
  const head = chars(first).slice(0, from.offset);
  const tail = chars(last).slice(to.offset);
  const inherited = head.at(-1) ?? chars(first)[0] ?? {};
  let nextId = maxId(doc);
  const lines = text.replace(/\r\n?/g, '\n').split('\n');
  const edited = lines.map((line, i) => {
    const p = i ? { ...first, id: ++nextId } : first;
    const inserted = Array.from(line, ch => ({ ...inherited, ...marks, ch }));
    p.runs = fromChars([...(i ? [] : head), ...inserted, ...(i + 1 === lines.length ? tail : [])]);
    return p;
  });
  doc.paragraphs.splice(start, end - start + 1, ...edited);
  return { caret: { id: edited.at(-1).id, offset: (lines.length === 1 ? from.offset : 0) + cpLen(lines.at(-1)) } };
}

export const docTools = {
  insert_text(doc, { at, to = at, text, marks }) { return editText(doc, at, to, text, marks); },
  delete(doc, { from, to }) { return editText(doc, from, to, ''); },
  split_paragraph(doc, { at, to = at }) {
    const p = para(doc, at.id);
    if (at.id === to.id && at.offset === to.offset && !textOf(p) && p.style.endsWith('_list')) {
      p.style = 'normal';
      return { caret: at };
    }
    const atEndOfHeading = at.id === to.id && at.offset === to.offset && p.style.startsWith('heading') && at.offset === cpLen(textOf(p));
    const result = editText(doc, at, to, '\n');
    if (atEndOfHeading) para(doc, result.caret.id).style = 'normal';
    return result;
  },
  set_alignment(doc, { ids, alignment }) {
    const ps = ids.map(id => para(doc, id));
    for (const p of ps) p.alignment = alignment;
    return { changed: ps.length };
  },
  get_outline(doc, {offset = 0, limit = 16} = {}) {
    const {paragraphs} = outline(doc);
    const end = offset + limit;
    return {paragraphs:paragraphs.slice(offset,end), block_count:paragraphs.length, next_offset:end<paragraphs.length?end:null};
  },

  read_range(doc, { ids, start = 0, length = 1600 }) {
    return {
      paragraphs: ids.map((id) => {
        const p = para(doc, id);
        const chars = [...textOf(p)];
        const end = start + length;
        const out = { id, style: p.style, alignment: p.alignment ?? 'left', text: chars.slice(start,end).join(''), start, length:chars.length, next_start:end<chars.length?end:null };
        const f = formatting(p).filter(span=>span.end>start && span.start<end)
          .map(span=>({...span,start:Math.max(start,span.start),end:Math.min(end,span.end)}));
        if (f.length) out.formatting = f;
        return out;
      }),
    };
  },

  find(doc, { text, match_case = false }) {
    const matches = [];
    for (const p of doc.paragraphs) {
      const t = [...textOf(p)];
      for (const s of findAll(textOf(p), text, match_case)) {
        if (matches.length >= 50) break;
        const n = cpLen(text);
        matches.push({ id: p.id, start: s, context: t.slice(Math.max(0, s - 30), s + n + 30).join('') });
      }
    }
    return { count: matches.length, matches };
  },

  replace_text(doc, { id, find, replace }) {
    if (/[\r\n]/.test(replace) || (find && /[\r\n]/.test(find))) throw new ToolError('line breaks are not allowed; use insert_paragraphs for new paragraphs');
    if (id === undefined && find === undefined) throw new ToolError('give id, find or both');
    const targets = id === undefined ? doc.paragraphs : [para(doc, id)];
    if (find === undefined) {
      const p = targets[0];
      const cs = chars(p);
      const base = cs[0] || { bold: false, italic: false, underline: false };
      p.runs = fromChars([...replace].map((ch) => ({ ...base, ch })));
      return { replaced: 1 };
    }
    let count = 0;
    for (const p of targets) {
      const hits = findAll(textOf(p), find, true);
      if (!hits.length) continue;
      const cs = chars(p);
      const n = cpLen(find);
      const out = [];
      let i = 0;
      for (const h of hits) {
        out.push(...cs.slice(i, h));
        const style = cs[h];
        for (const ch of replace) out.push({ ...style, ch });
        i = h + n;
        count++;
      }
      out.push(...cs.slice(i));
      p.runs = fromChars(out);
    }
    if (!count) throw new ToolError(`"${find}" not found${id === undefined ? '' : ` in paragraph ${id}`} (search is exact and case-sensitive)`);
    return { replaced: count };
  },

  insert_paragraphs(doc, { after_id, paragraphs }) {
    let at = 0;
    if (after_id !== 0) at = doc.paragraphs.indexOf(para(doc, after_id)) + 1;
    let next = maxId(doc);
    const created = paragraphs.map((x) => {
      if (/[\r\n]/.test(x.text)) throw new ToolError('text must not contain line breaks; pass one item per paragraph');
      return { id: (next += 1), style: x.style, runs: [{ text: x.text }] };
    });
    doc.paragraphs.splice(at, 0, ...created);
    return { ids: created.map((p) => p.id) };
  },

  set_paragraph_style(doc, { ids, style }) {
    const ps = ids.map((id) => para(doc, id));
    for (const p of ps) p.style = style;
    return { updated: ps.length };
  },

  apply_text_style(doc, args) {
    const { ids, find, color, match_case = false } = args;
    const set = MARKS.filter((m) => args[m] !== undefined);
    if (!set.length && color === undefined) throw new ToolError('set bold, italic, underline or a text color');
    if (color !== undefined && !/^#[0-9a-f]{6}$/i.test(color)) throw new ToolError('expected a color in #RRGGBB format');
    let { from, to } = args;
    let targets;
    if (from || to) {
      if (!from || !to) throw new ToolError('give both ends of the range');
      const index = pos => {
        const p = para(doc, pos.id);
        if (!Number.isInteger(pos.offset) || pos.offset < 0 || pos.offset > cpLen(textOf(p))) throw new ToolError('position outside paragraph');
        return doc.paragraphs.indexOf(p);
      };
      const first = index(from), last = index(to);
      if (first > last || (first === last && from.offset > to.offset)) [from, to] = [to, from];
      targets = doc.paragraphs.slice(Math.min(first, last), Math.max(first, last) + 1);
    } else {
      if (!ids && !find) throw new ToolError('give a range, ids or text to find');
      targets = ids ? ids.map((id) => para(doc, id)) : doc.paragraphs;
    }
    let spans = 0;
    for (const p of targets) {
      const cs = chars(p);
      const ranges = from ? [[p.id === from.id ? from.offset : 0, p.id === to.id ? to.offset : cs.length]]
        : find ? findAll(textOf(p), find, match_case).map((s) => [s, s + cpLen(find)]) : [[0, cs.length]];
      for (const [a, b] of ranges) {
        if (from && a === b) continue;
        for (let i = a; i < b; i++) {
          for (const m of set) cs[i][m] = args[m];
          if (color !== undefined) cs[i].color = color.toLowerCase();
        }
        spans++;
      }
      p.runs = fromChars(cs);
    }
    if (!spans && find) throw new ToolError(`"${find}" not found`);
    return { spans };
  },

  delete_paragraphs(doc, { ids }) {
    const ps = ids.map((id) => para(doc, id));
    if (ps.length >= doc.paragraphs.length) {
      // The document always keeps one paragraph, as in doc42-core.
      doc.paragraphs = [{ id: maxId(doc) + 1, style: 'normal', runs: [{ text: '' }] }];
      return { deleted: ps.length };
    }
    doc.paragraphs = doc.paragraphs.filter((p) => !ps.includes(p));
    return { deleted: ps.length };
  },
};

// Snapshot sent as the first user message: the outline only (D13: outline + selection, text via read tools).
export function docSnapshot(doc) {
  return 'Open file: text document.\nOutline (JSON):\n' + JSON.stringify(outline(doc));
}
