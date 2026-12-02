# 数据模型

> 当前 schema 版本：v1（草案，M1 落地时以迁移脚本为准）

## 设计原则

- **实体与行为分离**：题目 / 知识点是实体；每日任务、每次练习、复习安排是行为记录
- 所有表使用 `INTEGER PRIMARY KEY` 自增主键
- 时间戳统一为 UTC ISO 8601 文本；“属于哪一天”使用 `day`（本地逻辑日期 `YYYY-MM-DD`）
- 软删除使用 `deleted_at`，便于误删恢复

## ER 关系

```
problems ─┐                ┌─ attempts
          ├──< tasks >─────┤
topics  ──┘                └─ reviews

problem_lists ──< problem_list_items >── problems
```

## 表结构

### problems — 力扣题目

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| frontend_id | TEXT UNIQUE | 题号，如 `206`、`LCR 140` |
| title | TEXT | 题名 |
| difficulty | TEXT | `easy` / `medium` / `hard` |
| tags | TEXT | JSON 数组 |
| url | TEXT | 题目链接 |
| created_at | TEXT | |

### topics — 八股知识点

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| category | TEXT | 如 Java、OS、网络、MySQL、Redis |
| subject | TEXT | 主题，如“集合” |
| point | TEXT | 知识点，如“HashMap 扩容机制” |
| created_at | TEXT | |

唯一约束：`(category, subject, point)`。

### tasks — 每日任务 / 打卡项

| 字段 | 类型 | 说明 |
|---|---|---|
| id | INTEGER PK | |
| day | TEXT | 逻辑日期 |
| kind | TEXT | `lc` / `bagu` |
| problem_id | INTEGER FK NULL | kind = lc 时 |
| topic_id | INTEGER FK NULL | kind = bagu 时 |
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

### problem_lists / problem_list_items — 题单

| 表 | 字段 |
|---|---|
| problem_lists | id, name, description, created_at |
| problem_list_items | list_id FK, problem_id FK, position；PK(list_id, problem_id) |

### meta — 元信息与设置

| 字段 | 类型 | 说明 |
|---|---|---|
| key | TEXT PK | 如 `schema_version`、`day_cutoff`、`checkin_rule` |
| value | TEXT | |

## 索引

- `tasks(day)`、`tasks(problem_id)`、`tasks(topic_id)`
- `reviews(due_day) WHERE done_at IS NULL`

## 导入导出格式

```json
{
  "app": "grindlog",
  "schema_version": 1,
  "exported_at": "2026-01-01T00:00:00Z",
  "data": { "problems": [], "topics": [], "tasks": [], "attempts": [], "reviews": [] }
}
```
