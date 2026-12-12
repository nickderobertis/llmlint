// A stand-in npm registry on 127.0.0.1 that the real `npm` CLI publishes to,
// views and installs from: packuments, tarballs, `npm publish` (PUT, with a
// bearer token), `npm whoami`, and nothing else. It refuses a write whose token
// is not the one it was started with (401, as the public registry does) and a
// version already published (403), and records every publish in order, so a
// journey can say what reached it and when. `failNextPublish(name)` makes the
// next publish of `name` fail as a registry outage does (503), and
// `failRequests(request, { after, times })` answers 500 to `times` requests
// that are exactly `request` ("GET <name>") once `after` of them have passed.

import { createHash } from 'node:crypto';
import { createServer } from 'node:http';

import { tarballManifest } from '../../npm/packages.mjs';

// With `attested`, every version's dist names a provenance attestation (as npm
// shows one for a provenance publish) whose bundle the stand-in cannot serve,
// since only npm's Sigstore-backed registry can sign one.
export async function startRegistry({ token = 'stand-in-token', attested = false } = {}) {
  const packages = new Map();
  const published = [];
  const requests = [];
  const failing = new Set();
  const outages = [];
  let origin;

  function add(manifest, bytes) {
    const versions = packages.get(manifest.name) ?? new Map();
    const file = `${manifest.name.split('/').pop()}-${manifest.version}.tgz`;
    versions.set(manifest.version, { manifest, bytes, file });
    packages.set(manifest.name, versions);
  }

  function packument(name) {
    const versions = {};
    for (const [version, { manifest, bytes, file }] of packages.get(name)) {
      versions[version] = {
        ...manifest,
        _id: `${name}@${version}`,
        dist: {
          tarball: `${origin}/${name}/-/${file}`,
          shasum: createHash('sha1').update(bytes).digest('hex'),
          integrity: `sha512-${createHash('sha512').update(bytes).digest('base64')}`,
          ...(attested && {
            attestations: {
              url: `${origin}/-/npm/v1/attestations/${encodeURIComponent(name)}@${version}`,
              provenance: { predicateType: 'https://slsa.dev/provenance/v1' },
            },
          }),
        },
      };
    }
    const listed = Object.keys(versions);
    return { name, 'dist-tags': { latest: listed[listed.length - 1] }, versions };
  }

  const authorized = (request) => request.headers.authorization === `Bearer ${token}`;
  const send = (response, status, body) => {
    response.writeHead(status, { 'content-type': 'application/json' }).end(JSON.stringify(body));
  };

  function serve(request, response, body) {
    const path = decodeURIComponent(new URL(request.url, origin).pathname).slice(1);
    requests.push(`${request.method} ${path}`);
    for (const outage of outages) {
      if (outage.request !== `${request.method} ${path}`) continue;
      outage.seen += 1;
      if (outage.seen > outage.after && outage.seen <= outage.after + outage.times) {
        return send(response, 500, { error: 'Internal Server Error (stand-in)' });
      }
    }
    if (path === '-/whoami') {
      if (!authorized(request)) return send(response, 401, { error: 'authentication required' });
      return send(response, 200, { username: 'stand-in' });
    }
    const tarball = path.match(/^(.+)\/-\/([^/]+\.tgz)$/);
    if (tarball && request.method === 'GET') {
      const entry = [...(packages.get(tarball[1])?.values() ?? [])].find((e) => e.file === tarball[2]);
      if (!entry) return send(response, 404, { error: 'Not found' });
      return response.writeHead(200, { 'content-type': 'application/octet-stream' }).end(entry.bytes);
    }
    if (request.method === 'PUT') {
      if (!authorized(request)) return send(response, 401, { error: 'You must be logged in to publish packages.' });
      if (failing.delete(path)) return send(response, 503, { error: 'Service Unavailable (stand-in)' });
      let document;
      try {
        document = JSON.parse(body.toString('utf8'));
      } catch {
        return send(response, 400, { error: 'the publish body is not JSON' });
      }
      const attachments = document?._attachments;
      const [attachment] = attachments && typeof attachments === 'object' ? Object.values(attachments) : [];
      if (typeof attachment?.data !== 'string') return send(response, 400, { error: 'the publish carries no tarball attachment' });
      const bytes = Buffer.from(attachment.data, 'base64');
      let manifest;
      try {
        manifest = tarballManifest(bytes);
      } catch (error) {
        return send(response, 400, { error: `the tarball is not a package: ${error.message}` });
      }
      if (manifest.name !== path) return send(response, 400, { error: `tarball names ${manifest.name}, not ${path}` });
      if (packages.get(path)?.has(manifest.version)) {
        return send(response, 403, { error: `You cannot publish over the previously published versions: ${manifest.version}.` });
      }
      add(manifest, bytes);
      published.push(`${manifest.name}@${manifest.version}`);
      return send(response, 200, { ok: true });
    }
    if (request.method === 'GET' && packages.has(path)) return send(response, 200, packument(path));
    return send(response, 404, { error: 'Not found' });
  }

  const server = createServer((request, response) => {
    const chunks = [];
    request.on('data', (chunk) => chunks.push(chunk));
    request.on('end', () => {
      try {
        serve(request, response, Buffer.concat(chunks));
      } catch (error) {
        send(response, 500, { error: `stand-in registry: ${error.message}` });
      }
    });
  });
  await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
  origin = `http://127.0.0.1:${server.address().port}`;
  return {
    url: `${origin}/`,
    token,
    published,
    requests,
    add: (bytes) => add(tarballManifest(bytes), bytes),
    has: (name, version) => Boolean(packages.get(name)?.has(version)),
    failNextPublish: (name) => failing.add(name),
    failRequests: (request, { after = 0, times = 1 } = {}) => outages.push({ request, after, times, seen: 0 }),
    close: () => new Promise((done) => { server.closeAllConnections?.(); server.close(done); }),
  };
}
