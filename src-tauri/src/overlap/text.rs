//! A text reduced to its letters and digits, each with its place in the
//! original, so a match found here can be shown there.

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// The writing systems of the app's languages, as far as comparing needs to
/// tell them apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    /// Latin, and every script without its own entry.
    Latin,
    /// Devanagari, Bengali, Telugu and their neighbours.
    Indic,
    Arabic,
    /// Chinese characters, and kana.
    Han,
}

impl Script {
    fn of(c: char) -> Self {
        match u32::from(c) {
            0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF => Self::Arabic,
            0x0900..=0x0DFF => Self::Indic,
            0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0x20000..=0x3FFFF => Self::Han,
            _ => Self::Latin,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Letter {
    value: char,
    paragraph: u32,
    /// Byte range of the original character in its paragraph.
    from: u32,
    to: u32,
}

/// The letters and digits of a text, in order.
#[derive(Debug, Clone, Default)]
pub struct Text {
    letters: Vec<Letter>,
}

impl Text {
    pub fn new<S: AsRef<str>>(paragraphs: &[S]) -> Self {
        let mut letters = Vec::new();
        for (paragraph, text) in paragraphs.iter().enumerate() {
            let text = text.as_ref();
            let mut units = text.char_indices().peekable();
            while let Some((from, first)) = units.next() {
                // Compose a letter with the marks that follow it, so one
                // typed in pieces equals one typed whole.
                let mut to = from + first.len_utf8();
                while let Some(&(at, mark)) = units.peek().filter(|(_, c)| is_combining_mark(*c)) {
                    to = at + mark.len_utf8();
                    units.next();
                }
                for value in text[from..to].nfkc().flat_map(char::to_lowercase) {
                    if let Some(value) = compared(value) {
                        letters.push(Letter {
                            value,
                            paragraph: paragraph as u32,
                            from: from as u32,
                            to: to as u32,
                        });
                    }
                }
            }
        }
        Self { letters }
    }

    /// The number of letters and digits.
    pub fn len(&self) -> usize {
        self.letters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    pub(super) fn at(&self, index: usize) -> char {
        self.letters[index].value
    }

    pub(super) fn script(&self, index: usize) -> Script {
        Script::of(self.at(index))
    }

    /// Where the letter is in the original: its paragraph and byte range.
    pub(super) fn place(&self, index: usize) -> (u32, u32, u32) {
        let letter = self.letters[index];
        (letter.paragraph, letter.from, letter.to)
    }

    /// The hash of the run starting at each letter. `length` gives the run
    /// its length from the script it starts in. Ends where a run no longer
    /// fits.
    pub fn grams(&self, length: impl Fn(Script) -> usize) -> Vec<u64> {
        let mut out = Vec::with_capacity(self.len());
        for start in 0..self.len() {
            let end = start + length(self.script(start));
            let Some(run) = self.letters.get(start..end) else {
                break;
            };
            out.push(hash(run.iter().map(|letter| letter.value)));
        }
        out
    }
}

/// How a letter is compared; `None` for what is not compared at all.
fn compared(c: char) -> Option<char> {
    let c = match c {
        // Urdu and Arabic keyboards write these letters with other codes.
        'ي' | 'ى' => 'ی',
        'ك' => 'ک',
        'ة' | 'ه' | 'ھ' => 'ہ',
        c => c,
    };
    // Arabic vowel marks are optional in writing.
    let optional = matches!(u32::from(c), 0x064B..=0x0652 | 0x0670);
    (c.is_alphanumeric() && !optional).then_some(c)
}

/// The same on every device and in every version: fingerprints are published.
fn hash(run: impl Iterator<Item = char>) -> u64 {
    // FNV-1a over code points, then a finaliser so that the smallest hash in
    // a window is an even choice.
    let mut h = run.fold(0xcbf2_9ce4_8422_2325_u64, |h, c| {
        (h ^ u64::from(u32::from(c))).wrapping_mul(0x0000_0100_0000_01b3)
    });
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}
