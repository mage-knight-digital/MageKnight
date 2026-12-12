/** Display name for a city of the given color, e.g. `"blue"` → `"Blue City"`. */
export function formatCityName(cityColor: string): string {
  return `${cityColor.charAt(0).toUpperCase()}${cityColor.slice(1)} City`;
}
