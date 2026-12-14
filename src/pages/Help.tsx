import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { Modal } from "../components/Modal";
import {
  DEVMODE_GUIDE,
  Guide,
  GuideSteps,
  TRUST_GUIDE,
} from "../components/GuideSteps";
import { Diagnosis, SetupHelp } from "../components/SetupHelp";
import { SetupGuide } from "../components/SetupGuide";
import type { Setup } from "../useSetup";

const PROBLEMS: Exclude<Diagnosis, "ready">[] = [
  "driverMissing",
  "driverBroken",
  "driverStopped",
  "connecting",
  "noPhoneSeen",
  "phoneNeedsTrust",
];

export const Help = ({
  setup,
  loggedInAs,
  openAccount,
}: {
  setup: Setup;
  loggedInAs: string | null;
  openAccount: () => void;
}) => {
  const [open, setOpen] = useState<Guide | null>(null);
  const devMode = setup.state.devMode;

  return (
    <>
      <h1 className="page-title">Help</h1>

      <section className="workspace-section">
        <p className="section-label">Set up your iPhone</p>
        <SetupGuide
          setup={setup}
          loggedInAs={loggedInAs}
          onSignIn={openAccount}
        />
      </section>

      <section className="workspace-section">
        <p className="section-label">Single guides</p>
        <div className="workspace-list">
          <button
            className="workspace-list-item"
            onClick={() => setOpen(TRUST_GUIDE)}
          >
            {TRUST_GUIDE.title}
          </button>
          <button
            className="workspace-list-item"
            onClick={() => setOpen(DEVMODE_GUIDE)}
          >
            {DEVMODE_GUIDE.title}
            <span>
              {devMode === true
                ? "Already on"
                : devMode === false
                  ? "Needed"
                  : ""}
            </span>
          </button>
        </div>
      </section>

      <section className="workspace-section">
        <p className="section-label">Fix a problem</p>
        <div className="help-problems">
          {PROBLEMS.map((p) => (
            <SetupHelp key={p} diagnosis={p} />
          ))}
        </div>
      </section>

      <section className="workspace-section">
        <p className="section-label">Support</p>
        <button
          onClick={() =>
            invoke("open_log_folder").catch(() =>
              toast.error("Couldn't open the log folder."),
            )
          }
        >
          Open log folder
        </button>
      </section>

      <Modal isOpen={open !== null} close={() => setOpen(null)}>
        {open && <GuideSteps guide={open} onDone={() => setOpen(null)} />}
      </Modal>
    </>
  );
};
