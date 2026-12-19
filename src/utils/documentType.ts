// Guess what kind of document a learner added, from its text, so the skills
// it yields carry the right provenance. The guess leans to "resume" (the
// lowest document tier): a school or certificate signal only wins when the
// text does not read like a resume. The learner can correct it.
import type { DocType } from '@/composables/useSkillBootstrap'

export type DocumentType = Exclude<DocType, 'self_declared'>

const RESUME = /\b(curriculum vitae|resume|résumé|work experience|employment|professional summary|objective|responsibilities|references)\b/gi
const TRANSCRIPT = /\b(transcript|report card|progress report|mark ?sheet|marks obtained|grade point|cgpa|gpa|semester|term \d|class teacher|roll no)\b/gi
const CREDENTIAL = /\b(certificate|certify|certifies|certified that|hereby|diploma|has been awarded|awarded to|in recognition)\b/gi

function hits(pattern: RegExp, text: string): number {
  return text.match(pattern)?.length ?? 0
}

export function detectDocumentType(text: string): DocumentType {
  const resume = hits(RESUME, text)
  if (resume >= 2) return 'resume'
  const transcript = hits(TRANSCRIPT, text)
  const credential = hits(CREDENTIAL, text)
  if (transcript > resume && transcript >= credential && transcript >= 2) return 'transcript'
  if (credential > resume && credential >= 2) return 'accredited_credential'
  return 'resume'
}
