// Warning shown before a lower clipboard limit deletes history right away.

export function pruneWarning(count: number): string | null {
  if (count <= 0) return null;
  const what = count === 1 ? "1 elemento" : `${count.toLocaleString("es-AR")} elementos`;
  return `Este cambio borra ${what} del historial ahora mismo. Lo fijado se queda.`;
}
