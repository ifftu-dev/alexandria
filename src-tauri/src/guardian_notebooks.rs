use crate::domain::guardian::{
    GuardianNotebook, LocalNotebook, NotebookCover, NotebookRecommendation, SanitizedActivityItem,
};
use crate::p2p::guardian::{activity_record, now_utc_rfc3339, ACTIVITY_FOR_LINK};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection, OptionalExtension};

fn validate(cover: &NotebookCover) -> anyhow::Result<()> {
    anyhow::ensure!(
        matches!(
            cover.cover_preset.as_str(),
            "paper_fox" | "garden" | "stars"
        ),
        "unknown cover"
    );
    anyhow::ensure!(
        matches!(cover.accent_color.as_str(), "copper" | "teal" | "violet"),
        "unknown colour"
    );
    anyhow::ensure!(
        matches!(cover.chart_pattern.as_str(), "solid" | "striped" | "dotted"),
        "unknown pattern"
    );
    anyhow::ensure!(
        cover.cover_story.chars().count() <= 160,
        "cover story is too long"
    );
    if let Some(data) = &cover.cover_image {
        anyhow::ensure!(data.len() <= 44_000, "cover image is too large");
        let encoded = data
            .strip_prefix("data:image/jpeg;base64,")
            .ok_or_else(|| anyhow::anyhow!("expected JPEG cover"))?;
        let bytes = STANDARD.decode(encoded)?;
        anyhow::ensure!(
            bytes.starts_with(&[0xff, 0xd8, 0xff]) && bytes.ends_with(&[0xff, 0xd9]),
            "expected JPEG cover"
        );
    }
    Ok(())
}

fn cover_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<NotebookCover> {
    Ok(NotebookCover {
        cover_preset: row.get("cover_preset")?,
        cover_image: row.get("cover_image")?,
        cover_story: row.get("cover_story")?,
        accent_color: row.get("accent_color")?,
        chart_pattern: row.get("chart_pattern")?,
    })
}

fn read_cover(
    conn: &Connection,
    did: &str,
) -> rusqlite::Result<Option<(NotebookCover, Option<String>)>> {
    conn.query_row(
        "SELECT cover_preset,cover_image,cover_story,accent_color,chart_pattern,cover_revision
         FROM guardian_child_identities WHERE child_key=?1",
        [did],
        |row| Ok((cover_from_row(row)?, row.get("cover_revision")?)),
    )
    .optional()
}

fn own_did(conn: &Connection) -> anyhow::Result<String> {
    Ok(conn.query_row(
        "SELECT value FROM app_settings WHERE key='identity.local_did' AND value<>''",
        [],
        |r| r.get(0),
    )?)
}

pub fn own_cover(conn: &Connection) -> anyhow::Result<NotebookCover> {
    Ok(read_cover(conn, &own_did(conn)?)?
        .map(|(cover, _)| cover)
        .unwrap_or_default())
}

fn write_cover(
    conn: &Connection,
    did: &str,
    name: &str,
    cover: &NotebookCover,
    revision: &str,
) -> anyhow::Result<()> {
    validate(cover)?;
    conn.execute("INSERT INTO guardian_child_identities
        (child_key,display_name,cover_preset,cover_image,cover_story,accent_color,chart_pattern,cover_revision)
        VALUES (?1,?2,?3,?4,?5,?6,?7,?8)
        ON CONFLICT(child_key) DO UPDATE SET cover_preset=excluded.cover_preset, cover_image=excluded.cover_image,
        cover_story=excluded.cover_story,accent_color=excluded.accent_color,chart_pattern=excluded.chart_pattern,
        cover_revision=excluded.cover_revision,updated_at=datetime('now')
        WHERE guardian_child_identities.cover_revision IS NULL OR excluded.cover_revision > guardian_child_identities.cover_revision",
        params![did,name,cover.cover_preset,cover.cover_image,cover.cover_story,cover.accent_color,cover.chart_pattern,revision])?;
    Ok(())
}

pub fn save_own_cover(conn: &Connection, cover: &NotebookCover) -> anyhow::Result<()> {
    let name: String = conn.query_row(
        "SELECT COALESCE(display_name,'') FROM local_identity WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    write_cover(conn, &own_did(conn)?, &name, cover, &now_utc_rfc3339())
}

pub fn outbound_cover(
    conn: &Connection,
    did: &str,
) -> anyhow::Result<Option<SanitizedActivityItem>> {
    let Some((cover, Some(revision))) = read_cover(conn, did)? else {
        return Ok(None);
    };
    Ok(Some(SanitizedActivityItem {
        idempotency_key: format!("notebook:{revision}"),
        item_kind: "notebook_cover".into(),
        source_entity_id: did.into(),
        title: String::new(),
        summary: String::new(),
        evidence_level: "summary".into(),
        data: serde_json::to_value(cover)?,
        occurred_at: revision,
    }))
}

pub fn bind_link(conn: &Connection, link_id: &str, name: Option<&str>) -> anyhow::Result<String> {
    let (did, cached_name): (String, Option<String>) = conn.query_row(
        "SELECT peer_did,peer_display_name FROM guardian_links WHERE id=?1 AND side='guardian' AND status='active'",
        [link_id], |r| Ok((r.get(0)?,r.get(1)?)))?;
    conn.execute("INSERT INTO guardian_child_identities(child_key,link_id,display_name) VALUES (?1,?2,?3)
        ON CONFLICT(child_key) DO UPDATE SET link_id=excluded.link_id,
        display_name=COALESCE(NULLIF(excluded.display_name,''),guardian_child_identities.display_name)",
        params![did,link_id,name.or(cached_name.as_deref()).unwrap_or_default()])?;
    Ok(did)
}

pub fn receive_cover(
    conn: &Connection,
    did: &str,
    item: &SanitizedActivityItem,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        item.source_entity_id == did,
        "cover does not belong to this link"
    );
    let revision = chrono::DateTime::parse_from_rfc3339(&item.occurred_at)?
        .to_utc()
        .to_rfc3339_opts(chrono::SecondsFormat::Nanos, true);
    write_cover(
        conn,
        did,
        "",
        &serde_json::from_value(item.data.clone())?,
        &revision,
    )
}

