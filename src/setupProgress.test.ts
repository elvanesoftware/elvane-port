import { describe, expect, it } from "vitest";
import { EMPTY_SETUP_STATE, setupProgress } from "./setupProgress";

describe("setupProgress", () => {
  it("starts at step 1 with nothing done", () => {
    const p = setupProgress(EMPTY_SETUP_STATE);
    expect(p.done).toBe(0);
    expect(p.steps[0]).toBe("current");
    expect(p.steps.slice(1).every((s) => s === "todo")).toBe(true);
  });

  it("counts iTunes, a device and a sign-in as 3 done", () => {
    const p = setupProgress({
      ...EMPTY_SETUP_STATE,
      itunesOk: true,
      devicePresent: true,
      signedIn: true,
    });
    expect(p.done).toBe(3);
    expect(p.steps).toEqual([
      "done",
      "done",
      "current",
      "done",
      "todo",
      "todo",
      "todo",
      "todo",
    ]);
  });

  it("ticks Developer Mode when it is on, without the manual flag", () => {
    const p = setupProgress({ ...EMPTY_SETUP_STATE, devMode: true });
    expect(p.steps[6]).toBe("done");
  });

  it("uses the manual flag only when Developer Mode is unknown", () => {
    const manual = { ...EMPTY_SETUP_STATE, devModeDone: true };
    expect(setupProgress({ ...manual, devMode: null }).steps[6]).toBe("done");
    expect(setupProgress({ ...manual, devMode: false }).steps[6]).not.toBe(
      "done",
    );
  });

  it("stays 8 of 8 when the phone is unplugged after finishing", () => {
    const p = setupProgress({ ...EMPTY_SETUP_STATE, complete: true });
    expect(p.done).toBe(8);
    expect(p.steps.includes("current")).toBe(false);
  });

  it("is finished with 8 done and no current step", () => {
    const p = setupProgress({
      itunesOk: true,
      devicePresent: true,
      deviceSelected: true,
      signedIn: true,
      hasInstalls: true,
      trustDone: true,
      devMode: true,
      devModeDone: false,
      refreshUnderstood: true,
      complete: false,
    });
    expect(p.done).toBe(8);
    expect(p.steps.includes("current")).toBe(false);
  });
});
