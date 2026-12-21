import { realpath } from "node:fs/promises";
import { resolve, sep } from "node:path";

const { ASSET_ROOT, CLIENT_PORT = "4173", OMIT_ASSET } = process.env;
if (!ASSET_ROOT) throw new Error("ASSET_ROOT must point to the local asset directory");
const assets = await realpath(ASSET_ROOT);
const dist = await realpath(resolve(import.meta.dir, "../packages/client/dist"));
const index = () => new Response(Bun.file(resolve(dist, "index.html")));
const missing = () => new Response("Not found", { status: 404 });
const forbidden = () => new Response("Forbidden", { status: 403 });

async function serveFile(req: Request, root: string, prefix: string) {
  const path = new URL(req.url).pathname;
  if (!path.startsWith(prefix)) return forbidden();
  let name: string;
  try {
    name = decodeURIComponent(path.slice(prefix.length));
  } catch {
    return forbidden();
  }
  if (name.includes("\\") || name.includes("\0") ||
      name.split("/").some(part => !part || part === "." || part === "..")) return forbidden();
  if (root === assets && name === OMIT_ASSET) return missing();
  if (root === dist && name === "index.html") return missing();
  const candidate = resolve(root, name);
  if (!candidate.startsWith(root + sep)) return forbidden();
  const target = await realpath(candidate).catch(() => null);
  if (!target) return missing();
  if (!target.startsWith(root + sep)) return forbidden();
  const file = Bun.file(target);
  if (!(await file.exists())) return missing();
  if (root === assets) {
    const cacheControl = name === "atlas.json" ? "no-cache" : "public, max-age=604800";
    return new Response(file, { headers: { "Cache-Control": cacheControl } });
  }
  return new Response(file);
}

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: Number(CLIENT_PORT),
  development: false,
  routes: {
    "/": index,
    "/game/:gameId": index,
    "/game/:gameId/": index,
    // Bun matches the raw route before normalizing dot segments in req.url.
    "/assets/*": req => serveFile(req, assets, "/assets/"),
  },
  fetch: req => serveFile(req, dist, "/"),
});
console.log(`Serving ${dist} and ${assets} at ${server.url}`);
