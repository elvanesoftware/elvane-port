import React, { createContext, useContext, useState } from "react";
import { Modal } from "./components/Modal";
import "./ErrorContext.css";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { AppError } from "./errors";
import { friendlyError } from "./friendlyErrors";

export const ErrorContext = createContext<{
  err: (msg: string, err: AppError) => string;
}>({ err: () => "" });

export const ErrorProvider: React.FC<{ children: React.ReactNode }> = ({
  children,
}) => {
  const { t } = useTranslation();
  const [msg, setMsg] = useState<string | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [moreDetailsOpen, setMoreDetailsOpen] = useState<boolean>(false);

  const friendly = error ? friendlyError(error.type, error.message) : null;

  return (
    <ErrorContext.Provider
      value={{
        err: (msg: string, err: AppError) => {
          console.log(err);
          setMsg(msg);
          setError(err);
          setMoreDetailsOpen(false);
          return msg;
        },
      }}
    >
      <Modal
        zIndex={999999999}
        isOpen={error !== null || msg !== null}
        close={() => {
          setError(null);
          setMsg(null);
          setMoreDetailsOpen(false);
        }}
      >
        <div className="error-outer">
          <div className="error-header">
            <h2>{friendly ? friendly.title : (msg ?? t("error.unknown"))}</h2>
            <button
              onClick={() => {
                navigator.clipboard.writeText(
                  "```\n" +
                    (friendly?.details ?? t("common.no_error")) +
                    "\n```",
                );
                toast.success(t("common.copied_success"));
              }}
            >
              {t("common.copy_to_clipboard")}
            </button>
          </div>
          {msg && friendly && <p className="error-action">{msg}</p>}
          {friendly && <p className="error-fix">{friendly.fix}</p>}
          {friendly && (
            <p
              className="error-more-details"
              role="button"
              tabIndex={0}
              onClick={() => setMoreDetailsOpen(!moreDetailsOpen)}
            >
              {t("common.more_details")} {moreDetailsOpen ? "▲" : "▼"}
            </p>
          )}
          {friendly && moreDetailsOpen && (
            <pre className="error-inner error-details">{friendly.details}</pre>
          )}

          <button
            onClick={() => {
              setError(null);
              setMsg(null);
              setMoreDetailsOpen(false);
            }}
          >
            {t("common.dismiss")}
          </button>
        </div>
      </Modal>
      {children}
    </ErrorContext.Provider>
  );
};

export const useError = () => {
  return useContext(ErrorContext);
};
