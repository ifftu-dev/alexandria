ALTER TABLE interview_sessions ADD COLUMN consent_opening TEXT;
ALTER TABLE interview_participants ADD COLUMN consent_message_ms INTEGER;
-- A pre-upgrade choice for a remote panel seat had no authenticated owner.
-- Keep completed interview records and hand-over choices intact.
UPDATE interview_participants SET consented_at=NULL, consent_source=NULL, revoked_at=NULL,
    consent_transcription=0, consent_audio_recording=0, consent_video_recording=0,
    consent_sentinel=0, consent_camera=0, consent_voice=0, peer_id=NULL
WHERE this_device=0 AND consent_source='own_device' AND session_id IN (
    SELECT id FROM interview_sessions WHERE cloud_interview_id IS NOT NULL AND status <> 'completed'
);
