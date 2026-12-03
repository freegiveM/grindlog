# 扩展点设计（预留）

> 状态：只定接口，不实现。本文记录两项已确认的后续方向，保证现在写的代码不会挡路。

## 1. 星图风格切换

### 目标

星图页的视觉风格（夜空、极简、像素、手绘……）可以整体切换，物理、数据和交互保持不变。

### 分层

```
topic_stats ──► GalaxyModel（节点、半径、分组）──► d3-force 模拟 ──► GalaxyTheme 渲染
               └─ 与风格无关，只算一次                          └─ 可替换
```

- **数据层**：后端 `topic_stats` 只提供 `key / label / group_name / score / count / last_day`，不含任何颜色或样式。
- **模拟层**：节点位置、碰撞、拖动、惯性全部在模拟层，主题不能修改物理参数以外的数据。
- **渲染层**：每一帧把节点快照交给当前主题绘制。

### 接口草案（前端，`src/features/galaxy/theme.ts`）

```ts
export interface GalaxyTheme {
  id: string;                 // 'night'、'minimal'…，持久化在设置里
  name: string;               // 设置页显示名
  /** 复用设计令牌：返回的是令牌变体名，例如 'theme-night'。 */
  tokens: string;
  /** 分组 → 主色；未知分组走 fallback，保证新分类不会报错。 */
  palette(group: string): string;
  /** 背景层：初始化一次，窗口尺寸变化时重建。 */
  createBackground(ctx: CanvasRenderingContext2D, size: Size): Background;
  drawNode(ctx: CanvasRenderingContext2D, node: NodeSnapshot, state: NodeState): void;
  /** 击打等特效；返回 null 表示该主题不做特效。 */
  burst?(at: Point, color: string): Effect | null;
  /** 物理微调（向心力、碰撞间距），只允许在白名单范围内。 */
  physics?: Partial<PhysicsTuning>;
}

export const galaxyThemes = new Map<string, GalaxyTheme>(); // 注册表
```

- 夜空主题作为第一个内置主题注册，星图页只依赖接口，不 import 具体主题。
- 「减少动态效果」由页面统一处理：开启时不调用 `burst`，并通知背景层停止闪烁和流星。
- 设置项预留 `galaxy_theme`（meta 键），默认 `night`；找不到对应主题时回退到 `night`。

## 2. 八股场景题、卡片问答与知识包

### 目标

- 在八股主题之外，支持**问答卡片**和**场景题**两种练习形式。
- 卡片按**知识包**组织，可以导出成单个文件分享，也可以导入第三方或社区维护的包。

### 知识包格式（草案，`*.grindpack.zip`）

```
manifest.json
decks/
  java-collections.json
  redis-scenarios.json
assets/            # 可选，图片等静态资源
LICENSE
```

`manifest.json`：

```json
{
  "format": "grindlog-pack",
  "schemaVersion": 1,
  "id": "community.java-basics",
  "version": "1.2.0",
  "name": "Java 基础八股",
  "authors": ["…"],
  "license": "CC-BY-SA-4.0",
  "homepage": "https://…",
  "decks": ["decks/java-collections.json"]
}
```

卡片（`decks/*.json` 中的一项）：

```json
{
  "id": "hashmap-resize-01",
  "type": "qa",
  "topic": { "category": "Java", "subject": "HashMap", "point": "扩容机制" },
  "prompt": "HashMap 扩容时为什么容量是 2 的幂？",
  "answer": "Markdown…",
  "tags": ["集合"],
  "difficulty": "medium"
}
```

- `type` 预留 `qa`（问答）和 `scenario`（场景题，`answer` 可以分为要点和参考答案）；未知类型在导入时跳过并提示，不报错。
- `topic` 用名字而不是 id 关联：导入时走八股主题规范化流水线（别名、相似候选），落到本地已有主题，所以不同来源的包也能合到同一颗星球上。
- 卡片全局 id 为 `包 id + 卡片 id`，升级包时按它对齐，不会产生重复卡片。

### 安全与边界

- 包里只有数据（JSON、Markdown、图片），导入时校验 schema，**不执行任何脚本**。
- Markdown 沿用现有渲染器和白名单，禁止原始 HTML。
- 来源记为 `pack:<id>@<version>`；用户自己的练习记录与包内容分开存放，卸载包不会删除练习记录。
- 知识包内容不发送给 LLM。

### 数据库（实现时再加迁移，现在不建空表）

| 表 | 字段（草案） |
|---|---|
| packs | id, version, name, license, source, installed_at |
| cards | id, pack_id, type, topic_id, prompt, answer, meta(JSON) |
| card_reviews | card_id, day, grade, next_due |

现有设计里已经预留的衔接点：

- `tasks.kind` 可以新增 `card`，打卡、热力图和连续天数自动计入。
- 卡片练习可以作为 `topic_stats` 的新事件来源，或者新增 `dim`，星图不用改。
- 导入包可以入队一个新的后台任务类型（`import_pack`），沿用 `jobs` 的幂等和重试机制。
- JSON 导出格式按顶层键扩展，旧版本应用会忽略不认识的键。
