import { useState } from "react";
import { openUrl } from "@tauri-apps/plugin-opener";
import { maskEmail } from "../maskEmail";
import type { Setup } from "../useSetup";
import { SETUP_STEP_COUNT, StepStatus } from "../setupProgress";
import {
  DEVMODE_GUIDE,
  Guide,
  GuideSteps,
  TRUST_GUIDE,
} from "./GuideSteps";
import itunesImg from "../assets/guide/setup-itunes.svg";
import cableImg from "../assets/guide/setup-cable.svg";
import trustComputerImg from "../assets/guide/setup-trust-computer.svg";
import signinImg from "../assets/guide/setup-signin.svg";
import dropImg from "../assets/guide/setup-drop.svg";
import trust1 from "../assets/guide/trust-1.svg";
import dev1 from "../assets/guide/dev-1.svg";
import refreshImg from "../assets/guide/setup-refresh.svg";

const ITUNES_URL = "https://www.apple.com/itunes/download/win64";

const MARK: Record<StepStatus, string> = {
  done: "✓",
  current: "●",
  todo: "○",
};

type StepInfo = { title: string; text: string; image: string };

const STEPS: StepInfo[] = [
  {
    title: "Install iTunes",
    text: 'Install iTunes from Apple\'s website, not the Microsoft Store. Pick "Windows 64-bit". It adds the iPhone drivers Windows needs.',
    image: itunesImg,
  },
  {
    title: "Plug in your iPhone",
    text: "Use a cable that carries data. If the phone charges but nothing shows up, the cable is charge-only: try another cable or USB port.",
    image: cableImg,
  },
  {
    title: "Unlock and tap Trust",
    text: 'Unlock your iPhone. When it asks "Trust This Computer?", tap Trust and enter your passcode.',
    image: trustComputerImg,
  },
  {
    title: "Sign in with your Apple ID",
    text: "A free Apple ID is fine. Your password stays on this PC: it is only sent to Apple and kept in Windows Credential Manager.",
    image: signinImg,
  },
  {
    title: "Add your app",
    text: "Drag your app's .ipa file onto Home, or click the box to choose it.",
    image: dropImg,
  },
  {
    title: "Trust your Apple ID on the iPhone",
    text: "Settings → General → VPN & Device Management → your email → Trust.",
    image: trust1,
  },
  {
    title: "Turn on Developer Mode",
    text: "Settings → Privacy & Security → Developer Mode → On, then restart. The switch only appears after your first app is installed.",
    image: dev1,
  },
  {
    title: "Refresh every 7 days",
    text: "Free Apple IDs make apps stop opening after 7 days. Elvane Port reminds you; just press Refresh all on My apps with the phone plugged in. Keep Elvane Port running in the tray.",
    image: refreshImg,
  },
];

/** The whole setup as one checklist, with live ticks. */
export const SetupGuide = ({
  setup,
  loggedInAs,
  onSignIn,
  onClose,
  scroll,
}: {
  setup: Setup;
  loggedInAs: string | null;
  onSignIn: () => void;
  /** Shown as a "Close" button (in the pop-up). */
  onClose?: () => void;
  /** Limit the height and scroll (in the pop-up). */
  scroll?: boolean;
}) => {
  const [guide, setGuide] = useState<Guide | null>(null);
  const { steps, done } = setup.progress;
  const { state } = setup;

  if (guide) {
    return <GuideSteps guide={guide} onDone={() => setGuide(null)} />;
  }

  const tick = (label: string, set: (v: boolean) => void, on: boolean) =>
    on ? (
      <button onClick={() => set(false)}>Undo</button>
    ) : (
      <button onClick={() => set(true)}>{label}</button>
    );

  const actions = (i: number) => {
    switch (i) {
      case 0:
        return (
          <>
            <button onClick={() => openUrl(ITUNES_URL).catch(() => {})}>
              Open Apple's iTunes page
            </button>
            <button onClick={() => setup.refresh()}>Check again</button>
          </>
        );
      case 3:
        return state.signedIn ? null : (
          <button onClick={onSignIn}>Sign in</button>
        );
      case 5:
        return (
          <>
            <button onClick={() => setGuide(TRUST_GUIDE)}>Show me how</button>
            {tick("I did this", setup.setTrustDone, state.trustDone)}
          </>
        );
      case 6:
        return (
          <>
            <button onClick={() => setGuide(DEVMODE_GUIDE)}>Show me how</button>
            {state.devMode === null &&
              tick("I did this", setup.setDevModeDone, state.devModeDone)}
          </>
        );
      case 7:
        return tick("Got it", setup.setRefreshUnderstood, state.refreshUnderstood);
      default:
        return null;
    }
  };

  return (
    <div className={"setup-guide" + (scroll ? " scroll" : "")}>
      <h2 className="guide-title">Set up your iPhone</h2>
      <p className="setup-summary">
        {done} of {SETUP_STEP_COUNT} done
        {loggedInAs ? ` · Signed in as ${maskEmail(loggedInAs)}` : ""}
      </p>
      <ol className="setup-steps">
        {STEPS.map((s, i) => (
          <li key={s.title} className={"setup-step " + steps[i]}>
            <img className="setup-image" src={s.image} alt="" />
            <div className="setup-body">
              <p className="setup-step-title">
                <span className="setup-mark" aria-label={steps[i]}>
                  {MARK[steps[i]]}
                </span>
                {i + 1}. {s.title}
              </p>
              <p className="setup-text">{s.text}</p>
              <div className="setup-actions">{actions(i)}</div>
            </div>
          </li>
        ))}
      </ol>
      {onClose && (
        <div className="guide-buttons">
          <button onClick={onClose}>{done === SETUP_STEP_COUNT ? "Done" : "Close"}</button>
        </div>
      )}
    </div>
  );
};
