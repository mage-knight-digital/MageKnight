/**
 * ReplayModeShell - lazy-loaded container for `?mode=replay` so ReplayLoadScreen,
 * ReplayProvider, and artifact-browser CSS never bloat normal gameplay startup.
 */

import { useCallback, useState } from "react";
import { ReplayProvider, type ArtifactData } from "../../contexts/ReplayProvider";
import { ReplayLoadScreen } from "./ReplayLoadScreen";
import { GameShell } from "../GameShell";

export interface ReplayModeShellProps {
  readonly onExitReplay: () => void;
}

export function ReplayModeShell({ onExitReplay }: ReplayModeShellProps) {
  const [replayArtifact, setReplayArtifact] = useState<ArtifactData | null>(null);
  const [replayPlayerId, setReplayPlayerId] = useState<string | null>(null);
  const [replayArtifactName, setReplayArtifactName] = useState<string | null>(null);

  const handleReplayLoad = useCallback(
    (artifact: ArtifactData, playerId: string, artifactName: string) => {
      setReplayArtifact(artifact);
      setReplayPlayerId(playerId);
      setReplayArtifactName(artifactName);
    },
    [],
  );

  if (!replayArtifact || !replayPlayerId) {
    return <ReplayLoadScreen onLoad={handleReplayLoad} onBackToMenu={onExitReplay} />;
  }

  return (
    <ReplayProvider
      artifact={replayArtifact}
      playerId={replayPlayerId}
      artifactName={replayArtifactName ?? undefined}
    >
      <GameShell />
    </ReplayProvider>
  );
}

export default ReplayModeShell;
