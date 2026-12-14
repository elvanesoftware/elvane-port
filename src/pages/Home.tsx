import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { toast } from "sonner";
import { Device, DeviceInfo } from "../Device";
import { AppCard, CatalogApp } from "../components/AppCard";
import { DropZone } from "../components/DropZone";
import { installOperation, Operation } from "../components/operations";
import { useDialog } from "../DialogContext";
import { useError } from "../ErrorContext";
import { AppError } from "../errors";
import { maskEmail } from "../maskEmail";
import { load } from "@tauri-apps/plugin-store";
import { Modal } from "../components/Modal";
import { SETUP_STEP_COUNT } from "../setupProgress";
import {
  DEVMODE_GUIDE,
  Guide,
  GuideSteps,
  TRUST_GUIDE,
} from "../components/GuideSteps";

type IpaInfo = { bundleId: string; name: string; version: string };
type Preflight = {
  conflictingCopy: string | null;
  differentAppleId: string | null;
  differentTeam: boolean;
  activeApps: number;
};
type InstallRecord = { catalogId: string | null; originalBundleId: string };

export const Home = ({
  loggedInAs,
  openAccount,
  selectedDevice,
  setSelectedDevice,
  registerRefresh,
  startOperation,
  operationOpen = false,
  setupDone,
  showSetupBar,
  openSetup,
  hideSetupBar,
  onGuideOpenChange,
}: {
  setupDone: number;
  showSetupBar: boolean;
  openSetup: () => void;
  hideSetupBar: () => void;
  onGuideOpenChange?: (open: boolean) => void;
  operationOpen?: boolean;
  loggedInAs: string | null;
  openAccount: () => void;
  selectedDevice: DeviceInfo | null;
  setSelectedDevice: (d: DeviceInfo | null) => void;
  registerRefresh: (fn?: () => void) => void;
  startOperation: (
    op: Operation,
    params: { [key: string]: any },
  ) => Promise<void>;
}) => {
  const { confirm } = useDialog();
  const { err } = useError();
  const [catalog, setCatalog] = useState<CatalogApp[]>([]);
  const [records, setRecords] = useState<InstallRecord[]>([]);
  const [busy, setBusy] = useState(false);
  const [guides, setGuides] = useState<Guide[]>([]);
  const [guideUdid, setGuideUdid] = useState<string | null>(null);

  // Tell the app while the after-install guide is up, so no other guide stacks on it.
  const guidesOpen = guides.length > 0;
  useEffect(() => {
    onGuideOpenChange?.(guidesOpen);
    return () => onGuideOpenChange?.(false);
  }, [guidesOpen, onGuideOpenChange]);

  // Mark the guides as seen only once the user dismisses them.
  const dismissGuides = useCallback(async () => {
    const udid = guideUdid;
    setGuides([]);
    setGuideUdid(null);
    if (!udid) return;
    try {
      const store = await load("data.json");
      await store.set(`guideShown.${udid}`, true);
      await store.save();
    } catch (e) {
      console.error("Couldn't save the setup guide flag", e);
    }
  }, [guideUdid]);

  // After the first successful install on a phone, show the setup guides once.
  const maybeShowGuides = useCallback(async () => {
    if (!selectedDevice) return;
    try {
      const store = await load("data.json");
      const key = `guideShown.${selectedDevice.udid}`;
      if (await store.get<boolean>(key)) return;
      const devMode = await invoke<boolean | null>(
        "developer_mode_enabled",
      ).catch(() => null);
      setGuideUdid(selectedDevice.udid);
      // Unknown (null) counts as "not on": better one extra guide than a missed one.
      setGuides(devMode === true ? [TRUST_GUIDE] : [TRUST_GUIDE, DEVMODE_GUIDE]);
    } catch (e) {
      console.error("Couldn't show the setup guide", e);
    }
  }, [selectedDevice]);

  useEffect(() => {
    invoke<CatalogApp[]>("list_catalog")
      .then(setCatalog)
      .catch((e: AppError) => err("Couldn't load the Elvane apps", e));
  }, []);

  const loadRecords = useCallback(async () => {
    if (!selectedDevice) {
      setRecords([]);
      return;
    }
    try {
      setRecords(
        await invoke<InstallRecord[]>("list_installs", {
          udid: selectedDevice.udid,
        }),
      );
    } catch {
      setRecords([]);
    }
  }, [selectedDevice]);

  useEffect(() => {
    loadRecords();
  }, [loadRecords]);

  const runInstall = useCallback(
    async (
      path: string,
      catalogId: string | null,
      allowDifferentAppleId: boolean,
    ) => {
      setBusy(true);
      try {
        await startOperation(installOperation, {
          path,
          catalogId,
          allowDifferentAppleId,
        });
        maybeShowGuides();
      } catch (e: any) {
        console.error(e?.message ?? e);
      } finally {
        setBusy(false);
        loadRecords();
      }
    },
    [startOperation, loadRecords, maybeShowGuides],
  );

  const install = useCallback(
    async (path: string, catalogId: string | null) => {
      if (!loggedInAs) {
        toast.error("Sign in with your Apple ID first.");
        openAccount();
        return;
      }
      if (!selectedDevice) {
        toast.error("Plug in and unlock your iPhone first.");
        return;
      }
      setBusy(true);
      let info: IpaInfo;
      let pre: Preflight;
      try {
        // Both checks run before anything is signed or any App ID is used.
        info = await invoke<IpaInfo>("inspect_ipa", { path });
        pre = await invoke<Preflight>("preflight_install", { path });
      } catch (e) {
        setBusy(false);
        err("Couldn't install that app", e as AppError);
        return;
      }
      setBusy(false);

      const warnings: string[] = [];
      if (pre.conflictingCopy) {
        warnings.push(
          `This will install a second, empty copy of ${info.name}. The old copy and its data stay as they are.`,
        );
      }
      if (pre.differentAppleId) {
        warnings.push(
          `${info.name} was installed with ${pre.differentAppleId}. Installing with this Apple ID makes a new, empty copy.`,
        );
      }
      if (pre.differentTeam) {
        warnings.push(
          `Your Apple ID now uses a different team than when ${info.name} was installed. Installing makes a second, empty copy.`,
        );
      }
      if (warnings.length === 0) {
        runInstall(path, catalogId, false);
        return;
      }
      confirm(
        `Install ${info.name} anyway?`,
        warnings.join(" "),
        // The user has just read what will happen, so the backend may go ahead.
        () => runInstall(path, catalogId, true),
        undefined,
        { confirm: "Install anyway", cancel: "Cancel" },
      );
    },
    [loggedInAs, selectedDevice, openAccount, err, confirm, runInstall],
  );

  const onFile = useCallback(
    (path: string) => install(path, null),
    [install],
  );

  return (
    <>
      <h1 className="page-title">Home</h1>
      {showSetupBar && (
        <div className="setup-bar">
          <span className="setup-bar-text">
            Setup {setupDone} of {SETUP_STEP_COUNT} done &mdash;
          </span>
          <button onClick={openSetup}>Continue</button>
          <button
            className="setup-bar-close"
            aria-label="Hide this bar"
            onClick={hideSetupBar}
          >
            &times;
          </button>
        </div>
      )}
      <div className="status-strip">
        <div className="status-phone">
          <Device
            selectedDevice={selectedDevice}
            setSelectedDevice={setSelectedDevice}
            registerRefresh={registerRefresh}
          />
        </div>
        <button className="account-chip" onClick={openAccount}>
          {loggedInAs ? `Signed in as ${maskEmail(loggedInAs)}` : "Sign in"}
        </button>
      </div>

      {catalog.length > 0 && (
      <section className="workspace-section">
        <p className="section-label">Elvane apps</p>
        <div className="app-list">
          {catalog.map((app) => (
            <AppCard
              key={app.id}
              app={app}
              installed={records.some((r) => r.catalogId === app.id)}
              disabled={busy}
              onInstall={(a) => install(a.ipaPath, a.id)}
            />
          ))}
        </div>
      </section>
      )}

      <section className="workspace-section">
        <p className="section-label">Your own app</p>
        <DropZone disabled={busy} onFile={onFile} />
      </section>
      <Modal
        isOpen={guides.length > 0 && !operationOpen}
        close={dismissGuides}
      >
        {guides.length > 0 && !operationOpen && (
          <GuideSteps
            key={guides[0].id}
            guide={guides[0]}
            onDone={() =>
              guides.length > 1 ? setGuides(guides.slice(1)) : dismissGuides()
            }
          />
        )}
      </Modal>
    </>
  );
};