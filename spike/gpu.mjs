// Run inside the production page. Offers and tactics are CSS as of #1405.
// Reuse the hand sprite constructors and Pixi cache for a separate WebGL proof.
export function gpuFacts() {
  const { type, gl } = window.__PIXI_APP__.renderer;
  if (!gl || gl.isContextLost()) throw Error("No live WebGL renderer: " + type);
  const debug = gl.getExtension("WEBGL_debug_renderer_info");
  return {
    type, vendor: gl.getParameter(gl.VENDOR), renderer: gl.getParameter(gl.RENDERER),
    unmaskedVendor: debug && gl.getParameter(debug.UNMASKED_VENDOR_WEBGL),
    unmaskedRenderer: debug && gl.getParameter(debug.UNMASKED_RENDERER_WEBGL),
    max: gl.getParameter(gl.MAX_TEXTURE_SIZE), error: gl.getError(),
  };
}

export function drawSheet({key, sheet}) {
  const { stage, renderer } = window.__PIXI_APP__;
  const { gl } = renderer;
  const hand = stage.getChildByLabel("floating-hand", true);
  const card = hand.children[0].children.find(c => c.texture?.source);

  const texture = card.texture.constructor.from("/assets/" + sheet.file);
  if (texture?.source.width !== sheet.width || texture.source.height !== sheet.height)
    throw Error("Missing or wrong texture: " + key);
  const sprite = new card.constructor(texture);
  // Bound the readback only. The source texture uploads at its original size.
  sprite.width = sprite.height = 128;
  const target = new hand.constructor();
  target.addChild(sprite);
  const { pixels, width, height } = renderer.extract.pixels(target);
  target.destroy({ children: true });
  if (width !== 128 || height !== 128) throw Error("Wrong render target size");
  const error = gl.getError();
  const colors = new Set(new Uint32Array(pixels.buffer)).size;
  return { colors, error, lost: gl.isContextLost(), width, height };
}
