ALTER TABLE guardian_assessment_disclosures ADD COLUMN share_breakdown INTEGER NOT NULL DEFAULT 0;
ALTER TABLE guardian_assessment_disclosures ADD COLUMN graded_items INTEGER;
ALTER TABLE guardian_assessment_disclosures ADD COLUMN full_credit_items INTEGER;
