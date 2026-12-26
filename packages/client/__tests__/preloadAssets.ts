import { plugin } from "bun";
import { basename } from "node:path";

plugin({
  name: "static-image-assets",
  setup(build) {
    build.onLoad({ filter: /\.(webp|png)$/ }, (args) => ({
      contents: `export default ${JSON.stringify(`/__test_assets__/${basename(args.path)}`)};`,
      loader: "js",
    }));
  },
});
