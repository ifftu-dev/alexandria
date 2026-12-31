use chrono::Datelike;

use super::*;
use crate::db::Database;

/// Make the profile's holder `years` old today, on a profile in use.
pub(crate) fn holder_aged(conn: &Connection, years: i32) {
    let today = Utc::now().date_naive();
    // A day in January, so the age holds on any day the tests run.
    let born = NaiveDate::from_ymd_opt(today.year() - years, 1, 1).unwrap();
    conn.execute(
        "INSERT INTO local_identity (id, stake_address, payment_address, birthdate) \
         VALUES (1, 'stake', 'payment', ?1) \
         ON CONFLICT (id) DO UPDATE SET birthdate = excluded.birthdate",
        [born.to_string()],
    )
    .unwrap();
}

fn profile(birthdate: Option<&str>) -> Database {
    let db = Database::open_in_memory().unwrap();
    db.run_migrations().unwrap();
    db.conn()
        .execute(
            "INSERT INTO local_identity (id, stake_address, payment_address, birthdate) \
             VALUES (1, 'stake', 'payment', ?1)",
            [birthdate],
        )
        .unwrap();
    db
}

fn on(date: &str) -> NaiveDate {
    date.parse().unwrap()
}

const CLOUD: &str = "https://cloud.example";

fn kestrel() -> Counterparty {
    Counterparty::organisation(CLOUD, Some("kestrel.example".into()), "Kestrel")
}

fn every_purpose() -> [Purpose; 6] {
    [
        Purpose::Account,
        Purpose::Opportunities,
        Purpose::HiringReply(kestrel()),
        Purpose::Attach {
            application: Some("a".into()),
            to: kestrel(),
        },
        Purpose::Listing,
        Purpose::Present(kestrel()),
    ]
}

