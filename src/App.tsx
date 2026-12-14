import { useCallback, useEffect, useRef, useState } from "react";
import "./theme.css";
import "./App.css";
import { AppleID } from "./AppleID";
import { DeviceInfo } from "./Device";
import { invoke } from "@tauri-apps/api/core";
import {
  Operation,
  OperationState,
  OperationUpdate,
} from "./components/operations";
import { listen } from "@tauri-apps/api/event";
import OperationView from "./components/OperationView";
import { toast } from "sonner";
import { Modal } from "./components/Modal";
import { MigrateDialog } from "./components/MigrateDialog";
import { Certificates } from "./pages/Certificates";
import { AppIds } from "./pages/AppIds";
import { Settings } from "./pages/Settings";
import { getVersion } from "@tauri-apps/api/app";
import { Home } from "./pages/Home";
import { Help } from "./pages/Help";
import { About } from "./pages/About";
import { MyApps } from "./pages/MyApps";
import { useTranslation } from "react-i18next";
import { usePlatform } from "./PlatformContext";
import { SetupGuide } from "./components/SetupGuide";
import { SETUP_STEP_COUNT } from "./setupProgress";
import { useSetup } from "./useSetup";

const logo = "/elvane-port.png";

type Page = "home" | "apps" | "help" | "settings" | "about";
const NAV: { id: Page; label: string }[] = [
  { id: "home", label: "Home" },
  { id: "apps", label: "My apps" },
  { id: "help", label: "Help" },
  { id: "settings", label: "Settings" },
  { id: "about", label: "About" },
];

