import { inTauri } from '../../lib/desktop';
import { Row } from '../../components/SettingRow';
import { Markdown } from '../../components/Markdown';
import { useUpdateState, checkUpdate, downloadUpdate, installUpdate, setAutomatic } from './store';

export function UpdateSection() {
  const s = useUpdateState();
  const busy = ['checking', 'downloading', 'installing'].includes(s.stage);
  return (
    <section className="section setting-group" aria-label="应用更新">
      <h2>应用更新</h2>
      <Row
        label="后台检查新版"
        hint="启动后检查，之后最多每 12 小时检查一次。下载与安装均由你确认，不影响离线学习。"
      >
        <input
          type="checkbox"
          aria-label="后台检查新版"
          checked={s.automatic}
          disabled={!inTauri}
          onChange={(e) => setAutomatic(e.target.checked)}
        />
      </Row>
      <Row
        label={s.version ? `发现新版 ${s.version}` : '版本检查'}
        hint={
          !inTauri
            ? '仅桌面端可用'
            : s.checkedAt
              ? `最近检查：${new Date(s.checkedAt).toLocaleString('zh-CN')}`
              : '首次启用更新后可在这里手动检查'
        }
      >
        {s.stage === 'available' ? (
          <button className="btn btn-primary" onClick={() => void downloadUpdate()}>
            下载更新
          </button>
        ) : s.stage === 'ready' ? (
          <button className="btn btn-primary" onClick={() => void installUpdate()}>
            安装并重新打开
          </button>
        ) : (
          <button className="btn" disabled={!inTauri || busy} onClick={() => void checkUpdate()}>
            {s.stage === 'checking'
              ? '检查中…'
              : s.stage === 'downloading'
                ? `下载中 ${s.percent == null ? '' : `${s.percent}%`}`
                : s.stage === 'installing'
                  ? '正在备份并安装…'
                  : '检查更新'}
          </button>
        )}
      </Row>
      {s.stage === 'current' && (
        <p className="setting-hint" role="status">
          当前已是最新正式版本。
        </p>
      )}
      {s.error && (
        <p className="update-error" role="alert">
          {s.error}
        </p>
      )}
      {s.notes && (
        <details className="update-notes">
          <summary>查看此版本更新内容</summary>
          <Markdown source={s.notes} />
        </details>
      )}
      <p className="setting-hint">
        只接收正式发布的签名更新包；下载后验证签名，安装前创建数据库快照。旧版本不能直接打开更新后的数据库。
      </p>
    </section>
  );
}

export function UpdateNotice({ onOpen }: { onOpen: () => void }) {
  const s = useUpdateState();
  if (!['available', 'ready'].includes(s.stage)) return null;
  return (
    <button
      className="update-notice"
      onClick={onOpen}
      title={`Grindlog ${s.version} 可用，打开设置查看更新`}
    >
      新版可用
    </button>
  );
}
