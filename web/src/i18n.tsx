import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { en } from "./locales/en";
import { ko } from "./locales/ko";
import { koreanError } from "./locales/errors";

const catalogs = { en, ko };
type Language = keyof typeof catalogs;
const preference = "tgtdock.language";

function initialLanguage(): Language {
  try {
    const saved = localStorage.getItem(preference);
    if (saved === "ko" || saved === "en") return saved;
  } catch { /* Storage can be blocked by browser privacy settings. */ }
  return /^ko(?:-|$)/i.test(navigator.language) ? "ko" : "en";
}

const Locale = createContext<{ language: Language; change: (lang: Language) => void }>({
  language: "en", change: () => {},
});

export function LanguageProvider({ children }: { children: ReactNode }) {
  const [language, setLanguage] = useState(initialLanguage);
  useEffect(() => {
    document.documentElement.lang = language;
    document.title = `TgtDock · ${catalogs[language].title}`;
  }, [language]);
  function change(lang: Language) {
    setLanguage(lang);
    try { localStorage.setItem(preference, lang); } catch { /* Keep the in-memory choice. */ }
  }
  return <Locale.Provider value={{ language, change }}>{children}</Locale.Provider>;
}

export function LanguagePicker() {
  const { language, change } = useContext(Locale);
  return (
    <select className="language" aria-label={catalogs[language].language} value={language}
      onChange={(e) => change(e.target.value === "ko" ? "ko" : "en")}>
      <option lang="ko" value="ko">한국어</option>
      <option lang="en" value="en">English</option>
    </select>
  );
}

const formats = {
  en: new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 }),
  ko: new Intl.NumberFormat("ko-KR", { maximumFractionDigits: 2 }),
};

export function useI18n() {
  const { language } = useContext(Locale);
  const t = catalogs[language];
  const number = formats[language].format;
  function bytes(n: number | null) {
    if (n === null) return t.states.unknown;
    const unit = n > 0 ? Math.min(4, Math.floor(Math.log2(n) / 10)) : 0;
    return `${number(n / 1024 ** unit)} ${["B", "KiB", "MiB", "GiB", "TiB"][unit]}`;
  }
  function errorText(message: string) {
    if (message === "network") return t.networkError;
    if (message === "invalid") return t.requestError;
    return language === "ko" ? koreanError(message) ?? t.unexpectedError : message;
  }
  return { t, bytes, number, errorText };
}
