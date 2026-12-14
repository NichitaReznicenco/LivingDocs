import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { ActionKind } from "./ActionTile";
import type { FeedAction } from "./feedActions";
import { FeedRailActions } from "./FeedRail";

const action = (kind: ActionKind, label: string): FeedAction => ({
  kind,
  caption: label,
  label,
  hints: [],
  disabled: false,
  run: () => {},
});

describe("FeedRailActions", () => {
  it("rings the icon of the kind being created with its stage, and only that one (С5ж)", () => {
    render(
      <FeedRailActions
        actions={[action("sum", "Сводка"), action("pod", "Подкаст")]}
        creating={[{ kind: "pod", stage: "generating", startedAt: null }]}
      />,
    );

    const podcast = screen.getByRole("button", { name: "Подкаст" });
    const ring = within(podcast).getByRole("progressbar", { name: "Этап создания" });
    expect(ring).toHaveAttribute("aria-valuenow", "2");
    expect(ring).toHaveAttribute("aria-valuetext", "генерация");
    expect(podcast).toHaveAttribute("aria-busy", "true");
    expect(within(screen.getByRole("button", { name: "Сводка" })).queryByRole("progressbar")).toBeNull();
  });
});
