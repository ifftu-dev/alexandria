use anyhow::{ensure, Context, Result};
use live::rooms::RoomTicket;
use rusqlite::{params, Connection, OptionalExtension};

fn identity(ticket: &str) -> Result<(String, String)> {
    let ticket: RoomTicket = ticket
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid room ticket"))?;
    let [host] = ticket.bootstrap.as_slice() else {
        anyhow::bail!("one inviting host required")
    };
    Ok((hex::encode(ticket.topic_id.as_bytes()), host.to_string()))
}

pub fn protected(conn: &Connection) -> Result<bool> {
    let birthdate: Option<String> = conn
        .query_row("SELECT birthdate FROM local_identity WHERE id=1", [], |r| {
            r.get(0)
        })
        .optional()?
        .flatten();
    if let Some(date) = birthdate {
        return Ok(crate::domain::identity::is_minor(
            &date,
            chrono::Utc::now().date_naive(),
        ));
    }
    Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM local_identity WHERE activation_state='pending_guardian')
        OR EXISTS(SELECT 1 FROM guardian_links WHERE side='ward' AND status IN ('active','paused'))",[],|r|r.get(0))?)
}

pub fn check(conn: &Connection, ticket: &str) -> Result<()> {
    let any_block: bool =
        conn.query_row("SELECT EXISTS(SELECT 1 FROM blocked_hosts)", [], |r| {
            r.get(0)
        })?;
    let child = protected(conn)?;
    if !child && !any_block {
        return Ok(());
    }
    let (room, host) = identity(ticket)?;
    let blocked: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM blocked_hosts WHERE host_id IN (?1,?2))",
        params![host, format!("room:{room}")],
        |r| r.get(0),
    )?;
    ensure!(!blocked, "This invitation is blocked.");
    if child {
        let allowed:bool=conn.query_row("SELECT EXISTS(SELECT 1 FROM tutor_room_approvals a JOIN guardian_links l ON l.id=a.link_id
          WHERE a.host_id=?1 AND a.room_id=?2 AND a.status='approved' AND l.side='ward' AND l.status='active' AND l.revoke_pending=0)", params![host,room],|r| r.get(0))?;
        ensure!(
            allowed,
            "A linked adult must approve this host and room first."
        );
    }
    Ok(())
}

pub fn block(conn: &Connection, ticket: &str) -> Result<()> {
    let (room, host) = identity(ticket)?;
    conn.execute(
        "INSERT OR IGNORE INTO blocked_hosts(host_id) VALUES(?1),(?2)",
        params![host, format!("room:{room}")],
    )?;
    Ok(())
}

pub(crate) fn allow(conn: &Connection, ticket: &str, link: &str) -> Result<()> {
    let (room, host) = identity(ticket)?;
    let id = format!("{link}:{room}:{host}");
    conn.execute("INSERT INTO tutor_room_approvals(id,room_id,host_id,link_id,status,decided_at)
      VALUES(?1,?2,?3,?4,'approved',CURRENT_TIMESTAMP) ON CONFLICT(id) DO UPDATE SET status='approved',decided_at=CURRENT_TIMESTAMP",
      params![id,room,host,link]).context("could not record approval")?;
    Ok(())
}

/// A protected host gives its linked adult this exact ticket for approval
/// before starting a room. It is consumed only after successful creation.
pub fn planned_host_ticket(conn: &Connection, host: iroh::EndpointId) -> Result<Option<String>> {
    if !protected(conn)? {
        return Ok(None);
    }
    if let Some(ticket) = conn
        .query_row("SELECT ticket FROM safety_host_plan WHERE id=1", [], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
    {
        // A stored ticket in another format is replaced, like one for another host.
        if identity(&ticket).is_ok_and(|(_, planned)| planned == host.to_string()) {
            return Ok(Some(ticket));
        }
    }
    let mut ticket = RoomTicket::generate();
    ticket.bootstrap = vec![host];
    let ticket = ticket.to_string();
    conn.execute(
        "INSERT OR REPLACE INTO safety_host_plan VALUES(1,?1)",
        [&ticket],
    )?;
    Ok(Some(ticket))
}
