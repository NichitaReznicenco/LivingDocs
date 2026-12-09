import { useCallback, useEffect, useId, useRef, useState } from "react";

import type { Accounts, ConsentState, Settings, Theme } from "./api";

/** One of the project's upload consents as the window holds it: null while it is read or could not be. */
export type ConsentControl = {
  consent: ConsentState | null;
  saving: boolean;
  error: string | null;
  change: (allowed: boolean) => void;
};

export type SettingsTab = "app" | "project";

const THEMES: ReadonlyArray<[Theme, string, string]> = [
  ["system", "Система", "M3 5h18v11H3zM8 20h8M12 16v4"],
  ["light", "Светлая", "M12 4V2M12 22v-2M4 12H2M22 12h-2M5.6 5.6 4.2 4.2M19.8 19.8l-1.4-1.4M5.6 18.4l-1.4 1.4M19.8 4.2l-1.4 1.4M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z"],
  ["dark", "Тёмная", "M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"],
];

function NotebookAccount({ account }: { account: Accounts["notebook"] }) {
  if (account.state === "known") return <span className="account-state">{account.email}</span>;
  if (account.state === "not_supported") return <span className="account-state">фейковый провайдер — вход не нужен</span>;
  return (
    <>
      <span className="account-state account-state--missing">вход не выполнен</span>
      <span className="account-hint">
        Войдите в терминале: <code>notebooklm login --browser chrome</code>
      </span>
    </>
  );
}

function ClaudeAccount({ account }: { account: Accounts["claude_code"] }) {
  if (account.state === "found") return <span className="account-state">версия {account.version}</span>;
  return (
    <>
      <span className="account-state account-state--missing">не найден</span>
      <span className="account-hint">
        Установите Claude Code, запустите <code>claude</code> и выполните <code>/login</code>
      </span>
    </>
  );
}

/** Settings of the provider; the path is saved on blur so typing does not write settings per keystroke. */
function ProviderSettings({
  settings,
  saving,
  onSave,
}: {
  settings: Settings;
  saving: boolean;
  onSave: (next: Settings) => void;
}) {
  const [path, setPath] = useState(settings.notebooklm_path ?? "");

  useEffect(() => {
    setPath(settings.notebooklm_path ?? "");
  }, [settings.notebooklm_path]);

  const latest = useRef({ path, settings, onSave });
  latest.current = { path, settings, onSave };
  const savedPath = useRef<string | null | undefined>(undefined);

  /** Saves a changed path once: a blur and the close that follows it never write it twice. */
  const savePath = useCallback(() => {
    const { path: typed, settings: current, onSave: save } = latest.current;
    const trimmed = typed.trim() || null;
    if (trimmed === current.notebooklm_path || trimmed === savedPath.current) return;
    savedPath.current = trimmed;
    save({ ...current, notebooklm_path: trimmed });
  }, []);

  /** Escape and a click outside unmount the form without a blur, so the path is saved on the way out. */
  useEffect(() => savePath, [savePath]);

  return (
    <div className="provider-settings">
      <label htmlFor="provider">Провайдер</label>
      <select
        id="provider"
        value={settings.provider}
        disabled={saving}
        onChange={(event) => onSave({ ...settings, provider: event.currentTarget.value as Settings["provider"] })}
      >
        <option value="fake">Фейковый (без сети)</option>
        <option value="notebooklm">Gemini Notebook (notebooklm-py)</option>
      </select>
      {settings.provider === "notebooklm" && (
        <>
          <label htmlFor="notebooklm-path">Путь к notebooklm</label>
          <input
            id="notebooklm-path"
            value={path}
            disabled={saving}
            onChange={(event) => setPath(event.currentTarget.value)}
            onBlur={savePath}
            placeholder="пусто — искать notebooklm в PATH"
            spellCheck={false}
          />
        </>
      )}
    </div>
  );
}

function ConsentSwitch({ name, sub, control }: { name: string; sub: string; control: ConsentControl }) {
  const on = control.consent?.allowed === true;
  return (
    <li>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        className="consent-switch"
        disabled={control.consent === null || control.saving}
        onClick={() => control.change(!on)}
      >
        <span className="consent-switch-text">
          <span className="consent-switch-name">{name}</span>
          <span className="consent-switch-sub">{sub}</span>
        </span>
        <span aria-hidden="true" className="switch-track">
          <span className="switch-knob" />
        </span>
      </button>
      {control.consent?.problem && (
        <p role="alert" className="error">
          {control.consent.problem}
        </p>
      )}
      {control.error && (
        <p role="alert" className="error">
          {control.error}
        </p>
      )}
    </li>
  );
}

/**
 * The profile's popover: the app's settings (read-only accounts, theme, provider) and the open project's (its folder,
 * picked through the system dialog, and both upload consents). Consents are null with the fake provider, which sends
 * nothing anywhere. Escape and a click outside close it.
 */
