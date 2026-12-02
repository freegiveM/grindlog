import { useState, type KeyboardEvent } from 'react';

import { Markdown } from '../../components/Markdown';
import { Segmented } from '../../components/Segmented';
import type { Task, TaskEdit } from '../../repository';
import { MODE_OPTIONS } from './labels';

type Independence = '' | 'yes' | 'no';

interface Props {
  task: Task;
  onSave: (edit: TaskEdit) => void;
  onCancel: () => void;
}

export function TaskEditor({ task, onSave, onCancel }: Props) {
  const [mode, setMode] = useState(task.mode);
  const [note, setNote] = useState(task.note);
  const [preview, setPreview] = useState(false);
  const [duration, setDuration] = useState(task.durationMin?.toString() ?? '');
  const [independent, setIndependent] = useState<Independence>(
    task.independent == null ? '' : task.independent ? 'yes' : 'no',
  );

  function save() {
    const minutes = Number(duration);
    onSave({
      mode,
      note,
      durationMin:
        duration.trim() && Number.isFinite(minutes) ? Math.max(0, Math.round(minutes)) : null,
      independent: independent === '' ? null : independent === 'yes',
    });
  }

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      save();
    } else if (e.key === 'Escape') {
      onCancel();
    }
  }

  return (
    <div className="editor" onKeyDown={onKeyDown}>
      {preview ? (
        <Markdown className="md-preview" source={note.trim() ? note : '*（还没有内容）*'} />
      ) : (
        <textarea
          className="field"
          rows={4}
          autoFocus
          placeholder={
            task.kind === 'lc'
              ? '解题心得，支持 Markdown，代码用 ```java 包起来…'
              : '笔记，支持 Markdown…'
          }
          value={note}
          onChange={(e) => setNote(e.target.value)}
        />
      )}
      <div className="form-row">
        <Segmented label="学习方式" value={mode} options={MODE_OPTIONS} onChange={setMode} />
        <input
          className="field w-num"
          type="number"
          min={0}
          placeholder="分钟"
          aria-label="用时（分钟）"
          value={duration}
          onChange={(e) => setDuration(e.target.value)}
        />
        {task.kind === 'lc' && (
          <select
            className="field"
            aria-label="是否独立完成"
            value={independent}
            onChange={(e) => setIndependent(e.target.value as Independence)}
          >
            <option value="">是否独立</option>
            <option value="yes">独立完成</option>
            <option value="no">看了题解</option>
          </select>
        )}
        <span className="spacer" />
        <button
          type="button"
          className="btn"
          aria-pressed={preview}
          title="预览 Markdown"
          onClick={() => setPreview((p) => !p)}
        >
          {preview ? '编辑' : '预览'}
        </button>
        <button type="button" className="btn" onClick={onCancel}>
          取消
        </button>
        <button type="button" className="btn btn-primary" onClick={save}>
          保存
        </button>
      </div>
    </div>
  );
}
