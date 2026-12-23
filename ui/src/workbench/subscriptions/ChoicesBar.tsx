import { useContext, useEffect, useRef, useState } from "react";
import type { ReactNode } from "react";
import { Action, Busy, Details, LanguageContext, useCopy } from "../components";
import type { Language } from "../components";
import { formatNumber, pluralCount } from "../format";

export type BulkGoal = "one_click" | "file" | "keep";

export function readyCount(count: number, language: Language): string {
  if (count === 0)
    return language === "de"
      ? "Noch nichts zum Prüfen bereit"
      : "Nothing ready to check yet";
  return pluralCount(
    count,
    language,
    "choice ready to check",
    "choices ready to check",
    "Auswahl zum Prüfen bereit",
    "Auswahlen zum Prüfen bereit",
  );
}

export function outdatedCount(count: number, language: Language): string {
  return pluralCount(
    count,
    language,
    "choice no longer fits. Open the list and choose again.",
    "choices no longer fit. Open the lists and choose again.",
    "Auswahl passt nicht mehr. Öffne die Liste und wähle neu.",
    "Auswahlen passen nicht mehr. Öffne die Listen und wähle neu.",
  );
}

/** Says which choices the next review holds, and changes the ticked lists at once. */
export function ChoicesBar({
  ready,
  outdated,
  noMethod,
  noFolder,
  hidden,
  held,
  hidesAccounts,
  ticked,
  bulk,
  busy,
  onShowHidden,
  onRelease,
  onBulk,
  onClearTicks,
  onCheck,
}: {
  ready: number;
  /** Lists whose choice no longer fits. The review leaves them out. */
  outdated: string[];
  /** Lists to stop that still need a way to ask. The review leaves them out. */
  noMethod: string[];
  /** Lists to file in a new folder without a name. The review leaves them out. */
  noFolder: string[];
  /** Lists that the review holds although the search or the chosen senders hide them. */
  hidden: string[];
  held: string[];
  /** Whether a choice is on hold because the page hides one of its accounts. */
  hidesAccounts: boolean;
  ticked: number;
  /** How many ticked lists allow each goal. */
  bulk: Record<BulkGoal, number>;
  busy: boolean;
  onShowHidden: () => void;
  onRelease: () => void;
  onBulk: (goal: BulkGoal) => void;
  onClearTicks: () => void;
  onCheck: () => void;
}) {
  const t = useCopy();
  const language = useContext(LanguageContext);
  const [empty, setEmpty] = useState(false);
  const bar = useRef<HTMLElement>(null);
  // The page scrolls behind the bar, so it keeps the focus clear of the real height.
  useEffect(() => {
    const { style } = document.documentElement;
    const observer = new ResizeObserver(() =>
      style.setProperty("--choices-bar", `${bar.current?.offsetHeight ?? 0}px`),
    );
    observer.observe(bar.current!);
    return () => {
      observer.disconnect();
      style.removeProperty("--choices-bar");
    };
  }, []);
  const n = (value: number) => formatNumber(value, language);
  const goals: [BulkGoal, string][] = [
    [
      "one_click",
      t(
        `One-click request for ${n(bulk.one_click)}`,
        `${n(bulk.one_click)} mit einem Klick abmelden`,
      ),
    ],
    ["file", t(`File ${n(bulk.file)}`, `${n(bulk.file)} ablegen`)],
    ["keep", t(`Keep ${n(bulk.keep)}`, `${n(bulk.keep)} behalten`)],
  ];
  const lines: { names: string[]; text: string; label: string; act?: ReactNode }[] = [
    {
      names: outdated,
      text: outdatedCount(outdated.length, language),
      label: t("Choose again", "Neu wählen"),
    },
    {
      names: noMethod,
      text: pluralCount(
        noMethod.length,
        language,
        "list still needs a method and is not included.",
        "lists still need a method and are not included.",
        "Liste braucht noch eine Methode und ist nicht dabei.",
        "Listen brauchen noch eine Methode und sind nicht dabei.",
      ),
      label: t("Method missing", "Methode fehlt"),
    },
    {
      names: noFolder,
      text: pluralCount(
        noFolder.length,
        language,
        "list still needs a folder name and is not included.",
        "lists still need a folder name and are not included.",
        "Liste braucht noch einen Ordnernamen und ist nicht dabei.",
        "Listen brauchen noch einen Ordnernamen und sind nicht dabei.",
      ),
      label: t("Folder name missing", "Ordnername fehlt"),
    },
    {
      names: hidden,
      text: pluralCount(
        hidden.length,
        language,
        "choice is included, but not shown here.",
        "choices are included, but not shown here.",
        "Auswahl ist dabei, wird hier aber nicht angezeigt.",
        "Auswahlen sind dabei, werden hier aber nicht angezeigt.",
      ),
      label: t("Not shown here", "Hier nicht angezeigt"),
      act: (
        <Action size="compact" onClick={onShowHidden}>
          {t("Show them", "Anzeigen")}
        </Action>
      ),
    },
    {
      names: held,
      text: pluralCount(
        held.length,
        language,
        "choice is on hold and not included.",
        "choices are on hold and not included.",
        "Auswahl ist zurückgestellt und nicht dabei.",
        "Auswahlen sind zurückgestellt und nicht dabei.",
      ),
      label: t("On hold", "Zurückgestellt"),
      act: (
        <Action size="compact" onClick={onRelease}>
          {hidesAccounts
            ? t(
                "Show all accounts and use them",
                "Alle Konten anzeigen und verwenden",
              )
            : t("Use them", "Verwenden")}
        </Action>
      ),
    },
  ].filter((line) => line.names.length > 0);
  return (
    <section
      ref={bar}
      className="sub-bar"
      aria-label={t("Your choices", "Deine Auswahl")}
    >
      <div className="sub-bar-more">
        <div className="sub-bar-text">
          <strong>{readyCount(ready, language)}</strong>
          {lines.map(({ label, text, act }) => (
            <p className="help" key={label}>
              {text} {act}
            </p>
          ))}
          {lines.length > 0 && (
            <Details title={t("Show names", "Namen anzeigen")}>
              <ul>
                {lines.map(({ label, names }) => (
                  <li key={label}>
                    {label}:{" "}
                    {names.map((name, i) => (
                      <span key={i}>
                        {i > 0 && ", "}
                        <bdi>{name}</bdi>
                      </span>
                    ))}
                  </li>
                ))}
              </ul>
            </Details>
          )}
          <div role="alert">
            {empty && ready === 0 && (
              <p>
                {t(
                  "Open a list and choose what you want for it first.",
                  "Öffne zuerst eine Liste und wähle, was du mit ihr machen möchtest.",
                )}
              </p>
            )}
          </div>
        </div>
        {ticked > 0 && (
          <div className="sub-bulk">
            <span className="help">
              {pluralCount(
                ticked,
                language,
                "ticked list:",
                "ticked lists:",
                "markierte Liste:",
                "markierte Listen:",
              )}
            </span>
            {goals
              .filter(([goal]) => bulk[goal] > 0)
              .map(([goal, label]) => (
                <Action
                  key={goal}
                  size="compact"
                  disabled={busy}
                  onClick={() => onBulk(goal)}
                >
                  {label}
                </Action>
              ))}
            <Action size="compact" onClick={onClearTicks}>
              {t("Clear ticks", "Markierungen löschen")}
            </Action>
          </div>
        )}
      </div>
      <Action
        id="check-choices"
        primary
        aria-disabled={busy}
        onClick={() => {
          if (busy) return;
          setEmpty(ready === 0);
          if (ready > 0) onCheck();
        }}
      >
        {busy ? (
          <Busy>{t("Checking…", "Wird geprüft…")}</Busy>
        ) : (
          t("Check and approve", "Prüfen und freigeben")
        )}
      </Action>
    </section>
  );
}
