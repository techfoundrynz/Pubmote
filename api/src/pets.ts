import type { OtaEnv } from './ota';

const SOURCE = 'https://codex-pets.net';
const ID = /^[a-zA-Z0-9_-]{1,80}$/;
const MAX_JSON = 128 * 1024;
const MAX_IMAGE = 1024 * 1024;
/**
 * Cloudflare Images makes the picture small, which costs no CPU time of the Worker. The free plan
 * has 5000 different transformations a month, so all requests must have the same options. With a
 * quality of 100 the PNG has no palette. "png" may give a JPEG.
 */
const IMAGE = { width: 384, format: 'png-force', quality: 99 } as const;

/** Reads a page of codex-pets.net. Never follows a redirect to another site. */
async function read(
  url: string | URL,
  max: number,
  type: string,
  cf?: RequestInitCfProperties,
): Promise<Uint8Array> {
  const signal = AbortSignal.timeout(20000);
  const response = await fetch(url, { redirect: 'manual', signal, cf });
  if (!response.ok || !response.body || !response.headers.get('Content-Type')?.startsWith(type))
    // Cloudflare Images gives the reason in this header.
    throw new Error(`Pet source: ${response.status} ${response.headers.get('Cf-Resized') ?? ''}`);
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
  return record(
    JSON.parse(new TextDecoder().decode(await read(SOURCE + path, MAX_JSON, 'application/json'))),
  );
}

/** What a PNG filter adds to a pixel, from the ones at the left, above, and above at the left. */
function predict(filter: number, left: number, up: number, corner: number): number {
  if (filter < 3) return filter === 0 ? 0 : filter === 1 ? left : up;
  if (filter === 3) return (left + up) >> 1;
  const toLeft = Math.abs(up - corner);
  const toUp = Math.abs(left - corner);
  const toCorner = Math.abs(left + up - 2 * corner);
  return toLeft <= toUp && toLeft <= toCorner ? left : toUp <= toCorner ? up : corner;
}

/**
 * Turns a small PNG with a palette into the format for the remote: a header of 16 bytes, 256
 * colors, then 384x468 pixels with one byte each. That is 9 animations of up to 8 frames with
 * 48x52 pixels. `firmware/crates/core/src/pets.rs` reads it.
 */
export async function packPet(png: Uint8Array): Promise<Uint8Array> {
  const output = new Uint8Array(16 + 1024 + 384 * 468);
  output.set(new TextEncoder().encode('PMPET02\0'));
  // Frame size, animations and colors.
  const header = new DataView(output.buffer);
  [48, 52, 9, 256].forEach((value, index) => header.setUint16(8 + index * 2, value, true));
  const colors = output.subarray(16, 16 + 1024);
  const input = new DataView(png.buffer, png.byteOffset, png.length);
  const packed: Uint8Array[] = [];
  let height = 0;
  for (let at = 8; at < png.length;) {
    const data = png.subarray(at + 8, at + 8 + input.getUint32(at));
    const type = new TextDecoder().decode(png.subarray(at + 4, at + 8));
    if (type === 'IHDR') {
      height = input.getUint32(at + 12);
      // Version 2 of the sheets has two more rows at the end. The rest is: 8 bits, a palette, and
      // not interlaced.
      if (input.getUint32(at + 8) !== 384 || ![468, 572].includes(height))
        throw new Error('Unsupported pet sheet dimensions');
      if (data.subarray(8).join() !== '8,3,0,0,0') throw new Error('Pet has no palette');
    } else if (type === 'PLTE') {
      for (let i = 0; i < data.length / 3; i++)
        colors.set([data[i * 3], data[i * 3 + 1], data[i * 3 + 2], 255], i * 4);
    } else if (type === 'tRNS') {
      // The remote wants colors that are multiplied with their alpha.
      data.forEach((alpha, i) => {
        for (let c = i * 4; c < i * 4 + 4; c++) colors[c] = Math.round((colors[c] * alpha) / 255);
      });
    } else if (type === 'IDAT') packed.push(data);
    at += 12 + data.length;
  }
  const unpacked = new Blob(packed).stream().pipeThrough(new DecompressionStream('deflate'));
  const rows = new Uint8Array(await new Response(unpacked).arrayBuffer());
  if (!height || rows.length !== 385 * height) throw new Error('Invalid pet picture');
  for (let y = 0; y < 468; y++) {
    const [filter] = rows.subarray(y * 385);
    // Cloudflare writes no filters today, so this costs nothing.
    if (filter > 0)
      for (let at = y * 385 + 1; at < (y + 1) * 385; at++) {
        const left = at > y * 385 + 1;
        const up = y > 0;
        rows[at] += predict(
          filter,
          left ? rows[at - 1] : 0,
          up ? rows[at - 385] : 0,
          left && up ? rows[at - 386] : 0,
        );
      }
    output.set(rows.subarray(y * 385 + 1, (y + 1) * 385), 16 + 1024 + y * 384);
  }
  return output;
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
  return packPet(await read(sheet, MAX_IMAGE, 'image/png', { image: IMAGE }));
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
    // Without the query, which nobody checks.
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
    const reason = error instanceof Error ? error.message : 'Unknown error';
    console.error('Pet request failed', reason);
    if (reason.includes('err=9422'))
      return Response.json({ error: 'No more new pets this month' }, { status: 503 });
    return Response.json({ error: 'Unable to load pets from codex-pets.net' }, { status: 502 });
  }
}
