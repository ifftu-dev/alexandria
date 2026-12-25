/**
 * Short codes that tell unnamed learners apart: the end of each address, four
 * characters long, or as many more as it takes to be unique in the list.
 */
export function learnerCodes(dids: readonly string[]): Map<string, string> {
  const unique = [...new Set(dids)]
  const codes = new Map<string, string>()
  for (const did of unique) {
    let length = 4
    while (length < did.length && unique.some(other => other !== did && other.endsWith(did.slice(-length)))) length += 1
    codes.set(did, did.slice(-length))
  }
  return codes
}
