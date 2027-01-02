//! The fingerprint of a whole course, as its author publishes it: which
//! hashes its lessons keep, and where. Another device compares two courses
//! with it before it fetches either one's text.

use std::collections::BTreeMap;

use super::{fingerprint, Text};

/// The largest fingerprint published or fetched. The marks of about two
/// million letters, several times a long textbook, fit in it.
pub const MAX_BYTES: usize = 1024 * 1024;

const FORMAT: &[u8; 4] = b"AXF1";
/// A published hash keeps 48 of 64 bits. Across ten million stored marks a
/// chance match is still a one in ten million event, and the text has the
/// last word.
const DROPPED_BITS: u32 = 16;
const MAX_LESSONS: usize = 10_000;
const MAX_ID_BYTES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lesson {
    pub id: String,
    /// Letters and digits in its text.
    pub letters: u32,
}

/// One kept hash, the lesson it is in, and its place there in letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CourseMark {
    pub hash: u64,
    pub lesson: u32,
    pub at: u32,
}

/// Marks are sorted and distinct, and each lies inside its lesson.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CourseFingerprint {
    lessons: Vec<Lesson>,
    marks: Vec<CourseMark>,
}

/// Two lessons of different courses, and how many hashes they share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LessonPair {
    pub ours: String,
    pub theirs: String,
    pub marks: u32,
}

impl CourseFingerprint {
    pub fn new(lessons: impl IntoIterator<Item = (String, Text)>) -> Self {
        let mut course = Self::default();
        for (id, text) in lessons {
            let lesson = course.lessons.len() as u32;
            course
                .marks
                .extend(fingerprint(&text).into_iter().map(|mark| CourseMark {
                    hash: mark.hash >> DROPPED_BITS,
                    lesson,
                    at: mark.at,
                }));
            course.lessons.push(Lesson {
                id,
                letters: text.len() as u32,
            });
        }
        course.marks.sort_unstable();
        course
    }

    /// One lesson with these hashes, for measuring without writing a course.
    #[cfg(test)]
    pub(super) fn with_hashes(hashes: impl IntoIterator<Item = u64>) -> Self {
        let mut marks: Vec<CourseMark> = (0..)
            .zip(hashes)
            .map(|(n, hash)| CourseMark {
                hash: hash >> DROPPED_BITS,
                lesson: 0,
                at: n * 15,
            })
            .collect();
        marks.sort_unstable();
        let lessons = vec![Lesson {
            id: "one".into(),
            letters: marks.len() as u32 * 15,
        }];
        Self { lessons, marks }
    }

    pub fn marks(&self) -> &[CourseMark] {
        &self.marks
    }

    /// Letters and digits in the whole course.
    pub fn letters(&self) -> u64 {
        self.lessons.iter().map(|l| u64::from(l.letters)).sum()
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = FORMAT.to_vec();
        put(&mut out, self.lessons.len() as u64);
        for lesson in &self.lessons {
            put(&mut out, lesson.id.len() as u64);
            out.extend_from_slice(lesson.id.as_bytes());
            put(&mut out, u64::from(lesson.letters));
        }
        put(&mut out, self.marks.len() as u64);
        let mut last = 0;
        for mark in &self.marks {
            put(&mut out, mark.hash - last);
            put(&mut out, u64::from(mark.lesson));
            put(&mut out, u64::from(mark.at));
            last = mark.hash;
        }
        out
    }

    /// Reads a fingerprint another device wrote. `None` for anything
    /// [`Self::encode`] would not write.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let mut rest = bytes.strip_prefix(FORMAT)?;
        let count = usize::try_from(take(&mut rest)?).ok()?;
        if count > MAX_LESSONS {
            return None;
        }
        let mut lessons = Vec::with_capacity(count);
        for _ in 0..count {
            let length = usize::try_from(take(&mut rest)?).ok()?;
            if length > MAX_ID_BYTES {
                return None;
            }
            let id = std::str::from_utf8(rest.get(..length)?).ok()?.to_string();
            rest = &rest[length..];
            let letters = u32::try_from(take(&mut rest)?).ok()?;
            lessons.push(Lesson { id, letters });
        }
        // A mark takes at least three bytes, so the count cannot ask for more
        // memory than the bytes behind it.
        let count = usize::try_from(take(&mut rest)?).ok()?;
        if count > rest.len() / 3 {
            return None;
        }
        let mut marks: Vec<CourseMark> = Vec::with_capacity(count);
        for _ in 0..count {
            let last = marks.last().map_or(0, |mark| mark.hash);
            let mark = CourseMark {
                hash: last.checked_add(take(&mut rest)?)?,
                lesson: u32::try_from(take(&mut rest)?).ok()?,
                at: u32::try_from(take(&mut rest)?).ok()?,
            };
            let lesson = lessons.get(mark.lesson as usize)?;
            let in_order = marks.last().is_none_or(|last| *last < mark);
            if mark.hash >> (64 - DROPPED_BITS) != 0 || mark.at >= lesson.letters || !in_order {
                return None;
            }
            marks.push(mark);
        }
        rest.is_empty().then_some(Self { lessons, marks })
    }

    /// The lessons that share hashes with `theirs`, most shared first.
    pub fn pairs(&self, theirs: &Self) -> Vec<LessonPair> {
        let mut shared: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        let mut b = theirs.marks.as_slice();
        for same in self.marks.chunk_by(|x, y| x.hash == y.hash) {
            let hash = same[0].hash;
            b = &b[b.partition_point(|mark| mark.hash < hash)..];
            let other = &b[..b.partition_point(|mark| mark.hash == hash)];
            // One hash counts once for a pair, however often it repeats.
            let places = |marks: &[CourseMark]| {
                let mut lessons: Vec<u32> = marks.iter().map(|mark| mark.lesson).collect();
                lessons.dedup();
                lessons
            };
            for ours in places(same) {
                for theirs in places(other) {
                    *shared.entry((ours, theirs)).or_default() += 1;
                }
            }
        }
        let id = |course: &Self, lesson: u32| course.lessons[lesson as usize].id.clone();
        let mut pairs: Vec<LessonPair> = shared
            .into_iter()
            .map(|((ours, other), marks)| LessonPair {
                ours: id(self, ours),
                theirs: id(theirs, other),
                marks,
            })
            .collect();
        pairs.sort_by_key(|pair| std::cmp::Reverse(pair.marks));
        pairs
    }
}

