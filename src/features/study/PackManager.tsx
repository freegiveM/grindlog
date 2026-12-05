import { useState } from 'react';
import { KIND_LABELS, type Pack, type CardKind } from './model';
import { createStudyRepository } from '../../repository/study';
import { inTauri } from '../../lib/desktop';
import { invoke } from '@tauri-apps/api/core';

interface Props {
  packs: Pack[];
  onSaved: () => Promise<void>;
  onError: (s: string) => void;
}
const uid = () => `custom-${globalThis.crypto.randomUUID()}`;
export function PackManager({ packs, onSaved, onError }: Props) {
  const [target, setTarget] = useState('');
  const [title, setTitle] = useState('');
  const [category, setCategory] = useState('');
  const [question, setQuestion] = useState('');
  const [answer, setAnswer] = useState('');
  const [kind, setKind] = useState<CardKind>('knowledge');
  const [busy, setBusy] = useState(false);
  const [topic, setTopic] = useState('');
  const [draft, setDraft] = useState<Pack | null>(null);
  async function save() {
    setBusy(true);
    try {
      const old = packs.find((p) => p.id === target);
      if (!old && !title.trim()) throw new Error('请填写新题库名称');
      if (!category.trim() || !question.trim() || !answer.trim())
        throw new Error('分类、问题和答案不能为空');
      const pack: Pack = old
        ? structuredClone(old)
        : {
            format: 'grindlog-knowledge-pack',
            version: 1,
            id: uid(),
            title: title.trim(),
            description: '手动创建的知识包',
            cards: [],
          };
      pack.cards.push({
        id: uid(),
        category: category.trim(),
        kind,
        question: question.trim(),
        answer: answer.trim(),
        sources: [],
      });
      await createStudyRepository(inTauri).importPack(JSON.stringify(pack));
      await onSaved();
      setTarget(pack.id);
      setQuestion('');
      setAnswer('');
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }
  async function generate() {
    setBusy(true);
    setDraft(null);
    try {
      if (!topic.trim() || !category.trim()) throw new Error('请填写出题主题和分类');
      const pack = await invoke<Pack>('study_generate', {
        topic: topic.trim(),
        category: category.trim(),
        kind,
        count: 5,
      });
      setDraft(pack);
    } catch (e) {
      onError(String(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <details className="library-editor">
      <summary>新建题库 / 添加卡片 / AI 出题</summary>
      <div className="library-editor-fields">
        <label>
          保存位置
          <select
            aria-label="卡片保存位置"
            value={target}
            onChange={(e) => setTarget(e.target.value)}
          >
            <option value="">新建题库</option>
            {packs.map((p) => (
              <option key={p.id} value={p.id}>
                {p.title}
              </option>
            ))}
          </select>
        </label>
        {!target && (
          <label>
            题库名称
            <input
              aria-label="新题库名称"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
            />
          </label>
        )}
        <label>
          分类
          <input
            aria-label="新卡片分类"
            list="study-manager-categories"
            value={category}
            onChange={(e) => setCategory(e.target.value)}
            placeholder="选择已有分类或输入新分类"
          />
        </label>
        <datalist id="study-manager-categories">
          {[...new Set(packs.flatMap((p) => p.cards.map((c) => c.category)))].map((c) => (
            <option key={c}>{c}</option>
          ))}
        </datalist>
        <label>
          题型
          <select value={kind} onChange={(e) => setKind(e.target.value as CardKind)}>
            {Object.entries(KIND_LABELS).map(([id, label]) => (
              <option key={id} value={id}>
                {label}
              </option>
            ))}
          </select>
        </label>
        <label className="full">
          问题
          <textarea
            aria-label="新卡片问题"
            value={question}
            onChange={(e) => setQuestion(e.target.value)}
            maxLength={2000}
          />
        </label>
        <label className="full">
          答案
          <textarea
            aria-label="新卡片答案"
            value={answer}
            onChange={(e) => setAnswer(e.target.value)}
            maxLength={8000}
          />
        </label>
      </div>
      <button className="btn btn-primary" disabled={busy} onClick={() => void save()}>
        保存卡片
      </button>
      <div className="library-ai">
        <h4>本机 AI 出题</h4>
        <p>
          仅调用本机配置的模型；会发送你填写的主题和分类，不发送现有题库或学习记录。每次生成 5
          题，确认后存为独立题库。
        </p>
        <input
          aria-label="AI出题主题"
          placeholder="例如：Redis 缓存一致性，偏面试追问"
          value={topic}
          onChange={(e) => setTopic(e.target.value)}
          maxLength={500}
        />
        <button className="btn" disabled={!inTauri || busy} onClick={() => void generate()}>
          {busy ? '处理中…' : '生成草稿（5 题）'}
        </button>
        {draft && (
          <div className="library-ai-draft">
            <p>AI 草稿可能有错误，请核对后再保存。不会自动覆盖现有题库。</p>
            {draft.cards.map((c) => (
              <details key={c.id}>
                <summary>{c.question}</summary>
                <p>{c.answer}</p>
              </details>
            ))}
            <button
              className="btn btn-primary"
              disabled={busy}
              onClick={() =>
                void (async () => {
                  setBusy(true);
                  try {
                    await createStudyRepository(inTauri).importPack(JSON.stringify(draft));
                    await onSaved();
                    setDraft(null);
                  } catch (e) {
                    onError(String(e));
                  } finally {
                    setBusy(false);
                  }
                })()
              }
            >
              确认保存题库
            </button>
            <button className="btn" disabled={busy} onClick={() => setDraft(null)}>
              丢弃草稿
            </button>
          </div>
        )}
      </div>
    </details>
  );
}
