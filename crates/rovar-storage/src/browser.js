let database;
let flushing = false;
let inFlight = 0;
let releaseLock;

export function editorReady() {
    const shell = document.getElementById('shell');
    if (shell) shell.hidden = true;
}

export function reportError(message) {
    if (document.getElementById('shell')?.hidden === false) {
        document.getElementById('loading').textContent = message;
        document.getElementById('retry').hidden = false;
        return;
    }
    let element = document.getElementById('storage-status');
    if (!element) {
        element = document.createElement('div');
        element.id = 'storage-status';
        element.setAttribute('role', 'alert');
        element.style.cssText = 'position:fixed;bottom:16px;right:16px;max-width:min(460px,calc(100vw - 32px));box-sizing:border-box;padding:10px 14px;border:1px solid #464050;border-radius:8px;background:#25232e;color:#ffb5a8;font:13px/1.5 system-ui;z-index:100';
        document.body.append(element);
    }
    element.textContent = message;
    element.hidden = false;
}

export function clearStorageError() {
    const element = document.getElementById('storage-status');
    if (!element) return;
    element.hidden = true;
    element.textContent = '';
}

export async function initialize() {
    if (!navigator.locks) throw new Error('This browser does not support workspace locking.');
    // One writer per origin prevents two browser tabs overwriting the same workspace.
    await new Promise((resolve, reject) => {
        navigator.locks.request('rovar-workspace', { ifAvailable: true }, lock => {
            if (!lock) { reject(new Error('Rovar is already open in another tab. Close it, then reload this page.')); return; }
            resolve();
            return new Promise(release => { releaseLock = release; });
        }).catch(reject);
    });
    try {
        database = await new Promise((resolve, reject) => {
            const request = indexedDB.open('rovar-workspace', 1);
            request.onupgradeneeded = () => request.result.createObjectStore('files');
            request.onsuccess = () => resolve(request.result);
            request.onerror = () => reject(request.error);
            request.onblocked = () => reject(new Error('Close other Rovar tabs to open this workspace.'));
        });
        database.onversionchange = () => { database.close(); reportError('Workspace changed in another tab. Export your work and reload.'); };
        const files = await new Promise((resolve, reject) => {
            const tx = database.transaction('files', 'readonly');
            const store = tx.objectStore('files');
            const keys = store.getAllKeys(), values = store.getAll();
            tx.oncomplete = () => resolve(keys.result.map((key, i) => [key, values.result[i]]));
            tx.onabort = () => reject(tx.error);
            tx.onerror = () => reject(tx.error);
        });
        return files;
    } catch (error) { releaseLock?.(); throw error; }
}

export async function persist(changes) {
    inFlight++;
    try {
        await new Promise((resolve, reject) => {
            const tx = database.transaction('files', 'readwrite');
            const store = tx.objectStore('files');
            for (const [path, bytes] of changes) {
                if (bytes === null) store.delete(path); else store.put(bytes, path);
            }
            tx.oncomplete = resolve;
            tx.onabort = () => reject(tx.error || new Error('Storage transaction aborted'));
            tx.onerror = () => reject(tx.error);
        });
    } finally { inFlight--; }
}

export function watch(dirty, save) {
    const flush = async () => {
        if (flushing || !dirty()) return;
        flushing = true;
        try { await save(); }
        finally { flushing = false; }
    };
    setInterval(flush, 500);
    document.addEventListener('visibilitychange', () => { if (document.hidden) flush(); });
    window.addEventListener('beforeunload', event => {
        if (dirty() || inFlight) { event.preventDefault(); event.returnValue = ''; }
    });
}
