import { useContext } from "react";
import type { Account } from "../../api";
import { confirmProposals, reviewProposals } from "../../proposals-api";
import type { ProposalGeneration, ProposalReview } from "../../proposals-api";
import { formatNumber } from "../format";
import { localizedError } from "../status-labels";
import { Action, LanguageContext, useCopy } from "../components";

export function ProposalsSection({
  account,
  proposals,
  proposalReview,
  busy,
  dirty,
  onBusy,
  onError,
  onMessage,
  onProposals,
  onProposalReview,
  onReload,
}: {
  account: Account;
  proposals: ProposalGeneration;
  proposalReview: ProposalReview | null;
  busy: boolean;
  dirty: boolean;
  onBusy: (value: boolean) => void;
  onError: (value: string) => void;
  onMessage: (value: string) => void;
  onProposals: (value: ProposalGeneration) => void;
  onProposalReview: (value: ProposalReview | null) => void;
  onReload: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const visibleCandidates = proposals.candidates.slice(0, 20);

  async function previewBatch(
    candidates: { id: string; change: ProposalGeneration["candidates"][number]["change"] }[],
  ) {
    onBusy(true);
    onError("");
    try {
      onProposalReview(
        await reviewProposals(
          account.id,
          {
            account: account.id,
            generation: proposals.generation,
            candidates,
          },
          "accept",
        ),
      );
    } catch (err) {
      onError(
        localizedError(
          err,
          t,
          t(
            "Could not preview this proposal. Refresh proposals and try again.",
            "Vorschlag konnte nicht geprüft werden. Lade die Vorschläge neu.",
          ),
        ),
      );
    } finally {
      onBusy(false);
    }
  }

  async function rejectBatch(
    candidates: { id: string; change: ProposalGeneration["candidates"][number]["change"] }[],
  ) {
    onBusy(true);
    onError("");
    try {
      const rev = await reviewProposals(
        account.id,
        {
          account: account.id,
          generation: proposals.generation,
          candidates,
        },
        "reject",
      );
      onProposals(await confirmProposals(account.id, rev));
      onMessage(
        candidates.length > 1
          ? t("All shown proposals rejected.", "Alle gezeigten Vorschläge abgelehnt.")
          : t("Proposal rejected.", "Regelvorschlag abgelehnt."),
      );
    } catch (err) {
      onError(
        localizedError(
          err,
          t,
          t(
            "Could not reject this proposal. Refresh proposals and try again.",
            "Vorschlag konnte nicht abgelehnt werden. Lade die Vorschläge neu.",
          ),
        ),
      );
    } finally {
      onBusy(false);
    }
  }

  return (
    <section className="panel">
      <div className="section-heading">
        <div>
          <h2>
            {t(
              "Deterministic rule proposals",
              "Deterministische Regelvorschläge",
            )}
          </h2>
          <p className="muted">
            {formatNumber(proposals.candidates.length, language)}{" "}
            {t("candidates", "Kandidaten")}
          </p>
        </div>
        {visibleCandidates.length > 1 && (
          <div className="actions">
            <Action
              size="compact"
              disabled={busy || dirty}
              onClick={() =>
                void previewBatch(
                  visibleCandidates.map((c) => ({ id: c.id, change: c.change })),
                )
              }
            >
              {t("Preview all", "Alle prüfen")}
            </Action>
            <Action
              size="compact"
              tone="danger-outline"
              disabled={busy || dirty}
              onClick={() =>
                void rejectBatch(
                  visibleCandidates.map((c) => ({ id: c.id, change: c.change })),
                )
              }
            >
              {t("Reject all shown", "Alle gezeigten ablehnen")}
            </Action>
          </div>
        )}
      </div>
      {proposals.candidates.length === 0 ? (
        <p className="muted">
          {t(
            "No deterministic rule proposals for current unmatched senders.",
            "Keine deterministischen Regelvorschläge für aktuelle nicht zugeordnete Absender.",
          )}
        </p>
      ) : (
        <div className="page-stack">
          {visibleCandidates.map((cand) => (
            <div className="proposal-card" key={cand.id}>
              <div>
                <strong>{cand.sender_claim}</strong>
                <p className="help">{cand.uncertainty}</p>
              </div>
              <div className="actions">
                <Action
                  disabled={busy || dirty}
                  onClick={() =>
                    void previewBatch([{ id: cand.id, change: cand.change }])
                  }
                >
                  {t("Preview accept", "Annahme prüfen")}
                </Action>
                <Action
                  tone="danger-outline"
                  disabled={busy || dirty}
                  onClick={() =>
                    void rejectBatch([{ id: cand.id, change: cand.change }])
                  }
                >
                  {t("Reject", "Ablehnen")}
                </Action>
              </div>
            </div>
          ))}
        </div>
      )}
      {proposalReview && (
        <div className="subpanel">
          <p>{proposalReview.effects}</p>
          <pre tabIndex={0}>{proposalReview.document_diff}</pre>
          <div className="actions">
            <Action onClick={() => onProposalReview(null)}>
              {t("Cancel", "Abbrechen")}
            </Action>
            <Action
              primary
              disabled={!proposalReview.acceptance_available || busy || dirty}
              onClick={async () => {
                onBusy(true);
                onError("");
                try {
                  onProposals(
                    await confirmProposals(account.id, proposalReview),
                  );
                  onProposalReview(null);
                  onReload();
                  onMessage(
                    t(
                      "Proposal applied to local rules.",
                      "Vorschlag in lokale Regeln übernommen.",
                    ),
                  );
                } catch (err) {
                  onError(
                    localizedError(
                      err,
                      t,
                      t(
                        "Could not apply proposal. Reload rules and retry.",
                        "Vorschlag konnte nicht angewendet werden. Lade Regeln neu.",
                      ),
                    ),
                  );
                } finally {
                  onBusy(false);
                }
              }}
            >
              {t("Apply proposal", "Vorschlag anwenden")}
            </Action>
          </div>
        </div>
      )}
    </section>
  );
}
