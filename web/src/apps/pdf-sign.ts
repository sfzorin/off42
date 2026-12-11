// PDF ▸ Sign with certificate: a PAdES-style (adbe.pkcs7.detached) signature from a .p12/.pfx file, made entirely in
// the browser. pdf42-core prepares the signature field and the reserved gap (`pdfSignPrepare`), pdf-cms.ts reads the
// key with WebCrypto and builds the CMS over the signed byte ranges, and the engine embeds it (`pdfSignFinish`).
// Smart cards, OS key stores and RFC 3161 timestamps are not reachable from a web page (see PARITY.md).
import { el } from '../dom';
import { call, json } from '../engine';
import { t } from '../i18n';
import { errorNote, showAttached } from '../shell/ui';
import { message } from '../shell/util';
import { pdfDate, readPkcs12, signCms } from './pdf-cms';

/** Asks for a certificate file and password, signs the current state of the PDF; resolves with the signed bytes. */
export function signWithCertificate(handle: number, page: number, name: string): Promise<Uint8Array | null> {
  return new Promise((resolve) => {
    const file = el('input', { type: 'file', accept: '.p12,.pfx,application/x-pkcs12' });
    const password = el('input', { type: 'password', autocomplete: 'off' });
    const reason = el('input', { value: '', dir: 'auto', maxLength: 256 });
    const visible = el('input', { type: 'checkbox', checked: true });
    const status = el('div', { className: 'pdf-sign-status', role: 'status' });
    const submit = el('button', { type: 'submit', className: 'pill-button', textContent: t('pdf.signAndDownload') });
    const cancel = el('button', { type: 'button', className: 'outline-button', textContent: t('common.cancel') });
    const form = el('form', { className: 'pdf-dialog-form' },
      el('h2', { textContent: t('pdf.signCertificate') }),
      el('p', { className: 'muted', textContent: t('pdf.signCertificateText', { name }) }),
      el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: t('pdf.certificateFile') }), file),
      el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: t('pdf.password') }), password),
      el('label', { className: 'field' }, el('span', { className: 'field-label', textContent: t('pdf.reason') }), reason),
      el('label', { className: 'check' }, visible, el('span', { textContent: t('pdf.visibleSignature', { page: page + 1 }) })),
      el('p', { className: 'muted small', textContent: t('pdf.signLimits') }),
      status, el('div', { className: 'dialog-actions' }, cancel, submit));
    const dialog = el('dialog', { className: 'pdf-dialog', aria: { label: t('pdf.signCertificate') } }, form);
    let result: Uint8Array | null = null;
    dialog.addEventListener('close', () => { dialog.remove(); resolve(result); });
    cancel.onclick = () => dialog.close();
    form.onsubmit = async (e) => {
      e.preventDefault();
      const chosen = file.files?.[0];
      if (!chosen) { status.replaceChildren(errorNote(t('pdf.chooseCertificate'))); return; }
      submit.disabled = true;
      status.replaceChildren(el('span', { className: 'spinner' }), el('span', { textContent: t('pdf.signing') }));
      try {
        const identity = await readPkcs12(new Uint8Array(await chosen.arrayBuffer()), password.value).catch((error) => {
          throw new Error(message(error) === 'WRONG_PASSWORD' ? t('pdf.certificatePassword') : message(error));
        });
        const today = new Date().toISOString().slice(0, 10);
        if (identity.notAfter < today || identity.notBefore > today) throw new Error(t('pdf.certificateExpired', { from: identity.notBefore, to: identity.notAfter }));
        const now = new Date();
        const { draft } = await json<{ draft: number }>('pdfSignPrepare', handle, JSON.stringify({
          page, visible: visible.checked, reason: reason.value.trim(), subject: identity.subject, pdfDate: pdfDate(now),
          displayedDate: now.toLocaleString(),
        }));
        const signed = await call<Uint8Array>('pdfSignBytes', draft);
        const cms = await signCms(identity, signed, now);
        result = await call<Uint8Array>('pdfSignFinish', draft, cms);
        dialog.close();
      } catch (error) {
        status.replaceChildren(errorNote(message(error)));
        submit.disabled = false;
      }
    };
    document.body.append(dialog);
    showAttached(dialog);
    file.focus();
  });
}
