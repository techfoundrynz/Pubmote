import { graphql } from '@octokit/graphql';
import type { OtaEnv } from './ota';

const RELEASES_URL = 'https://github.com/techfoundrynz/express_accessories/releases';

// The repository also releases the LED strip libraries, under their own tag prefixes.
const TAG = /^float_accessories-v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/;

// Any chip of the ESP32 family, so a new one needs no change here.
const CHIP_PACKAGE = /^float_accessories_(esp32[a-z0-9]*)-(.+)\.vescpkg$/;

// Far more releases than exist; only bounds the number of GitHub calls.
const MAX_PAGES = 10;

const QUERY = `query ($after: String) {
  repository(owner: "techfoundrynz", name: "express_accessories") {
    releases(first: 100, after: $after, orderBy: {field: CREATED_AT, direction: DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        tagName createdAt isDraft isPrerelease
        assets: releaseAssets(first: 50) { nodes { name } }
      }
    }
  }
}`;

interface ReleasePage {
  repository: {
    releases: {
      pageInfo: { hasNextPage: boolean; endCursor: string | null };
      nodes: {
        tagName: string;
        createdAt: string;
        isDraft: boolean;
        isPrerelease: boolean;
        assets: { nodes: { name: string }[] };
      }[];
    };
  } | null;
}

async function fetchReleases(token: string) {
  const releases = [];
  let after: string | null = null;
  for (let page = 0; page < MAX_PAGES; page++) {
    const result: ReleasePage = await graphql<ReleasePage>(QUERY, {
      after,
      headers: { authorization: `Bearer ${token}`, 'user-agent': 'Pubmote-OTA' },
      request: { fetch, signal: AbortSignal.timeout(10000) },
    });
    if (!result.repository) throw new Error('GitHub repository unavailable');
    const { nodes, pageInfo } = result.repository.releases;
    for (const release of nodes) {
      const version = TAG.exec(release.tagName)?.[1];
      // The token may be able to see drafts, which nobody else can download.
      if (!version || release.isDraft) continue;
      const names = release.assets.nodes.map((asset) => asset.name);
      const zipUrl = (name: string) => `${RELEASES_URL}/download/${release.tagName}/${name}`;
      // The universal package. The others only fit one chip.
      const name = `float_accessories-${version}.vescpkg`;
      if (!names.includes(name)) continue;
      // The date of the commit. The versions up to 4.1.0 were published here much later.
      const date = release.createdAt;
      releases.push({
        version: `v${version}`,
        date,
        releaseType: release.isPrerelease ? 'prerelease' : 'release',
        // Only the universal package: older web tools offer everything in here, without the chip.
        variants: [{ variant: name, date, zipUrl: zipUrl(name) }],
        chips: names.flatMap((variant) => {
          const chip = CHIP_PACKAGE.exec(variant);
          return chip?.[2] === version ? [{ chip: chip[1], variant, zipUrl: zipUrl(variant) }] : [];
        }),
      });
    }
    if (!pageInfo.hasNextPage) break;
    after = pageInfo.endCursor;
  }
  return releases;
}

export async function floatAccessoriesResponse(
  request: Request,
  env: OtaEnv,
  cache: Pick<Cache, 'match' | 'put'>,
): Promise<Response> {
  if (request.method !== 'GET')
    return new Response('Method not allowed', { status: 405, headers: { Allow: 'GET' } });
  if (!env.RELEASES_AUTH_TOKEN)
    return Response.json({ error: 'Release service is not configured' }, { status: 503 });
  try {
    const ip = request.headers.get('CF-Connecting-IP') ?? 'local';
    // A separate key, so opening the web tool does not use up a remote's update checks.
    if (!(await env.OTA_RATE_LIMITER.limit({ key: `fa:${ip}` })).success)
      return Response.json(
        { error: 'Too many requests' },
        { status: 429, headers: { 'Retry-After': '60' } },
      );
    const key = new Request(
      new URL('/float-accessories/internal/releases-v2', request.url).toString(),
    );
    const cached = await cache.match(key);
    if (cached) return Response.json(await cached.json());
    const releases = await fetchReleases(env.RELEASES_AUTH_TOKEN);
    await cache.put(
      key,
      Response.json(releases, { headers: { 'Cache-Control': 'public, max-age=60' } }),
    );
    return Response.json(releases);
  } catch {
    return Response.json({ error: 'Unable to fetch Float Accessories releases' }, { status: 502 });
  }
}
