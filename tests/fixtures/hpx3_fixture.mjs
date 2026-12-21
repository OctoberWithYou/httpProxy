#!/usr/bin/env node
// HPX3 v3 post-auth frame fixture generator (test-only helper).
//
// Reads a JSON spec on stdin and prints JSON with a zstd-compressed stream that
// contains arbitrary HPX3 frames. Used by tests/common/probes.py to inject
// malformed/oversized post-auth frames after a real TLS + CLIENT_HELLO +
// SERVER_AUTH_OK handshake. Node >= 22.15 is required (zlib.zstdCompressSync).
//
// Spec:
//   {
//     "frames": [{"type": 1, "flags": 0, "streamId": 1, "payloadHex": "00ff",
//                 "lengthOverride": 4294967295}],
//     "rawHex": "optional already-encoded plaintext (overrides frames)"
//   }
// Output:
//   {"zstdHex": "...", "rawHex": "...", "frameCount": N, "node": "v24.x"}
//
// Frame header (protocol.md section 3): u8 type | u8 flags | u32 streamId | u32 length (big-endian),
// followed by `length` payload bytes. `lengthOverride` lets tests declare a length
// different from the actual payload (length-bomb probes).
import zlib from 'node:zlib';

// ESM module (.mjs): use `import`, not `require`.

function readStdin() {
  return new Promise((resolve, reject) => {
    const chunks = [];
    process.stdin.on('data', (c) => chunks.push(Buffer.from(c)));
    process.stdin.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')));
    process.stdin.on('error', reject);
  });
}

function buildFrames(spec) {
  if (typeof spec.rawHex === 'string' && spec.rawHex.length > 0) {
    return { raw: Buffer.from(spec.rawHex, 'hex'), frameCount: 0 };
  }
  const frames = Array.isArray(spec.frames) ? spec.frames : [];
  const parts = [];
  for (const f of frames) {
    const payload = Buffer.from(typeof f.payloadHex === 'string' ? f.payloadHex : '', 'hex');
    const header = Buffer.alloc(10);
    header.writeUInt8((f.type || 0) & 0xff, 0);
    header.writeUInt8((f.flags || 0) & 0xff, 1);
    header.writeUInt32BE((f.streamId || 0) >>> 0, 2);
    const declared = (typeof f.lengthOverride === 'number') ? f.lengthOverride : payload.length;
    header.writeUInt32BE(declared >>> 0, 6);
    parts.push(header, payload);
  }
  return { raw: Buffer.concat(parts), frameCount: frames.length };
}

async function main() {
  if (typeof zlib.zstdCompressSync !== 'function') {
    process.stderr.write('zstdCompressSync is not available in this Node build (need Node >= 22.15)\n');
    process.exit(2);
  }
  const input = await readStdin();
  let spec;
  try {
    spec = input.trim() ? JSON.parse(input) : {};
  } catch (err) {
    process.stderr.write('invalid JSON spec: ' + err.message + '\n');
    process.exit(2);
  }
  const { raw, frameCount } = buildFrames(spec);
  const compressed = zlib.zstdCompressSync(raw);
  process.stdout.write(JSON.stringify({
    zstdHex: compressed.toString('hex'),
    rawHex: raw.toString('hex'),
    frameCount,
    node: process.version,
  }));
}

main().catch((err) => {
  process.stderr.write(String(err && err.stack ? err.stack : err) + '\n');
  process.exit(1);
});
