import { formatEntityName } from "@mage-knight/shared";
import type { ClientPlayer, ClientSite, MazePath } from "../rust/types";

export const MAZE_PATHS: readonly {
  readonly path: MazePath;
  readonly label: string;
  readonly cost: number;
  readonly baseReward: string;
}[] = [
  { path: "short", label: "Short", cost: 2, baseReward: "2 Crystals (choice)" },
  { path: "medium", label: "Medium", cost: 4, baseReward: "1 Spell" },
  { path: "long", label: "Long", cost: 6, baseReward: "1 Artifact" },
];

export function formatMazePathReward(siteType: string, baseReward: string): string {
  return siteType === "labyrinth" ? `${baseReward} + 1 AA` : baseReward;
}

export interface MazePathSummaryProps {
  readonly site: Pick<ClientSite, "siteType" | "mazePaths">;
  readonly players?: readonly Pick<ClientPlayer, "id" | "hero">[];
}

export function MazePathSummary({ site, players }: MazePathSummaryProps) {
  if (site.siteType !== "maze" && site.siteType !== "labyrinth") {
    return null;
  }

  const paths = site.mazePaths;

  return (
    <ul className="maze-path-summary" style={{ listStyle: "none", padding: 0, margin: "0.35em 0 0" }}>
      {MAZE_PATHS.map(({ path, label, cost, baseReward }) => {
        const ownerId = paths?.[path];
        const owner = ownerId ? players?.find((p) => p.id === ownerId) : undefined;
        const ownerLabel = owner ? formatEntityName(owner.hero) : ownerId;
        const reward = formatMazePathReward(site.siteType, baseReward);
        return (
          <li
            key={path}
            style={{
              display: "flex",
              justifyContent: "space-between",
              gap: "0.75em",
              fontSize: "0.9em",
              opacity: ownerId ? 0.65 : 1,
            }}
          >
            <span>
              <strong>{label} ({cost})</strong>: {reward}
            </span>
            {ownerLabel && (
              <span aria-label={`${label} path conquered by ${ownerLabel}`}>
                Shield: {ownerLabel}
              </span>
            )}
          </li>
        );
      })}
    </ul>
  );
}
