const { studyQueue, KIND_LABELS, nextProgress } = require('../../lib/sdk');
const buildInfo = require('../../lib/build-info');
const ratings = [
  ['again', '不熟悉'],
  ['hard', '有点难'],
  ['good', '记住了'],
  ['easy', '很熟悉'],
];

Page({
  data: {
    packs: ['全部知识包'],
    categories: ['全部分类'],
    kinds: ['全部题型', ...Object.values(KIND_LABELS)],
    mode: 'learn',
    useBlur: false,
    libraryOpen: false,
    packIndex: 0,
    categoryIndex: 0,
    kindIndex: 0,
    search: '',
    explanationOpen: false,
    revealed: false,
    current: null,
    choice: null,
    due: 0,
    fresh: 0,
    completed: 0,
    busy: false,
    error: '',
    syncError: '',
    syncOpen: false,
    server: '',
    code: '',
    recovery: '',
    status: {},
    syncMessage: '',
    version: buildInfo.version,
    build: buildInfo.build,
    nextDue: '',
    ratings: [],
  },
  onShow() {
    this.store = getApp().study;
    this.setData({ useBlur: !!getApp().visual?.useBlur });
    if (!this.store) {
      this.setData({ error: getApp().startError || '学习数据无法打开' });
      return;
    }
    if (!this.started) {
      const snapshot = this.store.snapshot();
      this.setData({
        mode: snapshot.progress.some((p) => p.dueAt <= Date.now()) ? 'review' : 'learn',
      });
      this.started = true;
    }
    this.refresh();
    clearInterval(this.timer);
    this.timer = setInterval(() => this.refresh(), 30000);
  },
  onHide() {
    clearInterval(this.timer);
    this.setData({ recovery: '', code: '', syncError: '', syncMessage: '' });
  },
  onUnload() {
    clearInterval(this.timer);
  },
  refresh() {
    if (!this.store || this.data.busy) return;
    const snapshot = this.store.snapshot();
    this.snapshot = snapshot;
    const selectedPack = snapshot.packs[this.data.packIndex - 1];
    const all = snapshot.packs
      .filter((p) => !selectedPack || p.id === selectedPack.id)
      .flatMap((p) => p.cards.map((card) => ({ id: `${p.id}/${card.id}`, card })));
    const categories = ['全部分类', ...new Set(all.map((c) => c.card.category))];
    const category = categories[this.data.categoryIndex];
    const kind = Object.keys(KIND_LABELS)[this.data.kindIndex - 1];
    const cards = all.filter(
      ({ card }) =>
        (!this.data.categoryIndex || card.category === category) &&
        (!kind || card.kind === kind) &&
        `${card.question} ${card.answer} ${card.company || ''}`
          .toLowerCase()
          .includes(this.data.search.toLowerCase()),
    );
    const now = Date.now(),
      queue = studyQueue(
        cards.filter((c) =>
          this.data.mode === 'learn'
            ? !snapshot.progress.some((p) => p.id === c.id)
            : snapshot.progress.some((p) => p.id === c.id),
        ),
        snapshot.progress,
        now,
      ),
      item = queue[0];
    const current = item
      ? {
          ...item.card,
          favorited: !!snapshot.favorites?.some((f) => f.id === item.id && f.active),
          choices: item.card.choices || [],
          answerParagraphs: this.paragraphs(item.card.answer),
          explanation: (item.card.explanation || []).map((section) => ({
            ...section,
            content: section.content.replace(/`([^`]+)`/g, '$1'),
          })),
          sourceLinks: item.card.sources.map((url, i) => ({
            url,
            label: item.card.sourceNames?.[i] || `参考原文 ${i + 1}`,
          })),
          key: item.id,
          kindLabel: KIND_LABELS[item.card.kind],
        }
      : null;
    const progress = snapshot.progress.find((p) => p.id === current?.key);
    const nextDue = snapshot.progress
      .filter((p) => cards.some((c) => c.id === p.id) && p.dueAt > now)
      .sort((a, b) => a.dueAt - b.dueAt)[0];
    const changed = current?.key !== this.data.current?.key;
    this.patch({
      current,
      categories,
      packs: ['全部知识包', ...snapshot.packs.map((p) => p.title)],
      status: this.store.status(),
      ...(changed ? { revealed: false, choice: null, explanationOpen: false } : {}),
      due: cards.filter((c) => snapshot.progress.some((p) => p.id === c.id && p.dueAt <= now))
        .length,
      fresh: cards.filter((c) => !snapshot.progress.some((p) => p.id === c.id)).length,
      nextDue: nextDue ? new Date(nextDue.dueAt).toLocaleString() : '',
      ratings: current
        ? ratings.map(([id, label]) => {
            const p = nextProgress(current.key, progress, id, now);
            return {
              id,
              label,
              interval: p.intervalDays
                ? `${p.intervalDays} 天后`
                : id === 'again'
                  ? '1 分钟后'
                  : '10 分钟后',
            };
          })
        : [],
    });
  },
  patch(values) {
    const changed = {};
    for (const key of Object.keys(values)) {
      if (JSON.stringify(values[key]) !== JSON.stringify(this.data[key]))
        changed[key] = values[key];
    }
    if (Object.keys(changed).length) this.setData(changed);
  },
  paragraphs(answer) {
    const sentences = answer.replace(/`([^`]+)`/g, '$1').match(/[^。]+(?:。|$)/g) || [answer];
    const blocks = [];
    for (let i = 0; i < sentences.length; i += 2)
      blocks.push(
        sentences
          .slice(i, i + 2)
          .join('')
          .trim(),
      );
    return blocks;
  },
  filter(e) {
    this.setData({
      [e.currentTarget.dataset.field]: Number(e.detail.value),
      revealed: false,
      choice: null,
      ...(e.currentTarget.dataset.field === 'packIndex' ? { categoryIndex: 0 } : {}),
    });
    this.refresh();
  },
  search(e) {
    this.setData({ search: e.detail.value, revealed: false, choice: null });
    this.refresh();
  },
  reveal() {
    this.setData({ revealed: true });
  },
  choose(e) {
    if (!this.data.revealed)
      this.setData({ choice: Number(e.currentTarget.dataset.index), revealed: true });
  },
  grade(e) {
    if (this.data.busy || !this.data.revealed || !this.data.current) return;
    try {
      this.store.grade(this.data.current.key, e.currentTarget.dataset.rating);
      this.setData({
        revealed: false,
        choice: null,
        completed: this.data.completed + 1,
        error: '',
      });
      this.refresh();
      wx.pageScrollTo?.({ scrollTop: 0, duration: 0 });
    } catch (err) {
      this.setData({ error: err.message });
    }
  },
  toggleExplanation() {
    this.setData({ explanationOpen: !this.data.explanationOpen });
  },
  copySource(e) {
    wx.setClipboardData({ data: e.currentTarget.dataset.url });
  },
  tab(e) {
    this.setData({
      mode: e.currentTarget.dataset.mode,
      syncOpen: false,
      error: '',
      syncError: '',
      syncMessage: '',
      recovery: '',
      code: '',
      revealed: false,
      choice: null,
    });
    this.refresh();
  },
  otherMode() {
    this.setData({
      mode: this.data.mode === 'learn' ? 'review' : 'learn',
      revealed: false,
      choice: null,
    });
    this.refresh();
  },
  openLibrary() {
    wx.navigateTo({ url: '/pages/library/index' });
  },
  toggleFavorite() {
    try {
      if (this.data.current) {
        this.store.favorite(this.data.current.key, !this.data.current.favorited);
        this.setData({ error: '' });
        this.refresh();
      }
    } catch (e) {
      this.setData({ error: e.message });
    }
  },
  toggleLibrary() {
    this.setData({ libraryOpen: !this.data.libraryOpen });
  },
  toggleSync() {
    this.setData({
      syncOpen: !this.data.syncOpen,
      syncError: '',
      syncMessage: '',
      recovery: '',
      code: '',
    });
    this.refresh();
  },
  input(e) {
    this.setData({
      [e.currentTarget.dataset.field]: e.detail.value,
      syncError: '',
      syncMessage: '',
    });
  },
  async sync() {
    if (this.data.busy) return;
    this.setData({ busy: true, syncError: '', syncMessage: '' });
    try {
      if (!this.store.status().unlocked && !this.data.recovery.trim())
        throw new Error('请粘贴首次设置同步时保存的完整恢复码；不是配对码或同步口令');
      if (!this.store.status().connected)
        await this.store.connect(this.data.server, this.data.code, this.data.recovery);
      else if (!this.store.status().unlocked) this.store.unlock(this.data.recovery);
      const report = await this.store.sync();
      this.setData({
        syncMessage: `同步完成：上传 ${report.pushed} 条，拉取 ${report.pulled} 条`,
        recovery: '',
        code: '',
      });
    } catch (err) {
      this.setData({ syncError: err.message || '同步失败，本地数据已保留' });
    } finally {
      // Keep invalid input available for correction; leaving the page always clears it.
      this.setData({ busy: false });
      this.refresh();
    }
  },
  lockSync() {
    if (this.data.busy) return;
    getApp().lockSync();
    this.setData({
      recovery: '',
      code: '',
      syncError: '',
      syncMessage: '同步已锁定，本地学习不受影响',
    });
    this.refresh();
  },
  disconnect() {
    try {
      this.store.disconnect();
      this.setData({
        recovery: '',
        code: '',
        syncError: '',
        syncMessage: '已关闭同步，本地卡片与进度保留',
      });
      this.refresh();
    } catch (err) {
      this.setData({ syncError: err.message });
    }
  },
});
