import type { OtaEnv } from './ota';

const SOURCE = 'https://codex-pets.net';
const ID = /^[a-zA-Z0-9_-]{1,80}$/;
const MAX_JSON = 128 * 1024;
const MAX_IMAGE = 1024 * 1024;
/** Width of the pictures on codex-pets.net. Each has 8 frames side by side. */
const SHEET = 1536;
/**
 * Cloudflare Images makes the picture small and finds 256 colors for it, which costs no CPU time of
 * the Worker. The free plan has 5000 different transformations a month, so all requests for one
 * width must have the same options. With a quality of 100 the PNG has no palette. "png" may give a
 * JPEG.
 */
const IMAGE = { format: 'png-force', quality: 99 } as const;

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

/**
 * `firmware/crates/core/src/pets.rs` reads the PNG. It needs 9 rows of frames, whose height is 13/12
 * of their width. Version 2 of the sheets has two more rows at the end.
 */
function checkPicture(png: Uint8Array, width: number): void {
  const header = new DataView(png.buffer, png.byteOffset, png.length);
  const row = (width * 13) / 12;
  // 8 bits, a palette, and not interlaced.
  if (
    header.getUint32(16) !== width * 8 ||
    ![row * 9, row * 11].includes(header.getUint32(20)) ||
    png.subarray(24, 29).join() !== '8,3,0,0,0'
  )
    throw new Error('Unsupported pet picture');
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
  const query = new URLSearchParams({ page: String(page), pageSize: '1', sort: 'popular' });
  const search = url.searchParams.get('q')?.trim().slice(0, 64);
  if (search) query.set('q', search);
  const data = await readJson(`/api/pets?${query}`);
  const pages = data.totalPages;
  if (!Array.isArray(data.pets) || !Number.isInteger(pages) || (pages as number) < 0)
    throw new Error('Invalid catalog');
  if (pages === 0) return Response.json({ error: 'No pets found' }, { status: 404 });
  const pets = data.pets
    .slice(0, 1)
    .map(record)
    .filter((pet) => typeof pet.id === 'string' && ID.test(pet.id))
    .map((pet) => ({ id: pet.id, name: readableName(pet) }));
  return Response.json({ page, pages: Math.min(pages as number, 10000), pets });
}

async function picture(id: string, width: number): Promise<Uint8Array> {
  const pet = record((await readJson(`/api/pets/${id}`)).pet);
  if (typeof pet.spritesheetUrl !== 'string') throw new Error('Missing sprite source');
  const sheet = new URL(pet.spritesheetUrl, SOURCE);
  if (sheet.origin !== SOURCE || !sheet.pathname.startsWith('/assets/pets/'))
    throw new Error('Invalid sprite source');
  const image = { ...IMAGE, width: width * 8 };
  const png = await read(sheet, MAX_IMAGE, 'image/png', { image });
  checkPicture(png, width);
  return png;
}

export async function petsResponse(
  request: Request,
  env: OtaEnv,
  cache: Pick<Cache, 'match' | 'put'>,
): Promise<Response> {
  if (request.method !== 'GET')
    return new Response('Method not allowed', { status: 405, headers: { Allow: 'GET' } });
  const url = new URL(request.url);
  // The width of one frame, and the pet.
  const [, size, id] = /^\/pets\/(\d{2,3})\/([a-zA-Z0-9_-]{1,80})\.png$/.exec(url.pathname) ?? [];
  const width = Number(size);
  // Only these widths give frames with a whole number of rows.
  const valid = width > 0 && width <= SHEET / 8 && width % 12 === 0;
  if (!valid && url.pathname !== '/pets/catalog') return new Response('Not found', { status: 404 });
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
    const response = new Response(await picture(id, width), {
      headers: {
        'Content-Type': 'image/png',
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
