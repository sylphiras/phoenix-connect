"use client";

import { useState } from "react";
import { api, ApiError } from "@/lib/api";
import { useT } from "@/lib/i18n";
import { Modal } from "./Modal";

const REASONS = ["spam", "harassment", "hate", "violence", "self_harm", "csam", "impersonation", "other"];

export function ReportModal({ targetType, targetId, onClose }: { targetType: "message" | "user" | "server"; targetId: string; onClose: () => void }) {
  const { t } = useT();
  const [reason, setReason] = useState("");
  const [details, setDetails] = useState("");
  const [state, setState] = useState<"idle" | "sending" | "sent">("idle");
  const [error, setError] = useState("");

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setState("sending");
    try {
      await api("POST", "/reports", { target_type: targetType, target_id: targetId, reason, details: details || undefined });
      setState("sent");
    } catch (err) {
      setError(err instanceof ApiError ? err.message : String(err));
      setState("idle");
    }
  };

  return (
    <Modal title={t("common.report.title")} onClose={onClose}>
      {state === "sent" ? (
        <>
          <p className="success" role="status">{t("common.report.sent")}</p>
          <button className="primary" onClick={onClose}>OK</button>
        </>
      ) : (
        <form onSubmit={submit} className="stack">
          <p className="muted">{t("common.report.hint")}</p>
          <fieldset className="stack report-reasons">
            <legend className="muted">{t("common.report.reason")}</legend>
            {REASONS.map((r) => (
              <label key={r}>
                <input type="radio" name="reason" value={r} checked={reason === r} onChange={() => setReason(r)} required />{" "}
                {t(`common.report.reasons.${r}`)}
              </label>
            ))}
          </fieldset>
          <label>
            {t("common.report.details")}
            <textarea value={details} onChange={(e) => setDetails(e.target.value)} maxLength={2000} rows={3} />
          </label>
          {error && <p className="error" role="alert">{error}</p>}
          <button className="primary" type="submit" disabled={!reason || state === "sending"}>
            {t("common.report.send")}
          </button>
        </form>
      )}
    </Modal>
  );
}
