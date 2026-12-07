// The sealed summary also works as a text drawing on older adult devices.
export const gridSize = 6
export const paper = '□'
export const ink = '■'
export function drawingSummary(cells: boolean[]) {
  return Array.from({ length: gridSize }, (_, row) =>
    cells.slice(row * gridSize, (row + 1) * gridSize).map(on => on ? ink : paper).join(''),
  ).join('\n')
}
export function drawingCells(summary: string): string[] | null {
  if (summary.length !== gridSize * gridSize + gridSize - 1) return null
  const rows = summary.split('\n')
  return rows.length === gridSize && rows.every(row => /^[□■]{6}$/.test(row))
    ? rows.join('').split('') : null
}
