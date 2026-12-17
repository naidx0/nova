// The toaster, loaded after the first paint with sonner (message.tsx loadToasts), so none of it weighs on the launch.
// At most three notices stack in the chat's corner, above its composer, the newest in front; one under the pointer
// holds the whole stack. Each is the update sheet's glass (theme.css .toast): an icon for its kind, the kit's ghost
// close button and a washed action.
import { Toaster, toast } from "sonner";
import { CheckCircle, Ring, X, glyph } from "./icons";

export { Toaster, toast };
// Phosphor Regular x-circle, warning and info: the brand book's xc (Failed), warn and info. The chat bubble with dots
// (AlertCircle) means Needs you alone, and only a notice about one wears it (workbench.tsx tell).
const XCircle = glyph(
  "M165.66,101.66,139.31,128l26.35,26.34a8,8,0,0,1-11.32,11.32L128,139.31l-26.34,26.35a8,8,0,0,1-11.32-11.32L116.69,128,90.34,101.66a8,8,0,0,1,11.32-11.32L128,116.69l26.34-26.35a8,8,0,0,1,11.32,11.32ZM232,128A104,104,0,1,1,128,24,104.11,104.11,0,0,1,232,128Zm-16,0a88,88,0,1,0-88,88A88.1,88.1,0,0,0,216,128Z",
);
const Warning = glyph(
  "M236.8,188.09,149.35,36.22h0a24.76,24.76,0,0,0-42.7,0L19.2,188.09a23.51,23.51,0,0,0,0,23.72A24.35,24.35,0,0,0,40.55,224h174.9a24.35,24.35,0,0,0,21.33-12.19A23.51,23.51,0,0,0,236.8,188.09ZM222.93,203.8a8.5,8.5,0,0,1-7.48,4.2H40.55a8.5,8.5,0,0,1-7.48-4.2,7.59,7.59,0,0,1,0-7.72L120.52,44.21a8.75,8.75,0,0,1,15,0l87.45,151.87A7.59,7.59,0,0,1,222.93,203.8ZM120,144V104a8,8,0,0,1,16,0v40a8,8,0,0,1-16,0Zm20,36a12,12,0,1,1-12-12A12,12,0,0,1,140,180Z",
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
