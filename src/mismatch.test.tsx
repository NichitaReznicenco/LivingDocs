import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { Told } from "./mismatch";

describe("Told", () => {
  it("lays out bold and code and drops heading marks", () => {
    const { container } = render(<Told text={"## Итог\n**10%** в `a[0]`"} />);

    expect(container.innerHTML).toBe("Итог\n<strong>10%</strong> в <code>a[0]</code>");
  });
});
