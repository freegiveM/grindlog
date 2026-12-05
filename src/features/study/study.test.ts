import fixture from '../../../resources/study/protocol-v1.fixture.json';
import { describe, it, expect } from 'vitest';
import builtin from '../../../resources/study/core-v1.json';
import { MobileStudy, type MobileState, type Request } from './mobile';
import { b64, recoveryKey, rowCrypto, unb64, type RowBody } from './crypto';
import { nextProgress, parsePack, studyQueue, type Pack } from './model';

const pack = builtin as Pack;
const copy = <T>(v: T): T => JSON.parse(JSON.stringify(v));

describe('card learning and encrypted mobile sync', () => {
  it('validates packs, prioritises due cards, and resets a failed review', () => {
    expect(parsePack(JSON.stringify(pack)).cards).toHaveLength(47);
    const duplicate = copy(pack);
    duplicate.cards.push(duplicate.cards[0]);
    expect(() => parsePack(JSON.stringify(duplicate))).toThrow();
    const q = pack.cards.slice(0, 3).map((card) => ({ id: `${pack.id}/${card.id}`, card }));
    let p = nextProgress(q[1].id, undefined, 'good', 1000);
    expect(p.intervalDays).toBe(1);
    p = nextProgress(p.id, p, 'good', p.dueAt);
    expect(p.intervalDays).toBe(3);
    p = nextProgress(p.id, p, 'again', p.dueAt);
    expect(p.dueAt - p.reviewedAt).toBe(60000);
    expect(p.streak).toBe(0);
    expect(studyQueue(q, [p], p.dueAt)[0].id).toBe(p.id);
  });

  it('decrypts the Rust fixture, checks recovery codes and rejects tampering', () => {
    const key = recoveryKey(fixture.recovery);
    expect(b64(key)).toBe(fixture.key);
    const crypto = rowCrypto(key, fixture.vault);
    expect(crypto.open(fixture.rid, fixture.ct)).toEqual(fixture.body);
    const sealed = crypto.seal(fixture.body, new Uint8Array(24).fill(9));
    expect(crypto.open(sealed.rid, sealed.ct)).toEqual(fixture.body);
    const bad = unb64(sealed.ct);
    bad[30] ^= 1;
    expect(() => crypto.open(sealed.rid, b64(bad))).toThrow();
    expect(() => rowCrypto(key, 'another-vault').open(sealed.rid, sealed.ct)).toThrow();
    expect(() =>
      recoveryKey(fixture.recovery.replace(/^./, fixture.recovery[0] === '0' ? '1' : '0')),
    ).toThrow();
  });

  it('two clients converge, retain offline writes, and preserve pending writes on network failure', async () => {
    const vk = recoveryKey(fixture.recovery),
      crypto = rowCrypto(vk, fixture.vault);
    const remote = new Map<string, { seq: number; rid: string; ct: string }>();
    let seq = 0,
      device = 0,
      fail = false;
    const first = crypto.seal(
      {
        entity: 'study_pack',
        key: pack.id,
        version: '1700000000000.0000.00000001',
        deleted: false,
        data: pack,
      },
      new Uint8Array(24),
    );
    remote.set(first.rid, { ...first, seq: ++seq });
    const request: Request = async <T>(
      url: string,
      method: 'GET' | 'POST',
      _token?: string,
      data?: unknown,
    ): Promise<T> => {
      if (fail) throw new Error('offline');
      const u = new URL(url);
      if (u.pathname.endsWith('/enroll'))
        return {
          device_id: `${String(++device).padStart(8, '0')}-0000-4000-8000-000000000001`,
          vault_id: fixture.vault,
          token: 'test-token',
          key_envelope: {},
        } as T;
      if (method === 'GET') {
        const since = Number(u.searchParams.get('since')),
          limit = Number(u.searchParams.get('limit'));
        const all = [...remote.values()].filter((r) => r.seq > since).sort((a, b) => a.seq - b.seq);
        const rows = all.slice(0, limit);
        return { rows, next: rows[rows.length - 1]?.seq ?? since, more: all.length > limit } as T;
      }
      const rows = (data as { rows: { rid: string; ct: string; base_seq: number }[] }).rows;
      return {
        results: rows.map((r) => {
          if ((remote.get(r.rid)?.seq ?? 0) !== r.base_seq)
            return { status: 'conflict', rid: r.rid, current_seq: remote.get(r.rid)!.seq };
          const stored = { rid: r.rid, ct: r.ct, seq: ++seq };
          remote.set(r.rid, stored);
          return { status: 'stored', rid: r.rid, seq };
        }),
      } as T;
    };
    const make = () => {
      let persisted: MobileState | null = null;
      const storage = {
        load: () => persisted,
        save: (s: MobileState) => {
          persisted = copy(s);
        },
      };
      const create = () =>
        new MobileStudy(
          storage,
          request,
          async (n) => globalThis.crypto.getRandomValues(new Uint8Array(n)),
          pack,
        );
      return { create, read: () => persisted };
    };
    const one = make(),
      two = make(),
      a = one.create(),
      b = two.create();
    await a.connect('https://sync.example.com', 'code-a', fixture.recovery);
    await a.sync();
    await b.connect('https://sync.example.com', 'code-b', fixture.recovery);
    await b.sync();
    const id = `${pack.id}/${pack.cards[0].id}`;
    a.grade(id, 'good');
    fail = true;
    await expect(a.sync()).rejects.toThrow('offline');
    expect(a.status().pending).toBe(1);
    expect(a.snapshot().progress[0].intervalDays).toBe(1);
    fail = false;
    a.unlock(fixture.recovery);
    await a.sync();
    await b.sync();
    expect(b.snapshot().progress).toEqual(a.snapshot().progress);
    const restarted = one.create();
    expect(restarted.status().unlocked).toBe(false);
    expect(JSON.stringify(one.read())).not.toContain(fixture.recovery);
    expect(JSON.stringify(one.read())).not.toContain(fixture.key);
    b.grade(id, 'again');
    await b.sync();
    restarted.unlock(fixture.recovery);
    await restarted.sync();
    expect(restarted.snapshot().progress).toEqual(b.snapshot().progress);
    expect(restarted.snapshot().progress[0].lapses).toBe(1);
    restarted.disconnect();
    expect(restarted.snapshot().progress).toHaveLength(1);
    const allRows: RowBody[] = [...remote.values()].map((r) => crypto.open(r.rid, r.ct));
    expect(allRows.every((r) => ['study_pack', 'study_progress'].includes(r.entity))).toBe(true);
  });
});
