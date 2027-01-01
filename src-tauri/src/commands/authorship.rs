//! Who may change a course. Every command that writes to a course, its
//! chapters or its lessons asks here first.

use rusqlite::{params, Connection};

/// A row of a course, by id.
#[derive(Clone, Copy)]
pub(crate) enum CourseRow<'a> {
    Course(&'a str),
    Chapter(&'a str),
    Element(&'a str),
}

/// Refuses unless the active profile is the author of the course `row`
/// belongs to. A row that does not exist is refused the same way.
pub(crate) fn require_author(conn: &Connection, row: CourseRow<'_>) -> Result<(), String> {
    let (course, id) = match row {
        CourseRow::Course(id) => ("?1", id),
        CourseRow::Chapter(id) => ("(SELECT course_id FROM course_chapters WHERE id = ?1)", id),
        CourseRow::Element(id) => (
            "(SELECT c.course_id FROM course_elements e \
              JOIN course_chapters c ON c.id = e.chapter_id WHERE e.id = ?1)",
            id,
        ),
    };
    let authored: bool = conn
        .query_row(
            &format!(
                "SELECT EXISTS(SELECT 1 FROM courses WHERE id = {course} AND author_address = \
                 (SELECT stake_address FROM local_identity WHERE id = 1))"
            ),
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    if authored {
        Ok(())
    } else {
        Err("course not found or active profile is not its author".into())
    }
}
