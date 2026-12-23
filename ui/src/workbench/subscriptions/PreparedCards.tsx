import { Copy, ExternalLink } from "lucide-react";
import { Action, useCopy } from "../components";
import { Exact } from "./Named";

export interface PreparedCard {
  account: string;
  subscription: string;
  sender: string;
  uri: string | null;
  to: string | null;
  subject: string | null;
}

/** Links and drafts that the user finishes. The history keeps no link. */
export function PreparedCards({
  cards,
  synthetic,
  onCopy,
  onClose,
}: {
  cards: PreparedCard[];
  synthetic: boolean;
  onCopy: (link: string) => void;
  onClose: () => void;
}) {
  const t = useCopy();
  return (
    <section className="panel">
      <div className="section-heading">
        <h2>{t("Finish these yourself", "Das schließt du selbst ab")}</h2>
        <Action size="compact" onClick={onClose}>
          {t("Clear cards", "Karten schließen")}
        </Action>
      </div>
      <ul className="sub-cards">
        {cards.map((card) => (
          <li key={`${card.sender}:${card.uri ?? card.to}`}>
            <div>
              <strong>
                <bdi>{card.sender}</bdi>
              </strong>
              <p className="help">
                {card.uri ? (
                  <code>
                    <Exact>{card.uri}</Exact>
                  </code>
                ) : (
                  <>
                    {t("To", "An")}:{" "}
                    <code>
                      <Exact>{card.to ?? ""}</Exact>
                    </code>
                    {card.subject && (
                      <>
                        {" · "}
                        <Exact>{card.subject}</Exact>
                      </>
                    )}
                  </>
                )}
              </p>
            </div>
            {card.uri && (
              <div className="cell-actions">
                <Action
                  size="compact"
                  onClick={() => onCopy(card.uri!)}
                >
                  <Copy size={14} aria-hidden="true" />
                  {t("Copy link", "Link kopieren")}
                </Action>
                {/* Made-up links lead nowhere, so the demo opens none. */}
                {!synthetic && (
                  <a
                    className="button compact"
                    href={card.uri}
                    target="_blank"
                    rel="noreferrer"
                  >
                    <ExternalLink size={14} aria-hidden="true" />
                    {t("Open link", "Link öffnen")}
                  </a>
                )}
              </div>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}
