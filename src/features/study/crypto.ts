// Wire-compatible with sync/proto crypto.rs; no platform or browser globals.
import { xchacha20poly1305 } from '@noble/ciphers/chacha';
import { hkdf } from '@noble/hashes/hkdf';
import { hmac } from '@noble/hashes/hmac';
import { sha256 } from '@noble/hashes/sha256';
import { deflateSync, inflateSync, strFromU8, strToU8 } from 'fflate';

export interface RowBody {
  entity: string;
  key: string;
  version: string;
  deleted?: boolean;
  data: unknown;
}
const concat = (...parts: Uint8Array[]) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let offset = 0;
  for (const part of parts) {
    out.set(part, offset);
    offset += part.length;
  }
  return out;
};
const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
export function b64(bytes: Uint8Array): string {
  let out = '',
    buf = 0,
    bits = 0;
  for (const byte of bytes) {
    buf = (buf << 8) | byte;
    bits += 8;
    while (bits >= 6) {
      bits -= 6;
      out += alphabet[(buf >>> bits) & 63];
    }
    buf &= (1 << bits) - 1;
  }
  if (bits) out += alphabet[(buf << (6 - bits)) & 63];
  return out;
}
export function unb64(s: string): Uint8Array {
  if (!/^[A-Za-z0-9_-]*$/.test(s) || s.length % 4 === 1) throw new Error('密文编码无效');
  const out = [];
  let buf = 0,
    bits = 0;
  for (const c of s) {
    buf = (buf << 6) | alphabet.indexOf(c);
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out.push((buf >>> bits) & 255);
    }
    buf &= (1 << bits) - 1;
  }
  if (buf) throw new Error('密文编码无效');
  return new Uint8Array(out);
}

export function recoveryKey(code: string): Uint8Array {
  const chars = '0123456789ABCDEFGHJKMNPQRSTVWXYZ';
  const clean = code.toUpperCase().replace(/[-\s]/g, '').replace(/O/g, '0').replace(/[IL]/g, '1');
  if (clean.length !== 55) throw new Error('恢复码长度不正确');
  let buf = 0,
    bits = 0;
  const out = [];
  for (const c of clean) {
    const n = chars.indexOf(c);
    if (n < 0) throw new Error('恢复码包含无效字符');
    buf = (buf << 5) | n;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      out.push((buf >>> bits) & 255);
    }
    buf &= (1 << bits) - 1;
  }
  const key = new Uint8Array(out.slice(0, 32));
  const check = sha256(concat(strToU8('grindlog/v1/recovery'), key));
  if (buf !== 0 || out.length !== 34 || out[32] !== check[0] || out[33] !== check[1])
    throw new Error('恢复码校验失败');
  return key;
}

export function rowCrypto(vaultKey: Uint8Array, vaultId: string) {
  if (vaultKey.length !== 32) throw new Error('密钥长度无效');
  const enc = hkdf(sha256, vaultKey, undefined, strToU8('grindlog/v1/row-enc'), 32);
  const id = hkdf(sha256, vaultKey, undefined, strToU8('grindlog/v1/row-id'), 32);
  const rid = (entity: string, key: string) =>
    hmac(sha256, id, strToU8(`${entity}\0${key}`)).slice(0, 16);
  const aad = (r: Uint8Array) =>
    concat(strToU8('grindlog-sync/v1/row\0'), new Uint8Array([1]), r, strToU8(vaultId));
  return {
    rid: (entity: string, key: string) => b64(rid(entity, key)),
    seal(body: RowBody, nonce: Uint8Array) {
      const plain = strToU8(JSON.stringify(body));
      if (plain.length > 256 * 1024 || nonce.length !== 24)
        throw new Error('同步数据过大或随机数无效');
      const compressed = deflateSync(plain);
      const frame = new Uint8Array(Math.ceil((compressed.length + 4) / 256) * 256);
      new DataView(frame.buffer).setUint32(0, compressed.length, true);
      frame.set(compressed, 4);
      const r = rid(body.entity, body.key);
      const ct = xchacha20poly1305(enc, nonce, aad(r)).encrypt(frame);
      return { rid: b64(r), ct: b64(concat(new Uint8Array([1]), nonce, ct)) };
    },
    open(ridString: string, ctString: string): RowBody {
      const r = unb64(ridString),
        ct = unb64(ctString);
      if (r.length !== 16 || ct.length < 41 || ct.length > 264 * 1024 || ct[0] !== 1)
        throw new Error('密文格式无效');
      const frame = xchacha20poly1305(enc, ct.slice(1, 25), aad(r)).decrypt(ct.slice(25));
      if (frame.length < 4 || frame.length % 256) throw new Error('密文填充无效');
      const n = new DataView(frame.buffer, frame.byteOffset, frame.byteLength).getUint32(0, true);
      if (n > frame.length - 4 || frame.slice(4 + n).some((b) => b !== 0))
        throw new Error('密文长度无效');
      // A fixed output buffer bounds decompression of untrusted remote data.
      const plain = inflateSync(frame.slice(4, 4 + n), { out: new Uint8Array(256 * 1024 + 1) });
      if (plain.length > 256 * 1024) throw new Error('解压后数据过大');
      const body: RowBody = JSON.parse(strFromU8(plain));
      if (
        !body ||
        typeof body.entity !== 'string' ||
        typeof body.key !== 'string' ||
        typeof body.version !== 'string' ||
        !/^\d{13}\.\d{4}\.[a-f0-9]{8}$/.test(body.version) ||
        (body.deleted != null && typeof body.deleted !== 'boolean') ||
        b64(rid(body.entity, body.key)) !== ridString
      )
        throw new Error('密文记录标识无效');
      return body;
    },
    destroy() {
      enc.fill(0);
      id.fill(0);
    },
  };
}
