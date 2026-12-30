import { PhotonImage, SamplingFilter, crop, resize } from '@cf-wasm/photon';
import type { OtaEnv } from './ota';

const SOURCE = 'https://codex-pets.net';
const ID = /^[a-zA-Z0-9_-]{1,80}$/;
const MAX_JSON = 128 * 1024;
const MAX_IMAGE = 20 * 1024 * 1024;

/** Reads a page of codex-pets.net. Never follows a redirect to another site. */
async function read(url: string | URL, max: number): Promise<Uint8Array> {
  const response = await fetch(url, { redirect: 'manual', signal: AbortSignal.timeout(20000) });
  if (!response.ok || !response.body) throw new Error('Pet source unavailable');
  const chunks: Uint8Array[] = [];
  let size = 0;
  // Leaving the loop cancels the rest of the download.
  for await (const chunk of response.body as unknown as AsyncIterable<Uint8Array>) {
    size += chunk.length;
    if (size > max) throw new Error('Pet response too large');
    chunks.push(chunk);
  }
  const bytes = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.length;
  }
  return bytes;
}

function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value))
    throw new Error('Invalid pet metadata');
  return value as Record<string, unknown>;
}

async function readJson(path: string): Promise<Record<string, unknown>> {
  return record(JSON.parse(new TextDecoder().decode(await read(SOURCE + path, MAX_JSON))));
}

/**
 * The format for the remote: a header of 16 bytes, then 384x468 pixels of red, green, blue and alpha.
 * That is 9 animations of up to 8 frames with 48x52 pixels. `firmware/crates/core/src/pets.rs` reads it.
 */
export function packPet(sheet: Uint8Array): Uint8Array {
  const images: PhotonImage[] = [];
  const keep = (image: PhotonImage) => {
    images.push(image);
    return image;
  };
  try {
    const input = keep(PhotonImage.new_from_byteslice(sheet));
    // Version 2 of the sheets has two more rows at the end.
    if (input.get_width() !== 1536 || ![1872, 2288].includes(input.get_height()))
      throw new Error('Unsupported pet sheet dimensions');
    const animations = keep(crop(input, 0, 0, 1536, 1872));
    const pixels = keep(resize(animations, 384, 468, SamplingFilter.Nearest)).get_raw_pixels();
    const output = new Uint8Array(16 + pixels.length);
    output.set(new TextEncoder().encode('PMPET01\0'));
    // Frame size, animations, and milliseconds for each frame.
    const header = new DataView(output.buffer);
    [48, 52, 9, 260].forEach((value, index) => header.setUint16(8 + index * 2, value, true));
    output.set(pixels, 16);
    return output;
  } finally {
    // The memory of WebAssembly is not collected.
    for (const image of images) image.free();
  }
}

/** The fonts of the remote only have ASCII. */
function readableName(pet: Record<string, unknown>): string {
  const name = String(pet.displayName || pet.id)
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '');
  return (/^[\x20-\x7e]+$/.test(name) ? name : String(pet.id)).slice(0, 64);
}

async function catalog(url: URL): Promise<Response> {
  const page = Number(url.searchParams.get('page') ?? '1');
  if (
    !Number.isInteger(page) ||
    page < 1 ||
    page > 10000 ||
    url.searchParams.get('pageSize') !== '1'
  )
    return Response.json({ error: 'Invalid page' }, { status: 400 });
  const data = await readJson(`/api/pets?page=${page}&pageSize=1`);
  const pages = data.totalPages;
  if (!Array.isArray(data.pets) || !Number.isInteger(pages) || (pages as number) < 0)
    throw new Error('Invalid catalog');
  const pets = data.pets
    .slice(0, 1)
    .map(record)
    .filter((pet) => typeof pet.id === 'string' && ID.test(pet.id))
    .map((pet) => ({ id: pet.id, name: readableName(pet) }));
  return Response.json({ page, pages: Math.min(pages as number, 10000), pets });
}

async function convert(id: string): Promise<Uint8Array> {
  const pet = record((await readJson(`/api/pets/${id}`)).pet);
  if (typeof pet.spritesheetUrl !== 'string') throw new Error('Missing sprite source');
  const sheet = new URL(pet.spritesheetUrl, SOURCE);
  if (sheet.origin !== SOURCE || !sheet.pathname.startsWith('/assets/pets/'))
    throw new Error('Invalid sprite source');
  return packPet(await read(sheet, MAX_IMAGE));
}

export async function petsResponse(
  request: Request,
  env: OtaEnv,
  cache: Pick<Cache, 'match' | 'put'>,
): Promise<Response> {
  if (request.method !== 'GET')
    return new Response('Method not allowed', { status: 405, headers: { Allow: 'GET' } });
  const url = new URL(request.url);
  const id = /^\/pets\/([a-zA-Z0-9_-]{1,80})\.pet$/.exec(url.pathname)?.[1];
  if (!id && url.pathname !== '/pets/catalog') return new Response('Not found', { status: 404 });
  try {
    const ip = request.headers.get('CF-Connecting-IP') ?? 'local';
    // A separate key, so looking at pets does not use up a remote's update checks.
    if (!(await env.OTA_RATE_LIMITER.limit({ key: `pets:${ip}` })).success)
      return Response.json(
        { error: 'Too many requests' },
        { status: 429, headers: { 'Retry-After': '60' } },
      );
    if (!id) return await catalog(url);
    // The conversion takes a lot of CPU time. Without the query, which nobody checks.
    const key = new Request(new URL(url.pathname, url.origin).toString());
    const cached = await cache.match(key);
    if (cached) return cached;
    const response = new Response(await convert(id), {
      headers: {
        'Content-Type': 'application/octet-stream',
        'Cache-Control': 'public, max-age=86400',
      },
    });
    await cache.put(key, response.clone());
    return response;
  } catch (error) {
    console.error('Pet request failed', error instanceof Error ? error.message : 'Unknown error');
    return Response.json({ error: 'Unable to load pets from codex-pets.net' }, { status: 502 });
  }
}
