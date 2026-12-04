import type { ClientGameState } from "@mage-knight/shared";

export function ClientStateTab({ state }: { state: ClientGameState }) {
  const logState = () => {
    console.log("=== CLIENT STATE (with validActions) ===", state);
    console.log("=== validActions ===", state.validActions);
  };

  const downloadState = () => {
    const formatted = JSON.stringify(state, null, 2);
    const blob = new Blob([formatted], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = `mage-knight-client-state-${Date.now()}.json`;
    link.click();
    URL.revokeObjectURL(url);
  };

  return (
    <section className="debug-panel__section">
      <h4>Client State</h4>
      <div className="debug-panel__row">
        <button type="button" onClick={logState} title="Log client state to console (includes validActions)">
          Log to Console
        </button>
        <button type="button" onClick={downloadState} title="Download client state as JSON (includes validActions)">
          Download JSON
        </button>
      </div>
    </section>
  );
}