function App() {
  const { t } = useTranslation();

  const [operationState, setOperationState] = useState<OperationState | null>(
    null,
  );
  const [loggedInAs, setLoggedInAs] = useState<string | null>(null);
  const [selectedDevice, setSelectedDevice] = useState<DeviceInfo | null>(null);
  const [openModal, setOpenModal] = useState<
    null | "certificates" | "appids"
  >(null);
  const [page, setPage] = useState<Page>("home");
  const [accountOpen, setAccountOpen] = useState(false);
  const [version, setVersion] = useState<string>("");
  // Bumped after an import so the saved Apple IDs list reloads.
  const [idsVersion, setIdsVersion] = useState(0);
  // The "Set up your iPhone" pop-up, and which other pop-ups are up right now.
  const [setupOpen, setSetupOpen] = useState(false);
  const [migrateBusy, setMigrateBusy] = useState(true);
  const [homeGuideOpen, setHomeGuideOpen] = useState(false);
  const setup = useSetup(loggedInAs, selectedDevice, setupOpen || page === "help",
    operationState !== null,
  );
  const otherModalOpen =
    operationState !== null ||
    openModal !== null ||
    accountOpen ||
    migrateBusy ||
    homeGuideOpen;

  // First launch: open the guide once, but never on top of another pop-up.
  useEffect(() => {
    if (!setup.seen && !setupOpen && !otherModalOpen) setSetupOpen(true);
  }, [setup.seen, setupOpen, otherModalOpen]);

  const closeSetup = () => {
    setSetupOpen(false);
    setup.markSeen();
  };
  const signInFromSetup = () => {
    closeSetup();
    setAccountOpen(true);
  };

  const refreshDevicesRef = useRef<(() => void) | null>(null);
  const registerRefresh = useCallback((fn?: () => void) => {
    refreshDevicesRef.current = fn ?? null;
  }, []);

  const [noKeyringAvailable, setNoKeyringAvailable] = useState<boolean>(false);
  const { platform } = usePlatform();

  const checkKeyring = useCallback(async () => {
    try {
      let available = await invoke<boolean>("keyring_available");
      setNoKeyringAvailable(!available);
    } catch (e) {
      console.error("Unable to check keyring availability:", e);
      setNoKeyringAvailable(true);
    }
  }, []);

  useEffect(() => {
    checkKeyring();
  }, [checkKeyring]);

  // The tray asks to sign in when "Refresh all" finds no Apple ID.
  useEffect(() => {
    const unlisten = listen("open-apple-id", () => setAccountOpen(true));
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    const fetchVersion = async () => {
      const version = await getVersion();
      setVersion(version);
    };
    fetchVersion();
  }, []);

  const shortcutLabel = useCallback(
    (mac: string, windows: string, linux?: string) => {
      if (platform === "mac") return mac;
      if (platform === "linux") return linux ?? windows;
      return windows;
    },
    [platform],
  );

  const startOperation = useCallback(
    async (
      operation: Operation,
      params: { [key: string]: any },
    ): Promise<void> => {
      setOperationState({
        current: operation,
        started: [],
        failed: [],
        completed: [],
      });
      return new Promise<void>(async (resolve, reject) => {
        const unlistenFn = await listen<OperationUpdate>(
          "operation_" + operation.id,
          (event) => {
            setOperationState((old) => {
              if (old == null) return null;
              if (event.payload.updateType === "started") {
                return {
                  ...old,
                  started: [...old.started, event.payload.stepId],
                };
              } else if (event.payload.updateType === "finished") {
                return {
                  ...old,
                  completed: [...old.completed, event.payload.stepId],
                };
              } else if (event.payload.updateType === "failed") {
                return {
                  ...old,
                  failed: [
                    ...old.failed,
                    {
                      stepId: event.payload.stepId,
                      extraDetails: event.payload.extraDetails,
                    },
                  ],
                };
              }
              return old;
            });
          },
        );
        try {
          await invoke(operation.command ?? operation.id + "_operation", params);
          unlistenFn();
          resolve();
        } catch (e) {
          unlistenFn();
          reject(e);
        }
      });
    },
    [setOperationState],
  );

  const ensuredLoggedIn = useCallback((): boolean => {
    if (loggedInAs) return true;
    toast.error(t("app.must_be_logged_in"));
    return false;
  }, [loggedInAs, t]);

  const ensureSelectedDevice = useCallback((): boolean => {
    if (selectedDevice) return true;
    toast.error(t("app.must_select_device"));
    return false;
  }, [selectedDevice, t]);

  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (event.key === undefined) return;
      const key = event.key.toLowerCase();
      const primaryPressed = platform === "mac" ? event.metaKey : event.ctrlKey;
      if (!primaryPressed) return;

      if (event.shiftKey && key === "c") {
        event.preventDefault();
        if (!ensuredLoggedIn()) return;
        setOpenModal("certificates");
      } else if (event.shiftKey && key === "a") {
        event.preventDefault();
        if (!ensuredLoggedIn()) return;
        setOpenModal("appids");
      } else if (!event.shiftKey && key === "r") {
        event.preventDefault();
        refreshDevicesRef.current?.();
      }
    };

    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [platform, ensuredLoggedIn]);

  return (
    <main className="shell">
      <nav className="nav">
        <div className="nav-brand">
          <img src={logo} alt={t("app.logo_alt")} />
          <span>Elvane Port</span>
        </div>
        {NAV.map((item) => (
          <button
            key={item.id}
            className={"nav-item" + (page === item.id ? " active" : "")}
            onClick={() => setPage(item.id)}
          >
            {item.label}
          </button>
        ))}
        <div className="nav-spacer" />
        <span className="nav-version">
          {t("version")} {version}
        </span>
      </nav>
      <section className="page">
        {page === "home" && (
          <Home
            loggedInAs={loggedInAs}
            openAccount={() => setAccountOpen(true)}
            selectedDevice={selectedDevice}
            setSelectedDevice={setSelectedDevice}
            registerRefresh={registerRefresh}
            startOperation={startOperation}
            operationOpen={operationState !== null}
            setupDone={setup.progress.done}
            showSetupBar={
              !setup.barHidden && setup.progress.done < SETUP_STEP_COUNT
            }
            openSetup={() => setSetupOpen(true)}
            hideSetupBar={setup.hideBar}
            onGuideOpenChange={setHomeGuideOpen}
          />
        )}
        {page === "apps" && (
          <MyApps
            loggedInAs={loggedInAs}
            selectedDevice={selectedDevice}
            startOperation={startOperation}
          />
        )}
        {page === "help" && (
          <Help
            setup={setup}
            loggedInAs={loggedInAs}
            openAccount={() => setAccountOpen(true)}
          />
        )}
        {page === "about" && <About />}
        {page === "settings" && (
          <>
            <h1 className="page-title">Settings</h1>
            <section className="workspace-section">
              <p className="section-label">{t("app.section_management")}</p>
              <div className="workspace-list">
                <button
                  className="workspace-list-item"
                  onClick={() => {
                    if (!ensuredLoggedIn()) return;
                    setOpenModal("certificates");
                  }}
                >
                  {t("app.certificates")}{" "}
                  <span aria-hidden="true">
                    {shortcutLabel("⌘⇧C", "Ctrl+Shift+C")}
                  </span>
                </button>
                <button
                  className="workspace-list-item"
                  onClick={() => {
                    if (!ensuredLoggedIn()) return;
                    setOpenModal("appids");
                  }}
                >
                  {t("app.app_ids")}{" "}
                  <span aria-hidden="true">
                    {shortcutLabel("⌘⇧A", "Ctrl+Shift+A")}
                  </span>
                </button>
              </div>
            </section>
            <section className="workspace-section">
              <div className="glass-card settings-panel">
                <Settings
                  ensureSelectedDevice={ensureSelectedDevice}
                  setSelectedDevice={setSelectedDevice}
                  platform={platform}
                  shortcutLabel={shortcutLabel}
                  checkKeyring={checkKeyring}
                />
              </div>
            </section>
          </>
        )}
      </section>
      <MigrateDialog
        onImported={() => setIdsVersion((v) => v + 1)}
        onBusyChange={setMigrateBusy}
      />
      <AppleID
        key={idsVersion}
        loggedInAs={loggedInAs}
        setLoggedInAs={setLoggedInAs}
        noKeyringAvailable={noKeyringAvailable}
        showForm={accountOpen}
        closeForm={() => setAccountOpen(false)}
      />
      {operationState && (
        <OperationView
          operationState={operationState}
          closeMenu={() => setOperationState(null)}
        />
      )}
      <Modal isOpen={setupOpen} close={closeSetup}>
        {setupOpen && (
          <SetupGuide
            scroll
            setup={setup}
            loggedInAs={loggedInAs}
            onSignIn={signInFromSetup}
            onClose={closeSetup}
          />
        )}
      </Modal>
      <Modal
        isOpen={openModal === "certificates"}
        close={() => setOpenModal(null)}
      >
        <Certificates />
      </Modal>
      <Modal isOpen={openModal === "appids"} close={() => setOpenModal(null)}>
        <AppIds />
      </Modal>
    </main>
  );
}

export default App;