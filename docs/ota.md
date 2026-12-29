# OTA release discovery

Firmware requests `GET https://api.pubmote.com/ota/v1/releases?board=<HW_TYPE>`.
The v1 response contains `stable`, `prerelease`, and `nightly`, each either
`null` or `{ "tag": "...", "url": "https://..." }`. Downloads still use public
GitHub release assets directly. The Worker uses GitHub's `@octokit/graphql`
client for request serialization and HTTP/GraphQL error handling. Board names match the exact asset prefix
`<board>-`, and only `.bin` assets qualify.

Release selection: GitHub's latest release is stable; the two
most recently created releases are searched for the first matching non-nightly
prerelease and the mutable `nightly` tag. Nightly publishing and firmware version
comparison are unchanged. The Worker caches GitHub metadata for 60 seconds
across all boards, so new releases may take up to a minute to appear.

## Web firmware tool

The web tool uses `GET /ota/v1/releases?format=web` on the same Worker.
It returns stable, prerelease, and nightly packages with board variants and dates,
using the same cached GitHub metadata as device OTA. The firmware's compact
`?board=<HW_TYPE>` response remains compatible with existing devices.

ZIP and ELF links point to `GET /ota/v1/download?tag=<tag>&asset=<filename>`.
The Worker verifies the package against release metadata and streams its public
GitHub asset. It forwards no client range/cache headers or API token, requires a
complete upstream 200 response, and sends `Cache-Control: no-store`. All OTA
responses, including errors, include browser CORS headers. The generic `/cors` proxy has been removed.

Debug symbols are discovered through `GET /ota/v1/symbols?tag=<tag>&board=<board>`.
The service looks up older release tags when needed and caches their metadata for
60 seconds. Board matching is exact, and missing symbols never fall back to an
unrelated firmware version. Update checks also use the shared release service.

For local web development, set `VITE_API_BASE_URL=http://127.0.0.1:8787` while
running the Worker locally. Otherwise the tool uses `https://api.pubmote.com`.
Deploy the Worker and web tool together; older cached web pages using `/cors` must be refreshed.

## Float Accessories packages

The web tool lists Float Accessories from `GET /float-accessories/v1/releases` on the same
Worker, in the same format as the web firmware list. The Worker reads the releases of
`techfoundrynz/express_accessories` with `RELEASES_AUTH_TOKEN` and caches the list for 60 seconds,
so new releases appear without a commit or deployment here. Other packages in that repository,
drafts, and releases without the universal package are left out. The request limit is the same as
for update checks, but counted separately.

Downloads are plain links to the GitHub assets. The browser only opens them, and never reads the
bytes in script, so they need no CORS headers and no Worker download route.

## Rollout

1. The `Cloudflare Worker` GitHub Actions workflow copies
   the repository's `RELEASES_AUTH_TOKEN` secret into the Worker before deploying.
   It uses the existing `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` secrets.
   Checks run on relevant pull requests and pushes to `master`, or manually.
   Deployment runs only from `master`, after API and test type checks, lint,
   formatting, Vitest tests, and a Worker bundle check. PR checks need no secrets.
   Deployments are serialized. The credential is
   a Worker secret, never a firmware build flag or bundled variable.
2. Push the changes to `master` or run that workflow, then check the manifest for a supported
   board before distributing the new firmware. A missing secret returns 503;
   upstream failures return 502; missing assets are represented by null channels.
3. Build/distribute firmware. After allowing devices to migrate, replace the
   repository secret with a new GitHub token with the minimum required read
   permissions and rerun the Worker workflow before revoking the embedded token.
   Old firmware depends on that token for discovery;
   revoking it earlier requires users to update through the USB firmware tool.

For local/manual deployment, configure the Worker secret from `api` using
`pnpm exec wrangler secret put RELEASES_AUTH_TOKEN`, then `pnpm run deploy`.

Run `pnpm test` and `pnpm run typecheck` in `api` to validate the service.
Tests are TypeScript Vitest tests; `pnpm run test:watch` runs them during development.

## Memory and certificates

The manifest response buffer is bounded at 2 KiB (previously 32 KiB), prefers
PSRAM, and rejects overflow. HTTP/TLS is cleaned up before JSON parsing.
Manifest HTTP RX/TX buffers are 1 KiB/512 bytes; binary OTA RX/TX buffers are
4 KiB/1 KiB (previously 8 KiB/4 KiB). Failed OTA sessions are aborted to release
their allocations. These are allocation changes, not measured peak heap savings.

TLS still verifies certificates using the ESP certificate bundle, including
GitHub's download redirects. Reducing the bundle chiefly saves flash; pinning
a server leaf certificate would introduce certificate-renewal failures.
Partial OTA downloads plus a smaller mbedTLS receive buffer can save additional
RAM, but require testing the GitHub range responses and every other HTTPS client
before changing the shared TLS configuration. No TLS settings are changed here.

## Public endpoint protections

The manifest remains public, matching the public GitHub binaries. Cloudflare's
`OTA_RATE_LIMITER` binding permits 60 checks/downloads per public IP per minute at each
Cloudflare location. Exceeding it returns 429 with `Retry-After: 60`, before
cache/GitHub access. This is an approximate local abuse limit, not a global
quota or device authentication. A limiter failure returns an error.

The firmware manifest accepts only one `board` query parameter. Asset URLs must be canonical
HTTPS GitHub URLs in this repository, have no credentials/query/fragment, and
match the selected asset filename. The serialized manifest must fit the
firmware's 2 KiB buffer. Firmware also checks the initial download URL against
the repository and `.bin` extension before opening an OTA session. GitHub
redirects continue to use TLS certificate verification.

## Signed firmware rollout (not enabled)

Firmware signing remains disabled. HTTPS and URL validation do not replace
cryptographic firmware authentication. ESP-IDF supports signed OTA verification
without hardware Secure Boot, which is the recommended next step for this fleet:
<https://docs.espressif.com/projects/esp-idf/en/v5.5/esp32s3/security/secure-boot-v2.html#signed-app-verification-without-hardware-secure-boot>

Before enforcement, provision and back up a persistent private signing key in
the release pipeline, sign stable and nightly images, and test a migration
release on hardware. Verify that valid signed updates succeed, modified and
unsigned images fail, and USB recovery still works. Existing unsigned releases
will no longer be installable by a device enforcing signatures. Keep hardware
Secure Boot/eFuse changes out of this OTA migration. No signing keys were
generated and no signature-enforcement settings were changed in this update.
