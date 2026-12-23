import { useContext } from "react";
import { LanguageContext } from "./components";
import type { Language } from "./components";

export function localeFor(language: Language): string {
  return language === "de" ? "de-DE" : "en-US";
}

export function useLocale(): string {
  return localeFor(useContext(LanguageContext));
}

export function formatNumber(value: number, language: Language): string {
  return value.toLocaleString(localeFor(language));
}

export function formatBytes(bytes: number, language: Language): string {
  if (bytes < 1024) return `${formatNumber(bytes, language)} B`;
  const locale = localeFor(language);
  const units = [
    { limit: 1024 * 1024, div: 1024, unit: "KB" },
    { limit: 1024 * 1024 * 1024, div: 1024 * 1024, unit: "MB" },
  ];
  for (const { limit, div, unit } of units) {
    if (bytes < limit) {
      return `${(bytes / div).toLocaleString(locale, { maximumFractionDigits: 1 })} ${unit}`;
    }
  }
  return `${(bytes / (1024 * 1024 * 1024)).toLocaleString(locale, { maximumFractionDigits: 1 })} GB`;
}

export function formatDateTime(unixSecs: number, language: Language): string {
  if (!unixSecs) return "";
  try {
    return new Date(unixSecs * 1000).toLocaleString(localeFor(language), {
      year: "numeric",
      month: "short",
      day: "numeric",
      hour: "numeric",
      minute: "2-digit",
    });
  } catch {
    return "";
  }
}

export function formatTime(unixSecs: number, language: Language): string {
  return new Date(unixSecs * 1000).toLocaleTimeString(localeFor(language), {
    hour: "numeric",
    minute: "2-digit",
  });
}

export function formatShortDate(unixSecs: number, language: Language): string {
  if (!unixSecs) return "";
  try {
    return new Date(unixSecs * 1000).toLocaleDateString(localeFor(language), {
      year: "numeric",
      month: "short",
      day: "numeric",
    });
  } catch {
    return "";
  }
}

/** `month` is a year and month, such as "2026-10". */
export function formatMonth(month: string, language: Language): string {
  return new Date(`${month}-01T12:00:00`).toLocaleDateString(
    localeFor(language),
    { year: "numeric", month: "short" },
  );
}

export function pluralCount(
  count: number,
  language: Language,
  enOne: string,
  enOther: string,
  deOne: string,
  deOther: string,
): string {
  const num = formatNumber(count, language);
  if (language === "de") {
    return `${num} ${count === 1 ? deOne : deOther}`;
  }
  return `${num} ${count === 1 ? enOne : enOther}`;
}
