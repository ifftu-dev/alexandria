import type { NotebookWork, SavedRecallQuestion } from '@/types'
import { useLocalApi } from './useLocalApi'

export function useLearnerNotebook() {
  const { invoke } = useLocalApi()
  return {
    questions: () => invoke<SavedRecallQuestion[]>('notebook_questions'),
    work: () => invoke<NotebookWork[]>('notebook_work'),
    saveQuestion: (courseId: string, elementId: string, question: string) =>
      invoke<void>('notebook_save_question', { courseId, elementId, question }),
    reviewQuestion: (id: string, retire: boolean) =>
      invoke<void>('notebook_review_question', { id, retire }),
  }
}
