// Asks the shell's guided tour to run. The tour lives once in the app layout,
// so a page (Help) that offers a replay hands the request over rather than
// running its own copy, which would unmount when the tour moves to Home.

import { readonly, ref } from 'vue'

const requests = ref(0)

export function useTourRequest() {
  return {
    requests: readonly(requests),
    request: () => { requests.value++ },
  }
}
