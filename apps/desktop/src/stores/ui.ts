import { create } from "zustand";

export type ToastKind = "success" | "error" | "info";

export interface ToastItem {
  id: string;
  kind: ToastKind;
  title: string;
  message?: string;
}

interface UiState {
  task: string | null;
  toasts: ToastItem[];
  commandOpen: boolean;
  setTask: (message: string | null) => void;
  pushToast: (toast: Omit<ToastItem, "id">) => void;
  dismissToast: (id: string) => void;
  setCommandOpen: (open: boolean) => void;
}

function makeId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) {
    return crypto.randomUUID();
  }
  return `${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

export const useUiStore = create<UiState>((set) => ({
  task: null,
  toasts: [],
  commandOpen: false,
  setTask: (message) => set({ task: message }),
  pushToast: (toast) => {
    const id = makeId();
    set((state) => ({ toasts: [...state.toasts, { ...toast, id }] }));
    window.setTimeout(() => {
      set((state) => ({ toasts: state.toasts.filter((item) => item.id !== id) }));
    }, toast.kind === "error" ? 9000 : 4500);
  },
  dismissToast: (id) =>
    set((state) => ({ toasts: state.toasts.filter((item) => item.id !== id) })),
  setCommandOpen: (open) => set({ commandOpen: open }),
}));
