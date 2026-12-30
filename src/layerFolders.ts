import type { FileMark } from "./api";

/** A row of «Слои»: a folder with all under it or, when not `whole`, only with the files lying right in it. */
export type LayerFolder = { path: string; whole: boolean; files: string[] };

/**
 * The fewest folders that tell the layers: one whose files are all of one layer stands for everything under it, one
 * with no folders inside stays whole whatever its files are. The files of the project's root come last, as `path` "".
 */
export function foldersOf(files: FileMark[]): LayerFolder[] {
  const rows: LayerFolder[] = [];
  const add = (path: string, whole: boolean, inside: FileMark[]) => rows.push({ path, whole, files: inside.map((file) => file.path) });

  function walk(path: string, inside: FileMark[]) {
    const own: FileMark[] = [];
    const children = new Map<string, FileMark[]>();
    for (const file of inside) {
      const slash = file.path.indexOf("/", path === "" ? 0 : path.length + 1);
      if (slash === -1) {
        own.push(file);
        continue;
      }
      const child = file.path.slice(0, slash);
      const under = children.get(child);
      if (under === undefined) children.set(child, [file]);
      else under.push(file);
    }
    const layers = new Set(inside.map(({ layer }) => layer).filter((layer) => layer !== null));
    if (path !== "" && (layers.size < 2 || children.size === 0)) {
      add(path, true, inside);
      return;
    }
    for (const [child, under] of children) walk(child, under);
    if (own.length > 0) add(path, false, own);
  }

  walk("", files);
  return rows.sort((a, b) => Number(a.path === "") - Number(b.path === "") || a.path.localeCompare(b.path));
}

/** The layer most of the files have, null when every one of them waits for a mark. */
export function mainLayer(files: FileMark[]): FileMark["layer"] {
  const counts = new Map<FileMark["layer"], number>();
  for (const { layer } of files) if (layer !== null) counts.set(layer, (counts.get(layer) ?? 0) + 1);
  return [...counts].reduce<[FileMark["layer"], number]>((most, next) => (next[1] > most[1] ? next : most), [null, 0])[0];
}