/// An approval of `kind`, as it stands once a guardian answered.
fn approval(conn: &Connection, id: &str, kind: &str, status: &str) {
    conn.execute(
        "INSERT INTO guardian_approval_requests \
             (id, kind, subject, payload_json, binding, status, requested_at) \
         VALUES (?1, ?2, 'subject', ?4, 'binding', ?3, '2026-12-01T00:00:00Z')",
        [id, kind, status, r#"{"organisation":"Kestrel"}"#],
    )
    .unwrap();
}

fn grant(conn: &Connection, status: &str) {
    approval(conn, "grant-request", "org_grant", status);
    conn.execute_batch(
        "INSERT INTO org_grants (grant_id, cloud_url, org_domain, org_name, purpose, \
             skill_ids_json, sync, statement_json, granted_at) \
         VALUES ('g', 'https://cloud.example/', 'kestrel.example', 'Kestrel', 'hiring', \
             '[]', 0, '{}', 1); \
         INSERT INTO org_grant_requests (request_id, change, grant_id, choices_json, state, created_at) \
         VALUES ('grant-request', 'grant', 'g', '{}', 'done', '2026-12-01T00:00:00Z');",
    )
    .unwrap();
}

fn application(conn: &Connection, status: &str, state: &str) {
    approval(conn, "application-request", "application", status);
    conn.execute(
        "INSERT INTO applications (id, cloud_origin, org_id, listing_id, listing_revision, \
             organisation, title, state, created_at, submitted_at, guardian_request_id) \
         VALUES ('a', 'https://cloud.example', 'org-1', 'listing', 1, 'Kestrel', 'Engineer', \
             ?1, '2026-12-01T00:00:00Z', '2026-12-02T00:00:00Z', 'application-request')",
        [state],
    )
    .unwrap();
}

#[test]
fn an_adult_may_do_everything_without_a_guardian() {
    let db = profile(Some("1990-05-05"));
    for purpose in every_purpose() {
        assert!(
            decide(db.conn(), &purpose, on("2026-12-20")).is_ok(),
            "{purpose:?}"
        );
    }
    assert!(submit(db.conn(), false, on("2026-12-20")).is_ok());
}

#[test]
fn under_sixteen_has_no_openings_hiring_or_listing() {
    let db = profile(Some("2012-01-01"));
    let conn = db.conn();
    // An approval does not change what the age decides.
    grant(conn, "approved");
    application(conn, "approved", "submitted");
    let today = on("2026-12-20");
    for purpose in [Purpose::Opportunities, Purpose::HiringReply(kestrel())] {
        assert_eq!(
            decide(conn, &purpose, today).unwrap_err(),
            Refusal::TooYoung
        );
    }
    assert_eq!(
        decide(conn, &Purpose::Listing, today).unwrap_err(),
        Refusal::ListingAdultsOnly
    );
    assert_eq!(submit(conn, true, today).unwrap_err(), Refusal::TooYoung);
    assert!(decide(conn, &Purpose::Account, today).is_ok());
}

#[test]
fn sixteen_and_eighteen_are_worked_out_from_the_birthdate_each_time() {
    let db = profile(Some("2008-06-15"));
    let conn = db.conn();
    let before: String = conn
        .query_row(
            "SELECT json_group_array(birthdate) FROM local_identity",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let openings = |date| decide(conn, &Purpose::Opportunities, on(date)).is_ok();
    assert!(!openings("2024-06-14"));
    assert!(openings("2024-06-15"));
    let direct = |date| submit(conn, false, on(date)).is_ok();
    assert!(!direct("2026-06-14"));
    assert!(direct("2026-06-15"));
    let listing = |date| decide(conn, &Purpose::Listing, on(date)).is_ok();
    assert!(!listing("2026-06-14"));
    assert!(listing("2026-06-15"));
    let after: String = conn
        .query_row(
            "SELECT json_group_array(birthdate) FROM local_identity",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn a_birthdate_that_is_missing_or_not_a_date_refuses_what_depends_on_age() {
    for birthdate in [None, Some("someday")] {
        let db = profile(birthdate);
        for purpose in [
            Purpose::Opportunities,
            Purpose::HiringReply(kestrel()),
            Purpose::Listing,
            Purpose::Present(kestrel()),
        ] {
            assert_eq!(
                decide(db.conn(), &purpose, on("2026-12-20")).unwrap_err(),
                Refusal::Unreadable
            );
        }
        assert!(submit(db.conn(), true, on("2026-12-20")).is_err());
    }
}

#[test]
fn a_waiting_profile_gets_no_permit_at_any_age() {
    for birthdate in ["1990-05-05", "2009-05-05", "2015-05-05"] {
        let db = profile(Some(birthdate));
        db.conn()
            .execute(
                "UPDATE local_identity SET activation_state = 'pending_guardian'",
                [],
            )
            .unwrap();
        for purpose in every_purpose() {
            assert_eq!(
                decide(db.conn(), &purpose, on("2026-12-20")).unwrap_err(),
                Refusal::AwaitingGuardian
            );
        }
        assert_eq!(
            submit(db.conn(), true, on("2026-12-20")).unwrap_err(),
            Refusal::AwaitingGuardian
        );
    }
}

#[test]
fn taking_something_back_is_allowed_in_every_state_and_at_every_age() {
    let today = on("2026-12-20");
    for birthdate in [
        None,
        Some("1990-05-05"),
        Some("2009-05-05"),
        Some("2015-05-05"),
    ] {
        let db = profile(birthdate);
        for state in ["active", "pending_guardian"] {
            db.conn()
                .execute("UPDATE local_identity SET activation_state = ?1", [state])
                .unwrap();
            let permit = decide(db.conn(), &Purpose::TakeBack, today).unwrap();
            assert!(permit.takes_back_only());
        }
    }
    let adult = profile(Some("1990-05-05"));
    for purpose in every_purpose() {
        assert!(!decide(adult.conn(), &purpose, today)
            .unwrap()
            .takes_back_only());
    }
}

#[test]
fn only_what_sends_withdrawals_asks_to_take_something_back() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&source, &mut files);
    let mut asking: Vec<String> = files
        .iter()
        .filter(|path| !path.ends_with("tests.rs") && !path.ends_with("outbound.rs"))
        .filter(|path| {
            std::fs::read_to_string(path)
                .unwrap()
                .contains("Purpose::TakeBack")
        })
        .map(|path| {
            path.strip_prefix(&source)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    asking.sort();
    assert_eq!(asking, ["applications/mod.rs", "commands/organisations.rs"]);
}

#[test]
fn a_profile_that_cannot_be_read_gets_no_permit() {
    let db = Database::open_in_memory().unwrap();
    for purpose in every_purpose() {
        assert_eq!(
            decide(db.conn(), &purpose, on("2026-12-20")).unwrap_err(),
            Refusal::Unreadable,
            "no tables"
        );
    }
    db.run_migrations().unwrap();
    for purpose in every_purpose() {
        assert!(
            decide(db.conn(), &purpose, on("2026-12-20")).is_err(),
            "no identity"
        );
    }
}

#[test]
fn a_hiring_reply_at_sixteen_follows_an_approved_application_to_the_same_organisation() {
    let today = on("2026-12-20");
    let to = |cloud: &str, name: &str| {
        Purpose::HiringReply(Counterparty::organisation(cloud, None, name))
    };
    let db = profile(Some("2009-05-05"));
    let conn = db.conn();
    assert_eq!(
        decide(conn, &to(CLOUD, "Kestrel"), today).unwrap_err(),
        Refusal::GuardianNeeded
    );
    application(conn, "approved", "submitted");
    assert!(decide(conn, &to(CLOUD, "Kestrel"), today).is_ok());
    assert!(decide(conn, &to(CLOUD, "Heron"), today).is_err());
    assert!(decide(conn, &to("https://other.example", "Kestrel"), today).is_err());
    assert!(decide(conn, &Purpose::HiringReply(Counterparty::at(CLOUD)), today).is_err());

    for (status, state) in [
        ("withdrawn", "submitted"),
        ("approved", "withdrawn"),
        ("pending", "awaiting_guardian"),
    ] {
        let db = profile(Some("2009-05-05"));
        application(db.conn(), status, state);
        assert!(
            decide(db.conn(), &to(CLOUD, "Kestrel"), today).is_err(),
            "{status} {state}"
        );
    }
}

#[test]
fn an_approved_application_covers_credentials_added_to_that_application_only() {
    let today = on("2026-12-20");
    let db = profile(Some("2009-05-05"));
    let conn = db.conn();
    let attach = |application: Option<&str>, to: Counterparty| {
        let purpose = Purpose::Attach {
            application: application.map(Into::into),
            to,
        };
        decide(conn, &purpose, today)
    };
    application(conn, "approved", "submitted");
    let unnamed = || Counterparty::at(CLOUD);
    assert!(attach(Some("a"), unnamed()).is_ok());
    for (application, to) in [
        (Some("b"), unnamed()),
        (None, unnamed()),
        (None, kestrel()),
        (None, Counterparty::organisation(CLOUD, None, "Kestrel")),
    ] {
        assert_eq!(
            attach(application, to).unwrap_err(),
            Refusal::GuardianNeeded
        );
    }
    grant(conn, "approved");
    assert!(attach(None, kestrel()).is_ok());
    assert!(attach(None, unnamed()).is_err());
}

#[test]
fn a_supervised_learner_presents_only_to_an_organisation_with_an_approved_grant() {
    let today = on("2026-12-20");
    let db = profile(Some("2012-05-05"));
    let conn = db.conn();
    let present = |to: Counterparty| decide(conn, &Purpose::Present(to), today);
    assert_eq!(present(kestrel()).unwrap_err(), Refusal::GuardianNeeded);
    grant(conn, "approved");
    assert!(present(kestrel()).is_ok());
    assert!(present(Counterparty::organisation(CLOUD, None, "Kestrel")).is_err());
    assert!(present(Counterparty::at(CLOUD)).is_err());
    assert!(present(Counterparty::organisation(
        CLOUD,
        Some("other.example".into()),
        "Kestrel"
    ))
    .is_err());
    conn.execute("UPDATE org_grants SET revoked_at = 2", [])
        .unwrap();
    assert!(present(kestrel()).is_err());

    let withdrawn = profile(Some("2012-05-05"));
    grant(withdrawn.conn(), "withdrawn");
    assert!(decide(withdrawn.conn(), &Purpose::Present(kestrel()), today).is_err());
}

/// Every source file that builds its own HTTP client. A request to an
/// Alexandria Cloud goes through `cloud::client`, which takes a [`Permit`];
/// the others contact what is named here.
const HTTP_CLIENTS: &[(&str, &str)] = &[
    (
        "ai_auth/mod.rs",
        "the sign-in service of an AI provider the holder chose",
    ),
    ("cardano/chain_http.rs", "a chain provider"),
    ("cloud.rs", "Alexandria Cloud, with a permit"),
    (
        "commands/decisions.rs",
        "the provider of optional AI checks",
    ),
    ("commands/live_demo.rs", "tests against a local demo Cloud"),
    ("commands/updater.rs", "the app's own releases"),
    ("commands/username_registry.rs", "a relay's username lookup"),
    ("content_store/http.rs", "public content by address"),
    (
        "crates/alexandria-ai/src/endpoint.rs",
        "an AI provider the holder connected",
    ),
    (
        "crates/alexandria-decisions/src/lib.rs",
        "the provider of optional AI checks",
    ),
    (
        "crates/alexandria-studio/src/xapi/lrs.rs",
        "a record store the holder chose",
    ),
    ("model_packs/download.rs", "model files"),
];

fn sources(dir: &std::path::Path, into: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|e| e == "rs") {
            into.push(path);
        }
    }
}

#[test]
fn every_http_client_is_known_and_cloud_requests_need_a_permit() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace = app.parent().unwrap();
    let mut files = Vec::new();
    sources(&app.join("src"), &mut files);
    for library in std::fs::read_dir(workspace.join("crates")).unwrap() {
        let source = library.unwrap().path().join("src");
        if source.is_dir() {
            sources(&source, &mut files);
        }
    }
    let mut found: Vec<String> = files
        .iter()
        .filter(|path| {
            let text = std::fs::read_to_string(path).unwrap();
            // Tests may build clients of their own.
            let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
            [
                "reqwest::Client::",
                "Client::builder()",
                "Client::new()",
                "reqwest::get(",
                ".http_client(",
            ]
            .iter()
            .any(|needle| code.contains("reqwest") && code.contains(needle))
        })
        .map(|path| {
            path.strip_prefix(app.join("src"))
                .or_else(|_| path.strip_prefix(workspace))
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .filter(|path| !path.ends_with("tests.rs"))
        .collect();
    found.sort();
    let known: Vec<&str> = HTTP_CLIENTS.iter().map(|(path, _)| *path).collect();
    assert_eq!(
        found, known,
        "a new HTTP client: use cloud::client for a Cloud, or list what it contacts"
    );
}

#[test]
fn an_application_approval_covers_only_the_organisation_the_guardian_saw() {
    let today = on("2026-12-20");
    let db = profile(Some("2009-05-05"));
    let conn = db.conn();
    application(conn, "approved", "submitted");
    let reply = |domain: Option<&str>, name: &str| {
        let to = Counterparty::organisation(CLOUD, domain.map(Into::into), name);
        decide(conn, &Purpose::HiringReply(to), today).is_ok()
    };
    // Neither side has a domain: the name decides.
    assert!(reply(None, "Kestrel"));
    assert!(!reply(None, "Heron"));
    assert!(!reply(Some("kestrel.example"), "Kestrel"));
    conn.execute(
        "UPDATE guardian_approval_requests SET payload_json = \
             '{\"organisation\":\"Kestrel\",\"domain\":\"kestrel.example\"}'",
        [],
    )
    .unwrap();
    assert!(reply(Some("Kestrel.example"), "Kestrel Ltd"));
    assert!(!reply(Some("other.example"), "Kestrel"));
    assert!(!reply(None, "Kestrel"));
}
