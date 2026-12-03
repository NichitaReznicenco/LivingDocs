import { Layer, MismatchKind, PackageKind, SourceKind } from "./api";

/** How a package's kind is named wherever the window shows it in full. */
export const KIND_NAMES: Record<PackageKind, string> = {
  client: "документация заказчика",
  docs: "документация",
  code: "код",
};

/** The same for whatever a footnote or an opened file may come from, the mismatch report included. */
export const SOURCE_NAMES: Record<SourceKind, string> = { ...KIND_NAMES, report: "отчёт о несоответствиях" };

/** Short enough for a row of the file tree. */
export const KIND_MARKS: Record<PackageKind, string> = { client: "заказчик", docs: "док", code: "код" };

export const LAYER_NAMES: Record<Layer, string> = {
  client: "документация заказчика",
  tech_docs: "техническая документация",
  code: "код",
};

/** Why a pair was not checked: "нет кода". */
export const LAYER_MISSING: Record<Layer, string> = {
  client: "нет документации заказчика",
  tech_docs: "нет технической документации",
  code: "нет кода",
};

/** The labels the analysis asks the notebook to start an item with, as the glossary words the kinds. */
export const MISMATCH_KIND_NAMES: Record<MismatchKind, string> = {
  contradiction: "Слои говорят разное",
  unimplemented: "Требование без реализации",
  unrequested: "Реализация без требования",
  out_of_scope: "Сделано вне рамок",
};

export const UNKNOWN_MISMATCH_KIND = "не определён";
