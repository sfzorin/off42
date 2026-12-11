// IMG42 image provenance (AI generated, by whom, when): the status bar badge and the Info tab's Provenance part.
// The facts come from the engine's `imageProvenance(bytes)` (img42-core `provenance`, C2PA Content Credentials,
// IPTC/XMP, PNG generator text, EXIF), which runs in the engine worker and never fails. `unknown` shows no badge and
// says that nothing is known; it never claims "not AI". Invisible watermarks (SynthID…) are not checked.
import { el } from '../dom';
import { language, t } from '../i18n';
import { icon } from '../icons';
import { notify } from '../shell/ui';

export type ProvenanceAction = { action: string; digitalSourceType: string; softwareAgent: string; when: string; description: string };
export type Provenance = {
  verdict: 'ai_generated' | 'ai_edited' | 'composite_with_ai' | 'camera_capture' | 'edited' | 'unknown';
  source: 'none' | 'c2pa' | 'iptc' | 'png_text' | 'exif';
  digitalSourceType: string; generator: string; organisation: string; signer: string; issuer: string; model: string;
  when: string; title: string; actions: ProvenanceAction[]; ingredients: number;
  prompt: string; negativePrompt: string; seed: string; sampler: string;
  signature: 'none' | 'valid' | 'invalid' | 'unverified'; signatureDetail: string;
  fields: { group: string; key: string; label: string; value: string }[];
};

const AI = new Set(['ai_generated', 'ai_edited', 'composite_with_ai']);
const ICONS: Record<string, string> = { ai_generated: 'magic', ai_edited: 'magic', composite_with_ai: 'magic', camera_capture: 'picture', edited: 'adjust' };
const ACTIONS = ['created', 'opened', 'edited', 'placed', 'cropped', 'color_adjustments', 'resized', 'filtered', 'drawing',
  'converted', 'orientation', 'published'];

/** Interface strings for the engine's raw field keys (others keep the engine's English label). */
const FIELD_LABELS: Record<string, string> = {
  'c2pa.generator': 'prov.f.claimGenerator', 'c2pa.signer': 'prov.signedBy', 'c2pa.organisation': 'prov.organisation',
  'c2pa.issuer': 'prov.issuer', 'c2pa.certificate_validity': 'prov.f.certValidity', 'c2pa.algorithm': 'prov.f.algorithm',
  'c2pa.signed_at': 'prov.f.signedAt', 'c2pa.title': 'prov.titleRow', 'c2pa.format': 'images.format',
  'c2pa.claim_version': 'prov.f.claimVersion', 'c2pa.manifest': 'prov.f.manifest', 'c2pa.action': 'prov.f.action',
  'c2pa.ingredient': 'prov.f.ingredient', 'c2pa.training_mining': 'prov.f.trainingMining', 'c2pa.author': 'prov.f.author',
  'xmp.Iptc4xmpExt:DigitalSourceType': 'prov.f.digitalSourceType', 'xmp.Iptc4xmpExt:AISystemUsed': 'prov.f.aiSystem',
  'xmp.Iptc4xmpExt:AISystemVersionUsed': 'prov.f.aiSystemVersion', 'xmp.Iptc4xmpExt:AIPromptInformation': 'prov.f.aiPrompt',
  'xmp.Iptc4xmpExt:AIPromptWriterName': 'prov.f.aiPromptWriter', 'xmp.xmp:CreatorTool': 'prov.f.creatorTool',
  'xmp.xmp:CreateDate': 'prov.f.created', 'xmp.photoshop:Credit': 'prov.f.credit', 'xmp.photoshop:Source': 'prov.f.sourceField',
  'xmp.photoshop:DateCreated': 'prov.f.dateCreated', 'xmp.dc:creator': 'prov.f.creator', 'xmp.dc:title': 'prov.titleRow',
  'xmp.dc:description': 'prov.f.description', 'xmp.tiff:Make': 'prov.f.cameraMake', 'xmp.tiff:Model': 'prov.f.cameraModel',
  'xmp.exif:DateTimeOriginal': 'prov.f.taken',
  'iptc.object_name': 'prov.f.objectName', 'iptc.date_created': 'prov.f.dateCreated', 'iptc.program': 'prov.f.program',
  'iptc.program_version': 'prov.f.programVersion', 'iptc.byline': 'prov.f.byline', 'iptc.credit': 'prov.f.credit',
  'iptc.source': 'prov.f.sourceField', 'iptc.copyright': 'prov.f.copyright', 'iptc.caption': 'prov.f.caption',
  'gen.tool': 'prov.f.generator', 'gen.prompt': 'prov.prompt', 'gen.negative_prompt': 'prov.negative', 'gen.model': 'prov.f.model',
  'gen.seed': 'prov.seed', 'gen.sampler': 'prov.sampler', 'gen.steps': 'prov.f.steps', 'gen.guidance': 'prov.f.guidance',
  'gen.size': 'prov.f.size',
  'exif.make': 'prov.f.cameraMake', 'exif.model': 'prov.f.cameraModel', 'exif.software': 'prov.f.software',
  'exif.artist': 'prov.f.artist', 'exif.date_time_original': 'prov.f.taken', 'exif.image_description': 'prov.f.description',
  'exif.user_comment': 'prov.f.comment',
};
export const fieldLabel = (f: { key: string; label: string }) => (FIELD_LABELS[f.key] ? t(FIELD_LABELS[f.key]) : f.label);

