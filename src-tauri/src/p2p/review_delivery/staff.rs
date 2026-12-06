use super::*;
use crate::domain::course_staff::StaffAction as Permission;
use rusqlite::params;

impl Client {
    pub(super) async fn sync_staff(&self, peer: PeerId, remote: &str) -> Result<()> {
        let who = remote.to_owned();
        let lists = self.run(move |db, local| {
            let mut stmt = db.conn().prepare(
                "SELECT l.staff_list_json FROM course_staff_lists l LEFT JOIN irl_staff_sync s ON s.course=l.course_id AND s.recipient=?1 WHERE l.owner_did=?2 AND l.version>COALESCE(s.version,0) AND
                (s.recipient IS NOT NULL OR EXISTS(SELECT 1 FROM course_staff_grants g WHERE g.course_id=l.course_id AND g.staff_did=?1))")?;
            let rows = stmt.query_map(params![who, local], |r| r.get::<_, String>(0))?;
            rows.map(|r| Ok(serde_json::from_str::<CourseStaffList>(&r?)?))
                .collect::<Result<Vec<_>>>()
        }).await?;
        for list in lists {
            let course = list.payload.course_id.clone();
            let version = i64::try_from(list.payload.version)?;
            if matches!(
                self.exchange(peer, Some(remote), Request::Staff(list))
                    .await?
                    .1,
                Reply::Ok
            ) {
                let did = remote.to_owned();
                self.run(move |db, _| {
                    db.conn().execute(
                        "INSERT INTO irl_staff_sync VALUES(?1,?2,?3) ON CONFLICT(course,recipient)
                         DO UPDATE SET version=MAX(version,excluded.version)",
                        params![course, did, version],
                    )?;
                    Ok(())
                })
                .await?;
            }
        }
        let who = remote.to_owned();
        let courses = self
            .run(move |db, local| {
                Ok(course_staff::list_courses_for_staff(db.conn(), local)?
                    .into_iter()
                    .filter(|m| m.owner_did == who && m.capabilities.can_review)
                    .map(|m| m.course_id)
                    .collect::<Vec<_>>())
            })
            .await?;
        for course in courses {
            let c = course.clone();
            let cached = self
                .run(move |db, actor| {
                    let mut stmt = db.conn().prepare(
                        "SELECT attempt FROM irl_remote_drafts WHERE course=?1 AND reviewer=?2",
                    )?;
                    let rows = stmt.query_map(params![c, actor], |r| r.get::<_, String>(0))?;
                    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
                })
                .await?;
            match self
                .exchange(
                    peer,
                    Some(remote),
                    Request::Queue {
                        course: course.clone(),
                        cached,
                    },
                )
                .await?
                .1
            {
                Reply::Queue {
                    items,
                    actions,
                    expired,
                } => {
                    self.run(move |db, local| {
                        course_staff::verify_staff_action(
                            db.conn(),
                            &course,
                            local,
                            Permission::ListQueue,
                        )?;
                        ensure!(
                            items
                                .iter()
                                .all(|r| r.review_course_id.as_deref() == Some(&course)),
                            "incorrect course"
                        );
                        db.conn().execute(
                            "INSERT OR REPLACE INTO irl_remote_queue VALUES(?1,?2)",
                            params![course, serde_json::to_string(&items)?],
                        )?;
                        for id in expired {
                            db.conn().execute("DELETE FROM irl_remote_drafts WHERE course=?1 AND reviewer=?2 AND attempt=?3",params![course,local,id])?;
                        }
                        for action in actions {
                            delivery::notify(
                                db.conn(),
                                &format!("queue:{course}:{action}"),
                                "Submission ready",
                                "/instructor/inbox",
                            )?;
                        }
                        Ok(())
                    })
                    .await?;
                }
                Reply::Denied => {
                    self.run(move |db, _| {
                        db.conn()
                            .execute("DELETE FROM irl_remote_queue WHERE course=?1", [&course])?;
                        db.conn()
                            .execute("DELETE FROM irl_remote_drafts WHERE course=?1", [course])?;
                        Ok(())
                    })
                    .await?;
                }
                _ => (),
            }
        }
        let who = remote.to_owned();
        let claims = self.run(move |db, _| {
            let mut stmt = db.conn().prepare(
                "SELECT p.course,p.attempt FROM irl_pending_claims p JOIN courses c ON p.course=c.id WHERE c.creator_did=?1 ORDER BY p.rowid")?;
            let rows = stmt.query_map([who], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        }).await?;
        for (course, id) in claims {
            let reply = self
                .exchange(
                    peer,
                    Some(remote),
                    Request::Act {
                        course: course.clone(),
                        id: id.clone(),
                        action: review::StaffAction::Claim,
                    },
                )
                .await?
                .1;
            self.run(move |db, local| {
                if let Reply::Review(view) = reply {
                    delivery::staff::remember(db, local, *view)?;
                    delivery::notify(
                        db.conn(),
                        &format!("claim:{course}:{id}"),
                        "Review assigned",
                        "/instructor/inbox",
                    )?;
                }
                db.conn().execute(
                    "DELETE FROM irl_pending_claims WHERE course=?1 AND attempt=?2",
                    params![course, id],
                )?;
                Ok(())
            })
            .await?;
        }
        let who = remote.to_owned();
        let queued = self.run(move |db, local| {
            let mut stmt = db.conn().prepare(
                "SELECT p.course,p.attempt,p.decision,p.status FROM irl_pending_decisions p
                 JOIN courses c ON c.id=p.course WHERE c.creator_did=?1 AND
                 (p.status='queued' OR (p.status='saved' AND
                    json_extract(p.decision,'$.decision.kind') IN ('revision','release') AND EXISTS(
                    SELECT 1 FROM course_staff_grants g WHERE g.course_id=p.course AND g.staff_did=?2)))
                 ORDER BY p.rowid",
            )?;
            let rows = stmt.query_map(params![who, local], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        }).await?;
        for (course, id, raw, previous) in queued {
            let decision: review::Decision = serde_json::from_str(&raw)?;
            let op = decision.operation_id.clone();
            let reply = self
                .exchange(
                    peer,
                    Some(remote),
                    Request::Decide {
                        course: course.clone(),
                        id: id.clone(),
                        decision,
                    },
                )
                .await?
                .1;
            let state = match reply {
                Reply::Decision(r) => r.delivery,
                Reply::Denied if previous == "queued" => "rejected".into(),
                _ => continue,
            };
            self.run(move |db, _| {
                db.conn().execute(
                    "UPDATE irl_pending_decisions SET status=?4 WHERE course=?1 AND attempt=?2 AND operation=?3 AND status=?5",
                    params![course, id, op, state, previous],
                )?;
                Ok(())
            }).await?;
        }
        Ok(())
    }
}
