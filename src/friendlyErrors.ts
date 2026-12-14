export type FriendlyError = { title: string; fix: string; details: string };

type Rule = {
  match: (type: string, message: string) => boolean;
  title: string;
  fix: string;
};

// Order matters: the first matching rule wins. Rules that look at the error
// type come before the ones that only look at the message, so a driver
// "connection refused" is never mistaken for an offline PC.
const rules: Rule[] = [
  {
    match: (t) => t === "invalid_ipa",
    title: "This file isn't an iPhone app (.ipa)",
    fix: "Choose a file that ends in .ipa. A .zip or a renamed file won't work.",
  },
  {
    match: (t) => t === "different_apple_id",
    title: "Signed in as a different Apple ID",
    fix: "Sign in as the Apple ID this app was installed with, then try again.",
  },
  {
    match: (t, m) => t === "usbmuxd" && /connection refused/i.test(m),
    title: "Apple's iPhone driver isn't running",
    fix: "Install or repair iTunes from Apple's website (not the Microsoft Store), restart your PC and try again.",
  },
  {
    match: (t) => t === "team_changed",
    title: "Your Apple ID now uses a different team",
    fix: "This would make a second, empty copy. Install it from Home if you want that.",
  },
  {
    match: (t) => t === "refresh_busy",
    title: "Another refresh is running",
    fix: "Wait a moment and try again.",
  },
  {
    match: (_t, m) => /disconnected|broken pipe|NoDevice/i.test(m),
    title: "Your iPhone was disconnected",
    fix: "Unlock your iPhone, plug it back in with the USB cable and press Retry.",
  },
  {
    match: (t, m) =>
      t.includes("pairing") ||
      /InvalidHostID|lockdown.*pairing|not paired/i.test(m),
    title: "Your iPhone needs to trust this PC again",
    fix: "Unplug your iPhone, plug it back in, unlock it and tap Trust when asked. Then try again.",
  },
  {
    match: (_t, m) =>
      (/developerservices2\.apple\.com|Failed to list developer|Developer request failed/i.test(
        m,
      )) &&
      /error sending request|connection (reset|closed|refused)|timed out/i.test(m),
    title: "Couldn't reach Apple's developer service",
    fix: "This is usually a short hiccup on Apple's side. Check that your internet works, wait a minute and try again.",
  },
  {
    match: (t, m) => t === "anisette" || /\bADI\b/.test(m),
    title: "Can't reach Apple's sign-in helpers",
    fix: "Check your internet connection and try again.",
  },
  {
    match: (t, m) =>
      t === "auth" &&
      /2fa|2-step|two-factor|verification code/i.test(m) &&
      /time|expire/i.test(m),
    title: "The 2-step code wasn't entered in time",
    fix: "Sign in again and type the 6-digit code from your iPhone as soon as it appears.",
  },
  {
    match: (t, m) => t === "auth" && /-20101|incorrect/i.test(m),
    title: "Wrong Apple ID or password",
    fix: "Check your Apple ID and password and try again. If it keeps failing, sign in at appleid.apple.com to make sure they work.",
  },
  {
    match: (_t, m) =>
      /maximum number of certificates|max(imum)? certificates/i.test(m),
    title: "Your Apple ID has too many certificates",
    fix: "Choose which old certificates to revoke when asked, then try again.",
  },
  {
    match: (t, m) =>
      t === "not_enough_app_ids" || /Not enough available app IDs/i.test(m),
    title: "You've used your 10 app slots for this week",
    fix: "Free Apple IDs can make 10 App IDs every 7 days. Wait for the oldest ones to expire, then try again.",
  },
  {
    match: (t, m) =>
      t === "max_apps" || /maximum number of installed apps/i.test(m),
    title: "Free Apple IDs can have 3 apps on a phone",
    fix: "Delete one of the apps you installed this way from your iPhone (expired ones count too), then try again.",
  },
  {
    // The PC is offline: Apple's URL bag fetch fails before any anisette call
    // and reaches us as a generic error carrying network text.
    match: (t, m) =>
      t === "misc" &&
      /error sending request|dns error|failed to lookup address|timed out|connection refused|connection (reset|closed)/i.test(
        m,
      ),
    title: "Can't reach Apple's sign-in helpers",
    fix: "Check your internet connection and try again.",
  },
];

export function friendlyError(type: string, message: string): FriendlyError {
  const details = message.replace(/^\n+/, "");
  for (const rule of rules) {
    if (rule.match(type, message)) {
      return { title: rule.title, fix: rule.fix, details };
    }
  }
  return {
    title: "Something went wrong",
    fix: "Try again. If it keeps happening, restart Elvane Port and your iPhone.",
    details,
  };
}
