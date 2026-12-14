import { useEffect, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";

export const DropZone = ({
  disabled,
  onFile,
}: {
  disabled?: boolean;
  onFile: (path: string) => void;
}) => {
  const [over, setOver] = useState(false);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const p = event.payload;
        if (p.type === "enter" || p.type === "over") setOver(true);
        else if (p.type === "leave") setOver(false);
        else if (p.type === "drop") {
          setOver(false);
          if (!disabled && p.paths.length > 0) onFile(p.paths[0]);
        }
      })
      .then((fn) => {
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [disabled, onFile]);

  return (
    <button
      className={"drop-zone" + (over ? " over" : "")}
      disabled={disabled}
      onClick={async () => {
        const path = await openFileDialog({
          multiple: false,
          filters: [{ name: "iPhone apps", extensions: ["ipa"] }],
        });
        if (typeof path === "string") onFile(path);
      }}
    >
      Drop an .ipa here or click to choose
    </button>
  );
};