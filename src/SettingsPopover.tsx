import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import {
  Accounts,
  ChatEntry,
  ConsentState,
  KnowledgeStatus,
  Mode,
  Settings,
  Theme,
  archiveChat,
  deleteChat,
  errorMessage,
  listChats,
} from "./api";
import { ConfirmDialog } from "./ConfirmDialog";
import { LayersSettings } from "./LayersSettings";

/** One of the project's upload consents as the window holds it: null while it is read or could not be. */
export type ConsentControl = {
  consent: ConsentState | null;
  saving: boolean;
  error: string | null;
  change: (allowed: boolean) => void;
};

export type SettingsTab = "profile" | "mode" | "folder" | "layers" | "consents" | "archive";

function NotebookAccount({ account }: { account: Accounts["notebook"] }) {
  if (account.state === "known") return <span className="account-state">{account.email}</span>;
  if (account.state === "not_supported") return <span className="account-state">тестовый режим — вход не нужен</span>;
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

const MODES: { value: Mode; name: string; sub: string }[] = [
  { value: "normal", name: "Обычный", sub: "Свои проекты, Gemini Notebook и Claude Code" },
  { value: "test", name: "Тестовый", sub: "Встроенный тестовый проект, ничего не уходит наружу" },
];

/**
 * The mode and, in the normal one, the path to the notebook CLI; the path is saved on blur so typing does not write
 * settings per keystroke. The mode holds while something runs, since a switch would cut it off.
 */
function ModeSettings({
  settings,
  saving,
  running,
  onSave,
}: {
  settings: Settings;
  saving: boolean;
  running: string | null;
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
    if (current.mode !== "normal") return;
    const trimmed = typed.trim() || null;
    if (trimmed === current.notebooklm_path || trimmed === savedPath.current) return;
    savedPath.current = trimmed;
    save({ ...current, notebooklm_path: trimmed });
  }, []);

  /** Escape and a click outside unmount the form without a blur, so the path is saved on the way out. */
  useEffect(() => savePath, [savePath]);

  const ids = useId();
  return (
    <div className="provider-settings">
      <div role="radiogroup" aria-label="Режим" className="mode-choice">
        {MODES.map((mode) => (
          <label key={mode.value} className="mode-option">
            <input
              type="radio"
              name={`${ids}-mode`}
              value={mode.value}
              checked={settings.mode === mode.value}
              disabled={saving || running !== null}
              aria-describedby={`${ids}-${mode.value}`}
              onChange={() => onSave({ ...settings, mode: mode.value })}
            />
            <span className="mode-option-text">
              <span className="mode-option-name">{mode.name}</span>
              <span id={`${ids}-${mode.value}`} className="mode-option-sub">
                {mode.sub}
              </span>
            </span>
          </label>
        ))}
      </div>
      {running !== null && <p className="settings-sub">{running} — режим можно сменить после неё</p>}
      {settings.mode === "normal" && (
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

/**
 * The open project as a card: its name, the mode it is open in, its folder and, under them, how to open another. In
 * the normal mode that is the system picker; in the test mode it is an own folder, which takes the app to the normal
 * mode, and the test project's reset, after «Вы точно уверены?». Both hold while something runs, and the change of
 * folder also while the settings are written or the test project is reset. `problem` is why the last pick or change of
 * mode did not go through.
 */
function FolderCard({
  test,
  root,
  running,
  saving,
  problem,
  onPickFolder,
  onOpenOwnFolder,
  onReset,
}: {
  test: boolean;
  root: string;
  running: string | null;
  saving: boolean;
  problem: string | null;
  onPickFolder: () => void;
  onOpenOwnFolder: () => void;
  onReset: () => Promise<void>;
}) {
  const nameId = useId();
  const [asking, setAsking] = useState(false);
  const [resetting, setResetting] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  async function reset() {
    setResetting(true);
    setFailure(null);
    try {
      await onReset();
    } catch (error) {
      setFailure(errorMessage(error));
    } finally {
      setResetting(false);
      setAsking(false);
    }
  }

  const folder = root.split(/[\\/]/).filter(Boolean).pop() ?? root;
  const name = test ? "Тестовый проект" : folder || "Папка не выбрана";
  const about = test
    ? "Открыт встроенный тестовый проект — ничего не уходит наружу. Свои проекты открываются в обычном режиме."
    : root === ""
      ? "Выберите папку проекта, чтобы начать."
      : "Проект синхронизируется с блокнотом Gemini Notebook.";
  const pick = test ? "Открыть свою папку…" : root === "" ? "Открыть папку…" : "Открыть другую папку…";
  const held = running !== null;

  return (
    <section aria-labelledby={nameId} className={`folder-card${test ? " folder-card--test" : ""}`}>
      <span aria-hidden="true" className="folder-card-icon">
        <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round">
          <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
        </svg>
      </span>
      <div className="folder-card-text">
        <p className="folder-card-title">
          <span id={nameId} className="settings-project-name">
            {name}
          </span>
          <span className="folder-card-mode">{test ? "тестовый режим" : "обычный режим"}</span>
        </p>
        {root !== "" && <p className="settings-path">{root}</p>}
      </div>
      <p className="settings-sub folder-card-note">{about}</p>
      {held && <p className="settings-sub folder-card-note">{running} — сменить папку можно после неё</p>}
      <div className="folder-card-actions">
        <button type="button" className="button-primary" disabled={held || saving || resetting} onClick={test ? onOpenOwnFolder : onPickFolder}>
          {pick}
        </button>
        {test && (
          <button type="button" className="button-quiet" disabled={held || resetting} onClick={() => setAsking(true)}>
            Сбросить тестовый проект
          </button>
        )}
      </div>
      {(failure ?? problem) && (
        <p role="alert" className="error folder-card-note">
          {failure ?? problem}
        </p>
      )}
      {asking && (
        <ConfirmDialog
          message="Файлы тестового проекта вернутся к исходным, его чаты, медиа и отчёты удалятся."
          confirmLabel="Сбросить"
          busy={resetting}
          onConfirm={() => void reset()}
          onCancel={() => setAsking(false)}
        />
      )}
    </section>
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
 * The project's archived chats, each with «Вернуть» and «Удалить» (after «Вы точно уверены?»). `onChanged` and
 * `onDeleted` tell the window what happened, so its chat list reads again.
 */
function ArchivedChats({
  root,
  onChanged,
  onDeleted,
}: {
  root: string;
  onChanged: () => void;
  onDeleted: (id: string) => void;
}) {
  const headingId = useId();
  const [chats, setChats] = useState<ChatEntry[] | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [rereads, setRereads] = useState(0);
  const [deleting, setDeleting] = useState<ChatEntry | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setChats(null);
  }, [root]);

  useEffect(() => {
    let cancelled = false;
    listChats(root, "", true)
      .then((found) => {
        if (cancelled) return;
        setChats(found);
        setFailure(null);
      })
      .catch((error) => {
        if (!cancelled) setFailure(errorMessage(error));
      });
    return () => {
      cancelled = true;
    };
  }, [root, rereads]);

  async function act(run: () => Promise<void>) {
    setFailure(null);
    try {
      await run();
      setRereads((count) => count + 1);
      onChanged();
    } catch (error) {
      setFailure(errorMessage(error));
    }
  }

  async function confirmDelete(entry: ChatEntry) {
    setBusy(true);
    await act(async () => {
      await deleteChat(root, entry.id);
      onDeleted(entry.id);
    });
    setBusy(false);
    setDeleting(null);
  }

  return (
    <section className="settings-section" aria-labelledby={headingId}>
      <h3 id={headingId} className="visually-hidden">
        Архив чатов
      </h3>
      {failure !== null && (
        <p role="alert" className="error">
          {failure}
        </p>
      )}
      {chats !== null && chats.length === 0 && <p className="settings-sub">Архив пуст</p>}
      {chats !== null && chats.length > 0 && (
        <ul className="archive-list">
          {chats.map((entry) => (
            <li key={entry.id} className="archive-row">
              <span className="archive-title" title={entry.title}>
                {entry.title}
              </span>
              <button
                type="button"
                className="chat-action"
                aria-label={`Вернуть «${entry.title}»`}
                onClick={() => void act(() => archiveChat(root, entry.id, false))}
              >
                Вернуть
              </button>
              <button
                type="button"
                className="chat-action chat-action--danger"
                aria-label={`Удалить «${entry.title}»`}
                onClick={() => setDeleting(entry)}
              >
                Удалить
              </button>
            </li>
          ))}
        </ul>
      )}
      {deleting && (
        <ConfirmDialog
          message={`Чат «${deleting.title}» удалится без возврата. Документы, оформленные из него, останутся в проекте.`}
          confirmLabel="Удалить"
          busy={busy}
          onConfirm={() => void confirmDelete(deleting)}
          onCancel={() => setDeleting(null)}
        />
      )}
    </section>
  );
}

const SECTIONS: { group: string; items: { id: SettingsTab; label: string; icon: string }[] }[] = [
  {
    group: "Приложение",
    items: [
      { id: "profile", label: "Профиль", icon: "M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4 21a8 8 0 0 1 16 0" },
      { id: "mode", label: "Режим", icon: "M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3zM5 17a3 3 0 0 1 3-3h11" },
    ],
  },
  {
    group: "Проект",
    items: [
      { id: "folder", label: "Папка", icon: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" },
      { id: "layers", label: "Слои", icon: "M12 3l9 5-9 5-9-5zM3 12.5l9 5 9-5M3 17l9 5 9-5" },
      { id: "consents", label: "Разрешения", icon: "M12 3l8 3v6c0 4.5-3.4 8-8 9-4.6-1-8-4.5-8-9V6z" },
      { id: "archive", label: "Архив чатов", icon: "M3 5h18v4H3zM5 9v10h14V9M10 13h4" },
    ],
  },
];

const FOCUSABLE = 'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [href], [tabindex]:not([tabindex="-1"])';

const LABELS =Object.fromEntries(SECTIONS.flatMap((section) => section.items.map((item) => [item.id, item.label]))) as Record<
  SettingsTab,
  string
>;

/** What each section is for, told under its title. */
const ABOUT: Record<SettingsTab, string> = {
  profile: "Кто подключён к приложению и как оно выглядит.",
  mode: "С чем работает приложение: с вашими проектами или со встроенным примером.",
  folder: "Проект, который открыт сейчас.",
  layers:
    "Приложение сверяет три части проекта: что просил заказчик, что записала команда и что сделано в коде. Это и есть слои. Здесь видно, к какому слою отнесён каждый файл, и слой можно сменить.",
  consents: "Куда можно отправлять файлы этого проекта. Пока разрешения нет, они остаются на этом компьютере.",
  archive: "Чаты, убранные из списка. Их можно вернуть или удалить навсегда.",
};

const THEMES: [Theme, string][] = [
  ["light", "Светлая"],
  ["dark", "Тёмная"],
  ["system", "Как в системе"],
];

/**
 * The profile's settings as a modal window: a menu of the app's sections (profile with read-only accounts and
 * the theme, the mode) and the open project's (its folder — picked through the system dialog, or the test project with its reset in
 * the test mode —, the layers of its files, both upload consents and the archive of its chats) beside the chosen one. Consents are null in the
 * test mode, which sends nothing anywhere. `running` names what runs now, holding the mode and the reset. Escape,
 * «Закрыть» and a click beside the window close it.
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
  onOpenOwnFolder = () => {},
  pickError = null,
  onChatsChanged,
  onChatDeleted,
  running,
  onResetTestProject,
  notebookConsent,
  editModelConsent,
  knowledge,
  withoutNotebook = false,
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
  /** The test mode's way to an own folder: the system picker first, the normal mode once a folder is picked. */
  onOpenOwnFolder?: () => void;
  pickError?: string | null;
  onChatsChanged: () => void;
  onChatDeleted: (id: string) => void;
  running: string | null;
  onResetTestProject: () => Promise<void>;
  notebookConsent: ConsentControl | null;
  editModelConsent: ConsentControl | null;
  knowledge: KnowledgeStatus | null;
  /** The window went on without the notebook's sign-in: no sync runs, so the layers cannot be marked again. */
  withoutNotebook?: boolean;
}) {
  const ids = useId();
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  const shownTab = useRef<HTMLButtonElement>(null);
  const marker = useRef<HTMLSpanElement>(null);
  const windowRef = useRef<HTMLDivElement>(null);

  /** Wraps Tab from the window's last control to its first and Shift+Tab back, so focus never leaves the modal. */
  function keepFocusInside(event: KeyboardEvent) {
    const box = windowRef.current;
    if (!box) return;
    const controls = [...box.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((element) => !element.closest("[hidden]"));
    if (controls.length === 0) return;
    const first = controls[0];
    const last = controls[controls.length - 1];
    const active = document.activeElement;
    const outside = !box.contains(active);
    if (event.shiftKey && (active === first || outside)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (active === last || outside)) {
      event.preventDefault();
      first.focus();
    }
  }

  /** Puts the marker under the chosen section; after the first placement it slides there (see .settings-marker). */
  useLayoutEffect(() => {
    const mark = marker.current;
    const chosen = shownTab.current;
    if (!mark || !chosen) return;
    mark.style.transform = `translateY(${chosen.offsetTop}px)`;
    mark.style.height = `${chosen.offsetHeight}px`;
    if (!mark.classList.contains("settings-marker--moving")) {
      const frame = requestAnimationFrame(() => mark.classList.add("settings-marker--moving"));
      return () => cancelAnimationFrame(frame);
    }
  }, [tab]);

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    shownTab.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (document.querySelector('[role="alertdialog"]')) return;
      if (event.key === "Escape") onCloseRef.current();
      if (event.key === "Tab") keepFocusInside(event);
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  const tabId = (name: SettingsTab) => `${ids}-tab-${name}`;
  const panelId = `${ids}-panel`;
  const aboutId = `${ids}-about`;

  return (
    <div className="modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && onClose()}>
      <div ref={windowRef} role="dialog" aria-modal="true" aria-label="Профиль и настройки" className="modal settings">
        <div role="tablist" aria-label="Разделы настроек" aria-orientation="vertical" className="settings-menu">
          <span ref={marker} aria-hidden="true" className="settings-marker" />
          {SECTIONS.map((section) => (
            <div key={section.group} role="presentation" className="settings-menu-group">
              <span role="presentation" className="settings-caption">
                {section.group}
              </span>
              {section.items.map((item) => (
                <button
                  key={item.id}
                  ref={item.id === tab ? shownTab : undefined}
                  id={tabId(item.id)}
                  type="button"
                  role="tab"
                  aria-selected={tab === item.id}
                  aria-controls={panelId}
                  className="settings-menu-item"
                  onClick={() => onTab(item.id)}
                >
                  <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                    <path d={item.icon} />
                  </svg>
                  {item.label}
                </button>
              ))}
            </div>
          ))}
        </div>

        <div key={tab} role="tabpanel" id={panelId} aria-labelledby={tabId(tab)} aria-describedby={aboutId} className="settings-panel">
          <div className="settings-head">
            <h2 className="settings-title">
              {LABELS[tab]}
            </h2>
            <button type="button" className="icon-button" aria-label="Закрыть" title="Закрыть" onClick={onClose}>
              <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round">
                <path d="M6 6l12 12M18 6 6 18" />
              </svg>
            </button>
          </div>
          <p id={aboutId} className="settings-about">
            {ABOUT[tab]}
          </p>

          {tab === "profile" && (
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
              <section className="settings-section settings-theme" aria-labelledby={`${ids}-theme`}>
                <h3 id={`${ids}-theme`} className="settings-caption">
                  Тема
                </h3>
                {settings && (
                  <div role="radiogroup" aria-labelledby={`${ids}-theme`} className="segmented">
                    {THEMES.map(([theme, label]) => (
                      <button
                        key={theme}
                        type="button"
                        role="radio"
                        aria-checked={settings.theme === theme}
                        className="segmented-item"
                        disabled={saving}
                        onClick={() => onSave({ ...settings, theme })}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                )}
                {settingsError && (
                  <p role="alert" className="error">
                    {settingsError}
                  </p>
                )}
              </section>
            </>
          )}

          {tab === "mode" && (
            <section className="settings-section">
              {settings ? (
                <ModeSettings settings={settings} saving={saving} running={running} onSave={onSave} />
              ) : (
                !settingsError && <p className="settings-loading">Загрузка настроек…</p>
              )}
              {settingsError && <p className="error">{settingsError}</p>}
            </section>
          )}

          {tab === "folder" &&
            (settings ? (
              <FolderCard
                test={settings.mode === "test"}
                root={root}
                running={running}
                saving={saving}
                problem={pickError ?? settingsError}
                onPickFolder={onPickFolder}
                onOpenOwnFolder={onOpenOwnFolder}
                onReset={onResetTestProject}
              />
            ) : settingsError ? (
              <p role="alert" className="error">
                {settingsError}
              </p>
            ) : (
              <p className="settings-loading">Загрузка настроек…</p>
            ))}

          {tab === "layers" &&
            (root.trim() !== "" ? (
              <LayersSettings
                key={root.trim()}
                root={root.trim()}
                knowledge={knowledge}
                allowed={editModelConsent === null || editModelConsent.consent?.allowed !== false}
                withoutNotebook={withoutNotebook}
                onConsents={() => onTab("consents")}
              />
            ) : (
              <p className="settings-sub">Сначала выберите папку проекта</p>
            ))}

          {tab === "consents" && (
            <section className="settings-section">
              {notebookConsent && editModelConsent ? (
                <ul className="consents">
                  <ConsentSwitch name="Gemini Notebook" sub="Ответы, сводка, сверка, документ, медиа" control={notebookConsent} />
                  <ConsentSwitch name="Claude Code" sub="Разметка слоёв и правки, расходует лимит подписки" control={editModelConsent} />
                </ul>
              ) : (
                <p className="settings-sub">Тестовый режим ничего не отправляет — разрешения не нужны.</p>
              )}
            </section>
          )}

          {tab === "archive" &&
            (root.trim() !== "" ? (
              <ArchivedChats root={root.trim()} onChanged={onChatsChanged} onDeleted={onChatDeleted} />
            ) : (
              <p className="settings-sub">Сначала выберите папку проекта</p>
            ))}
        </div>
      </div>
    </div>
  );
}