pub fn notebook(conn: &Connection, link_id: &str) -> anyhow::Result<GuardianNotebook> {
    let (did, status, display_name): (String, String, Option<String>) = conn.query_row(
        "SELECT link.peer_did, link.status, COALESCE(NULLIF(link.peer_display_name,''), identity.display_name)
         FROM guardian_links AS link LEFT JOIN guardian_child_identities AS identity
         ON identity.child_key=link.peer_did AND link.status IN ('active','paused')
         WHERE link.id=?1 AND link.side='guardian' AND link.status<>'revoked'",
        [link_id],
        |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
    )?;
    if status == "pending" {
        return Ok(GuardianNotebook {
            display_name,
            cover: NotebookCover::default(),
            highlight: None,
            last_received_at: None,
            recommendation: None,
        });
    }
    let highlight = conn.query_row(
        &format!("{ACTIVITY_FOR_LINK} AND item_kind NOT IN ('pause_notice','resume_notice','course')
         ORDER BY (item_kind='help_request' AND evidence_level='help_request' AND seen_at IS NULL) DESC, julianday(occurred_at) DESC, received_at DESC, id LIMIT 1"),
        [link_id], activity_record,
    ).optional()?;
    let evidence = conn.query_row(
        &format!("{ACTIVITY_FOR_LINK} AND item_kind IN ('assessment_outcome','submission_outcome','share_item')
         ORDER BY julianday(occurred_at) DESC, received_at DESC, id LIMIT 1"),
        [link_id], activity_record,
    ).optional()?;
    let recommendation = evidence.map(|item| {
        // A topic or score alone says nothing about which comparisons need practice.
        // Recognise a specific shared observation or instruction; quote the original
        // evidence and use the general review activity for unrecognised wording.
        let feedback = item
            .data
            .get("feedback")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        let missed_items = item.data["full_credit_items"]
            .as_i64()
            .zip(item.data["graded_items"].as_i64())
            .is_some_and(|(full, total)| full >= 0 && full < total);
        let comparison_topic = matches!(
            item.title.trim().to_lowercase().as_str(),
            "compare thirds and sixths" | "comparing thirds and sixths"
        );
        let practice_fractions = matches!(item.evidence_level.as_str(), "evidence" | "feedback")
            && feedback
                .to_lowercase()
                .split(['.', '!', '?', ';', '\n'])
                .any(|sentence| {
                    let words: Vec<_> = sentence.split(|c: char| !c.is_alphabetic()).collect();
                    let directs_practice = [
                        "compare",
                        "comparing",
                        "missed",
                        "struggled",
                        "practise",
                        "practice",
                    ]
                    .iter()
                    .any(|word| words.contains(word));
                    words.contains(&"thirds") && words.contains(&"sixths") && directs_practice
                });
        let use_strips = practice_fractions
            || (item.evidence_level == "evidence" && comparison_topic && missed_items);
        NotebookRecommendation {
            evidence: item,
            activity: if use_strips {
                "paper_strips"
            } else {
                "review_together"
            },
        }
    });
    Ok(GuardianNotebook {
        display_name,
        cover: read_cover(conn, &did)?
            .map(|(cover, _)| cover)
            .unwrap_or_default(),
        last_received_at: conn.query_row(
            "SELECT MAX(received_at) FROM guardian_activity_items WHERE link_id = ?1",
            [link_id],
            |r| r.get(0),
        )?,
        highlight,
        recommendation,
    })
}

pub fn local_notebooks(conn: &Connection) -> anyhow::Result<Vec<LocalNotebook>> {
    let mut statement = conn.prepare(
        "SELECT child_key, display_name, cover_preset, cover_image, cover_story, accent_color, chart_pattern
         FROM guardian_child_identities AS identity
         WHERE local_profile_id IS NOT NULL AND NOT EXISTS (
             SELECT 1 FROM guardian_links
             WHERE side='guardian' AND status IN ('active','paused') AND peer_did=identity.child_key
         ) ORDER BY display_name, child_key"
    )?;
    let identities = statement.query_map([], |row| {
        Ok(LocalNotebook {
            child_key: row.get("child_key")?,
            display_name: row.get("display_name")?,
            cover: cover_from_row(row)?,
        })
    })?;
    Ok(identities.collect::<rusqlite::Result<_>>()?)
}
