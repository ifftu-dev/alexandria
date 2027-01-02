import type { NotebookWork, RecallRating, SavedRecallQuestion, SaveQuestionRequest } from '@/types'
import { useLocalApi } from './useLocalApi'

export function useLearnerNotebook() {
  const { invoke } = useLocalApi()
  return {
    questions: () => invoke<SavedRecallQuestion[]>('notebook_questions'),
    work: () => invoke<NotebookWork[]>('notebook_work'),
    saveQuestion: (req: SaveQuestionRequest) => invoke<void>('notebook_save_question', { req }),
    reviewQuestion: (id: string, rating: RecallRating) => invoke<void>('notebook_review_question', { id, rating }),
  }
}
