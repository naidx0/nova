// The toaster, loaded after the first paint with sonner (message.tsx loadToasts), so none of it weighs on the launch.
// At most three notices stack in the chat's corner, above its composer, the newest in front; one under the pointer
// holds the whole stack. Each is the update sheet's glass (theme.css .toast): an icon for its kind, the kit's ghost
// close button and a washed action.
import { Toaster, toast } from "sonner";
import { CheckCircle, Ring, Warning, X, glyph } from "./icons";

export { Toaster, toast };
// Phosphor Regular x-circle, warning and info: the brand book's xc (Failed), warn and info. The chat bubble with dots
// (AlertCircle) means Needs you alone, and only a notice about one wears it (workbench.tsx tell).
const XCircle = glyph(
  "M165.66,101.66,139.31,128l26.35,26.34a8,8,0,0,1-11.32,11.32L128,139.31l-26.34,26.35a8,8,0,0,1-11.32-11.32L116.69,128,90.34,101.66a8,8,0,0,1,11.32-11.32L128,116.69l26.34-26.35a8,8,0,0,1,11.32,11.32ZM232,128A104,104,0,1,1,128,24,104.11,104.11,0,0,1,232,128Zm-16,0a88,88,0,1,0-88,88A88.1,88.1,0,0,0,216,128Z",
);
const Info = glyph(
  "M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24Zm0,192a88,88,0,1,1,88-88A88.1,88.1,0,0,1,128,216Zm16-40a8,8,0,0,1-8,8,16,16,0,0,1-16-16V128a8,8,0,0,1,0-16,16,16,0,0,1,16,16v40A8,8,0,0,1,144,176ZM112,84a12,12,0,1,1,12,12A12,12,0,0,1,112,84Z",
);
export const toaster = {
  position: "bottom-right",
  visibleToasts: 3,
  // Its height above the composer is theme.css's: it rises as the composer grows.
  offset: { right: 20 },
  // Sonner writes its own 356 px width inline on the stack; this is BRAND.md's 360 px.
  style: { "--width": "360px" } as React.CSSProperties,
  closeButton: true,
  icons: { success: <CheckCircle />, info: <Info />, warning: <Warning />, error: <XCircle />, loading: <Ring />, close: <X /> },
  toastOptions: {
    unstyled: true,
    closeButtonAriaLabel: "Dismiss",
    classNames: {
      toast: "toast", content: "toastBody", title: "toastTitle", description: "toastNote", icon: "toastIcon",
      actionButton: "sq row toastAction", cancelButton: "sq row toastAction", closeButton: "sq ghost toastClose",
    },
  },
} as const;
