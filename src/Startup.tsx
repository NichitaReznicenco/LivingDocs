import { ReactNode, useEffect, useRef, useState } from "react";

import { checkLogin, errorMessage, logInNotebook, restoreLogin, Settings } from "./api";

/** Why the window goes on without the notebook: the session expired, the check failed, or there is no `notebooklm`. */
export type WithoutNotebook = "expired" | "unchecked" | "not_installed";

export type LoginOutcome = "signed_in" | "offline" | "not_needed" | WithoutNotebook;

/** Why the window went on without the notebook, when it is sent back to the login. */
export type Reopened = Exclude<WithoutNotebook, "not_installed"> | null;

/** Long enough to read «Нет связи — вход не проверен» before the window opens. */
const OFFLINE_NOTICE_MS = 1500;

const RESTORE_FAILED = "Не удалось переподключиться";
const CHECK_FAILED = "Не удалось проверить вход";

/** A failed step names what going on without the notebook means; only a missing `notebooklm` rules out a login. */
type Step = { kind: "busy"; text: string } | { kind: "failed"; title: string; reason: ReactNode; without: WithoutNotebook };

const busy = (text: string): Step => ({ kind: "busy", text });
const failed = (title: string, reason: ReactNode, without: WithoutNotebook = "expired"): Step => ({
  kind: "failed",
  title,
  reason,
  without,
});

const REOPENED: Record<Exclude<Reopened, null>, Step> = {
  expired: failed("Вход в Gemini Notebook истёк", "Войдите заново, чтобы знания снова обновлялись"),
  unchecked: failed("Вход в Gemini Notebook не проверен", "Войдите, чтобы знания снова обновлялись", "unchecked"),
};

const NO_BROWSER = (
  <>
    Нет браузера для переподключения. Установите его: <code>playwright install chromium-headless-shell</code>
  </>
);

/** A rejected call becomes the step's own failure, so every answer goes through one `switch`. */
function settle<T>(call: Promise<T>, onError: (reason: string) => T): Promise<T> {
  return call.catch((error) => onError(errorMessage(error)));
}

/**
 * The screen before the window: loads the app, checks the Gemini Notebook login with the server and, for an expired
 * session, reconnects on its own; failing that, offers a browser login or to go on without the notebook. `reopened`
 * starts at those buttons, for a window that went on without the notebook.
 */
export function Startup({
  provider,
  reopened,
  onDone,
}: {
  provider: Settings["provider"] | null;
  reopened: Reopened;
  onDone: (outcome: LoginOutcome) => void;
}) {
  const [step, setStep] = useState<Step>(busy("Загружаю приложение…"));
  const alive = useRef(true);
  const finish = useRef(onDone);
  finish.current = onDone;

  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  useEffect(() => {
    if (provider === null) return;
    if (reopened !== null) {
      setStep(REOPENED[reopened]);
      return;
    }
    if (provider === "fake") {
      finish.current("not_needed");
      return;
    }
    let cancelled = false;
    let notice: ReturnType<typeof setTimeout> | undefined;
    const show = (next: Step) => !cancelled && setStep(next);
    const done = (outcome: LoginOutcome) => !cancelled && finish.current(outcome);

    async function begin() {
      show(busy("Проверяю вход в Gemini Notebook…"));
      const checked = await settle(checkLogin(), (reason) => ({ state: "failed" as const, reason }));
      switch (checked.state) {
        case "signed_in":
          return done("signed_in");
        case "not_needed":
          return done("not_needed");
        case "offline":
          show(busy("Нет связи — вход не проверен"));
          notice = setTimeout(() => done("offline"), OFFLINE_NOTICE_MS);
          return;
        case "not_installed":
          return show(failed(CHECK_FAILED, checked.reason, "not_installed"));
        case "failed":
          return show(failed(CHECK_FAILED, checked.reason, "unchecked"));
        case "expired":
          return reconnect();
      }
    }

    async function reconnect() {
      show(busy("Сессия истекла — переподключаюсь…"));
      const restored = await settle(restoreLogin(), (reason) => ({ state: "failed" as const, reason }));
      switch (restored.state) {
        case "restored":
          return done("signed_in");
        case "not_needed":
          return done("not_needed");
        case "google_signed_out":
          return show(failed(RESTORE_FAILED, "Сессия Google тоже истекла — войдите заново"));
        case "no_browser":
          return show(failed(RESTORE_FAILED, NO_BROWSER));
        case "offline":
        case "failed":
          return show(failed(RESTORE_FAILED, restored.reason));
      }
    }

    void begin();
    return () => {
      cancelled = true;
      clearTimeout(notice);
    };
  }, [provider, reopened]);

  /** A login that did not happen leaves the screen's reason for going on as it was. */
  async function logIn(without: WithoutNotebook) {
    setStep(busy("Войдите в открывшемся окне Chrome…"));
    const attempt = await settle(logInNotebook(), (reason) => ({ state: "not_done" as const, reason }));
    if (!alive.current) return;
    if (attempt.state === "not_done") {
      setStep(failed("Вход не выполнен", attempt.reason, without));
      return;
    }
    finish.current(attempt.state === "done" ? "signed_in" : "not_needed");
  }

  return (
    <main className="startup" aria-busy={step.kind === "busy"}>
      <span className="wordmark">
        Living<em>Docs</em>
      </span>
      {step.kind === "busy" ? (
        <p className="startup-step" role="status">
          <svg aria-hidden="true" className="spin" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
            <path d="M21 12a9 9 0 1 1-6.2-8.6" />
          </svg>
          {step.text}
        </p>
      ) : (
        <section className="startup-failure" aria-labelledby="startup-title">
          <h1 id="startup-title" className="startup-title">
            {step.title}
          </h1>
          <p className="startup-reason">{step.reason}</p>
          <div className="startup-actions">
            {step.without !== "not_installed" && (
              <button type="button" className="button-primary" onClick={() => void logIn(step.without)}>
                Войти в браузере
              </button>
            )}
            <button type="button" className="button-quiet" onClick={() => finish.current(step.without)}>
              Продолжить без блокнота
            </button>
          </div>
        </section>
      )}
    </main>
  );
}
