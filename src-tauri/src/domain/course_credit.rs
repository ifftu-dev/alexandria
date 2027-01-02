//! What others may do with a course, and the work its lessons build on.
//!
//! Both travel in the signed course document. They state what the author
//! says; nothing here proves it.

use serde::{Deserialize, Serialize};

/// The licences an author can publish a course under. Every one of them,
/// [`Licence::AllRightsReserved`] included, lets Alexandria devices pass
/// copies of the course on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Licence {
    CcBy,
    Cc0,
    CcBySa,
    CcByNc,
    AllRightsReserved,
}

impl Licence {
    /// The value stored in `courses.licence` and in the course document.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CcBy => "cc-by",
            Self::Cc0 => "cc0",
            Self::CcBySa => "cc-by-sa",
            Self::CcByNc => "cc-by-nc",
            Self::AllRightsReserved => "all-rights-reserved",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::CcBy,
            Self::Cc0,
            Self::CcBySa,
            Self::CcByNc,
            Self::AllRightsReserved,
        ]
        .into_iter()
        .find(|licence| licence.as_str() == value)
    }

    /// Whether another author may copy a lesson into their own course.
    pub fn allows_reuse(self) -> bool {
        self != Self::AllRightsReserved
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Course,
    Paper,
    Book,
    Web,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceUse {
    Quoted,
    Adapted,
    Permission,
}

/// One work a lesson builds on, as its author credits it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonSource {
    pub kind: SourceKind,
    /// For a course, the title of the lesson used.
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authors: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<Licence>,
    #[serde(rename = "use")]
    pub used: SourceUse,
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub reference: Option<SourceRef>,
}

/// The exact lesson of the exact course version a credit names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    pub course_id: String,
    pub course_title: String,
    /// BLAKE3 hash of the signed course document the lesson came from.
    pub document: String,
    pub lesson_id: String,
}

const MAX_SOURCES: usize = 50;
const MAX_TEXT: usize = 300;
const MAX_URL: usize = 2048;

/// Checks the credits of one lesson, whether typed here or received.
pub fn validate_sources(sources: &[LessonSource]) -> Result<(), String> {
    if sources.len() > MAX_SOURCES {
        return Err(format!("a lesson can list at most {MAX_SOURCES} credits"));
    }
    for source in sources {
        let text = |value: &str| value.chars().count() <= MAX_TEXT;
        if source.title.trim().is_empty() || !text(&source.title) {
            return Err(format!(
                "a credit needs a title of at most {MAX_TEXT} characters"
            ));
        }
        if !source.authors.as_deref().is_none_or(text) {
            return Err(format!(
                "the authors of a credit take at most {MAX_TEXT} characters"
            ));
        }
        if let Some(url) = &source.url {
            let web = url::Url::parse(url)
                .is_ok_and(|url| matches!(url.scheme(), "https" | "http") && url.has_host());
            if url.len() > MAX_URL || !web {
                return Err("the link of a credit must be a web address".into());
            }
        }
        if let Some(reference) = &source.reference {
            let hash = reference.document.len() == 64
                && reference.document.bytes().all(|b| b.is_ascii_hexdigit());
            if !hash || !text(&reference.course_title) {
                return Err("a credit names a course version that cannot exist".into());
            }
        }
    }
    Ok(())
}

/// Reads the `sources_json` column.
pub fn sources_from_json(json: Option<String>) -> Vec<LessonSource> {
    json.and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Writes the `sources_json` column: no credits is no value.
pub fn sources_to_json(sources: &[LessonSource]) -> Result<Option<String>, String> {
    if sources.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(sources)
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper() -> LessonSource {
        LessonSource {
            kind: SourceKind::Paper,
            title: "The shortest path through a maze".into(),
            authors: Some("E. F. Moore".into()),
            year: Some(1959),
            url: None,
            licence: None,
            used: SourceUse::Quoted,
            reference: None,
        }
    }

    #[test]
    fn a_credit_keeps_its_published_field_names() {
        let json = serde_json::to_value(paper()).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"kind":"paper","title":"The shortest path through a maze",
                "authors":"E. F. Moore","year":1959,"use":"quoted"})
        );
    }

    #[test]
    fn every_licence_reads_back_from_its_stored_value() {
        for licence in [
            Licence::CcBy,
            Licence::Cc0,
            Licence::CcBySa,
            Licence::CcByNc,
            Licence::AllRightsReserved,
        ] {
            assert_eq!(Licence::parse(licence.as_str()), Some(licence));
            assert_eq!(serde_json::to_value(licence).unwrap(), licence.as_str());
        }
        assert_eq!(Licence::parse("gpl"), None);
    }

    #[test]
    fn credits_need_a_title_and_link_only_to_the_web() {
        assert!(validate_sources(&[paper()]).is_ok());
        let untitled = LessonSource {
            title: " ".into(),
            ..paper()
        };
        assert!(validate_sources(&[untitled]).is_err());
        for url in ["javascript:alert(1)", "file:///etc/passwd", "not a link"] {
            let source = LessonSource {
                url: Some(url.into()),
                ..paper()
            };
            assert!(validate_sources(&[source]).is_err(), "{url}");
        }
        let linked = LessonSource {
            url: Some("https://example.org/maze".into()),
            ..paper()
        };
        assert!(validate_sources(&[linked]).is_ok());
        assert!(validate_sources(&vec![paper(); MAX_SOURCES + 1]).is_err());
    }
}
