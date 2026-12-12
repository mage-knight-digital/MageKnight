import { capitalize } from "../components/CardInteraction/utils/colorHelpers";

/** Display name for a city of the given color, e.g. `"blue"` → `"Blue City"`. */
export function formatCityName(cityColor: string): string {
  return `${capitalize(cityColor)} City`;
}
