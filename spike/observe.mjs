const fatal = /Failed to warm sprite sheets:|\[pixiTextureLoader\] (Failed|No sprite data|Card not found|Sheet not found)|\[useGameBoardRenderer\] (Intro|Map) render failed|Failed to load (tile texture|enemy texture|hero token|ruins token texture)|WebGL: (INVALID_|OUT_OF_MEMORY|CONTEXT_LOST)|GL_(INVALID_|OUT_OF_MEMORY|CONTEXT_LOST)|webglcontextlost|unhandledrejection/i;

export async function observe(page, result, sheets, allowed) {
  const fail = message => {
    console.error(message);
    result.errors.push(message);
  };
  page.setDefaultTimeout(90000);
  page.on("pageerror", e => fail(e.stack ?? e.message));
  page.on("crash", () => fail("Chromium renderer crashed"));
  page.on("console", msg => {
    if (fatal.test(msg.text())) fail(msg.text());
    else if (["warning","error"].includes(msg.type())) console.log(msg.type(), msg.text());
  });
  const context = page.context();
  await context.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.hostname === "127.0.0.1") return route.continue();
    fail("external: " + url);
    return route.abort("blockedbyclient");
  });
  await context.routeWebSocket(/^(?!ws:\/\/127\.0\.0\.1:18400\/ws(?:\?|$))/, socket => {
    fail("external WS: " + socket.url());
    return socket.close();
  });
  context.on("requestfailed", req => fail("requestfailed " + req.url() + " " + req.failure()?.errorText));
  context.on("response", res => {
    if (res.status() >= 400) fail("HTTP " + res.status() + " " + res.url());
  });
  context.on("request", req => {
    const path = decodeURIComponent(new URL(req.url()).pathname);
    if (!path.startsWith("/assets/")) return;
    const asset = path.slice(8);
    if (!allowed.has(asset)) fail("unallowlisted: " + asset);
    if (!result.assets.includes(asset)) result.assets.push(asset);
  });
  await page.addInitScript(files => {
    window.addEventListener("webglcontextlost", () => console.error("webglcontextlost"), true);
    window.addEventListener("unhandledrejection", e => console.error("unhandledrejection", e.reason));
    // Observe Pixi's actual worker decode completions, including sheets with equal dimensions.
    const waiting = new Set(files.map(file => "/assets/" + file));
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function (message, ...rest) {
      if (message?.id === "loadImageBitmap") {
        const path = new URL(message.data[0], location.href).pathname;
        this.addEventListener("message", ({data}) => {
          if (data.uuid === message.uuid && data.data instanceof ImageBitmap && waiting.delete(path) && !waiting.size)
            window.warmedAt = Math.round(performance.now());
        }, {once:true});
      }
      return send.call(this, message, ...rest);
    };
  }, [...new Set(Object.values(sheets).flatMap(s =>
    Array.isArray(s.parts) && s.parts.length > 0 ? s.parts.map(p => p.file) : [s.file]
  ))]);
}