export function SettingsPopover({
  tab,
  onTab,
  onClose,
  settings,
  settingsError,
  saving,
  onSave,
  accounts,
  root,
  onPickFolder,
  pickError = null,
  notebookConsent,
  editModelConsent,
}: {
  tab: SettingsTab;
  onTab: (tab: SettingsTab) => void;
  onClose: () => void;
  settings: Settings | null;
  settingsError: string | null;
  saving: boolean;
  onSave: (next: Settings) => void;
  accounts: Accounts | null;
  root: string;
  onPickFolder: () => void;
  pickError?: string | null;
  notebookConsent: ConsentControl | null;
  editModelConsent: ConsentControl | null;
}) {
  const ids = useId();
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const firstTab = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    firstTab.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  const folder = root.split(/[\\/]/).filter(Boolean).pop() ?? root;
  const tabId = (name: SettingsTab) => `${ids}-tab-${name}`;
  const panelId = `${ids}-panel`;

  return (
    <>
      <div className="popover-backdrop" onMouseDown={onClose} />
      <div role="dialog" aria-label="Профиль и настройки" className="settings">
        <div role="tablist" aria-label="Настройки" className="segmented">
          {(
            [
              ["app", "Приложение"],
              ["project", "Проект"],
            ] as const
          ).map(([name, label]) => (
            <button
              key={name}
              ref={name === "app" ? firstTab : undefined}
              id={tabId(name)}
              type="button"
              role="tab"
              aria-selected={tab === name}
              aria-controls={panelId}
              className="segmented-item"
              onClick={() => onTab(name)}
            >
              {label}
            </button>
          ))}
        </div>

        <div role="tabpanel" id={panelId} aria-labelledby={tabId(tab)} className="settings-panel">
          {tab === "app" ? (
            <>
              <div className="settings-profile">
                <span aria-hidden="true" className="avatar avatar--large">
                  <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
                    <path d="M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4 21a8 8 0 0 1 16 0" />
                  </svg>
                </span>
                <span>
                  <span className="settings-profile-name">Мой профиль</span>
                  <span className="settings-sub">Профиль хранится на этом компьютере</span>
                </span>
              </div>
              <section className="settings-section" aria-labelledby={`${ids}-accounts`}>
                <h3 id={`${ids}-accounts`} className="settings-caption">
                  Аккаунты
                </h3>
                {accounts === null ? (
                  <p className="settings-sub">Проверяю аккаунты…</p>
                ) : (
                  <ul className="accounts" aria-label="Аккаунты">
                    <li className="account">
                      <span className="account-name">Gemini Notebook</span>
                      <NotebookAccount account={accounts.notebook} />
                    </li>
                    <li className="account">
                      <span className="account-name">Claude Code</span>
                      <ClaudeAccount account={accounts.claude_code} />
                    </li>
                  </ul>
                )}
              </section>
              <section className="settings-section">
                <h3 id={`${ids}-theme`} className="settings-caption">
                  Тема
                </h3>
                <div role="radiogroup" aria-labelledby={`${ids}-theme`} className="segmented segmented--three">
                  {THEMES.map(([theme, label, icon]) => (
                    <button
                      key={theme}
                      type="button"
                      role="radio"
                      aria-checked={settings?.theme === theme}
                      className="segmented-item"
                      disabled={settings === null || saving}
                      onClick={() => settings && settings.theme !== theme && onSave({ ...settings, theme })}
                    >
                      <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                        <path d={icon} />
                      </svg>
                      {label}
                    </button>
                  ))}
                </div>
              </section>
              <section className="settings-section">
                <h3 className="settings-caption">Блокнот</h3>
                {settings ? (
                  <ProviderSettings settings={settings} saving={saving} onSave={onSave} />
                ) : (
                  !settingsError && <p className="settings-loading">Загрузка настроек…</p>
                )}
                {settingsError && <p className="error">{settingsError}</p>}
              </section>
            </>
          ) : (
            <>
              <section className="settings-section">
                <p className="settings-project-name">{folder || "Папка не выбрана"}</p>
                {root !== "" && <p className="settings-path">{root}</p>}
                <button type="button" className="button-quiet" onClick={onPickFolder}>
                  Открыть другую папку…
                </button>
                {pickError && (
                  <p role="alert" className="error">
                    {pickError}
                  </p>
                )}
              </section>
              <section className="settings-section">
                <h3 className="settings-caption">Можно отправлять файлы проекта</h3>
                {notebookConsent && editModelConsent ? (
                  <ul className="consents">
                    <ConsentSwitch
                      name="Gemini Notebook"
                      sub="Ответы, сводка, сверка, документ, медиа"
                      control={notebookConsent}
                    />
                    <ConsentSwitch name="Claude Code" sub="Правки в документации и коде" control={editModelConsent} />
                  </ul>
                ) : (
                  <p className="settings-sub">Фейковый провайдер ничего не отправляет — разрешения не нужны.</p>
                )}
              </section>
            </>
          )}
        </div>
      </div>
    </>
  );
}
