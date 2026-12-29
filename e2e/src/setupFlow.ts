import { expect, type Page } from "@playwright/test";

export interface StartSoloGameOptions {
  readonly entryUrl: string;
  readonly scenarioTitle: "Wedge of Exploration" | "First Reconnaissance";
  readonly heroName: "Arythea";
}

/**
 * Drive the real accessible DOM setup screens to launch a solo game.
 */
export async function startSoloGame(
  page: Page,
  options: StartSoloGameOptions,
): Promise<void> {
  await page.goto(options.entryUrl);
  await page.getByRole("button", { name: /Solo Game/i }).click();
  await page.getByRole("button", { name: new RegExp(options.scenarioTitle, "i") }).click();
  await page.getByRole("button", { name: "Take your seats" }).click();
  await page.getByRole("button", { name: new RegExp(`^${options.heroName}\\b`, "i") }).click();
  await page.getByRole("button", { name: "Review the muster" }).click();
  await page.getByRole("button", { name: "March out" }).click();
  await expect(page.getByTestId("pixi-hex-grid")).toBeVisible();
}
