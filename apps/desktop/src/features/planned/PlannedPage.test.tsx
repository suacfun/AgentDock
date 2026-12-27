import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { PlannedPage } from "./PlannedPage";

describe("PlannedPage", () => {
  it("explains that automatic updates are unavailable and exposes no fake action buttons", () => {
    render(<PlannedPage kind="updates" />);
    expect(screen.getByRole("heading", { name: "更新" })).toBeInTheDocument();
    expect(screen.getByText(/不执行自动更新/)).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });
});
