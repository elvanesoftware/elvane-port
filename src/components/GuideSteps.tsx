import { useState } from "react";
import trust1 from "../assets/guide/trust-1.svg";
import trust2 from "../assets/guide/trust-2.svg";
import trust3 from "../assets/guide/trust-3.svg";
import trust4 from "../assets/guide/trust-4.svg";
import trust5 from "../assets/guide/trust-5.svg";
import dev1 from "../assets/guide/dev-1.svg";
import dev2 from "../assets/guide/dev-2.svg";
import dev3 from "../assets/guide/dev-3.svg";
import dev4 from "../assets/guide/dev-4.svg";
import dev5 from "../assets/guide/dev-5.svg";

export type GuideStep = { image: string; text: string };
export type Guide = { id: "trust" | "devmode"; title: string; steps: GuideStep[] };

export const TRUST_GUIDE: Guide = {
  id: "trust",
  title: "Trust your Apple ID",
  steps: [
    { image: trust1, text: "On your iPhone, open Settings and tap General." },
    { image: trust2, text: "Tap VPN & Device Management." },
    {
      image: trust3,
      text: 'Under "Developer App", tap your Apple ID email.',
    },
    { image: trust4, text: "Tap Trust." },
    { image: trust5, text: "Tap Trust again to confirm." },
  ],
};

export const DEVMODE_GUIDE: Guide = {
  id: "devmode",
  title: "Turn on Developer Mode",
  steps: [
    { image: dev1, text: "On your iPhone, open Settings and tap Privacy & Security." },
    { image: dev2, text: "Scroll down and tap Developer Mode." },
    { image: dev3, text: "Switch Developer Mode on." },
    { image: dev4, text: "Tap Restart. Your iPhone restarts." },
    {
      image: dev5,
      text: "After the restart, tap Turn On and enter your passcode.",
    },
  ],
};

/** One step per screen: a picture and one sentence, with Back / Next / Done. */
export const GuideSteps = ({
  guide,
  onDone,
}: {
  guide: Guide;
  onDone: () => void;
}) => {
  const [index, setIndex] = useState(0);
  const step = guide.steps[index];
  const last = index === guide.steps.length - 1;
  return (
    <div className="guide-steps">
      <h2 className="guide-title">{guide.title}</h2>
      <img className="guide-image" src={step.image} alt="" />
      <p className="guide-text">
        <span className="guide-count">
          Step {index + 1} of {guide.steps.length}.{" "}
        </span>
        {step.text}
      </p>
      <div className="guide-buttons">
        <button disabled={index === 0} onClick={() => setIndex(index - 1)}>
          Back
        </button>
        {last ? (
          <button onClick={onDone}>Done</button>
        ) : (
          <button onClick={() => setIndex(index + 1)}>Next</button>
        )}
      </div>
    </div>
  );
};
