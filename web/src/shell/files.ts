// Files on the person's computer (DESIGN.md, "Web: files"). Chromium browsers offer the File System Access API: Open
// hands the page a file handle, Save writes back into that same file, and Save As asks for a place once and then keeps
// writing there; the handles of recent files are kept in this browser (IndexedDB), so a recent file reopens after the
// browser asks for permission again. Safari and Firefox have no such API: a file is read from the Open dialog and
// written as a download ("Download"), and a copy of each recent file is kept in the origin-private file system (OPFS)
// so it reopens without asking for the file again. Nothing leaves the device.

/** The parts of the File System Access API the app uses (not yet in TypeScript's DOM library). */
type PickerType = { description?: string; accept: Record<string, string[]> };
type Picker = {
  showOpenFilePicker?: (options?: { multiple?: boolean; types?: PickerType[]; excludeAcceptAllOption?: boolean; id?: string }) => Promise<FileSystemFileHandle[]>;
  showSaveFilePicker?: (options?: { suggestedName?: string; types?: PickerType[]; id?: string; startIn?: FileSystemHandle | string }) => Promise<FileSystemFileHandle>;
};
type Permissioned = FileSystemFileHandle & {
  queryPermission?: (options: { mode: 'read' | 'readwrite' }) => Promise<PermissionState>;
  requestPermission?: (options: { mode: 'read' | 'readwrite' }) => Promise<PermissionState>;
  createWritable?: () => Promise<{ write: (data: BlobPart) => Promise<void>; close: () => Promise<void> }>;
};

const picker = () => window as unknown as Picker;

/** Whether this browser can write into the person's files (Chromium); otherwise saving downloads a copy. */
export const canSaveInPlace = () => typeof picker().showSaveFilePicker === 'function' && typeof picker().showOpenFilePicker === 'function';

/** A cancelled picker (the person closed it) resolves to null rather than an error. */
const cancelled = (error: unknown) => error instanceof DOMException && (error.name === 'AbortError' || error.name === 'NotAllowedError');

export type PickedFile = { name: string; bytes: Uint8Array; handle?: FileSystemFileHandle };

/** The Open dialog of the File System Access API (with handles), or null when cancelled. */
export async function pickWithHandles(extensions: string[] | null, multiple = false): Promise<PickedFile[] | null> {
  const types: PickerType[] | undefined = extensions?.length
    ? [{ accept: { 'application/octet-stream': extensions.map((e) => `.${e}`) } }] : undefined;
  let handles: FileSystemFileHandle[];
  try {
    handles = await picker().showOpenFilePicker!({ multiple, types, id: 'off42-open' });
  } catch (error) {
    if (cancelled(error)) return null;
    throw error;
  }
  return Promise.all(handles.map(async (handle) => {
    const file = await handle.getFile();
    return { name: file.name, bytes: new Uint8Array(await file.arrayBuffer()), handle };
  }));
}

/** Asks for (or confirms) access to a handle; needs a user gesture the first time in a session. */
export async function permitted(handle: FileSystemFileHandle, mode: 'read' | 'readwrite'): Promise<boolean> {
  const h = handle as Permissioned;
  try {
    if (!h.queryPermission) return true;
    if ((await h.queryPermission({ mode })) === 'granted') return true;
    return (await h.requestPermission?.({ mode })) === 'granted';
  } catch {
    return false;
  }
}

/** Writes `data` into the file behind `handle` (asking for write access when needed). */
export async function writeHandle(handle: FileSystemFileHandle, data: Uint8Array | string): Promise<boolean> {
  if (!(await permitted(handle, 'readwrite'))) return false;
  const writable = await (handle as Permissioned).createWritable!();
  await writable.write(data as BlobPart);
  await writable.close();
  return true;
}

