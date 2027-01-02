-- Version 1 allowed the kind to generate a fourth priority. Keep only
-- curated items in revision documents and in replayable receipts.
UPDATE revisions SET document = json_set(document, '$.items', (
    SELECT json_group_array(json(value)) FROM json_each(document, '$.items')
    WHERE value->>'priority' IN ('high','medium','low')
));
DELETE FROM checks AS c WHERE NOT EXISTS (
    SELECT 1 FROM revisions v, json_each(v.document, '$.items') i
    WHERE v.review=c.review AND v.number=c.revision AND i.value->>'id'=c.item
);
UPDATE calls SET result = json_set(result, '$.items', (
    SELECT json_group_array(json(value)) FROM json_each(result, '$.items')
    WHERE value->>'priority' IN ('high','medium','low')
)) WHERE result IS NOT NULL AND tool IN ('submit_review','submit_revision','amend_review');
UPDATE calls SET result = json_set(result, '$.carried', (
    SELECT json_group_array(c.value) FROM json_each(result, '$.carried') c
    WHERE EXISTS (SELECT 1 FROM json_each(result, '$.items') i WHERE i.value->>'id'=c.value)
)) WHERE result IS NOT NULL AND tool IN ('submit_review','submit_revision','amend_review');
