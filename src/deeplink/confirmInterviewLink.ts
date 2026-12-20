// The question asked before a link from outside the app reaches the server
// it names (an interview seat, or an opening on a Cloud other than the
// network's): which host, and whether to contact it. The deep link handler
// asks; `InterviewLinkConfirm.vue`, mounted once in `App.vue` while a profile
// is unlocked, shows it. One question at a time: a newer one answers the
// older with "no".

import { computed, shallowRef } from 'vue'

/** What the link opens, which sets the question's words. */
export type LinkKind = 'interview' | 'opportunity'

interface Question {
  host: string
  kind: LinkKind
  answer: (open: boolean) => void
}

const question = shallowRef<Question | null>(null)

/** Ask whether to open a link served from `host`. Resolves true to open. */
export function confirmInterviewLink(host: string, kind: LinkKind = 'interview'): Promise<boolean> {
  question.value?.answer(false)
  return new Promise(resolve => {
    const asked: Question = {
      host,
      kind,
      answer: (open) => {
        if (question.value === asked) question.value = null
        resolve(open)
      },
    }
    question.value = asked
  })
}

const host = computed(() => question.value?.host ?? null)
const kind = computed<LinkKind>(() => question.value?.kind ?? 'interview')

/** The host of the open question (null when none), for the dialog that shows it. */
export function useInterviewLinkConfirm() {
  function answer(open: boolean): void {
    question.value?.answer(open)
  }
  return { host, kind, answer }
}
