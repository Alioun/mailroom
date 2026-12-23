import { useContext } from "react";
import type { Account } from "../../api";
import type { FilingPlan } from "../../subscriptions-api";
import { LanguageContext, useCopy } from "../components";
import { filingLimit, planSentences } from "../filing-wording";
import { FilingSteps } from "./FilingSteps";
import type { Outlook } from "./model";
import { Named } from "./Named";

/** What the approval does about one rule: the account, the whole destination, and
 * everything that goes beyond filing there. */
export function PlannedRule({
  plan,
  ...about
}: {
  plan: FilingPlan;
  name: string;
  recipient: string;
  login: string;
  provider: Account["provider"];
  arrives: Outlook["arrives"];
}) {
  const language = useContext(LanguageContext);
  return (
    <>
      {planSentences(plan, about, language).map((sentence) => (
        <p key={sentence}>
          <Named names={[about.name]}>{sentence}</Named>
        </p>
      ))}
    </>
  );
}

/** The steps the user takes, and what the change leaves alone. */
export function PlannedRuleLimits({ plan }: { plan: FilingPlan }) {
  const t = useCopy();
  return (
    <>
      {plan.guide && <FilingSteps guide={plan.guide} />}
      <p className="help">{filingLimit(plan, t)}</p>
    </>
  );
}
