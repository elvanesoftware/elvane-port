import { describe, expect, it } from "vitest";
import { friendlyError } from "./friendlyErrors";

const title = (type: string, message: string) =>
  friendlyError(type, message).title;

describe("friendlyError", () => {
  it("different Apple ID is refused with a clear title", () => {
    const r = friendlyError(
      "different_apple_id",
      "Signed in as a different Apple ID (a***@b.c). Sign in as the one this app was installed with.",
    );
    expect(r.title).toBe("Signed in as a different Apple ID");
    expect(r.details).toContain("a***@b.c");
  });

  it("team change on refresh has its own friendly text", () => {
    const r = friendlyError(
      "team_changed",
      "Your Apple ID now uses a different team, so this would make a second, empty copy. Install it from Home if you want that.",
    );
    expect(r.title).toBe("Your Apple ID now uses a different team");
    expect(r.fix).toContain("second, empty copy");
    expect(r.fix).toContain("Install it from Home");
  });

  it("busy refresh is not 'something went wrong'", () => {
    const r = friendlyError(
      "refresh_busy",
      "Another refresh is running. Wait a moment and try again.",
    );
    expect(r.title).toBe("Another refresh is running");
    expect(r.fix).toBe("Wait a moment and try again.");
  });

  it("driver advice matches the setup help (iTunes from apple.com)", () => {
    const fix = friendlyError("usbmuxd", "connection refused").fix;
    expect(fix).toContain("iTunes from Apple's website");
    expect(fix).toContain("not the Microsoft Store");
    expect(fix).not.toContain("Apple Devices");
  });

  it("developer service send failure is not blamed on sign-in helpers", () => {
    expect(
      title(
        "misc",
        "Failed to list developer app IDs\nerror sending request for url (https://developerservices2.apple.com/services/QH65B2/ios/listAppIds.action)",
      ),
    ).toBe("Couldn't reach Apple's developer service");
  });

  it("developer error that merely says account closed is not a connection failure", () => {
    expect(
      title(
        "misc",
        "Developer request failed: your developerservices2.apple.com account closed",
      ),
    ).not.toBe("Couldn't reach Apple's developer service");
  });

  it("anisette type maps to sign-in helpers", () => {    expect(title("anisette", "Failed to get anisette data for login")).toBe(
      "Can't reach Apple's sign-in helpers",
    );
  });

  it("any type with ADI text maps to sign-in helpers", () => {
    expect(title("misc", "ADI provisioning failed")).toBe(
      "Can't reach Apple's sign-in helpers",
    );
  });

  it("offline_pc_maps_to_sign_in_helpers", () => {
    for (const msg of [
      "error sending request for url (https://gsa.apple.com/grandslam)",
      "dns error: failed to lookup address information",
      "error trying to connect: dns error",
      "operation timed out",
      "Connection refused (os error 111)",
    ]) {
      const r = friendlyError("misc", msg);
      expect(r.title).toBe("Can't reach Apple's sign-in helpers");
      expect(r.fix.toLowerCase()).toContain("internet");
    }
  });

  it("unplugged phone reported as misc is not offline", () => {
    expect(title("misc", "Device disconnected")).toBe(
      "Your iPhone was disconnected",
    );
    expect(title("misc", "no established connection")).toBe(
      "Something went wrong",
    );
  });

  it("usbmuxd connection refused is not mistaken for offline", () => {
    expect(title("usbmuxd", "Failed to connect: Connection refused")).toBe(
      "Apple's iPhone driver isn't running",
    );
  });

  it("wrong password", () => {
    expect(title("auth", "Authentication failed -20101")).toBe(
      "Wrong Apple ID or password",
    );
    expect(title("auth", "Incorrect Apple ID or password")).toBe(
      "Wrong Apple ID or password",
    );
  });

  it("2fa timeout", () => {
    expect(title("auth", "2FA timed out waiting for the code")).toBe(
      "The 2-step code wasn't entered in time",
    );
  });

  it("max certificates", () => {
    expect(title("misc", "Maximum number of certificates reached")).toBe(
      "Your Apple ID has too many certificates",
    );
  });

  it("not enough app ids", () => {
    expect(title("not_enough_app_ids", "Not enough available app IDs")).toBe(
      "You've used your 10 app slots for this week",
    );
  });

  it("max apps", () => {
    expect(title("max_apps", "maximum number of installed apps")).toBe(
      "Free Apple IDs can have 3 apps on a phone",
    );
  });

  it("pairing", () => {
    for (const t of ["lockdown_pairing", "remote_pairing"]) {
      expect(title(t, "pairing failed")).toBe(
        "Your iPhone needs to trust this PC again",
      );
    }
    expect(title("device_coms_with_message", "InvalidHostID")).toBe(
      "Your iPhone needs to trust this PC again",
    );
  });

  it("friendly_error_disconnected_mid_install", () => {
    expect(title("device_coms", "Socket: broken pipe")).toBe(
      "Your iPhone was disconnected",
    );
    expect(title("usbmuxd", "device disconnected")).toBe(
      "Your iPhone was disconnected",
    );
    expect(title("device_coms_with_message", "x: NoDevice")).toBe(
      "Your iPhone was disconnected",
    );
    const fix = friendlyError("device_coms", "broken pipe").fix;
    expect(fix).toContain("Unlock");
    expect(fix).toContain("Retry");
  });

  it("usbmuxd connection refused", () => {
    expect(title("usbmuxd", "connection refused")).toBe(
      "Apple's iPhone driver isn't running",
    );
  });

  it("unknown type", () => {
    const r = friendlyError("weird", "raw text here");
    expect(r.title).toBe("Something went wrong");
    expect(r.details).toBe("raw text here");
    expect(r.fix.length).toBeGreaterThan(0);
  });

  it("every result has a fix and keeps raw details", () => {
    const r = friendlyError("auth", "bad -20101 thing");
    expect(r.fix.length).toBeGreaterThan(0);
    expect(r.details).toBe("bad -20101 thing");
  });

  it("invalid_ipa_maps_to_not_an_iphone_app", () => {
    expect(title("invalid_ipa", "not a zip archive")).toBe(
      "This file isn't an iPhone app (.ipa)",
    );
  });
});
