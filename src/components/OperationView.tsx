import { OperationState } from "./operations";
import "./OperationView.css";
import { Modal } from "./Modal";
import {
  FaCircleExclamation,
  FaCircleCheck,
  FaCircleMinus,
} from "react-icons/fa6";
import { useState } from "react";
import { toast } from "sonner";
import { useTranslation } from "react-i18next";
import { friendlyError } from "../friendlyErrors";

export default ({
  operationState,
  closeMenu,
}: {
  operationState: OperationState;
  closeMenu: () => void;
}) => {
  const { t } = useTranslation();
  const operation = operationState.current;
  const opFailed = operationState.failed.length > 0;
  const done =
    (opFailed &&
      operationState.started.length ==
        operationState.completed.length + operationState.failed.length) ||
    operationState.completed.length == operation.steps.length;

  const [moreDetailsOpen, setMoreDetailsOpen] = useState<string | null>(null);

  return (
    <Modal
      isOpen={true}
      close={() => {
        if (done) closeMenu();
      }}
      hideClose={!done}
      sizeFit
    >
      <div className="operation-header">
        <h2>
          {done && !opFailed && operation.successTitleKey
            ? t(operation.successTitleKey)
            : t(operation.titleKey)}
        </h2>
        <p>
          {done
            ? opFailed
              ? t("operation.failed")
              : t("operation.completed")
            : t("operation.please_wait")}
        </p>
      </div>
      <div className="operation-content-container">
        <div className="operation-content">
          {operation.steps.map((step) => {
            let failed = operationState.failed.find((f) => f.stepId == step.id);
            let completed = operationState.completed.includes(step.id);
            let started = operationState.started.includes(step.id);
            let notStarted = !failed && !completed && !started;

            const friendly = failed
              ? friendlyError(failed.extraDetails.type, failed.extraDetails.message)
              : null;

            return (
              <div className="operation-step" key={step.id}>
                <div className="operation-step-icon">
                  {failed && (
                    <FaCircleExclamation className="operation-error" />
                  )}
                  {!failed && completed && (
                    <FaCircleCheck className="operation-check" />
                  )}
                  {!failed && !completed && started && (
                    <div className="loading-icon" />
                  )}
                  {notStarted && !opFailed && <div className="waiting-icon" />}
                  {notStarted && opFailed && (
                    <FaCircleMinus className="operation-skipped" />
                  )}
                </div>

                <div className="operation-step-internal">
                  <p>{t(step.titleKey)}</p>
                  {friendly && (
                    <>
                      <p className="operation-error-title">{friendly.title}</p>
                      <p className="operation-extra-details">{friendly.fix}</p>
                      <p
                        className="operation-more-details"
                        role="button"
                        tabIndex={0}
                        onClick={() =>
                          setMoreDetailsOpen(
                            moreDetailsOpen === step.id ? null : step.id,
                          )
                        }
                      >
                        {t("common.more_details")} {moreDetailsOpen === step.id ? "▲" : "▼"}
                      </p>
                      {moreDetailsOpen === step.id && (
                        <pre className="operation-extra-details">
                          {friendly.details}
                        </pre>
                      )}
                    </>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>
      {done && !opFailed && operation.successMessageKey && (
        <p className="operation-success-message">
          {t(operation.successMessageKey!)}
        </p>
      )}
      {done && !(!opFailed && operation.successMessageKey) && <p></p>}
      {opFailed && done && (
        <div className="operation-suggestions">
          <button
            style={{ width: "100%" }}
            className="action-button primary"
            onClick={() => {
              navigator.clipboard.writeText(
                "```\n" +
                  (operationState.failed[0]?.extraDetails?.message.replace(
                    /^\n+/,
                    "",
                  ) ?? t("common.no_error")) +
                  "\n```",
              );
              toast.success(t("common.copied_success"));
            }}
          >
            {t("operation.copy_error_clipboard")}
          </button>
        </div>
      )}
      {done && (
        <button style={{ width: "100%" }} onClick={closeMenu}>
          {t("common.dismiss")}
        </button>
      )}
    </Modal>
  );
};
