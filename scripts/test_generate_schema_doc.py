import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parent / 'db' / 'generate-schema-doc.py'
spec = importlib.util.spec_from_file_location('generate_schema_doc', SCRIPT)
schema_doc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(schema_doc)


class GenerateSchemaDocTests(unittest.TestCase):
    def test_every_current_migration_is_documented(self):
        migrations = schema_doc.migrations()
        self.assertEqual([version for version, _, _ in migrations], list(range(1, 101)))
        tables, indexes, views, triggers = schema_doc.inventory()
        self.assertEqual(len(tables), 236)
        self.assertIn("video_bucket_signals", tables)
        self.assertIn('enrollment_bookmarks', tables)
        self.assertIn('reading_positions', tables)
        self.assertIn('developer_discussion_drafts', tables)
        self.assertIn('discussion_events', tables)
        self.assertIn('tutoring_presence', tables)
        self.assertIn('decision_shadow_samples', tables)
        self.assertIn('org_grants', tables)
        self.assertIn('hosted_attempt_organisations', tables)
        self.assertIn('chat_threads', tables)
        self.assertIn('plugin_irl_preview_receipts', tables)
        self.assertIn('irl_learner_outcomes', tables)
        self.assertIn('irl_staff_decisions', tables)
        self.assertIn('irl_feedback_delivery', tables)
        submission_columns = {column['name'] for column in tables['plugin_irl_submissions']['columns']}
        self.assertTrue({'frozen_prompt', 'plugin_version'} <= submission_columns)
        self.assertIn('meaning_vectors', tables)
        self.assertIn('meaning_documents', views)
        self.assertIn('keyword_search_fts', tables)
        self.assertNotIn('keyword_search_fts_data', tables)
        self.assertIn('chat_message_search', tables)
        self.assertNotIn('chat_message_search_data', tables)
        self.assertIn('guardian_approval_requests', tables)
        self.assertIn('guardian_outbox', tables)
        self.assertIn('applications', tables)
        self.assertIn('hiring_messages', tables)
        self.assertIn('no_show_reports', tables)
        self.assertIn('safety_help_requests', tables)
        self.assertNotIn('guardian_ai_requests', tables)
        self.assertIn('org_grant_requests', tables)
        self.assertIn('learning_record_tombstones', tables)
        self.assertIn('notifications', tables)
        self.assertIn('push_operation_state', tables)
        self.assertIn('exchange_requests', tables)
        self.assertIn('packages', tables)
        self.assertIn('package_attempts', tables)
        self.assertIn('learning_records', tables)
        self.assertIn('learning_record_outbox', tables)
        self.assertIn('hosted_attempt_keys', tables)
        self.assertIn('unit_statement_outbox', tables)
        self.assertIn('search_history', tables)
        self.assertIn('classroom_joins', tables)
        self.assertEqual(schema_doc.render(tables, indexes, views, triggers),
                         schema_doc.DOC.read_text())

    def test_multiline_sql_preserves_newlines_and_escaped_quotes(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / 'schema.rs'
            sql = 'CREATE TABLE "samples"(id INTEGER);\n    DELETE FROM "samples";'
            literal = sql.replace('"', r'\"')
            source.write_text(f'pub const MIGRATIONS: &[(i64, &str, &str)] = &[\n'
                              f'(1, "multiline", "{literal}"),\n];')
            with patch.object(schema_doc, 'SCHEMA', source):
                self.assertEqual(schema_doc.migrations(), [(1, "multiline", sql)])

    def test_unsupported_expression_is_not_silently_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / 'schema.rs'
            source.write_text('pub const MIGRATIONS: &[(i64, &str, &str)] = &[\n'
                              '(1, "unknown", concat!("CREATE ", "TABLE sample(id);")),\n];')
            with patch.object(schema_doc, 'SCHEMA', source):
                with self.assertRaisesRegex(SystemExit, 'unsupported migration entry'):
                    schema_doc.migrations()


if __name__ == '__main__':
    unittest.main()
