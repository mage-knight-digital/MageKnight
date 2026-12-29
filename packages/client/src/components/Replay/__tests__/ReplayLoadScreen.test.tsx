import { describe, expect, it } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { buildMainMenuHref, ReplayLoadScreen } from "../ReplayLoadScreen";

describe("ReplayLoadScreen war-table archive & Main Menu navigation (Wave 1)", () => {
  it("strips mode=replay while preserving other query parameters in buildMainMenuHref", () => {
    expect(buildMainMenuHref("?mode=replay")).toBe("/");
    expect(buildMainMenuHref("?serverUrl=ws%3A%2F%2Flocalhost%3A3031%2Fws&mode=replay")).toBe(
      "/?serverUrl=ws%3A%2F%2Flocalhost%3A3031%2Fws",
    );
    expect(buildMainMenuHref("")).toBe("/");
  });

  it("renders a Main Menu button when onBackToMenu is provided", () => {
    const html = renderToStaticMarkup(
      <ReplayLoadScreen onLoad={() => {}} onBackToMenu={() => {}} />,
    );

    expect(html).toContain("Replay Viewer");
    expect(html).toContain("<button");
    expect(html).toContain("replay-load-screen__back-button");
    expect(html).toContain("Main Menu");
    expect(html).toContain("Choose artifact JSON");
  });

  it("renders a Main Menu fallback link when onBackToMenu is omitted", () => {
    const html = renderToStaticMarkup(<ReplayLoadScreen onLoad={() => {}} />);

    expect(html).toContain("<a");
    expect(html).toContain("replay-load-screen__back-button");
    expect(html).toContain("Main Menu");
  });
});
