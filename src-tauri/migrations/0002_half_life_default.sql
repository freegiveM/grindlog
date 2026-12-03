-- Align the seeded half-life with docs/insights.md (30 days).
-- v1 seeded 14; no UI could change it yet, so only the untouched seed moves.
UPDATE meta SET value = '30' WHERE key = 'half_life_days' AND value = '14';
