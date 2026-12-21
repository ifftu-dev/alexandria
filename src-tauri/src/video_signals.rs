//! Device-local video playback and note timeline summaries.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

/// Number of quantized timeline buckets per video (`0..100`, 1% each).
pub const VIDEO_SIGNAL_BUCKETS: usize = 100;

/// Minimum distinct anonymous learners in a bucket (or adjacent cluster) before
/// flagging it as a community-wide popular note spot.
const POPULAR_NOTE_MIN_LEARNERS: u32 = 2;

const MAX_ID_LEN: usize = 160;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VideoSignalPayload {
    pub course_id: String,
    pub element_id: String,
    /// `"watch"` (playback/replay activity) or `"note"` (learner created a note).
    pub signal_kind: String,
    /// Quantized position along the video timeline (`0..100`).
    pub bucket: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PopularNoteSpot {
    pub bucket: u8,
    pub count: u32,
    pub community: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VideoSignalsSummary {
    pub buckets: usize,
    pub watch_counts: Vec<u32>,
    pub note_counts: Vec<u32>,
    pub popular_note_spots: Vec<PopularNoteSpot>,
    pub total_watch_signals: u32,
    pub total_note_signals: u32,
}

fn validate_payload(p: &VideoSignalPayload) -> Result<(), String> {
    if p.course_id.trim().is_empty() || p.course_id.len() > MAX_ID_LEN {
        return Err("invalid course_id".into());
    }
    if p.element_id.trim().is_empty() || p.element_id.len() > MAX_ID_LEN {
        return Err("invalid element_id".into());
    }
    if p.signal_kind != "watch" && p.signal_kind != "note" {
        return Err("invalid signal_kind".into());
    }
    if usize::from(p.bucket) >= VIDEO_SIGNAL_BUCKETS {
        return Err("bucket out of range".into());
    }
    Ok(())
}

/// Convert a video timestamp and total duration into a `0..100` bucket index.
pub fn bucket_for_timestamp(seconds: f64, duration_seconds: f64) -> Option<u8> {
    if !seconds.is_finite() || !duration_seconds.is_finite() || duration_seconds <= 0.0 {
        return None;
    }
    let ratio = (seconds / duration_seconds).clamp(0.0, 0.999_999);
    let idx = (ratio * VIDEO_SIGNAL_BUCKETS as f64).floor() as usize;
    Some(idx.min(VIDEO_SIGNAL_BUCKETS - 1) as u8)
}

/// Persist a single quantized signal bucket (idempotent per sender token).
pub fn record_bucket(
    conn: &Connection,
    payload: &VideoSignalPayload,
    sender_token: &str,
    is_local: bool,
) -> Result<(), String> {
    validate_payload(payload)?;
    conn.execute(
        "INSERT INTO video_bucket_signals
            (course_id, element_id, signal_kind, bucket_index, sender_token, is_local, recorded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now'))
         ON CONFLICT (course_id, element_id, signal_kind, bucket_index, sender_token)
         DO UPDATE SET recorded_at = datetime('now')",
        params![
            payload.course_id,
            payload.element_id,
            payload.signal_kind,
            i64::from(payload.bucket),
            sender_token,
            if is_local { 1 } else { 0 },
        ],
    )
    .map_err(|e| format!("failed to store video signal: {e}"))?;
    Ok(())
}

/// Aggregate anonymous watch/replay counts and popular note spots for a video.
pub fn summarize(
    conn: &Connection,
    course_id: &str,
    element_id: &str,
) -> Result<VideoSignalsSummary, String> {
    let mut watch_counts = vec![0u32; VIDEO_SIGNAL_BUCKETS];
    let mut note_counts = vec![0u32; VIDEO_SIGNAL_BUCKETS];
    let mut community_note_counts = vec![0u32; VIDEO_SIGNAL_BUCKETS];

    let mut stmt = conn
        .prepare(
            "SELECT signal_kind, bucket_index, COUNT(*) AS total,
                    SUM(CASE WHEN is_local = 0 THEN 1 ELSE 0 END) AS remote
               FROM video_bucket_signals
              WHERE course_id = ?1 AND element_id = ?2
              GROUP BY signal_kind, bucket_index",
        )
        .map_err(|e| format!("failed to read video signals: {e}"))?;

    let rows = stmt
        .query_map(params![course_id, element_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, u32>(2)?,
                r.get::<_, u32>(3)?,
            ))
        })
        .map_err(|e| format!("failed to query video signals: {e}"))?;

    for row in rows {
        let (kind, idx, total, remote) =
            row.map_err(|e| format!("failed to decode video signal row: {e}"))?;
        if idx < 0 || (idx as usize) >= VIDEO_SIGNAL_BUCKETS {
            continue;
        }
        let i = idx as usize;
        match kind.as_str() {
            "watch" => watch_counts[i] = total,
            "note" => {
                note_counts[i] = total;
                if remote > 0 {
                    community_note_counts[i] = total;
                }
            }
            _ => {}
        }
    }

    // Identify peak popular note spots: merge adjacent buckets within ±2% so
    // closely clustered notes become one clean Udemy-style marker on the bar.
    let mut candidates: Vec<(usize, u32, bool)> = (0..VIDEO_SIGNAL_BUCKETS)
        .filter_map(|i| {
            let count = note_counts[i];
            if count >= POPULAR_NOTE_MIN_LEARNERS {
                Some((
                    i,
                    count,
                    community_note_counts[i] >= POPULAR_NOTE_MIN_LEARNERS,
                ))
            } else {
                None
            }
        })
        .collect();
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let mut popular_note_spots: Vec<PopularNoteSpot> = Vec::new();
    for (bucket, count, community) in candidates {
        if popular_note_spots
            .iter()
            .any(|s| (i32::from(s.bucket) - bucket as i32).abs() <= 3)
        {
            continue;
        }
        popular_note_spots.push(PopularNoteSpot {
            bucket: bucket as u8,
            count,
            community,
        });
        if popular_note_spots.len() >= 8 {
            break;
        }
    }
    popular_note_spots.sort_by_key(|s| s.bucket);

    let total_watch_signals = watch_counts.iter().sum();
    let total_note_signals = note_counts.iter().sum();

    Ok(VideoSignalsSummary {
        buckets: VIDEO_SIGNAL_BUCKETS,
        watch_counts,
        note_counts,
        popular_note_spots,
        total_watch_signals,
        total_note_signals,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    fn db() -> Database {
        let d = Database::open_in_memory().unwrap();
        d.run_migrations().unwrap();
        d
    }

    #[test]
    fn bucket_mapping_clamps_to_valid_range() {
        assert_eq!(bucket_for_timestamp(0.0, 120.0), Some(0));
        assert_eq!(bucket_for_timestamp(60.0, 120.0), Some(50));
        assert_eq!(bucket_for_timestamp(120.0, 120.0), Some(99));
        assert_eq!(bucket_for_timestamp(5.0, 0.0), None);
    }

    #[test]
    fn repeated_playback_is_counted_once_per_bucket() {
        let d = db();
        let signal = VideoSignalPayload {
            course_id: "c1".into(),
            element_id: "v1".into(),
            signal_kind: "watch".into(),
            bucket: 20,
        };
        record_bucket(d.conn(), &signal, "local", true).unwrap();
        record_bucket(d.conn(), &signal, "local", true).unwrap();
        assert_eq!(summarize(d.conn(), "c1", "v1").unwrap().watch_counts[20], 1);
    }
}
