import { RefObject, useRef, useState } from "react";

import { errorMessage, formatSettings } from "./api";
import { align, aligns, NotAligned } from "./align";
import type { EditorHandle } from "./CodeEditor";

const NOT_THIS_LANGUAGE = "Оформить нельзя: оформляются Markdown, TypeScript, JavaScript, JSON, CSS и Vue";
const TOO_LARGE = "Оформить нельзя: файл слишком большой";
const TYPED_MEANWHILE = "Текст изменился, пока оформлялся, — нажмите «Оформить» ещё раз";

/**
 * «Оформить» of the file typed in `editor`: aligns its text in one step of undo, as the project's own settings say, and
 * saves nothing. `refusal` is why such a file is not aligned at all, `told` what came of the last press, until the text
 * is typed over.
 */
export function useAlign({
  root,
  path,
  text,
  tooLarge,
  editor,
}: {
  root: string | null;
  path: string;
  text: string;
  tooLarge: boolean;
  editor: RefObject<EditorHandle | null>;
}) {
  const [last, setLast] = useState<{ of: string; message: string } | null>(null);
  const running = useRef(false);
  const typed = useRef(text);
  typed.current = text;
  const refusal = tooLarge ? TOO_LARGE : aligns(path) ? null : NOT_THIS_LANGUAGE;

  async function run() {
    if (refusal !== null) return setLast({ of: text, message: refusal });
    if (running.current || root === null) return;
    running.current = true;
    setLast({ of: text, message: "Оформляю…" });
    let from: string | null = null;
    try {
      const { options, file, unread } = await formatSettings(root, path);
      from = file;
      const aligned = await align(path, text, options);
      if (typed.current !== text) return setLast({ of: typed.current, message: TYPED_MEANWHILE });
      const done = aligned === text ? "Уже оформлено" : "Оформлено";
      if (aligned !== text) editor.current?.retype(aligned);
      setLast({ of: aligned, message: unread === null ? done : `${done} без настроек проекта: ${unread} приложение не читает` });
    } catch (failure) {
      if (typed.current !== text) return setLast({ of: typed.current, message: TYPED_MEANWHILE });
      if (failure instanceof NotAligned && failure.offset !== null) {
        const line = text.slice(0, failure.offset).split("\n").length;
        editor.current?.show(failure.offset);
        editor.current?.focus();
        return setLast({ of: text, message: `Оформить не вышло: ошибка в строке ${line}, текст не изменён` });
      }
      const why = failure instanceof NotAligned && from !== null ? `настройки ${from} не подходят — ${failure.message}` : errorMessage(failure);
      setLast({ of: text, message: `Оформить не вышло: ${why}` });
    } finally {
      running.current = false;
    }
  }

  return { refusal, told: last?.of === text ? last.message : "", run: () => void run() };
}
