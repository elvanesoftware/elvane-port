import { describe, expect, it } from "vitest";
import { countdown } from "./Countdown";

const H = 3600_000;
const now = 1_000_000_000_000;

describe("countdown", () => {
  it("shows days and hours", () => {
    expect(countdown(now + 4 * 24 * H + 3 * H, now)).toEqual({
      text: "Expires in 4 days 3 h",
      urgency: "ok",
    });
  });
  it("is amber under 2 days and red under 1 day", () => {
    expect(countdown(now + 30 * H, now).urgency).toBe("soon");
    expect(countdown(now + 5 * H + 20 * 60_000, now)).toEqual({
      text: "Expires in 5 h 20 min",
      urgency: "urgent",
    });
  });
  it("says Expired after the date", () => {
    expect(countdown(now - 1, now)).toEqual({ text: "Expired", urgency: "expired" });
  });
});
