import { PackageKind } from "./api";

/** How a package's kind is named wherever the window shows it in full. */
export const KIND_NAMES: Record<PackageKind, string> = {
  client: "документация заказчика",
  docs: "документация",
  code: "код",
};

/** Short enough for a row of the file tree. */
export const KIND_MARKS: Record<PackageKind, string> = { client: "заказчик", docs: "док", code: "код" };
