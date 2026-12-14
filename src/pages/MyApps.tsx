import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { toast } from "sonner";
import { DeviceInfo } from "../Device";
import { Countdown } from "../components/Countdown";
import { installOperation, Operation } from "../components/operations";

type InstallRecord = {
  udid: string;
  originalBundleId: string;
  signedBundleId: string;
  name: string;
  appleId: string;
  teamId: string;
  signedAt: string;
  expiresAt: string;
  ipaCopy: string;
  catalogId: string | null;
};
type MyApp = { record: InstallRecord; expiresAt: string; installed: boolean | null };
type Limits = {
  activeApps: number | null;
  maxActiveApps: number;
  appIdsUsed: number;
  appIdsMax: number;
  nextAppIdFreeAt: string | null;
};

const slotTime = (iso: string) =>
  new Date(iso).toLocaleString("en-GB", {
    weekday: "short",
    hour: "2-digit",
    minute: "2-digit",
  });

export const MyApps = ({
  loggedInAs,
  selectedDevice,
  startOperation,
}: {
  loggedInAs: string | null;
  selectedDevice: DeviceInfo | null;
  startOperation: (
    op: Operation,
    params: { [key: string]: any },
  ) => Promise<void>;
}) => {
  const [apps, setApps] = useState<MyApp[]>([]);
  const [limits, setLimits] = useState<Limits | null>(null);
  const [blocked, setBlocked] = useState<Record<string, string | null>>({});
  const [busy, setBusy] = useState(false);
  const [refreshingAll, setRefreshingAll] = useState(false);
  // The result of the last "Refresh all", shown on the page (never silent).
  const [refreshAllResult, setRefreshAllResult] = useState<string | null>(null);

  const load = useCallback(async () => {
    const list = await invoke<MyApp[]>("my_apps").catch(() => [] as MyApp[]);
    setApps(list);
    if (loggedInAs) {
      setLimits(await invoke<Limits>("app_limits").catch(() => null));
      const reasons: Record<string, string | null> = {};
      for (const a of list) {
        // Fail closed: if the check itself fails, treat the app as blocked.
        reasons[a.record.signedBundleId] = await invoke<string | null>(
          "can_refresh_app",
          { record: a.record },
        ).catch(() => "Couldn't check which Apple ID this app was installed with.");
      }
      setBlocked(reasons);
    } else {
      setLimits(null);
      setBlocked({});
    }
  }, [loggedInAs, selectedDevice]);

  useEffect(() => {
    load();
  }, [load]);

  // A tray or background refresh finished.
  useEffect(() => {
    const unlisten = listen("installs-changed", () => load());
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [load]);

  const refresh = async (a: MyApp) => {
    if (!selectedDevice) {
      toast.error("Plug in and unlock your iPhone first.");
      return;
    }
    setBusy(true);
    try {
      // Same install flow as Home, from the stored copy, so the app keeps its data.
      await startOperation(installOperation, {
        path: a.record.ipaCopy,
        catalogId: a.record.catalogId,
        allowDifferentAppleId: false,
      });
    } catch (e) {
      console.error((e as any)?.message ?? e);
    } finally {
      setBusy(false);
      load();
    }
  };

  const refreshAll = async () => {
    setBusy(true);
    setRefreshingAll(true);
    setRefreshAllResult(null);
    try {
      // Signing in may ask for the 2-step code in this window.
      const summary = await invoke<string>("refresh_all_apps");
      setRefreshAllResult(summary || "Nothing was refreshed.");
    } catch (e) {
      setRefreshAllResult(String((e as any)?.message ?? e));
    } finally {
      setRefreshingAll(false);
      setBusy(false);
      load();
    }
  };

  return (
    <>
      <h1 className="page-title">My apps</h1>
      {apps.length > 0 && (
        <button className="primary" disabled={busy} onClick={refreshAll}>
          {refreshingAll ? "Refreshing…" : "Refresh all"}
        </button>
      )}
      {refreshAllResult && (
        <p className="quiet-note" role="status">
          {refreshAllResult}
        </p>
      )}
      {!selectedDevice && (
        <p className="quiet-note">Plug in your iPhone to check what's on it</p>
      )}
      {selectedDevice && apps.some((a) => a.installed === null) && (
        <p className="quiet-note">
          Couldn't read the iPhone. Unlock it and try again.
        </p>
      )}
      {limits && (
        <div className="limits-strip">
          {selectedDevice && limits.activeApps !== null && (
            <span>
              Apps on this iPhone {limits.activeApps} / {limits.maxActiveApps}
            </span>
          )}
          <span>
            App slots this week {limits.appIdsUsed} / {limits.appIdsMax}
          </span>
          {limits.nextAppIdFreeAt && (
            <span>Next slot frees up {slotTime(limits.nextAppIdFreeAt)}</span>
          )}
        </div>
      )}
      {apps.length === 0 ? (
        <p className="quiet-note">Apps you install will show up here.</p>
      ) : (
        <div className="app-list">
          {apps.map((a) => {
            const reason = !loggedInAs
              ? "Sign in with your Apple ID to refresh."
              : blocked[a.record.signedBundleId];
            return (
              <div className="card app-card" key={a.record.signedBundleId}>
                <div className="app-card-text">
                  <div className="app-card-name">{a.record.name}</div>
                  <div className="app-card-blurb">
                    <Countdown expiresAt={a.expiresAt} />
                    {selectedDevice && a.installed === false && " · not on this iPhone"}
                  </div>
                  {reason && <div className="app-card-blurb">{reason}</div>}
                </div>
                <button
                  className="primary"
                  disabled={busy || !!reason || !selectedDevice}
                  onClick={() => refresh(a)}
                >
                  Refresh
                </button>
              </div>
            );
          })}
        </div>
      )}
    </>
  );
};