/// LEB128: seven bits a byte, smallest first.
fn put(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn take(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0_u64;
    for shift in (0..64).step_by(7) {
        let (byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            // One spelling for each number, and none that overflows.
            let canonical = *byte != 0 || shift == 0;
            return (canonical && (shift < 63 || *byte == 1)).then_some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prose(seed: u32, words: u32) -> String {
        (0..words)
            .map(|n| {
                format!(
                    "w{} ",
                    seed.wrapping_mul(2_654_435_761).wrapping_add(n * n + n)
                )
            })
            .collect()
    }

    fn course(lessons: &[(&str, &str)]) -> CourseFingerprint {
        CourseFingerprint::new(
            lessons
                .iter()
                .map(|(id, text)| ((*id).to_string(), Text::new(&[text]))),
        )
    }

    #[test]
    fn a_fingerprint_survives_the_trip_and_stays_small() {
        let (one, two) = (prose(1, 2_000), prose(2, 2_000));
        let course = course(&[("one", &one), ("empty", ""), ("two", &two)]);
        let bytes = course.encode();
        assert_eq!(CourseFingerprint::decode(&bytes), Some(course.clone()));
        let per_mark = bytes.len() as f64 / course.marks().len() as f64;
        assert!(per_mark < 10.0, "{per_mark} bytes a mark");
        let letters_held = course.letters() as f64 * MAX_BYTES as f64 / bytes.len() as f64;
        assert!(letters_held > 1_500_000.0, "{letters_held} letters fit");
    }

    #[test]
    fn bytes_no_device_would_write_are_refused() {
        let text = prose(3, 300);
        let good = course(&[("one", &text)]).encode();
        for cut in 0..good.len() {
            assert!(CourseFingerprint::decode(&good[..cut]).is_none());
        }
        assert!(CourseFingerprint::decode(&[good.as_slice(), &[0]].concat()).is_none());
        assert!(CourseFingerprint::decode(&vec![0; MAX_BYTES + 1]).is_none());

        let refused = |lessons: &[Lesson], marks: &[CourseMark]| {
            let bytes = CourseFingerprint {
                lessons: lessons.to_vec(),
                marks: marks.to_vec(),
            }
            .encode();
            assert!(CourseFingerprint::decode(&bytes).is_none());
        };
        let one = &[Lesson {
            id: "one".into(),
            letters: 10,
        }];
        let mark = |hash, lesson, at| CourseMark { hash, lesson, at };
        refused(one, &[mark(1, 1, 0)]);
        refused(one, &[mark(1, 0, 10)]);
        refused(one, &[mark(1 << 48, 0, 0)]);
        refused(one, &[mark(1, 0, 3), mark(1, 0, 3)]);
        refused(one, &[mark(1, 0, 4), mark(1, 0, 3)]);

        // A huge count with nothing behind it asks for no memory.
        let mut bomb = FORMAT.to_vec();
        put(&mut bomb, 0);
        put(&mut bomb, u64::MAX);
        assert!(CourseFingerprint::decode(&bomb).is_none());
    }

    #[test]
    fn a_copied_lesson_is_found_by_its_pair() {
        let (copied, own, other) = (prose(4, 400), prose(5, 400), prose(6, 400));
        let ours = course(&[("intro", &own), ("taken", &copied)]);
        let theirs = course(&[("source", &copied), ("else", &other)]);
        let pairs = ours.pairs(&theirs);
        assert_eq!(pairs.len(), 1);
        assert_eq!((&*pairs[0].ours, &*pairs[0].theirs), ("taken", "source"));
        assert!(pairs[0].marks > 50);
        assert!(course(&[("intro", &own)]).pairs(&theirs).is_empty());
    }
}
