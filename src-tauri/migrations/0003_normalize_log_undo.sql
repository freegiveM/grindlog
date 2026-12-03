-- Let a normalization be undone later: remember where the task pointed
-- before and which alias the decision wrote.
ALTER TABLE normalize_log ADD COLUMN from_topic_id INTEGER REFERENCES topics(id);
ALTER TABLE normalize_log ADD COLUMN alias_key TEXT;
CREATE INDEX idx_normalize_log_task ON normalize_log(task_id);