/** The engine's fixed signature reasons (img42-core provenance/c2pa.rs, verify.rs), as interface strings. */
const REASONS: Record<string, string> = {
  'Signature verification is not included in this build': 'notIncluded',
  'The signature does not match the claim (the credentials were altered)': 'sigMismatch',
  'The claim signature is missing or unreadable': 'sigMissing',
  'The claim signature is malformed': 'sigMalformed',
  'The signing certificate is missing or unreadable': 'certMissing',
  'The manifest does not bind to the image content (no hard binding)': 'noBinding',
  'The content hash assertion is unreadable': 'hashUnreadable',
  'The image was modified after it was signed (content hash mismatch)': 'contentModified',
  'The signing certificate was not valid at the signing time': 'certTime',
  'The content hash refers to a remote asset': 'remote',
  'The Content Credentials are unreadable': 'unreadable',
  'The Content Credentials claim is missing or unreadable': 'claimMissing',
};
const REASON_PATTERNS: [RegExp, string, string][] = [
  [/^The assertion (.+) is missing$/, 'assertionMissing', 'label'],
  [/^The assertion (.+) is unreadable$/, 'assertionUnreadable', 'label'],
  [/^The assertion (.+) was modified after signing$/, 'assertionModified', 'label'],
  [/^Unsupported signature algorithm (.+)$/, 'sigAlg', 'alg'],
  [/^Unsupported hash algorithm (.+)$/, 'hashAlg', 'alg'],
  [/^Content binding (.+) is not checked by this reader$/, 'binding', 'name'],
];
/** A signature reason in the interface language; parts joined with "; " are translated one by one, unknown ones kept. */
export function reasonText(reason: string): string {
  return reason.split('; ').map((part) => {
    if (REASONS[part]) return t(`prov.r.${REASONS[part]}`);
    for (const [re, key, name] of REASON_PATTERNS) {
      const m = re.exec(part);
      if (m) return t(`prov.r.${key}`, { [name]: m[1] });
    }
    return part;
  }).join('; ');
}
/** The engine's c2pa.status value ("Valid", "Invalid: …", "Not verified: …") in the interface language. */
const statusText = (value: string) => {
  if (value === 'Valid') return t('prov.sig.valid');
  const m = /^(Invalid|Not verified): (.*)$/s.exec(value);
  return m ? `${t(m[1] === 'Invalid' ? 'prov.sig.invalid' : 'prov.sig.unverified')}: ${reasonText(m[2])}` : value;
};

/** What saving did to the opened file's provenance: dropped it, kept it only unsigned, or nothing to say (null). */
export type SaveLoss = 'lost' | 'unsigned' | null;
export function saveLoss(before: Provenance | undefined, after: Provenance | undefined): SaveLoss {
  if (!before || (before.verdict === 'unknown' && before.signature === 'none')) return null;
  if (!after || (after.verdict === 'unknown' && after.signature === 'none')) return 'lost';
  return before.signature !== 'none' && after.signature === 'none' ? 'unsigned' : null;
}

const field = (p: Provenance, key: string) => p.fields.find((f) => f.key === key)?.value ?? '';
/** "Canon" + "Canon EOS R6" → "Canon EOS R6"; "Nikon" + "D850" → "Nikon D850". */
const joinNames = (a: string, b: string) => (!a ? b : !b ? a : b.toLowerCase().startsWith(a.toLowerCase()) ? b
  : a.toLowerCase().includes(b.toLowerCase()) ? a : `${a} ${b}`);

/** Who the badge names: the organisation or generator for AI, the camera for a capture, the software for an edit. */
export function provenanceWho(p: Provenance): string {
  if (AI.has(p.verdict)) return p.organisation || p.generator || p.model;
  if (p.verdict === 'camera_capture') return joinNames(field(p, 'exif.make'), field(p, 'exif.model')) || p.model || p.generator;
  if (p.verdict === 'edited') return p.generator || p.organisation;
  return '';
}

