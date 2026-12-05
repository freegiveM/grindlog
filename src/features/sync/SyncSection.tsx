import { useEffect, useState } from 'react';
import { ask } from '@tauri-apps/plugin-dialog';

import { Row } from '../../components/SettingRow';
import { inTauri, onSyncStatus } from '../../lib/desktop';
import { repo, type SyncPairing, type SyncStatus } from '../../repository';
import { errorMessage } from '../tasks/useTasks';

const DESKTOP_ONLY = '仅桌面端可用';

const at = (iso: string | null) =>
  iso ? new Date(iso).toLocaleString('zh-CN', { hour12: false }) : '还没有同步过';

const clock = (iso: string) =>
  new Date(iso).toLocaleTimeString('zh-CN', { hour12: false, hour: '2-digit', minute: '2-digit' });

interface Props {
  /** Shows a short confirmation in the page toast. */
  onNotice: (text: string) => void;
  onError: (text: string) => void;
}

/** Optional E2E-encrypted sync: connect, set or enter the passphrase, then run in the background. */
export function SyncSection({ onNotice, onError }: Props) {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const [version, setVersion] = useState(0);
  const [busy, setBusy] = useState(false);
  const [serverUrl, setServerUrl] = useState('');
  const [code, setCode] = useState('');
  const [deviceName, setDeviceName] = useState('');
  const [passphrase, setPassphrase] = useState('');
  const [confirm, setConfirm] = useState('');
  const [recovery, setRecovery] = useState<string | null>(null);
  const [pairing, setPairing] = useState<SyncPairing | null>(null);

  useEffect(() => onSyncStatus(() => setVersion((v) => v + 1)), []);

  useEffect(() => {
    let alive = true;
    repo.sync.status().then(
      (s) => alive && setStatus(s),
      (e) => alive && onError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [version, onError]);

  async function run(op: () => Promise<void>) {
    setBusy(true);
    try {
      await op();
    } catch (e) {
      onError(errorMessage(e));
    } finally {
      setBusy(false);
      setVersion((v) => v + 1);
    }
  }

  const connect = () =>
    run(async () => {
      await repo.sync.connect(serverUrl, code.trim(), deviceName.trim() || null);
      setCode('');
    });

  const createKey = () =>
    run(async () => {
      if (passphrase !== confirm) throw new Error('两次输入的口令不一致');
      setRecovery(await repo.sync.createKey(passphrase));
      setPassphrase('');
      setConfirm('');
    });

  const unlock = () =>
    run(async () => {
      await repo.sync.unlock(passphrase);
      setPassphrase('');
      onNotice('已加入同步，正在拉取其他设备的数据');
    });

  const syncNow = () =>
    run(async () => {
      const r = await repo.sync.syncNow();
      onNotice(`已同步：上传 ${r.pushed} 条，拉取 ${r.pulled} 条`);
    });

  const addDevice = () =>
    run(async () => {
      setPairing(await repo.sync.addDevice());
    });

  const disable = () =>
    run(async () => {
      const ok = await ask(
        '断开后这台设备不再同步，本机已有数据保留不变，服务器上的数据也不会删除。之后重新连接需要新的配对码和同步口令。',
        { title: '断开同步', kind: 'warning', okLabel: '断开', cancelLabel: '取消' },
      );
      if (!ok) return;
      await repo.sync.disable();
      setRecovery(null);
      setPairing(null);
      onNotice('已断开同步');
    });

  const locked = !inTauri || busy;
  const title = inTauri ? undefined : DESKTOP_ONLY;
  const stage = status?.stage ?? 'off';

  return (
    <section className="section setting-group" aria-label="同步">
      <h2>同步</h2>

      {stage === 'off' && (
        <>
          <Row
            label="多设备同步"
            hint="可选功能。连接自己部署的同步服务器，数据在本机加密后才上传，服务器看不到内容"
          >
            <span className="setting-hint">未开启</span>
          </Row>
          <form
            className="sync-form"
            onSubmit={(e) => {
              e.preventDefault();
              void connect();
            }}
          >
            <input
              className="field mono"
              aria-label="服务器地址"
              placeholder="https://sync.example.com"
              spellCheck={false}
              value={serverUrl}
              onChange={(e) => setServerUrl(e.target.value)}
            />
            <input
              className="field mono"
              aria-label="注册码或配对码"
              placeholder="注册码 / 配对码"
              spellCheck={false}
              autoComplete="off"
              value={code}
              onChange={(e) => setCode(e.target.value)}
            />
            <input
              className="field"
              aria-label="设备名称"
              placeholder="设备名称（可选）"
              value={deviceName}
              onChange={(e) => setDeviceName(e.target.value)}
            />
            <button
              className="btn btn-primary"
              type="submit"
              disabled={locked || !serverUrl.trim() || !code.trim()}
              title={title}
            >
              连接
            </button>
          </form>
          <p className="setting-hint sync-note">
            第一台设备用服务器管理员生成的注册码；之后的设备在已连接的设备上点「添加设备」获取配对码。
          </p>
        </>
      )}

      {stage === 'needs_create' && (
        <>
          <Row
            label="设置同步口令"
            hint="口令用来加密同步数据，只保存在你的设备上。至少 16 个字符，或 12 个字符以上并包含三类字符"
          >
            <span className="setting-hint mono">{status?.serverUrl}</span>
          </Row>
          <form
            className="sync-form"
            onSubmit={(e) => {
              e.preventDefault();
              void createKey();
            }}
          >
            <input
              className="field"
              type="password"
              aria-label="同步口令"
              placeholder="同步口令"
              autoComplete="new-password"
              value={passphrase}
              onChange={(e) => setPassphrase(e.target.value)}
            />
            <input
              className="field"
              type="password"
              aria-label="确认同步口令"
              placeholder="再输入一次"
              autoComplete="new-password"
              value={confirm}
              onChange={(e) => setConfirm(e.target.value)}
            />
            <button
              className="btn btn-primary"
              type="submit"
              disabled={locked || !passphrase || !confirm}
            >
              开启同步
            </button>
            <button className="btn" type="button" disabled={locked} onClick={() => void disable()}>
              取消
            </button>
          </form>
        </>
      )}

      {stage === 'needs_unlock' && (
        <>
          <Row label="输入同步口令" hint="输入第一台设备设置的同步口令，用来解密其他设备的数据">
            <span className="setting-hint mono">{status?.serverUrl}</span>
          </Row>
          <form
            className="sync-form"
            onSubmit={(e) => {
              e.preventDefault();
              void unlock();
            }}
          >
            <input
              className="field"
              type="password"
              aria-label="同步口令"
              placeholder="同步口令"
              autoComplete="current-password"
              value={passphrase}
              onChange={(e) => setPassphrase(e.target.value)}
            />
            <button className="btn btn-primary" type="submit" disabled={locked || !passphrase}>
              加入同步
            </button>
            <button className="btn" type="button" disabled={locked} onClick={() => void disable()}>
              取消
            </button>
          </form>
        </>
      )}

      {stage === 'on' && status && (
        <>
          <Row
            label="同步状态"
            hint={
              status.lastError ? (
                <span className="sync-error">上次失败：{status.lastError}</span>
              ) : (
                `上次同步：${at(status.lastSyncAt)}${status.pending > 0 ? ` · ${status.pending} 条待上传` : ''}`
              )
            }
          >
            <button className="btn" disabled={locked} onClick={() => void syncNow()}>
              立即同步
            </button>
          </Row>
          <Row
            label="本机"
            hint={
              <span className="mono">
                {status.deviceName ?? '未命名设备'} · {status.serverUrl}
              </span>
            }
          >
            <button className="btn" disabled={locked} onClick={() => void addDevice()}>
              添加设备
            </button>
            <button className="btn" disabled={locked} onClick={() => void disable()}>
              断开
            </button>
          </Row>
          {pairing && (
            <div className="sync-secret" role="status">
              <span>
                在新设备的「同步」里填入服务器地址和这个配对码，{clock(pairing.expiresAt)}{' '}
                前有效，只能用一次
              </span>
              <code className="mono">{pairing.code}</code>
            </div>
          )}
        </>
      )}

      {recovery && (
        <div className="sync-secret" role="alert">
          <span>
            恢复码只显示这一次。请抄下来放在安全的地方：忘记同步口令时，可以用它恢复对同步数据的访问。
          </span>
          <code className="mono">{recovery}</code>
          <button className="btn" onClick={() => setRecovery(null)}>
            我已保存
          </button>
        </div>
      )}
    </section>
  );
}
