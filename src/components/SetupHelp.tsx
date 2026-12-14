import { openUrl } from "@tauri-apps/plugin-opener";

export type Diagnosis =
  | "ready"
  | "driverMissing"
  | "driverStopped"
  | "driverBroken"
  | "connecting"
  | "noPhoneSeen"
  | "phoneNeedsTrust";

const ITUNES_URL = "https://www.apple.com/itunes/download/win64";

const TEXT: Record<Exclude<Diagnosis, "ready">, string> = {
  driverMissing:
    "Install iTunes from Apple's website (not the Microsoft Store). Pick 'Windows 64-bit'.",
  driverBroken:
    "Install iTunes from Apple's website (not the Microsoft Store). Pick 'Windows 64-bit'.",
  driverStopped:
    "Apple's iPhone service is stopped. Restart your PC or reinstall iTunes.",
  connecting: "Your iPhone is connecting...",
  noPhoneSeen:
    "Plug your iPhone in with a cable. If it charges but doesn't show up here, the cable is charge-only: try another cable or USB port.",
  phoneNeedsTrust: "Unlock your iPhone and tap Trust, then enter your passcode.",
};

export const SetupHelp = ({
  diagnosis,
  onCheckAgain,
}: {
  diagnosis: Diagnosis;
  onCheckAgain?: () => void;
}) => {
  if (diagnosis === "ready") return null;
  const needsItunes =
    diagnosis === "driverMissing" || diagnosis === "driverBroken";
  return (
    <div className="card setup-help" role="status">
      <p style={{ margin: 0 }}>{TEXT[diagnosis]}</p>
      {needsItunes && (
        <div style={{ display: "flex", gap: "0.5rem", marginTop: "0.75rem" }}>
          <button onClick={() => openUrl(ITUNES_URL).catch(() => {})}>
            Open Apple's iTunes page
          </button>
          <button onClick={onCheckAgain}>Check again</button>
        </div>
      )}
    </div>
  );
};
