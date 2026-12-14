import { describe, expect, it } from "vitest";
import { maskEmail } from "./maskEmail";

describe("maskEmail", () => {
  it("keeps the first character and the domain", () => {
    expect(maskEmail("alex@example.com")).toBe("a***@example.com");
  });
  it("masks anything that is not an email", () => {
    expect(maskEmail("nonsense")).toBe("***");
  });
});