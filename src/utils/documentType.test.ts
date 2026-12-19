import { describe, expect, it } from 'vitest'
import { detectDocumentType } from './documentType'

describe('detectDocumentType', () => {
  it('reads a resume as a resume, even one that lists certifications and a GPA', () => {
    expect(detectDocumentType('Professional summary. Work experience: Acme. Certified Scrum Master. GPA 3.8')).toBe('resume')
  })

  it('reads a school report card as a transcript', () => {
    expect(detectDocumentType('Report card — Term 2. Roll No 14. Marks obtained: Mathematics 92, Science 88.')).toBe('transcript')
  })

  it('reads an award as a certificate', () => {
    expect(detectDocumentType('This is to certify that Asha Rao has been awarded this certificate in recognition of …')).toBe('accredited_credential')
  })

  it('falls back to a resume when nothing stands out', () => {
    expect(detectDocumentType('Python, SQL, Git')).toBe('resume')
    expect(detectDocumentType('')).toBe('resume')
  })
})