/** The Save dialog: a new file the person chose (null when cancelled). */
export async function chooseSaveTarget(name: string, ext: string, mime: string, description: string): Promise<FileSystemFileHandle | null> {
  try {
    return await picker().showSaveFilePicker!({
      suggestedName: name, id: 'off42-save',
      types: ext ? [{ description, accept: { [mime]: [`.${ext}`] } }] : undefined,
    });
  } catch (error) {
    if (cancelled(error)) return null;
    // Some names (or system folders) are refused by the browser: try once more without the type filter.
    if (error instanceof TypeError) {
      try {
        return await picker().showSaveFilePicker!({ suggestedName: name });
      } catch (again) {
        if (cancelled(again)) return null;
        throw again;
      }
    }
    throw error;
  }
}

// MARK: - Handles of recent files (IndexedDB)

const DB = 'off42-files';
let database: Promise<IDBDatabase> | undefined;
function db(): Promise<IDBDatabase> {
  database ??= new Promise((resolve, reject) => {
    const request = indexedDB.open(DB, 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore('handles');
      request.result.createObjectStore('thumbs');
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  return database;
}

async function store<T>(name: 'handles' | 'thumbs', mode: IDBTransactionMode, run: (s: IDBObjectStore) => IDBRequest<T>): Promise<T | undefined> {
  try {
    const tx = (await db()).transaction(name, mode);
    const request = run(tx.objectStore(name));
    return await new Promise<T>((resolve, reject) => {
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  } catch {
    return undefined; // Storage unavailable (private mode): recent files then need choosing again.
  }
}

export const saveHandle = (id: string, handle: FileSystemFileHandle) => store('handles', 'readwrite', (s) => s.put(handle, id));
export const loadHandle = (id: string) => store<FileSystemFileHandle>('handles', 'readonly', (s) => s.get(id));
export const saveThumb = (id: string, url: string) => store('thumbs', 'readwrite', (s) => s.put(url, id));
export const loadThumb = (id: string) => store<string>('thumbs', 'readonly', (s) => s.get(id));
export async function forgetStored(id: string) {
  await store('handles', 'readwrite', (s) => s.delete(id));
  await store('thumbs', 'readwrite', (s) => s.delete(id));
  await removeCopy(id);
}

// MARK: - Copies of recent files (origin-private file system; Safari and Firefox)

const COPY_LIMIT = 64 * 1024 * 1024;
async function copies(): Promise<FileSystemDirectoryHandle | null> {
  try {
    const root = await navigator.storage.getDirectory();
    return await root.getDirectoryHandle('recent', { create: true });
  } catch {
    return null;
  }
}

/** Keeps a private copy of an opened file so it reopens from Recent; large files are not copied. */
export async function keepCopy(id: string, bytes: Uint8Array): Promise<boolean> {
  if (bytes.length > COPY_LIMIT) return false;
  const dir = await copies();
  if (!dir) return false;
  try {
    const file = await dir.getFileHandle(id, { create: true }) as Permissioned;
    if (!file.createWritable) return false; // Safari writes OPFS files only from workers.
    const writable = await file.createWritable();
    await writable.write(bytes as BlobPart);
    await writable.close();
    return true;
  } catch {
    return false;
  }
}

export async function readCopy(id: string): Promise<Uint8Array | null> {
  const dir = await copies();
  if (!dir) return null;
  try {
    const file = await (await dir.getFileHandle(id)).getFile();
    return new Uint8Array(await file.arrayBuffer());
  } catch {
    return null;
  }
}

async function removeCopy(id: string) {
  try {
    await (await copies())?.removeEntry(id);
  } catch {
    // No copy.
  }
}

/** A small picture of an image for the recent list (JPEG data URL, at most 360 px). */
export async function thumbnail(bytes: Uint8Array, type: string): Promise<string | null> {
  try {
    const bitmap = await createImageBitmap(new Blob([bytes as BlobPart], { type }));
    const scale = Math.min(1, 360 / Math.max(bitmap.width, bitmap.height));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round(bitmap.width * scale));
    canvas.height = Math.max(1, Math.round(bitmap.height * scale));
    const g = canvas.getContext('2d')!;
    g.fillStyle = '#fff';
    g.fillRect(0, 0, canvas.width, canvas.height);
    g.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
    bitmap.close();
    return canvas.toDataURL('image/jpeg', 0.78);
  } catch {
    return null;
  }
}
