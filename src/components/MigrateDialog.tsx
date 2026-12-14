import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emit, listen } from "@tauri-apps/api/event";
import { load } from "@tauri-apps/plugin-store";
import { Modal } from "./Modal";
import { maskEmail } from "../maskEmail";

const ASKED_KEY = "migrate.asked";

async function markAsked() {
  const store = await load("data.json");
  await store.set(ASKED_KEY, true);
  await store.save();
}

/** Asked once, on first launch, when an iloader sign-in is found on this PC. */
export const MigrateDialog = ({
  onImported,
  onBusyChange,
}: {
  onImported: () => void;
  onBusyChange?: (busy: boolean) => void;
}) => {
  const [emails, setEmails] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  // Asked in the middle of a sign-in; the sign-in waits for the answer.
  const [offer, setOffer] = useState(false);
  // True until the first-launch look for an old sign-in has finished.
  const [checking, setChecking] = useState(true);

  // Tell the app while a pop-up from here is (or may soon be) open.
  useEffect(() => {
    onBusyChange?.(checking || offer || emails.length > 0);
  }, [checking, offer, emails, onBusyChange]);

  useEffect(() => {
    const unlisten = listen("migrate-offer", () => setOffer(true));
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  const answerOffer = async (reuse: boolean) => {
    setOffer(false);
    await emit("migrate-answer", reuse ? "reuse" : "fresh");
  };

  useEffect(() => {
    (async () => {
      try {
        const store = await load("data.json");
        if (await store.get<boolean>(ASKED_KEY)) return;
        const found = await invoke<string[]>("existing_signin_found");
        setEmails(found);
      } catch (e) {
        console.error("Couldn't look for an existing sign-in", e);
      } finally {
        setChecking(false);
      }
    })();
  }, []);

  const finish = async () => {
    try {
      await markAsked();
    } catch (e) {
      console.error("Couldn't save the answer", e);
    }
    setEmails([]);
  };

  const reuse = async () => {
    setBusy(true);
    setFailed(false);
    try {
      for (const email of emails) {
        await invoke("import_existing_signin", { email });
      }
      onImported();
      await finish();
    } catch (e) {
      console.error("Couldn't reuse the sign-in", e);
      setFailed(true);
    }
    setBusy(false);
  };

  const copy =
    "We found your iloader sign-in on this PC. Reuse it? Your apps keep working and you won't hit the certificate limit.";

  return (
    <>
    <Modal isOpen={offer} hideClose sizeFit zIndex={2000}>
      <h2>Reuse your sign-in?</h2>
      <p>{copy}</p>
      <div className="guide-buttons">
        <button className="primary" onClick={() => answerOffer(true)}>
          Reuse
        </button>
        <button onClick={() => answerOffer(false)}>Start fresh</button>
      </div>
    </Modal>
    <Modal isOpen={emails.length > 0} hideClose sizeFit>
      <h2>Reuse your sign-in?</h2>
      <p>
        We found your iloader sign-in on this PC. Reuse it? Your apps keep
        working and you won&apos;t hit the certificate limit.
      </p>
      <ul>
        {emails.map((email) => (
          <li key={email}>{maskEmail(email)}</li>
        ))}
      </ul>
      {failed && (
        <p>Couldn&apos;t copy it. You can try again or start fresh.</p>
      )}
      <div className="guide-buttons">
        <button className="primary" disabled={busy} onClick={reuse}>
          Reuse
        </button>
        <button disabled={busy} onClick={finish}>
          Start fresh
        </button>
      </div>
    </Modal>
    </>
  );
};
