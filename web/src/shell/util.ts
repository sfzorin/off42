// Small helpers shared by the shell and every app: names, sizes, MIME types, downloads.
import { el } from '../dom';
import { language, t } from '../i18n';
import { notify } from './ui';

// MARK: - Helpers

export const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

export const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

export function stem(name: string): string {
  const dot = name.lastIndexOf('.');
  return dot > 0 ? name.slice(0, dot) : name;
}

/** The extension, lower case; none for names without one (`Makefile`) or dot files (`.gitignore`), as `stem`. */
export function extension(name: string): string {
  const dot = name.lastIndexOf('.');
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : '';
}

/** A file size in the interface language (Intl unit formatting needs no catalog strings). */
export function bytesText(bytes: number): string {
  const [value, unit] = bytes >= 1024 * 1024 ? [bytes / 1024 / 1024, 'megabyte'] : [Math.max(bytes / 1024, 0.1), 'kilobyte'];
  return new Intl.NumberFormat(language, { style: 'unit', unit, unitDisplay: 'short', maximumFractionDigits: 1 }).format(value);
}

export const number = (n: number) => new Intl.NumberFormat(language, { maximumFractionDigits: 10 }).format(n);
export const percent = (n: number) => new Intl.NumberFormat(language, { style: 'percent' }).format(n / 100);

/** A random 64-bit seed as a decimal string (Web Crypto; the engine has no clock or entropy of its own). */
export function seed(): string {
  const value = crypto.getRandomValues(new BigUint64Array(1))[0];
  return (value === 0n ? 1n : value).toString();
}

export function today(): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getDate())}/${pad(d.getMonth() + 1)}/${d.getFullYear()}`;
}

export function debounce<A extends unknown[]>(fn: (...args: A) => void, ms: number) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  return (...args: A) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), ms);
  };
}

export const MAC = /Mac|iPhone|iPad/.test(navigator.platform);
export const shortcut = (key: string) => (MAC ? `⌘${key}` : `Ctrl+${key}`);
export const rtl = () => document.documentElement.dir === 'rtl';

export const MIME: Record<string, string> = {
  docx: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
  doc: 'application/msword',
  odt: 'application/vnd.oasis.opendocument.text',
  epub: 'application/epub+zip',
  rtf: 'application/rtf',
  md: 'text/markdown',
  html: 'text/html',
  txt: 'text/plain',
  xlsx: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
  xls: 'application/vnd.ms-excel',
  ods: 'application/vnd.oasis.opendocument.spreadsheet',
  csv: 'text/csv',
  pptx: 'application/vnd.openxmlformats-officedocument.presentationml.presentation',
  odp: 'application/vnd.oasis.opendocument.presentation',
  pdf: 'application/pdf',
  jpg: 'image/jpeg', jpeg: 'image/jpeg', webp: 'image/webp', bmp: 'image/bmp', gif: 'image/gif',
  png: 'image/png',
  svg: 'image/svg+xml',
};

export function download(data: Uint8Array | string, name: string, type: string, announce = true) {
  const url = URL.createObjectURL(new Blob([data as BlobPart], { type }));
  const link = el('a', { href: url, download: name });
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
  if (announce) notify(t('files.saved', { name }));
}

export function imageFrom(data: Uint8Array | string, type: string, alt: string): HTMLImageElement {
  const url = URL.createObjectURL(new Blob([data as BlobPart], { type }));
  const image = el('img', { src: url, alt, draggable: false });
  image.addEventListener('load', () => URL.revokeObjectURL(url), { once: true });
  return image;
}
