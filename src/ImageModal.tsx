import { useEffect, useRef, useState } from "react";

/**
 * The kept infographic alone over the window, with no buttons: a click on the image switches between fitting the
 * window and its natural size; Esc or a click beside it closes it, and focus goes back where it was.
 */
export function ImageModal({ src, alt, onClose }: { src: string; alt: string; onClose: () => void }) {
  const [natural, setNatural] = useState(false);
  const dialog = useRef<HTMLDivElement>(null);
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useEffect(() => {
    const returnTo = document.activeElement as HTMLElement | null;
    dialog.current?.focus();
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onCloseRef.current();
    };
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("keydown", onKey);
      returnTo?.focus?.();
    };
  }, []);

  return (
    <div
      ref={dialog}
      role="dialog"
      aria-modal="true"
      aria-label={alt}
      tabIndex={-1}
      className={natural ? "image-modal image-modal--natural" : "image-modal"}
      onClick={(event) => event.target === event.currentTarget && onClose()}
    >
      <img src={src} alt={alt} onClick={() => setNatural((current) => !current)} />
    </div>
  );
}
