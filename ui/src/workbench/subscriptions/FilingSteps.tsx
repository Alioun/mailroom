import type { FilingGuide } from "../../subscriptions-api";
import { useCopy } from "../components";
import { guideStep } from "../filing-wording";
import { Exact } from "./Named";

/** The exact steps in the provider's own settings, with the text to copy. */
export function FilingSteps({ guide }: { guide: FilingGuide }) {
  const t = useCopy();
  return (
    <ol className="filing-steps">
      {guide.steps.map((step) => {
        const { text, values = [] } = guideStep(step, guide, t);
        return (
          <li key={step}>
            {text}
            {values.map(({ label, value }) => (
              <div key={label ?? value}>
                {label && <span className="help">{label}</span>}
                <code>
                  <Exact>{value}</Exact>
                </code>
              </div>
            ))}
          </li>
        );
      })}
    </ol>
  );
}