/** The badge text, or '' when there is nothing to show (unknown verdict and no credentials). */
export function provenanceBadge(p: Provenance): string {
  const verdict = p.verdict === 'unknown' ? '' : t(`prov.v.${p.verdict}`);
  if (p.signature === 'invalid') return AI.has(p.verdict) ? `${verdict} · ${t('prov.changed')}` : t('prov.changed');
  if (!verdict) return '';
  const who = provenanceWho(p);
  return who ? `${verdict} · ${who}` : verdict;
}

/** A date from C2PA/XMP (ISO 8601) or EXIF ("2026:05:01 09:30:00", local time) in the interface language. */
export function formatWhen(value: string): string {
  const exif = /^(\d{4})[:-](\d{2})[:-](\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?$/.exec(value.trim());
  let date: Date | null = null;
  if (exif) date = new Date(+exif[1], +exif[2] - 1, +exif[3], +exif[4], +exif[5], +(exif[6] ?? 0));
  else if (/^\d{4}-\d{2}-\d{2}(T\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?)?$/.test(value.trim())) date = new Date(value.trim());
  if (!date || Number.isNaN(date.getTime())) return value;
  const timed = exif || value.includes('T');
  try {
    return new Intl.DateTimeFormat(language, timed ? { dateStyle: 'medium', timeStyle: 'short' } : { dateStyle: 'medium' }).format(date);
  } catch { return value; }
}

const actionName = (a: ProvenanceAction) => {
  const code = a.action.replace(/^c2pa\./, '');
  return ACTIONS.includes(code) ? t(`prov.a.${code}`) : code.replace(/[._]/g, ' ');
};

/**
 * The badge (a button for the status bar) and the Provenance part of the Info tab. `show` renders one file's
 * provenance (null while it is being read); `saved` adds a line when saving dropped all of it ('lost') or kept it
 * only as unsigned metadata ('unsigned').
 */
export function provenanceView(open: () => void) {
  const badgeIcon = el('span', { className: 'image-provenance-icon' });
  const badgeText = el('span', { className: 'image-provenance-text' });
  const badgeMark = el('span', { className: 'image-provenance-mark' });
  const badge = el('button', { type: 'button', className: 'image-provenance', hidden: true }, badgeIcon, badgeText, badgeMark);
  badge.addEventListener('click', open);
  const list = el('dl', { className: 'image-info image-provenance-rows' });
  const extra = el('div', { className: 'image-provenance-extra' });
  const lostNote = el('p', { className: 'image-provenance-note', hidden: true });
  const footnote = el('p', { className: 'image-provenance-footnote', textContent: t('prov.footnote') });
  const element = el('div', { className: 'image-provenance-info', aria: { label: t('prov.title') } },
    el('h3', { className: 'image-provenance-title', textContent: t('prov.title') }), list, extra, lostNote, footnote);

  const show = (p: Provenance | null, saved: SaveLoss = null) => {
    lostNote.hidden = !saved;
    lostNote.textContent = saved === 'lost' ? t('prov.notKept') : saved === 'unsigned' ? t('prov.unsigned') : '';
    lostNote.dataset.kind = saved ?? '';
    const text = p ? provenanceBadge(p) : '';
    badge.hidden = !text;
    badge.dataset.verdict = p?.verdict ?? 'unknown';
    badge.dataset.signature = p?.signature ?? 'none';
    badge.classList.toggle('ai', !!p && AI.has(p.verdict));
    badgeText.textContent = text;
    const kind = p && p.signature === 'invalid' && !AI.has(p.verdict) ? 'warn' : p ? ICONS[p.verdict] : undefined;
    badgeIcon.replaceChildren(...(kind ? [icon(kind, 'icon small')] : []));
    badgeMark.replaceChildren();
    let tip = t('prov.open');
    if (p?.signature === 'valid') {
      const verified = p.signer ? t('prov.verifiedBy', { signer: p.signer }) : t('prov.sig.valid');
      badgeMark.append(icon('checkCircle', 'icon small'));
      badgeMark.setAttribute('aria-label', verified);
      tip = `${verified}\n${tip}`;
    } else if (p?.signature === 'invalid') {
      if (AI.has(p.verdict)) badgeMark.append(icon('warn', 'icon small'));
      badgeMark.setAttribute('aria-label', t('prov.changed'));
      tip = `${p.signatureDetail ? reasonText(p.signatureDetail) : t('prov.changed')}\n${tip}`;
    } else badgeMark.removeAttribute('aria-label');
    badgeMark.hidden = !badgeMark.childElementCount;
    badge.title = tip;
    badge.setAttribute('aria-label', `${text}. ${tip.replace('\n', '. ')}`);

    extra.replaceChildren();
    if (!p) { list.replaceChildren(); return; }
    const rows: [string, Node | string][] = [];
    const add = (label: string, value: Node | string) => { if (value) rows.push([label, value]); };
    add(t('prov.verdict'), p.verdict === 'unknown' ? t('prov.none') : t(`prov.v.${p.verdict}`));
    if (p.source !== 'none') add(t('prov.source'), t(`prov.src.${p.source}`));
    add(t('prov.createdWith'), p.generator && p.model && !p.generator.includes(p.model) ? `${p.generator} · ${p.model}` : p.generator || p.model);
    if (p.verdict === 'camera_capture') add(t('prov.camera'), joinNames(field(p, 'exif.make'), field(p, 'exif.model')));
    add(t('prov.organisation'), p.organisation);
    add(t('prov.signedBy'), p.signer);
    add(t('prov.issuer'), p.issuer);
    add(t('prov.date'), p.when ? formatWhen(p.when) : '');
    if (p.actions.length) {
      add(t('prov.actions'), el('ul', { className: 'image-provenance-actions' }, ...p.actions.map((a) => el('li', { dir: 'auto',
        textContent: [actionName(a) + (a.description ? ` — ${a.description}` : ''), a.softwareAgent,
          /trainedAlgorithmicMedia|compositeSynthetic/i.test(a.digitalSourceType) ? t('prov.aiMark') : '',
          a.when ? formatWhen(a.when) : ''].filter(Boolean).join(' · ') }))));
    }
    if (p.ingredients > 0) add(t('prov.parents'), String(p.ingredients));
    add(t('prov.titleRow'), p.title);
    if (p.signature !== 'none') {
      const state = t(`prov.sig.${p.signature}`);
      add(t('prov.signature'), el('span', { className: `image-provenance-signature ${p.signature}` },
        ...(p.signature === 'valid' ? [icon('checkCircle', 'icon small')] : p.signature === 'invalid' ? [icon('warn', 'icon small')] : []),
        el('span', { textContent: p.signatureDetail ? `${state}: ${reasonText(p.signatureDetail)}` : state })));
    }
    list.replaceChildren(...rows.flatMap(([k, v]) => [el('dt', { textContent: k }),
      typeof v === 'string' ? el('dd', { textContent: v, dir: 'auto' }) : el('dd', {}, v)]));

    // The prompt and the generation settings: collapsed, with Copy.
    const settings: [string, string][] = ([[t('prov.prompt'), p.prompt], [t('prov.negative'), p.negativePrompt],
      [t('prov.seed'), p.seed], [t('prov.sampler'), p.sampler]] as [string, string][]).filter(([, v]) => v);
    if (settings.length) {
      const copy = el('button', { type: 'button', className: 'text-button image-provenance-copy' }, icon('copy', 'icon small'),
        el('span', { textContent: t('prov.copy') }));
      copy.addEventListener('click', async () => {
        const text = [p.prompt, p.negativePrompt && `${t('prov.negative')}: ${p.negativePrompt}`].filter(Boolean).join('\n');
        try { await navigator.clipboard.writeText(text); notify(t('prov.copied')); } catch { notify(t('prov.copyFailed'), 'warn'); }
      });
      extra.append(el('details', { className: 'image-provenance-prompt' }, el('summary', { textContent: t('prov.promptGroup') }),
        el('dl', { className: 'image-info' }, ...settings.flatMap(([k, v]) => [el('dt', { textContent: k }), el('dd', { textContent: v, dir: 'auto' })])),
        el('div', { className: 'kit-actions' }, copy)));
    }
    // Every field the engine read, grouped by where it came from (the labels are the engine's own).
    if (p.fields.length) {
      const groups = [...new Set(p.fields.map((f) => f.group))];
      extra.append(el('details', { className: 'image-provenance-fields' }, el('summary', { textContent: t('prov.allFields') }),
        ...groups.map((g) => el('div', { className: 'image-provenance-group' }, el('h4', { textContent: g, dir: 'ltr' }),
          el('dl', { className: 'image-info' }, ...p.fields.filter((f) => f.group === g)
            .flatMap((f) => [el('dt', { textContent: fieldLabel(f), title: f.key }),
              el('dd', { textContent: f.key === 'c2pa.status' ? statusText(f.value) : f.value, dir: 'auto' })]))))));
    }
  };
  return { badge, element, show };
}
