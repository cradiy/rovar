let loadedFonts = [];
export function fontData() { return loadedFonts; }

const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
export function loginMotionAllowed() { return !document.hidden && !reducedMotion.matches; }

export async function loadFonts() {
    if (!navigator.gpu) throw new Error('Rovar needs WebGPU. Open it in a supported browser on HTTPS or localhost.');
    loadedFonts = await Promise.all(['IBMPlexSans-Regular.ttf', 'IBMPlexSans-SemiBold.ttf', 'Lilex-Regular.ttf', 'NotoSansCJKsc-Regular.otf', 'NotoSansSymbols2-Regular.ttf'].map(async name => {
        const response = await fetch(new URL(`fonts/${name}`, document.baseURI));
        if (!response.ok) throw new Error(`Could not load font: ${name}`);
        return new Uint8Array(await response.arrayBuffer());
    }));
    return loadedFonts;
}

export function downloadBytes(name, bytes) {
    const url = URL.createObjectURL(new Blob([bytes]));
    const link = document.createElement('a'); link.href = url; link.download = name;
    document.body.append(link); link.click(); link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60000);
}
