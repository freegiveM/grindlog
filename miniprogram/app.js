const { MobileStudy } = require('./lib/sdk');
const builtin = require('./lib/builtin');
const BACKGROUND_LOCK_MS = 5 * 60 * 1000;

App({
  onLaunch() {
    // Query once. Unknown or lower performance devices keep the inexpensive glass fill.
    this.visual = { useBlur: false };
    try {
      const info = wx.getSystemInfoSync();
      this.visual.useBlur = typeof info.benchmarkLevel === 'number' && info.benchmarkLevel >= 30;
    } catch {
      /* Semi-transparent surfaces work without backdrop filtering. */
    }
    try {
      this.study = new MobileStudy(
        {
          load: () => wx.getStorageSync('grindlog.study.v1') || null,
          save: (value) => wx.setStorageSync('grindlog.study.v1', value),
        },
        (url, method, token, data) =>
          new Promise((resolve, reject) => {
            wx.request({
              url,
              method,
              data,
              timeout: 20000,
              header: {
                'content-type': 'application/json',
                ...(token ? { Authorization: `Bearer ${token}` } : {}),
              },
              success: (res) =>
                res.statusCode >= 200 && res.statusCode < 300
                  ? resolve(res.data)
                  : reject(
                      new Error(`同步服务返回 ${res.statusCode}，请检查配对码、设备权限或限流状态`),
                    ),
              fail: () =>
                reject(new Error('网络请求失败，请检查 HTTPS 地址、网络和开发工具域名设置')),
            });
          }),
        (length) =>
          new Promise((resolve, reject) => {
            if (!wx.getRandomValues) return reject(new Error('请升级微信基础库以使用安全随机数'));
            wx.getRandomValues({
              length,
              success: (res) => resolve(new Uint8Array(res.randomValues)),
              fail: () => reject(new Error('安全随机数不可用')),
            });
          }),
        builtin,
      );
    } catch (e) {
      this.startError = e.message;
    }
  },
  clearLockTimer() {
    if (this.lockTimer != null) clearTimeout(this.lockTimer);
    this.lockTimer = null;
  },
  lockSync() {
    this.clearLockTimer();
    this.study?.lock();
  },
  onShow() {
    this.clearLockTimer();
    // Background timers may be suspended by WeChat. Check the deadline before
    // the page is shown, including keys created by an in-flight connection.
    if (this.lockAt && Date.now() >= this.lockAt) this.study?.lock();
    this.lockAt = 0;
  },
  onHide() {
    this.clearLockTimer();
    this.lockAt = Date.now() + BACKGROUND_LOCK_MS;
    this.lockTimer = setTimeout(() => {
      this.lockTimer = null;
      this.study?.lock();
    }, BACKGROUND_LOCK_MS);
  },
});
