const { libraryStatistics, KIND_LABELS } = require('../../lib/sdk');
Page({
  data: {
    tab: 'library',
    stats: null,
    packIndex: 0,
    packNames: [],
    favorites: [],
    editor: false,
    title: '',
    category: '',
    question: '',
    answer: '',
    kindIndex: 0,
    kinds: Object.values(KIND_LABELS),
    error: '',
    message: '',
  },
  onShow() {
    this.store = getApp().study;
    this.refresh();
  },
  refresh() {
    if (!this.store) return;
    const snapshot = this.store.snapshot();
    this.snapshot = snapshot;
    const selected = snapshot.packs[this.data.packIndex - 1];
    const stats = libraryStatistics(snapshot, selected?.id || '', Date.now());
    const favorites = snapshot.packs.flatMap((p) =>
      p.cards
        .filter((c) => snapshot.favorites?.some((f) => f.id === `${p.id}/${c.id}` && f.active))
        .map((c) => ({ ...c, key: `${p.id}/${c.id}`, pack: p.title })),
    );
    this.setData({
      stats,
      favorites,
      packNames: ['新建题库', ...snapshot.packs.map((p) => p.title)],
    });
  },
  tab(e) {
    this.setData({ tab: e.currentTarget.dataset.tab });
  },
  editor() {
    this.setData({ editor: !this.data.editor });
  },
  input(e) {
    this.setData({ [e.currentTarget.dataset.field]: e.detail.value });
  },
  select(e) {
    this.setData({ [e.currentTarget.dataset.field]: Number(e.detail.value) });
    this.refresh();
  },
  remove(e) {
    try {
      this.store.favorite(e.currentTarget.dataset.id, false);
      this.refresh();
    } catch (err) {
      this.setData({ error: err.message });
    }
  },
  importPack() {
    wx.chooseMessageFile({
      count: 1,
      type: 'file',
      extension: ['json'],
      success: (r) => {
        const f = r.tempFiles[0];
        if (f.size > 256 * 1024) {
          this.setData({ error: '每个题包最多 256 KiB' });
          return;
        }
        wx.getFileSystemManager().readFile({
          filePath: f.path,
          encoding: 'utf8',
          success: (r) => {
            try {
              const p = this.store.importPack(r.data);
              this.setData({ message: `已导入 ${p.cards.length} 张卡片，原有进度保留`, error: '' });
              this.refresh();
            } catch (err) {
              this.setData({ error: err.message });
            }
          },
          fail: () => this.setData({ error: '文件读取失败' }),
        });
      },
    });
  },
  save() {
    try {
      const d = this.data;
      if (!d.category.trim() || !d.question.trim() || !d.answer.trim())
        throw Error('分类、问题和答案不能为空');
      const old = this.snapshot.packs[d.packIndex - 1];
      if (!old && !d.title.trim()) throw Error('请填写题库名称');
      const id = `custom-${Date.now()}-${Math.floor(Math.random() * 1e9)}`;
      const p = old
        ? JSON.parse(JSON.stringify(old))
        : {
            format: 'grindlog-knowledge-pack',
            version: 1,
            id,
            title: d.title.trim(),
            description: '手动创建的知识包',
            cards: [],
          };
      p.cards.push({
        id,
        category: d.category.trim(),
        kind: Object.keys(KIND_LABELS)[d.kindIndex],
        question: d.question.trim(),
        answer: d.answer.trim(),
        sources: [],
      });
      this.store.importPack(JSON.stringify(p));
      this.setData({
        question: '',
        answer: '',
        error: '',
        message: '卡片已保存在本机，同步后桌面可见',
      });
      this.refresh();
    } catch (e) {
      this.setData({ error: e.message });
    }
  },
});
