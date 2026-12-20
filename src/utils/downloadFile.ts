/**
 * Hand the web view a text file to save, the way the credential export
 * always has: a Blob behind a temporary `<a download>`. JSON unless `type`
 * says otherwise.
 */
export function downloadTextFile(name: string, text: string, type = 'application/json'): void {
  const blob = new Blob([text], { type })
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = url
  anchor.download = name
  document.body.appendChild(anchor)
  anchor.click()
  document.body.removeChild(anchor)
  URL.revokeObjectURL(url)
}
