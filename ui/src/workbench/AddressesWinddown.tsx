import { useEffect, useState } from "react";
import { AtSign, BookUser, Forward, TrendingDown } from "lucide-react";
import type { Account } from "../api";
import { SubTabs, useCopy } from "./components";
import type { SubTabItem } from "./components";
import type { SetupVisit } from "./SubscriptionSetup";
import { AliasPanel } from "./winddown/AliasPanel";
import { LedgerPanel } from "./winddown/LedgerPanel";
import { GmailForwardingPanel } from "./winddown/GmailForwardingPanel";
import { WinddownPanel } from "./winddown/WinddownPanel";

type Tab = "ledger" | "aliases" | "forwarding" | "winddown";

export function AddressesWinddown({
  account,
  active = true,
  refresh = 0,
  hasLocalRules,
  onGoRules,
  visit,
  onReturn,
}: {
  account: Account;
  active?: boolean;
  refresh?: number;
  hasLocalRules?: boolean;
  onGoRules?: () => void;
  visit?: SetupVisit | null;
  onReturn?: () => void;
}) {
  const t = useCopy();
  const [tab, setTab] = useState<Tab>("ledger");
  useEffect(() => {
    if (visit) setTab("aliases");
  }, [visit]);

  const items: SubTabItem<Tab>[] = [
    {
      value: "ledger",
      label: t("Address ledger", "Adressverzeichnis"),
      icon: <BookUser size={15} />,
      content: (
        <LedgerPanel
          account={account}
          active={active && tab === "ledger"}
          refresh={refresh}
          hasLocalRules={hasLocalRules}
          onGoRules={onGoRules}
        />
      ),
    },
    {
      value: "aliases",
      label: t("Aliases", "Aliasse"),
      icon: <AtSign size={15} />,
      content: (
        <AliasPanel
          account={account}
          active={active && tab === "aliases"}
          refresh={refresh}
          visit={visit}
          onReturn={onReturn}
        />
      ),
    },
    {
      value: "forwarding",
      label: t("Gmail forwarding", "Gmail-Weiterleitung"),
      icon: <Forward size={15} />,
      content: <GmailForwardingPanel />,
    },
    {
      value: "winddown",
      label: t("Account wind-down", "Konto-Abbau"),
      icon: <TrendingDown size={15} />,
      content: (
        <WinddownPanel
          account={account}
          active={active && tab === "winddown"}
          refresh={refresh}
        />
      ),
    },
  ];

  return (
    <div className="page-stack">
      <SubTabs
        value={tab}
        onChange={setTab}
        label={t("Addresses & wind-down sections", "Bereiche für Adressen & Abbau")}
        items={items}
      />
    </div>
  );
}
