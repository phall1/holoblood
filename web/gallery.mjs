import {readFileSync, writeFileSync} from "node:fs";

const sources = {};
for (const name of ["room","graph","field","assembly"]) {
  sources[name] = readFileSync(`demo/${name}.js`, "utf8");
}
writeFileSync("site/gallery.json", JSON.stringify(sources,null,2)+"\n");
