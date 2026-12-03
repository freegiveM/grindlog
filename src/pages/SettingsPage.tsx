import { useEffect, useState, type ReactNode } from 'react';
import { ask, open, save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';

import { Segmented, type Option } from '../components/Segmented';
import { errorMessage } from '../features/tasks/useTasks';
import { formatDay } from '../lib/date';
import { inTauri } from '../lib/desktop';
import { applyTheme } from '../lib/theme';
import {
  repo,
  type AppInfo,
  type BackupInfo,
  type LlmState,
  type LlmStatus,
  type Settings,
  type SettingsPatch,
  type Theme,
} from '../repository';
import '../styles/settings.css';

const NOTICE_MS = 2500;
const SHOWN_BACKUPS = 5;
const DESKTOP_ONLY = '仅桌面端可用';
const JSON_FILTER = [{ name: 'JSON', extensions: ['json'] }];
const EDITABLE = [
  'dayCutoff',
  'closeToTray',
  'quickShortcut',
  'backupKeep',
  'theme',
  'reminderEnabled',
  'reminderTime',
  'halfLifeDays',
] as const;
const THEME_OPTIONS: readonly Option<Theme>[] = [
  { value: 'system', label: '跟随系统' },
  { value: 'light', label: '浅色' },
  { value: 'dark', label: '深色' },
];

const LLM_STATE: Record<LlmState, string> = {
  disabled: '已关闭',
  unconfigured: '未配置',
  ready: '已启用',
};

function llmHint(s: LlmStatus | null): ReactNode {
  if (!s) return '浏览器预览：不调用 LLM，只用本地规则';
  if (s.state === 'disabled') return 'GRINDLOG_LLM_ENABLED=false：完全不联网，只用本地规则';
  if (s.state === 'unconfigured')
    return '在 .env 中填写 GRINDLOG_LLM_API_KEY 后重启生效；未配置时只用本地规则';
  return (
    <span className="mono">
      {s.model} · {s.baseUrl}
    </span>
  );
}

function Row({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="setting-row">
      <div className="setting-text">
        <span className="setting-label">{label}</span>
        {hint && <span className="setting-hint">{hint}</span>}
      </div>
      <div className="setting-control">{children}</div>
    </div>
  );
}

const when = (iso: string | null) =>
  iso ? new Date(iso).toLocaleString('zh-CN', { hour12: false }) : '还没有备份';

const size = (bytes: number) =>
  bytes >= 1 << 20 ? `${(bytes / (1 << 20)).toFixed(1)} MB` : `${Math.ceil(bytes / 1024)} KB`;

function diff(saved: Settings, draft: Settings): SettingsPatch {
  const patch: Record<string, unknown> = {};
  for (const key of EDITABLE) if (saved[key] !== draft[key]) patch[key] = draft[key];
  return patch as SettingsPatch;
}

export function SettingsPage() {
  const [saved, setSaved] = useState<Settings | null>(null);
  const [draft, setDraft] = useState<Settings | null>(null);
  const [info, setInfo] = useState<AppInfo | null>(null);
  const [backups, setBackups] = useState<BackupInfo[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [llm, setLlm] = useState<LlmStatus | null>(null);

  useEffect(() => {
    let alive = true;
    repo.settings.llmStatus().then(
      (s) => alive && setLlm(s),
      () => {},
    );
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    let alive = true;
    Promise.all([repo.settings.get(), repo.settings.info(), repo.data.backups()]).then(
      ([s, i, b]) => {
        if (!alive) return;
        setSaved(s);
        setDraft(s);
        setInfo(i);
        setBackups(b);
      },
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), NOTICE_MS);
    return () => clearTimeout(timer);
  }, [notice]);

  /** Runs an action with the page locked; errors go to the toast. */
  async function run(op: () => Promise<void>) {
    setBusy(true);
    try {
      await op();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  }

  /** Reloads stored values that actions change (last backup time, imported settings). */
  async function refresh(keepDraft: boolean) {
    const [s, b] = await Promise.all([repo.settings.get(), repo.data.backups()]);
    setSaved(s);
    setDraft((d) => (keepDraft && d ? { ...d, lastBackupAt: s.lastBackupAt } : s));
    setBackups(b);
  }

  if (!saved || !draft) return null;

  const patch = diff(saved, draft);
  const dirty = Object.keys(patch).length > 0;
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) =>
    setDraft((d) => (d ? { ...d, [key]: value } : d));

  const saveSettings = () =>
    run(async () => {
      const next = await repo.settings.update(patch);
      setSaved(next);
      setDraft(next);
      applyTheme(next.theme);
      setNotice('设置已保存');
    });

  const backupNow = () =>
    run(async () => {
      setBackups(await repo.data.backupNow());
      await refresh(true);
      setNotice('已备份当前数据');
    });

  const exportData = () =>
    run(async () => {
      const path = await save({
        defaultPath: `grindlog-${formatDay(new Date())}.json`,
        filters: JSON_FILTER,
      });
      if (!path) return;
      await repo.data.exportTo(path);
      setNotice('已导出全部数据');
    });

  const importData = () =>
    run(async () => {
      const path = await open({ multiple: false, directory: false, filters: JSON_FILTER });
      if (typeof path !== 'string') return;
      const confirmed = await ask(
        '导入会用文件中的数据替换当前全部记录、复习、题单和设置。导入前会自动备份当前数据。',
        { title: '导入数据', kind: 'warning', okLabel: '导入', cancelLabel: '取消' },
      );
      if (!confirmed) return;
      const s = await repo.data.importFrom(path);
      await refresh(false);
      applyTheme((await repo.settings.get()).theme);
      setNotice(`已导入 ${s.tasks} 条记录、${s.lists} 个题单、${s.reviews} 条待复习`);
    });

  const exportAs = (format: 'csv' | 'md') =>
    run(async () => {
      const path = await save({
        defaultPath: `grindlog-${formatDay(new Date())}.${format}`,
        filters: [{ name: format === 'csv' ? 'CSV' : 'Markdown', extensions: [format] }],
      });
      if (!path) return;
      if (format === 'csv') await repo.data.exportCsv(path);
      else await repo.data.exportMarkdown(path, null, null);
      setNotice(format === 'csv' ? '已导出 CSV' : '已导出 Markdown');
    });

  return (
    <div className="page settings">
      <header className="day-header">
        <div>
          <p className="eyebrow">设置</p>
          <h1>偏好与数据</h1>
        </div>
        <div className="day-nav">
          <button className="btn" disabled={!dirty || busy} onClick={() => setDraft(saved)}>
            还原
          </button>
          <button
            className="btn btn-primary"
            disabled={!dirty || busy}
            onClick={() => void saveSettings()}
          >
            保存
          </button>
        </div>
      </header>

      <section className="section setting-group" aria-label="外观">
        <h2>外观</h2>
        <Row label="主题" hint="深色模式适合夜间刷题；跟随系统时随 Windows 设置切换">
          <Segmented
            label="主题"
            value={draft.theme}
            options={THEME_OPTIONS}
            onChange={(t) => set('theme', t)}
          />
        </Row>
      </section>

      <section className="section setting-group" aria-label="打卡">
        <h2>打卡</h2>
        <Row label="日切时间" hint="这个时间之前仍算前一天，熬夜刷题不会断签">
          <input
            type="time"
            className="field"
            aria-label="日切时间"
            value={draft.dayCutoff}
            onChange={(e) => set('dayCutoff', e.target.value)}
          />
        </Row>
      </section>

      <section className="section setting-group" aria-label="桌面">
        <h2>桌面</h2>
        <Row label="关闭窗口时" hint="开启后点 × 只隐藏到托盘，从托盘菜单退出">
          <label className="toggle">
            <input
              type="checkbox"
              checked={draft.closeToTray}
              onChange={(e) => set('closeToTray', e.target.checked)}
            />
            最小化到托盘
          </label>
        </Row>
        <Row label="快速打卡快捷键" hint="全局可用，如 Alt+Shift+G、Ctrl+Alt+K；被占用时保存会失败">
          <input
            className="field mono"
            aria-label="快速打卡快捷键"
            spellCheck={false}
            value={draft.quickShortcut}
            onChange={(e) => set('quickShortcut', e.target.value)}
          />
        </Row>
      </section>

      <section className="section setting-group" aria-label="提醒">
        <h2>提醒</h2>
        <Row label="每日提醒" hint="到点时如果今天还没有完成任何一项，弹出系统通知；每天最多一次">
          <label className="toggle">
            <input
              type="checkbox"
              checked={draft.reminderEnabled}
              onChange={(e) => set('reminderEnabled', e.target.checked)}
            />
            开启
          </label>
          <input
            type="time"
            className="field"
            aria-label="提醒时间"
            disabled={!draft.reminderEnabled}
            value={draft.reminderTime}
            onChange={(e) => set('reminderTime', e.target.value)}
          />
          <button
            className="btn"
            disabled={!inTauri || busy}
            title={inTauri ? '立即发送一条测试通知' : DESKTOP_ONLY}
            onClick={() =>
              void run(async () => {
                await repo.settings.testReminder();
                setNotice('已发送测试通知');
              })
            }
          >
            测试
          </button>
        </Row>
      </section>

      <section className="section setting-group" aria-label="整理">
        <h2>整理</h2>
        <Row label="LLM 整理" hint={llmHint(llm)}>
          <span>
            {llm ? LLM_STATE[llm.state] : '不可用'}
            {llm?.state === 'ready' && ` · 今日 ${llm.callsToday}/${llm.maxCallsPerDay} 次`}
          </span>
        </Row>
        <Row label="频率半衰期" hint="星图大小按时间衰减：多少天前的记录只算一半分量">
          <span className="keep">
            <input
              type="number"
              className="field w-num"
              min={1}
              max={3650}
              aria-label="频率半衰期天数"
              value={draft.halfLifeDays}
              onChange={(e) => set('halfLifeDays', Math.round(Number(e.target.value)) || 0)}
            />
            天
          </span>
        </Row>
      </section>

      <section className="section setting-group" aria-label="数据">
        <h2>数据</h2>
        <Row
          label="数据位置"
          hint={
            info ? (
              <span className="mono">{info.dbFile}</span>
            ) : (
              '浏览器预览：数据保存在 localStorage'
            )
          }
        >
          <button
            className="btn"
            disabled={!info}
            title={info ? undefined : DESKTOP_ONLY}
            onClick={() =>
              info && void revealItemInDir(info.dbFile).catch((e) => setError(errorMessage(e)))
            }
          >
            打开文件夹
          </button>
        </Row>
        <Row label="自动备份" hint={`每天第一次启动时备份 · 上次：${when(saved.lastBackupAt)}`}>
          <span className="keep">
            保留
            <input
              type="number"
              className="field w-num"
              min={1}
              max={100}
              aria-label="保留备份份数"
              value={draft.backupKeep}
              onChange={(e) => set('backupKeep', Math.round(Number(e.target.value)) || 0)}
            />
            份
          </span>
          <button
            className="btn"
            disabled={!inTauri || busy}
            title={inTauri ? undefined : DESKTOP_ONLY}
            onClick={() => void backupNow()}
          >
            立即备份
          </button>
        </Row>
        {backups.length > 0 && (
          <ul className="backup-list">
            {backups.slice(0, SHOWN_BACKUPS).map((b) => (
              <li key={b.name}>
                <span className="mono">{b.name}</span>
                <span>{size(b.size)}</span>
              </li>
            ))}
            {backups.length > SHOWN_BACKUPS && <li>… 共 {backups.length} 份</li>}
          </ul>
        )}
        <Row label="导出 / 导入" hint="JSON 包含全部记录、复习、题单和设置；导入会替换当前数据">
          <button
            className="btn"
            disabled={!inTauri || busy}
            title={inTauri ? undefined : DESKTOP_ONLY}
            onClick={() => void exportData()}
          >
            导出 JSON
          </button>
          <button
            className="btn"
            disabled={!inTauri || busy}
            title={inTauri ? undefined : DESKTOP_ONLY}
            onClick={() => void importData()}
          >
            导入 JSON
          </button>
        </Row>
        <Row label="导出阅读版" hint="CSV 可用 Excel 打开分析；Markdown 按日期整理全部记录与心得">
          <button
            className="btn"
            disabled={!inTauri || busy}
            title={inTauri ? undefined : DESKTOP_ONLY}
            onClick={() => void exportAs('csv')}
          >
            导出 CSV
          </button>
          <button
            className="btn"
            disabled={!inTauri || busy}
            title={inTauri ? undefined : DESKTOP_ONLY}
            onClick={() => void exportAs('md')}
          >
            导出 Markdown
          </button>
        </Row>
      </section>

      <p className="hints">Grindlog {info ? `v${info.version}` : '· 浏览器预览'}</p>

      {notice && (
        <button className="toast notice" role="status" onClick={() => setNotice(null)}>
          {notice}
        </button>
      )}
      {error && (
        <button className="toast" role="alert" title="点击关闭" onClick={() => setError(null)}>
          {error}
        </button>
      )}
    </div>
  );
}
