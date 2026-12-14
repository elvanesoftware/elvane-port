import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { DeviceInfo } from "./Device";
import { Diagnosis } from "./components/SetupHelp";
import { useStore } from "./StoreContext";
import {
  EMPTY_SETUP_STATE,
  SETUP_STEP_COUNT,
  setupProgress,
  SetupState,
} from "./setupProgress";

const DRIVER_PROBLEMS: Diagnosis[] = [
  "driverMissing",
  "driverBroken",
  "driverStopped",
];

/**
 * Live state for the "Set up your iPhone" guide: what the PC and phone report,
 * plus the few steps the user ticks themself (kept in the store).
 * While `active` (and no operation is running) it re-checks every few seconds.
 */
export function useSetup(
  loggedInAs: string | null,
  selectedDevice: DeviceInfo | null,
  active: boolean,
  operationRunning: boolean,
) {
  const [seen, setSeen] = useStore<boolean>("setup.seen", false);
  const [barHidden, setBarHidden] = useStore<boolean>("setup.barHidden", false);
  const [trustDone, setTrustDone] = useStore<boolean>("setup.trustDone", false);
  const [devModeDone, setDevModeDone] = useStore<boolean>(
    "setup.devModeDone",
    false,
  );
  const [refreshUnderstood, setRefreshUnderstood] = useStore<boolean>(
    "setup.refreshUnderstood",
    false,
  );
  // Last known answers, kept for when the phone is unplugged.
  const [hadInstalls, setHadInstalls] = useStore<boolean>(
    "setup.hadInstalls",
    false,
  );
  const [devModeOn, setDevModeOn] = useStore<boolean>("setup.devModeOn", false);
  const [complete, setComplete] = useStore<boolean>("setup.complete", false);

  const [itunesOk, setItunesOk] = useState(false);
  const [devicePresent, setDevicePresent] = useState(false);
  const [hasInstalls, setHasInstalls] = useState(false);
  const [devMode, setDevMode] = useState<boolean | null>(null);

  const udid = selectedDevice?.udid ?? null;
  const inFlight = useRef(false);

  const refresh = useCallback(async () => {
    if (operationRunning || inFlight.current) return;
    inFlight.current = true;
    try {
      try {
        const d = await invoke<Diagnosis>("pc_check", { phoneSeenPolls: 0 });
        const ok = !DRIVER_PROBLEMS.includes(d);
        setItunesOk(ok);
        if (ok) {
          // Any entry counts: a phone that is not trusted yet is still plugged in.
          const results = await invoke<unknown[]>("list_devices");
          setDevicePresent(results.length > 0);
        } else {
          setDevicePresent(false);
        }
      } catch {
        /* keep the last answer */
      }
      if (udid) {
        const [installs, dev] = await Promise.all([
          invoke<unknown[]>("list_installs", { udid }).catch(() => null),
          invoke<boolean | null>("developer_mode_enabled").catch(() => null),
        ]);
        if (installs !== null) {
          setHasInstalls(installs.length > 0);
          if (installs.length > 0) setHadInstalls(true);
        }
        setDevMode(dev);
        if (dev === true) setDevModeOn(true);
      } else {
        setHasInstalls(false);
        setDevMode(null);
      }
    } finally {
      inFlight.current = false;
    }
  }, [udid, operationRunning, setHadInstalls, setDevModeOn]);

  // Check again when the phone, the account or an operation changes, and
  // whenever the guide or Help becomes visible.
  useEffect(() => {
    refresh();
  }, [refresh, loggedInAs, active]);

  useEffect(() => {
    if (!active || operationRunning) return;
    const timer = setInterval(() => {
      if (!document.hidden) refresh();
    }, 5000);
    return () => clearInterval(timer);
  }, [active, operationRunning, refresh]);

  const state: SetupState = useMemo(
    () => ({
      ...EMPTY_SETUP_STATE,
      itunesOk,
      devicePresent,
      deviceSelected: selectedDevice !== null,
      signedIn: loggedInAs !== null,
      hasInstalls: hasInstalls || hadInstalls,
      trustDone,
      devMode: devMode === null && devModeOn ? true : devMode,
      devModeDone,
      refreshUnderstood,
      complete,
    }),
    [
      itunesOk,
      devicePresent,
      selectedDevice,
      loggedInAs,
      hasInstalls,
      hadInstalls,
      trustDone,
      devMode,
      devModeOn,
      devModeDone,
      refreshUnderstood,
      complete,
    ],
  );
  const progress = useMemo(() => setupProgress(state), [state]);

  // Once everything has been done, it stays done (the bar never comes back).
  useEffect(() => {
    if (!complete && progress.done === SETUP_STEP_COUNT) setComplete(true);
  }, [complete, progress.done, setComplete]);

  return {
    state,
    progress,
    refresh,
    seen,
    markSeen: () => setSeen(true),
    barHidden,
    hideBar: () => setBarHidden(true),
    setTrustDone,
    setDevModeDone,
    setRefreshUnderstood,
  };
}

export type Setup = ReturnType<typeof useSetup>;
