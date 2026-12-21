import assert from "node:assert/strict";

export async function game(page, name, result, dir, sample, atlas) {
  const { sheets } = atlas;
  const wedge = name === "wedge";
  const button = name => page.getByRole("button", { name });
  const now = () => page.evaluate(() => Math.round(performance.now()));
  const times = result.ms = { navigation: 0 };
  const shot = label => page.screenshot({ path: dir + "/" + label + ".png" });
  const settled = selector => page.locator(selector).evaluate(async el => {
    await Promise.allSettled(el.getAnimations({ subtree: true }).filter(a =>
      a.effect.getTiming().iterations !== Infinity).map(a => a.finished));
  });
  await page.goto("http://127.0.0.1:4173/?seed=42&serverUrl=ws://127.0.0.1:18400/ws", { waitUntil: "domcontentloaded" });
  const solo = button(/Solo Game/i);
  await solo.focus();
  times.setup = await now();
  await page.waitForFunction(() => window.warmedAt);
  times.warm = await page.evaluate(() => window.warmedAt);
  if (name === "first") {
    sample("setup");
    await shot("setup");
  }
  await solo.press("Enter");
  await button(wedge ? /Wedge of Exploration/i : /First Reconnaissance/i).press("Enter");
  await button(/Take your seats/i).press("Enter");
  await button(/Arythea/i).press("Enter");
  await button(/Review the muster/i).press("Enter");
  times.launch = await now();
  await button(/March out/i).press("Enter");
  if (!wedge) {
    const rethink = button(/^rethink$/i);
    await rethink.waitFor();
    await settled(".tactic-row");
    times.tactics = await now();
    result.tactics = await cards(page, ".tactic-row__card", sheets.tactics, await shot(name + "-tactics"));
    assert.equal(result.tactics.length, 6);
    await rethink.press("Enter");
    await button(/Keep this hand/i).press("Enter");
  }
  await page.locator(".turn-plate .end-turn-seal").waitFor();
  await page.getByRole("group", { name: "Your hand" }).waitFor({ state: "attached" });
  await page.waitForFunction(() => window.__PIXI_APP__.stage.getChildByLabel("floating-hand", true)?.children.length === 5);
  times.hand = await now();
  result.hand = await page.evaluate(() => {
    const hand = window.__PIXI_APP__.stage.getChildByLabel("floating-hand", true);
    if (!hand.visible || !hand.isRenderable) throw Error("hand hidden");
    return hand.children.map(card => {
      const sprite = card.children.find(c => c.texture?.source);
      if (!card.isRenderable || !sprite.isRenderable) throw Error("hidden hand sprite");
      const { source, frame } = sprite.texture;
      if (source.resource instanceof HTMLCanvasElement && source.width === 200 && source.height === 300)
        throw Error("200x300 placeholder");
      return [source.width, source.height, frame.x, frame.y];
    });
  });
  for (const [width,height] of result.hand)
    assert.deepEqual([width,height], [sheets.basic_actions.width,sheets.basic_actions.height]);
  if (wedge) {
    assert.equal(await button(/Pick up March/i).count(), 5);
    const { col, row } = atlas.cards.basic_actions.march;
    const { cardWidth, cardHeight } = sheets.basic_actions;
    for (const [, , x, y] of result.hand)
      assert.deepEqual([x, y], [col * cardWidth, row * cardHeight]);
  }
  await settled(".turn-plate");
  await shot(name + "-hand");
  if (wedge) return;
  await page.keyboard.press("4");
  await page.getByRole("dialog", { name: "Offers" }).waitFor();
  await page.keyboard.press("e");
  await page.getByRole("button", { name: "Advanced actions", pressed: true }).waitFor();
  await settled(".offer-view__row");
  result.aa = await cards(page, ".offer-view__row .piece__face", sheets.advanced_actions, await shot(name + "-aa"));
  assert.equal(result.aa.length, 3);
  times.aa = await now();
}

// Read the actual composited screenshot, cropping out borders and shadows.
async function cards(page, selector, sheet, png) {
  const stats = await page.evaluate(async ({selector, sheet, data}) => {
    const allowedFiles = Array.isArray(sheet.parts) && sheet.parts.length > 0
      ? sheet.parts.map(p => p.file)
      : [sheet.file];
    const image = new Image();
    image.src = "data:image/png;base64," + data;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 64;
    const ctx = canvas.getContext("2d", {willReadFrequently:true});
    return Array.from(document.querySelectorAll(selector), el => {
      const { x,y,width:w,height:h } = el.getBoundingClientRect();
      const spriteSrc = el.getAttribute("data-sprite-src") ?? "";
      const canvas = el.querySelector("canvas.piece__canvas");
      const bg = getComputedStyle(el).backgroundImage;
      const usesWarmedCanvas = Boolean(canvas && canvas.width > 0 && canvas.height > 0 && allowedFiles.some(file => spriteSrc.includes("/assets/" + file)));
      const usesCssBg = allowedFiles.some(file => bg.includes("/assets/" + file));
      if (!el.checkVisibility({opacityProperty: true, visibilityProperty: true}) ||
          !el.contains(document.elementFromPoint(x+w/2, y+h/2)) ||
          (!usesWarmedCanvas && !usesCssBg) ||
          x < 0 || y < 0 || x+w > image.width+1 || y+h > image.height+1)
        throw Error("Invalid sprite: " + el.outerHTML);
      ctx.drawImage(image,x+w*.1,y+h*.1,w*.8,h*.8,0,0,64,64);
      const pixels = ctx.getImageData(0,0,64,64).data;
      return { name: el.ariaLabel, mode: usesWarmedCanvas ? "canvas" : "css", colors: new Set(new Uint32Array(pixels.buffer)).size };
    });
  }, { selector, sheet, data: png.toString("base64") });
  assert.ok(stats.length && stats.every(c => c.colors > 100), JSON.stringify(stats));
  return stats;
}
