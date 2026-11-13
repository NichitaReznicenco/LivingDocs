import assert from "node:assert/strict";
import { describe, test } from "node:test";

import { findProblems, planRenumber, rewriteReferences } from "./renumber.mjs";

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
