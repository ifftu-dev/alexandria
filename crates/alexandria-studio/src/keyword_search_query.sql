SELECT d.kind, d.entry_id, d.title
FROM keyword_search_fts
JOIN keyword_documents d ON d.rowid = keyword_search_fts.rowid
WHERE keyword_search_fts MATCH ?1
  AND (d.kind <> 'classroom' OR EXISTS (
      SELECT 1 FROM classrooms c
      JOIN classroom_members m ON m.classroom_id = c.id
      JOIN app_settings own ON own.key = 'identity.local_did' AND own.value = m.did
      WHERE c.id = d.entry_id AND c.status = 'active'
  ))
ORDER BY rank, d.kind, d.entry_id
LIMIT 80
