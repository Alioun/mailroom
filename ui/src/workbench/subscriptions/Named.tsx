import type { ReactNode } from "react";
import { useCopy } from "../components";

/** A sentence whose names keep their own reading direction. A name in Hebrew or
 * Arabic then never moves the words around it. */
export function Named({
  names,
  children,
}: {
  names: (string | null | undefined)[];
  children: string;
}) {
  const known = names
    .filter((name): name is string => Boolean(name))
    .sort((a, b) => b.length - a.length)
    .map((name) => name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  // The group keeps the names in the result, at every second place.
  const parts = known.length
    ? children.split(new RegExp(`(${known.join("|")})`))
    : [children];
  return (
    <span>
      {parts.map((part, i) => (i % 2 ? <bdi key={i}>{part}</bdi> : part))}
    </span>
  );
}

// Characters that change the order of the text around them without being visible.
const TURNS = /([\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069])/;

/** A value exactly as it goes out, with every space. A character that would reorder
 * the text shows as its code instead. */
export function Exact({ children }: { children: string }) {
  const t = useCopy();
  const parts = children.split(TURNS).map((part, i): ReactNode =>
    i % 2 ? (
      <span className="badge subtle" key={i}>
        {`U+${part.charCodeAt(0).toString(16).toUpperCase().padStart(4, "0")}`}
      </span>
    ) : (
      part
    ),
  );
  return (
    <>
      <bdi className="sub-exact">{parts}</bdi>
      {parts.length > 1 && (
        <span className="help sub-turns">
          {t(
            "This text holds invisible characters that change its order. Mailroom shows each one as a code here, and the text itself keeps them.",
            "Dieser Text enthält unsichtbare Zeichen, die seine Reihenfolge ändern. Mailroom zeigt jedes hier als Code, im Text selbst bleiben sie erhalten.",
          )}
        </span>
      )}
    </>
  );
}
