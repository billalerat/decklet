import { useEffect, useRef } from 'react';

interface Props {
  title: string;
  detail: string;
  confirmLabel: string;
  onConfirm: () => void;
  onClose: () => void;
}

export function ConfirmDialog({ title, detail, confirmLabel, onConfirm, onClose }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  return (
    <dialog
      ref={ref}
      onCancel={onClose}
      className="m-auto w-96 rounded-xl border border-line bg-panel p-5 text-ink shadow-2xl backdrop:bg-black/60"
    >
      <h2 className="text-base font-semibold">{title}</h2>
      <p className="mt-2 text-muted">{detail}</p>
      <div className="mt-5 flex justify-end gap-2">
        <button className="control" onClick={onClose}>Annuler</button>
        <button
          className="control border-danger/60 text-danger"
          onClick={() => {
            onConfirm();
            onClose();
          }}
        >
          {confirmLabel}
        </button>
      </div>
    </dialog>
  );
}
