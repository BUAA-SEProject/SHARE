BEGIN;
ALTER TABLE collection_tasks
    ADD COLUMN IF NOT EXISTS estimated_total bigint
    CHECK (estimated_total IS NULL OR estimated_total >= 0);
UPDATE collection_tasks t
SET estimated_total = p.estimated_records
FROM import_previews p
WHERE t.preview_id = p.id
  AND t.estimated_total IS NULL
  AND p.estimated_records IS NOT NULL;
COMMIT;
