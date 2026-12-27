import { describe, expect, it } from "vitest";
import { move } from "./logic";

describe("move", () => {
  it("names the to-do it now stands before", () => {
    expect(move([1, 2, 3], 3, 0)).toEqual({ ids: [3, 1, 2], before: 1 });
    expect(move([1, 2, 3], 1, 2)).toEqual({ ids: [2, 1, 3], before: 3 });
    expect(move([1, 2, 3], 1, 3)).toEqual({ ids: [2, 3, 1], before: null });
  });
  it("is nothing where the order would not change", () => {
    expect(move([1, 2, 3], 2, 1)).toBeNull();
    expect(move([1, 2, 3], 2, 2)).toBeNull();
    expect(move([1, 2, 3], 1, -1)).toBeNull();
    expect(move([1, 2, 3], 3, 4)).toBeNull();
  });
});
