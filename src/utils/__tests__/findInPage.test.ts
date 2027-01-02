import { afterEach, expect, test } from 'vitest'
import { findInPage } from '@/utils/findInPage'

afterEach(() => { document.body.innerHTML = '' })
function found(html: string, query: string) {
  document.body.innerHTML = `<main>${html}</main>`
  return findInPage(document.querySelector('main')!, query).map(range => range.toString())
}

test('finds every match whatever its case, across words in bold, but never from one paragraph into the next', () => {
  expect(found('<p>Merge <b>so</b>rt</p><p>MERGE SORT</p><p>merge</p><p>sort</p>', 'merge sort')).toEqual(['Merge sort', 'MERGE SORT'])
})

test('leaves out what is not shown as text', () => {
  expect(found('<p>graph</p><script>graph</script><span aria-hidden="true">graph</span><textarea>graph</textarea>', 'graph')).toEqual(['graph'])
})

test('a space in the search matches a line break or a fixed space, and an empty one finds nothing', () => {
  expect(found('<p>binary\nsearch and binary\u00a0search</p>', 'binary search')).toHaveLength(2)
  expect(found('<p>binary search</p>', '  ')).toEqual([])
})
