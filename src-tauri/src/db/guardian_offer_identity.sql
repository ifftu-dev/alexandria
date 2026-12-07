ALTER TABLE guardian_links ADD COLUMN offer_adult_name TEXT;
UPDATE guardian_links SET offer_adult_name=(SELECT display_name FROM local_identity WHERE id=1)
WHERE side='guardian' AND status='pending';
