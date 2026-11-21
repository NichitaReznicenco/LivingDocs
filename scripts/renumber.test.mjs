import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { blockersIn, creationOrder, findProblems, numberHeading, planRenumber, rewriteReferences } from "./renumber.mjs";

const ISSUES = { width: 3 };
const ADR = { width: 4 };

describe("planRenumber", () => {
  test("placeholders continue after the highest existing number, in the given order", () => {
    const renames = planRenumber({
      ...ISSUES,
      names: ["001-first-sync.md", "013-infographic-survives-restart.md", "NNN-client-package.md", "NNN-mismatch-report.md"],
    });

    assert.deepEqual([...renames], [
      ["NNN-client-package.md", "014-client-package.md"],
      ["NNN-mismatch-report.md", "015-mismatch-report.md"],
    ]);
  });

  test("an empty folder starts at one", () => {
    const renames = planRenumber({ ...ISSUES, names: ["NNN-first.md"] });

    assert.deepEqual([...renames], [["NNN-first.md", "001-first.md"]]);
  });

  test("ADR numbers are four digits wide", () => {
    const renames = planRenumber({
      ...ADR,
      names: ["0003-code-and-sync-snapshot-in-notebook.md", "NNNN-client-docs-in-repo.md"],
    });

    assert.deepEqual([...renames], [["NNNN-client-docs-in-repo.md", "0004-client-docs-in-repo.md"]]);
  });

  test("files that are neither numbered nor placeholders are left alone", () => {
    const renames = planRenumber({ ...ISSUES, names: ["README.md", "005-x.md", "NNN-y.md"] });

    assert.deepEqual([...renames], [["NNN-y.md", "006-y.md"]]);
  });
});

describe("rewriteReferences", () => {
  const renames = new Map([["NNN-client-package.md", "014-client-package.md"]]);

  test("header links and relative paths point at the new name", () => {
    const text = "- `Blocked by: NNN-client-package.md`\n- see ../issues/NNN-client-package.md\n";

    assert.equal(
      rewriteReferences(text, renames),
      "- `Blocked by: 014-client-package.md`\n- see ../issues/014-client-package.md\n",
    );
  });

  test("a longer name that merely starts the same way is not touched", () => {
    const text = "Blocked by: NNN-client-package-ui.md, XNNN-client-package.md";

    assert.equal(rewriteReferences(text, renames), text);
  });
});

describe("creationOrder", () => {
  test("placeholders created together are numbered blockers first", () => {
    const order = creationOrder([
      { name: "NNN-ask-limited-to-sources.md", created: 100, blockedBy: [] },
      { name: "NNN-client-docs-package.md", created: 100, blockedBy: ["NNN-upload-consent.md"] },
      { name: "NNN-mismatch-report-tracer.md", created: 100, blockedBy: ["NNN-client-docs-package.md", "NNN-ask-limited-to-sources.md"] },
      { name: "NNN-upload-consent.md", created: 100, blockedBy: [] },
    ]);

    assert.deepEqual(order, [
      "NNN-ask-limited-to-sources.md",
      "NNN-upload-consent.md",
      "NNN-client-docs-package.md",
      "NNN-mismatch-report-tracer.md",
    ]);
  });

  test("without blockers the older file comes first, and files git does not know yet come last", () => {
    const order = creationOrder([
      { name: "NNN-a.md", created: Number.POSITIVE_INFINITY, blockedBy: [] },
      { name: "NNN-b.md", created: 200, blockedBy: [] },
      { name: "NNN-c.md", created: 100, blockedBy: [] },
    ]);

    assert.deepEqual(order, ["NNN-c.md", "NNN-b.md", "NNN-a.md"]);
  });

  test("a blocker that is already numbered does not hold a file back", () => {
    const order = creationOrder([
      { name: "NNN-a.md", created: 100, blockedBy: ["017-chat-layout.md"] },
      { name: "NNN-b.md", created: 200, blockedBy: [] },
    ]);

    assert.deepEqual(order, ["NNN-a.md", "NNN-b.md"]);
  });

  test("a cycle in Blocked by keeps every file", () => {
    const order = creationOrder([
      { name: "NNN-b.md", created: 100, blockedBy: ["NNN-a.md"] },
      { name: "NNN-a.md", created: 100, blockedBy: ["NNN-b.md"] },
    ]);

    assert.deepEqual(order, ["NNN-a.md", "NNN-b.md"]);
  });
});

describe("blockersIn", () => {
  test("the Blocked by line names the placeholders a ticket waits for", () => {
    const text = [
      "# NNN: Трассер",
      "",
      "Status: todo",
      "Blocked by: NNN-client-docs-package.md, NNN-ask-limited-to-sources.md, 017-chat-layout.md",
      "Touches: core/analysis",
      "",
      "В теле упомянут NNN-other.md.",
    ].join("\n");

    assert.deepEqual(blockersIn(text, 3), ["NNN-client-docs-package.md", "NNN-ask-limited-to-sources.md"]);
  });

  test("a dash means nothing blocks the ticket", () => {
    assert.deepEqual(blockersIn("Status: todo\nBlocked by: —\n", 3), []);
  });
});

describe("numberHeading", () => {
  test("the placeholder in the ticket's own heading gets its number", () => {
    assert.equal(
      numberHeading("# NNN: Отправка в блокнот\n\nВ теле NNN остаётся.\n", 3, 21),
      "# 021: Отправка в блокнот\n\nВ теле NNN остаётся.\n",
    );
  });

  test("a heading without the placeholder is left alone", () => {
    const text = "# Отчёт о несоответствиях собирается из сносок\n";

    assert.equal(numberHeading(text, 4, 5), text);
  });
});

describe("findProblems", () => {
  test("two files with one number are reported", () => {
    const problems = findProblems({ ...ISSUES, dir: "docs/issues", names: ["014-a.md", "014-b.md", "015-c.md"] });

    assert.deepEqual(problems, ["docs/issues: номер 014 у нескольких файлов: 014-a.md, 014-b.md"]);
  });

  test("a placeholder left before merge is reported", () => {
    const problems = findProblems({ ...ISSUES, dir: "docs/issues", names: ["014-a.md", "NNN-b.md"] });

    assert.deepEqual(problems, ["docs/issues: NNN-b.md без номера — запусти npm run renumber"]);
  });

  test("placeholders are allowed while the PR is a draft", () => {
    const problems = findProblems({ ...ISSUES, dir: "docs/issues", names: ["NNN-b.md"], allowPlaceholders: true });

    assert.deepEqual(problems, []);
  });

  test("a clean folder has no problems", () => {
    const problems = findProblems({ ...ADR, dir: "docs/adr", names: ["0001-a.md", "0002-b.md", "README.md"] });

    assert.deepEqual(problems, []);
  });
});
