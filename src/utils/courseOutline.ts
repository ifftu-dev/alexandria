/**
 * A pasted course outline: `# Chapter` headings and `- Lesson` items (also
 * `*`, `•` or `1.`). A plain line names a chapter until one exists, then a
 * lesson. Lessons before any heading go in an untitled first chapter.
 */
export interface OutlineChapter {
  /** Empty for the untitled chapter that holds lessons before any heading. */
  title: string
  lessons: string[]
}

/** Longest chapter or lesson title kept, in characters. */
const MAX_TITLE = 200

export function parseOutline(text: string): OutlineChapter[] {
  const chapters: OutlineChapter[] = []
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim()
    if (!line) continue
    const heading = /^#{1,6}\s*(.*)$/.exec(line)
    const item = /^(?:[-*•]|\d+[.)])(?:\s+(.*))?$/.exec(line)
    const title = (heading ? heading[1] ?? '' : item ? item[1] ?? '' : line).trim().slice(0, MAX_TITLE)
    if (!title) continue
    if (heading || (!item && chapters.length === 0)) {
      chapters.push({ title, lessons: [] })
    } else {
      if (chapters.length === 0) chapters.push({ title: '', lessons: [] })
      chapters[chapters.length - 1]!.lessons.push(title)
    }
  }
  return chapters
}
