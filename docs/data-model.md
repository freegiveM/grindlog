# 数据模型

> 当前 schema 版本：v4，以 `src-tauri/migrations/` 中的迁移脚本为准

## 设计原则

- **实体与行为分离**：题目 / 知识点是实体；每日任务、每次练习、复习安排是行为记录
- **原文与归类分离**：用户输入保存在 `tasks.raw_text`；规范化结果是映射，可回溯、可撤销
- **派生数据可重建**：`topic_stats`、`jobs` 可随时清空重算，不参与导出
- 所有表使用 `INTEGER PRIMARY KEY` 自增主键
- 时间戳统一为 UTC ISO 8601 文本；“属于哪一天”使用 `day`（本地逻辑日期 `YYYY-MM-DD`）
- 软删除使用 `deleted_at`，便于误删恢复

## ER 关系

```
problems ─┬─────────────┐            ┌─ attempts
          │             ├──< tasks >─┤
topics  ──┼─< topic_aliases          └─ reviews
          │
problems ──── problem_patterns (1:1)

problem_lists ──< problem_list_items >── problems

派生 / 运行时：topic_stats · jobs · normalize_log · merge_suggestions
```

## 表结构

### problems — 力扣题目

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| frontend_id | TEXT UNIQUE | 题号，如 `206`、`LCR 140` |
| title | TEXT | 题名 |
| difficulty | TEXT | `easy` / `medium` / `hard` |
| tags | TEXT | JSON 数组（力扣官方标签） |
| url | TEXT | 题目链接 |
| created_at | TEXT | |

### topics — 八股知识点（规范名）

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| category | TEXT | 如 Java、OS、网络、MySQL、Redis |
| subject | TEXT | 主题，如“集合” |
| point | TEXT | 知识点，如“HashMap 扩容机制” |
| merged_into | INTEGER FK NULL | 被合并后指向保留的主题 |
| created_at | TEXT | |

唯一约束：`(category, subject, point)`。规范名创建后不再自动改名。

### tasks — 每日任务 / 打卡项

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| day | TEXT | 逻辑日期 |
| kind | TEXT | `lc` / `bagu` |
| problem_id | INTEGER FK NULL | kind = lc 时 |
| topic_id | INTEGER FK NULL | kind = bagu 时 |
| raw_text | TEXT NULL | 用户原始输入（八股主题原文） |
| mode | TEXT | `learn` / `review` |
| status | TEXT | `planned` / `done` / `skipped` |
| source | TEXT | `planned` / `backfill` |
| carried_from | TEXT NULL | 顺延来源日期 |
| sort_order | INTEGER | 当天内排序 |
| completed_at | TEXT NULL | |
| created_at / updated_at / deleted_at | TEXT | |

约束：`CHECK ((kind='lc' AND problem_id IS NOT NULL) OR (kind='bagu' AND topic_id IS NOT NULL))`。

### attempts — 每次练习

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| task_id | INTEGER FK | |
| attempt_no | INTEGER | 对同一题目 / 知识点的第几次 |
| duration_min | INTEGER NULL | 用时（分钟） |
| independent | INTEGER NULL | 是否独立完成（0/1） |
| note | TEXT | 心得 / 笔记（Markdown） |
| created_at | TEXT | |

### reviews — 复习安排

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| kind | TEXT | `lc` / `bagu` |
| problem_id / topic_id | INTEGER FK NULL | |
| due_day | TEXT | 到期逻辑日期 |
| done_at | TEXT NULL | |
| created_from_task_id | INTEGER FK NULL | |

### topic_aliases — 主题别名

| 字段 | 类型 | 说明 |
|---|---|---|
| category | TEXT | |
| alias_key | TEXT | 本地清洗后的输入 |
| topic_id | INTEGER FK | |
| source | TEXT | `rule` / `llm` / `manual` / `merge` |
| created_at | TEXT | |

主键：`(category, alias_key)`。命中别名时不再调用 LLM。

### problem_patterns — 力扣解法分类

| 字段 | 类型 | 说明 |
|---|---|---|
| problem_id | INTEGER PK FK | |
| primary_pattern | TEXT | 固定分类表中的值 |
| secondary_pattern | TEXT NULL | |
| source | TEXT | `manual` / `catalog` / `llm` |
| confidence | REAL NULL | |
| prompt_version | TEXT NULL | |
| updated_at | TEXT | |

`source = manual` 的记录后台任务不覆盖。

### normalize_log — 规范化日志

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| task_id | INTEGER FK | |
| raw | TEXT | 原始输入 |
| topic_id | INTEGER FK | 结果主题 |
| decision | TEXT | `reuse` / `create` / `fallback` |
| source | TEXT | `rule` / `alias` / `llm` |
| confidence | REAL NULL | |
| prompt_version | TEXT NULL | |
| created_at | TEXT | |
| reverted_at | TEXT NULL | 用户撤销时间 |

### merge_suggestions — 合并建议

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| keep_topic_id / merge_topic_id | INTEGER FK | |
| similarity | REAL | |
| status | TEXT | `pending` / `accepted` / `dismissed` |
| created_at | TEXT | |

唯一约束：`(keep_topic_id, merge_topic_id)`，已忽略的建议不会重复出现。

### topic_stats — 星图统计（派生）

| 字段 | 类型 | 说明 |
|---|---|---|
| dim | TEXT | `bagu_subject` / `bagu_point` / `lc_pattern` |
| key | TEXT | 主题 id 或解法类型名 |
| label | TEXT | 显示名 |
| group_name | TEXT | 着色分组（八股分类 / 解法大类） |
| score | REAL | 时间衰减后的频率分数 |
| count | INTEGER | 累计次数 |
| last_day | TEXT | 最近练习日期 |
| updated_at | TEXT | |

主键：`(dim, key)`。

### jobs — 后台任务队列（运行时）

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| kind | TEXT | `normalize_topic` / `classify_problem` / `refresh_stats` / `daily_sweep` |
| payload | TEXT | JSON |
| input_hash | TEXT UNIQUE | 幂等键 |
| status | TEXT | `queued` / `running` / `done` / `failed` |
| attempts | INTEGER | 已尝试次数 |
| run_after | TEXT | 最早执行时间（退避） |
| last_error | TEXT NULL | |
| created_at / updated_at | TEXT | |

### problem_lists / problem_list_items — 题单

| 表 | 字段 |
|---|---|
| problem_lists | id, name, description, created_at |
| problem_list_items | list_id FK, problem_id FK, position；PK(list_id, problem_id) |

### meta — 元信息与设置

| 字段 | 类型 | 说明 |
|---|---|---|
| key | TEXT PK | 如 `schema_version`、`day_cutoff`、`checkin_rule`、`half_life_days`、`last_daily_sweep_day`、`llm_calls_day`、`llm_calls_count` |
| value | TEXT | |

## 索引

- `tasks(day)`、`tasks(problem_id)`、`tasks(topic_id)`
- `reviews(due_day) WHERE done_at IS NULL`
- `jobs(status, run_after)`
- `topic_stats(dim, score DESC)`

## 导入导出格式

```json
{
  "app": "grindlog",
  "schema_version": 1,
  "exported_at": "2026-01-01T00:00:00Z",
  "data": {
    "problems": [], "topics": [], "tasks": [], "attempts": [], "reviews": [],
    "topic_aliases": [], "problem_patterns": []
  }
}
```

`topic_stats`、`jobs`、`normalize_log`、`merge_suggestions` 不导出，导入后由 `daily_sweep` 重建。
