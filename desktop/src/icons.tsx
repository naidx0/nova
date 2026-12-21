import { useEffect, useRef } from "react";
import { loop } from "./motion";
import { initialOf, isPhoto, isPortrait, profileArt, type Profile } from "./profile";

// Phosphor Regular paths from the Brand Book and Round 18 ICONS maps.
export function glyph(path: string) {
  return function Icon(props: React.SVGProps<SVGSVGElement>) {
    return (
      <svg
        aria-hidden="true"
        viewBox="0 0 256 256"
        fill="currentColor"
        {...props}
      >
        <path d={path} />
      </svg>
    );
  };
}
export const SquarePen = glyph(
  "M229.66,58.34l-32-32a8,8,0,0,0-11.32,0l-96,96A8,8,0,0,0,88,128v32a8,8,0,0,0,8,8h32a8,8,0,0,0,5.66-2.34l96-96A8,8,0,0,0,229.66,58.34ZM124.69,152H104V131.31l64-64L188.69,88ZM200,76.69,179.31,56,192,43.31,212.69,64ZM224,128v80a16,16,0,0,1-16,16H48a16,16,0,0,1-16-16V48A16,16,0,0,1,48,32h80a8,8,0,0,1,0,16H48V208H208V128a8,8,0,0,1,16,0Z",
);
export const Search = glyph(
  "M229.66,218.34l-50.07-50.06a88.11,88.11,0,1,0-11.31,11.31l50.06,50.07a8,8,0,0,0,11.32-11.32ZM40,112a72,72,0,1,1,72,72A72.08,72.08,0,0,1,40,112Z",
);
export const Settings2 = glyph(
  "M128,80a48,48,0,1,0,48,48A48.05,48.05,0,0,0,128,80Zm0,80a32,32,0,1,1,32-32A32,32,0,0,1,128,160Zm109.94-52.79a8,8,0,0,0-3.89-5.4l-29.83-17-.12-33.62a8,8,0,0,0-2.83-6.08,111.91,111.91,0,0,0-36.72-20.67,8,8,0,0,0-6.46.59L128,41.85,97.88,25a8,8,0,0,0-6.47-.6A112.1,112.1,0,0,0,54.73,45.15a8,8,0,0,0-2.83,6.07l-.15,33.65-29.83,17a8,8,0,0,0-3.89,5.4,106.47,106.47,0,0,0,0,41.56,8,8,0,0,0,3.89,5.4l29.83,17,.12,33.62a8,8,0,0,0,2.83,6.08,111.91,111.91,0,0,0,36.72,20.67,8,8,0,0,0,6.46-.59L128,214.15,158.12,231a7.91,7.91,0,0,0,3.9,1,8.09,8.09,0,0,0,2.57-.42,112.1,112.1,0,0,0,36.68-20.73,8,8,0,0,0,2.83-6.07l.15-33.65,29.83-17a8,8,0,0,0,3.89-5.4A106.47,106.47,0,0,0,237.94,107.21Zm-15,34.91-28.57,16.25a8,8,0,0,0-3,3c-.58,1-1.19,2.06-1.81,3.06a7.94,7.94,0,0,0-1.22,4.21l-.15,32.25a95.89,95.89,0,0,1-25.37,14.3L134,199.13a8,8,0,0,0-3.91-1h-.19c-1.21,0-2.43,0-3.64,0a8.08,8.08,0,0,0-4.1,1l-28.84,16.1A96,96,0,0,1,67.88,201l-.11-32.2a8,8,0,0,0-1.22-4.22c-.62-1-1.23-2-1.8-3.06a8.09,8.09,0,0,0-3-3.06l-28.6-16.29a90.49,90.49,0,0,1,0-28.26L61.67,97.63a8,8,0,0,0,3-3c.58-1,1.19-2.06,1.81-3.06a7.94,7.94,0,0,0,1.22-4.21l.15-32.25a95.89,95.89,0,0,1,25.37-14.3L122,56.87a8,8,0,0,0,4.1,1c1.21,0,2.43,0,3.64,0a8.08,8.08,0,0,0,4.1-1l28.84-16.1A96,96,0,0,1,188.12,55l.11,32.2a8,8,0,0,0,1.22,4.22c.62,1,1.23,2,1.8,3.06a8.09,8.09,0,0,0,3,3.06l28.6,16.29A90.49,90.49,0,0,1,222.9,142.12Z",
);
export const LayoutGrid = glyph(
  "M104,40H56A16,16,0,0,0,40,56v48a16,16,0,0,0,16,16h48a16,16,0,0,0,16-16V56A16,16,0,0,0,104,40Zm0,64H56V56h48v48Zm96-64H152a16,16,0,0,0-16,16v48a16,16,0,0,0,16,16h48a16,16,0,0,0,16-16V56A16,16,0,0,0,200,40Zm0,64H152V56h48v48Zm-96,32H56a16,16,0,0,0-16,16v48a16,16,0,0,0,16,16h48a16,16,0,0,0,16-16V152A16,16,0,0,0,104,136Zm0,64H56V152h48v48Zm96-64H152a16,16,0,0,0-16,16v48a16,16,0,0,0,16,16h48a16,16,0,0,0,16-16V152A16,16,0,0,0,200,136Zm0,64H152V152h48v48Z",
);
export const PanelLeft = glyph(
  "M216,40H40A16,16,0,0,0,24,56V200a16,16,0,0,0,16,16H216a16,16,0,0,0,16-16V56A16,16,0,0,0,216,40ZM40,56H80V200H40ZM216,200H96V56H216V200Z",
);
export const Star = glyph(
  "M239.18,97.26A16.38,16.38,0,0,0,224.92,86l-59-4.76L143.14,26.15a16.36,16.36,0,0,0-30.27,0L90.11,81.23,31.08,86a16.46,16.46,0,0,0-9.37,28.86l45,38.83L53,211.75a16.38,16.38,0,0,0,24.5,17.82L128,198.49l50.53,31.08A16.4,16.4,0,0,0,203,211.75l-13.76-58.07,45-38.83A16.43,16.43,0,0,0,239.18,97.26Zm-15.34,5.47-48.7,42a8,8,0,0,0-2.56,7.91l14.88,62.8a.37.37,0,0,1-.17.48c-.18.14-.23.11-.38,0l-54.72-33.65a8,8,0,0,0-8.38,0L69.09,215.94c-.15.09-.19.12-.38,0a.37.37,0,0,1-.17-.48l14.88-62.8a8,8,0,0,0-2.56-7.91l-48.7-42c-.12-.1-.23-.19-.13-.5s.18-.27.33-.29l63.92-5.16A8,8,0,0,0,103,91.86l24.62-59.61c.08-.17.11-.25.35-.25s.27.08.35.25L153,91.86a8,8,0,0,0,6.75,4.92l63.92,5.16c.15,0,.24,0,.33.29S224,102.63,223.84,102.73Z",
);
export const CheckCircle = glyph(
  "M173.66,98.34a8,8,0,0,1,0,11.32l-56,56a8,8,0,0,1-11.32,0l-24-24a8,8,0,0,1,11.32-11.32L112,148.69l50.34-50.35A8,8,0,0,1,173.66,98.34ZM232,128A104,104,0,1,1,128,24,104.11,104.11,0,0,1,232,128Zm-16,0a88,88,0,1,0-88,88A88.1,88.1,0,0,0,216,128Z",
);
export const Check = glyph(
  "M229.66,77.66l-128,128a8,8,0,0,1-11.32,0l-56-56a8,8,0,0,1,11.32-11.32L96,188.69,218.34,66.34a8,8,0,0,1,11.32,11.32Z",
);
export const Pin = glyph(
  "M235.32,81.37,174.63,20.69a16,16,0,0,0-22.63,0L98.37,74.49c-10.66-3.34-35-7.37-60.4,13.14a16,16,0,0,0-1.29,23.78L85,159.71,42.34,202.34a8,8,0,0,0,11.32,11.32L96.29,171l48.29,48.29A16,16,0,0,0,155.9,224c.38,0,.75,0,1.13,0a15.93,15.93,0,0,0,11.64-6.33c19.64-26.1,17.75-47.32,13.19-60L235.33,104A16,16,0,0,0,235.32,81.37ZM224,92.69h0l-57.27,57.46a8,8,0,0,0-1.49,9.22c9.46,18.93-1.8,38.59-9.34,48.62L48,100.08c12.08-9.74,23.64-12.31,32.48-12.31A40.13,40.13,0,0,1,96.81,91a8,8,0,0,0,9.25-1.51L163.32,32,224,92.68Z",
);
export const ChevronDown = glyph(
  "M213.66,101.66l-80,80a8,8,0,0,1-11.32,0l-80-80A8,8,0,0,1,53.66,90.34L128,164.69l74.34-74.35a8,8,0,0,1,11.32,11.32Z",
);
export const ChevronRight = glyph(
  "M181.66,133.66l-80,80a8,8,0,0,1-11.32-11.32L164.69,128,90.34,53.66a8,8,0,0,1,11.32-11.32l80,80A8,8,0,0,1,181.66,133.66Z",
);
export const ArrowUp = glyph(
  "M205.66,117.66a8,8,0,0,1-11.32,0L136,59.31V216a8,8,0,0,1-16,0V59.31L61.66,117.66a8,8,0,0,1-11.32-11.32l72-72a8,8,0,0,1,11.32,0l72,72A8,8,0,0,1,205.66,117.66Z",
);
export const Square = glyph(
  "M200,40H56A16,16,0,0,0,40,56V200a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V56A16,16,0,0,0,200,40Zm0,160H56V56H200V200Z",
);
// Open outside Nova: a page in the system browser, a file in the system's own app (Phosphor ArrowSquareOut).
export const ExternalLink = glyph(
  "M224,104a8,8,0,0,1-16,0V59.32l-66.33,66.34a8,8,0,0,1-11.32-11.32L196.68,48H152a8,8,0,0,1,0-16h64a8,8,0,0,1,8,8Zm-40,24a8,8,0,0,0-8,8v72H48V80h72a8,8,0,0,0,0-16H48A16,16,0,0,0,32,80V208a16,16,0,0,0,16,16H176a16,16,0,0,0,16-16V136A8,8,0,0,0,184,128Z",
);
export const FolderOpen = glyph(
  "M216,72H130.67L102.93,51.2a16.12,16.12,0,0,0-9.6-3.2H40A16,16,0,0,0,24,64V200a16,16,0,0,0,16,16H216.89A15.13,15.13,0,0,0,232,200.89V88A16,16,0,0,0,216,72Zm0,128H40V64H93.33L123.2,86.4A8,8,0,0,0,128,88h88Z",
);
export const Monitor = glyph(
  "M208,40H48A24,24,0,0,0,24,64V176a24,24,0,0,0,24,24h72v16H96a8,8,0,0,0,0,16h64a8,8,0,0,0,0-16H136V200h72a24,24,0,0,0,24-24V64A24,24,0,0,0,208,40ZM48,56H208a8,8,0,0,1,8,8v80H40V64A8,8,0,0,1,48,56ZM208,184H48a8,8,0,0,1-8-8V160H216v16A8,8,0,0,1,208,184Z",
);
const Laptop = glyph(
  "M232,168h-8V72a24,24,0,0,0-24-24H56A24,24,0,0,0,32,72v96H24a8,8,0,0,0-8,8v16a24,24,0,0,0,24,24H216a24,24,0,0,0,24-24V176A8,8,0,0,0,232,168ZM48,72a8,8,0,0,1,8-8H200a8,8,0,0,1,8,8v96H48ZM224,192a8,8,0,0,1-8,8H40a8,8,0,0,1-8-8v-8H224ZM152,88a8,8,0,0,1-8,8H112a8,8,0,0,1,0-16h32A8,8,0,0,1,152,88Z",
);
const Server = glyph(
  "M208,136H48a16,16,0,0,0-16,16v48a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V152A16,16,0,0,0,208,136Zm0,64H48V152H208v48Zm0-160H48A16,16,0,0,0,32,56v48a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V56A16,16,0,0,0,208,40Zm0,64H48V56H208v48ZM192,80a12,12,0,1,1-12-12A12,12,0,0,1,192,80Zm0,96a12,12,0,1,1-12-12A12,12,0,0,1,192,176Z",
);
export function machineIcon(form?: string | null) {
  switch (form?.trim()) {
    case "laptop": return Laptop;
    case "monitor":
    case "desktop": return Monitor;
    case "server": return Server;
    case "phone": return Phone;
    case "tablet": return Tablet;
    default: return Computer;
  }
}
export function MachineBadge({ name }: { name?: string }) {
  return name ? (
    <span className="machineBadge" title={"Runs on " + name}>
      <Monitor /><bdi className="truncate">{name}</bdi>
    </span>
  ) : null;
}
export const GitBranch = glyph(
  "M232,64a32,32,0,1,0-40,31v17a8,8,0,0,1-8,8H96a23.84,23.84,0,0,0-8,1.38V95a32,32,0,1,0-16,0v66a32,32,0,1,0,16,0V144a8,8,0,0,1,8-8h88a24,24,0,0,0,24-24V95A32.06,32.06,0,0,0,232,64ZM64,64A16,16,0,1,1,80,80,16,16,0,0,1,64,64ZM96,192a16,16,0,1,1-16-16A16,16,0,0,1,96,192ZM200,80a16,16,0,1,1,16-16A16,16,0,0,1,200,80Z",
);
export const WifiSlash = glyph(
  "M213.92,210.62a8,8,0,1,1-11.84,10.76l-52-57.15a60,60,0,0,0-57.41,7.24,8,8,0,1,1-9.42-12.93A75.43,75.43,0,0,1,128,144c1.28,0,2.55,0,3.82.1L104.9,114.49A108,108,0,0,0,61,135.31,8,8,0,0,1,49.73,134,8,8,0,0,1,51,122.77a124.27,124.27,0,0,1,41.71-21.66L69.37,75.4a155.43,155.43,0,0,0-40.29,24A8,8,0,0,1,18.92,87,171.87,171.87,0,0,1,58,62.86L42.08,45.38A8,8,0,1,1,53.92,34.62ZM128,192a12,12,0,1,0,12,12A12,12,0,0,0,128,192ZM237.08,87A172.3,172.3,0,0,0,106,49.4a8,8,0,1,0,2,15.87A158.33,158.33,0,0,1,128,64a156.25,156.25,0,0,1,98.92,35.37A8,8,0,0,0,237.08,87ZM195,135.31a8,8,0,0,0,11.24-1.3,8,8,0,0,0-1.3-11.24,124.25,124.25,0,0,0-51.73-24.2A8,8,0,1,0,150,114.24,108.12,108.12,0,0,1,195,135.31Z",
);
export const Plus = glyph(
  "M224,128a8,8,0,0,1-8,8H136v80a8,8,0,0,1-16,0V136H40a8,8,0,0,1,0-16h80V40a8,8,0,0,1,16,0v80h80A8,8,0,0,1,224,128Z",
);
export const AtSign = glyph(
  "M128,24a104,104,0,0,0,0,208c21.51,0,44.1-6.48,60.43-17.33a8,8,0,0,0-8.86-13.33C166,210.38,146.21,216,128,216a88,88,0,1,1,88-88c0,26.45-10.88,32-20,32s-20-5.55-20-32V88a8,8,0,0,0-16,0v4.26a48,48,0,1,0,5.93,65.1c6,12,16.35,18.64,30.07,18.64,22.54,0,36-17.94,36-48A104.11,104.11,0,0,0,128,24Zm0,136a32,32,0,1,1,32-32A32,32,0,0,1,128,160Z",
);
export const Slash = glyph(
  "M214.64,41.36a32,32,0,0,0-50.2,38.89L80.25,164.44a32.06,32.06,0,0,0-38.89,4.94h0a32,32,0,1,0,50.2,6.37l84.19-84.19a32,32,0,0,0,38.89-50.2Zm-139.33,162a16,16,0,0,1-22.64-22.64h0a16,16,0,0,1,22.63,0h0A16,16,0,0,1,75.31,203.33Zm128-128a16,16,0,1,1,0-22.63A16,16,0,0,1,203.33,75.3Z",
);
export const FileCode2 = glyph(
  "M181.66,146.34a8,8,0,0,1,0,11.32l-24,24a8,8,0,0,1-11.32-11.32L164.69,152l-18.35-18.34a8,8,0,0,1,11.32-11.32Zm-72-24a8,8,0,0,0-11.32,0l-24,24a8,8,0,0,0,0,11.32l24,24a8,8,0,0,0,11.32-11.32L91.31,152l18.35-18.34A8,8,0,0,0,109.66,122.34ZM216,88V216a16,16,0,0,1-16,16H56a16,16,0,0,1-16-16V40A16,16,0,0,1,56,24h96a8,8,0,0,1,5.66,2.34l56,56A8,8,0,0,1,216,88Zm-56-8h28.69L160,51.31Zm40,136V96H152a8,8,0,0,1-8-8V40H56V216H200Z",
);
export const Code2 = glyph(
  "M69.12,94.15,28.5,128l40.62,33.85a8,8,0,1,1-10.24,12.29l-48-40a8,8,0,0,1,0-12.29l48-40a8,8,0,0,1,10.24,12.3Zm176,27.7-48-40a8,8,0,1,0-10.24,12.3L227.5,128l-40.62,33.85a8,8,0,1,0,10.24,12.29l48-40a8,8,0,0,0,0-12.29ZM162.73,32.48a8,8,0,0,0-10.25,4.79l-64,176a8,8,0,0,0,4.79,10.26A8.14,8.14,0,0,0,96,224a8,8,0,0,0,7.52-5.27l64-176A8,8,0,0,0,162.73,32.48Z",
);
export const ScanSearch = glyph(
  "M208,24H72A32,32,0,0,0,40,56V224a8,8,0,0,0,8,8H192a8,8,0,0,0,0-16H56a16,16,0,0,1,16-16H208a8,8,0,0,0,8-8V32A8,8,0,0,0,208,24ZM120,40h48v72L148.79,97.6a8,8,0,0,0-9.6,0L120,112Zm80,144H72a31.82,31.82,0,0,0-16,4.29V56A16,16,0,0,1,72,40h32v88a8,8,0,0,0,12.8,6.4L144,114l27.21,20.4A8,8,0,0,0,176,136a8,8,0,0,0,8-8V40h16Z",
);
export const GitPullRequest = glyph(
  "M104,64A32,32,0,1,0,64,95v66a32,32,0,1,0,16,0V95A32.06,32.06,0,0,0,104,64ZM56,64A16,16,0,1,1,72,80,16,16,0,0,1,56,64ZM88,192a16,16,0,1,1-16-16A16,16,0,0,1,88,192Zm120-31V110.63a23.85,23.85,0,0,0-7-17L163.31,56H192a8,8,0,0,0,0-16H144a8,8,0,0,0-8,8V96a8,8,0,0,0,16,0V67.31L189.66,105a8,8,0,0,1,2.34,5.66V161a32,32,0,1,0,16,0Zm-8,47a16,16,0,1,1,16-16A16,16,0,0,1,200,208Z",
);
export const PanelRight = glyph(
  "M230.91,172A8,8,0,0,1,228,182.91l-96,56a8,8,0,0,1-8.06,0l-96-56A8,8,0,0,1,36,169.09l92,53.65,92-53.65A8,8,0,0,1,230.91,172ZM220,121.09l-92,53.65L36,121.09A8,8,0,0,0,28,134.91l96,56a8,8,0,0,0,8.06,0l96-56A8,8,0,1,0,220,121.09ZM24,80a8,8,0,0,1,4-6.91l96-56a8,8,0,0,1,8.06,0l96,56a8,8,0,0,1,0,13.82l-96,56a8,8,0,0,1-8.06,0l-96-56A8,8,0,0,1,24,80Zm23.88,0L128,126.74,208.12,80,128,33.26Z",
);
export const Hash = glyph(
  "M224,88H175.4l8.47-46.57a8,8,0,0,0-15.74-2.86l-9,49.43H111.4l8.47-46.57a8,8,0,0,0-15.74-2.86L95.14,88H48a8,8,0,0,0,0,16H92.23L83.5,152H32a8,8,0,0,0,0,16H80.6l-8.47,46.57a8,8,0,0,0,6.44,9.3A7.79,7.79,0,0,0,80,224a8,8,0,0,0,7.86-6.57l9-49.43H144.6l-8.47,46.57a8,8,0,0,0,6.44,9.3A7.79,7.79,0,0,0,144,224a8,8,0,0,0,7.86-6.57l9-49.43H208a8,8,0,0,0,0-16H163.77l8.73-48H224a8,8,0,0,0,0-16Zm-76.5,64H99.77l8.73-48h47.73Z",
);
export const Warning = glyph(
  "M236.8,188.09,149.35,36.22h0a24.76,24.76,0,0,0-42.7,0L19.2,188.09a23.51,23.51,0,0,0,0,23.72A24.35,24.35,0,0,0,40.55,224h174.9a24.35,24.35,0,0,0,21.33-12.19A23.51,23.51,0,0,0,236.8,188.09ZM222.93,203.8a8.5,8.5,0,0,1-7.48,4.2H40.55a8.5,8.5,0,0,1-7.48-4.2,7.59,7.59,0,0,1,0-7.72L120.52,44.21a8.75,8.75,0,0,1,15,0l87.45,151.87A7.59,7.59,0,0,1,222.93,203.8ZM120,144V104a8,8,0,0,1,16,0v40a8,8,0,0,1-16,0Zm20,36a12,12,0,1,1-12-12A12,12,0,0,1,140,180Z",
);
export const AlertCircle = glyph(
  "M140,128a12,12,0,1,1-12-12A12,12,0,0,1,140,128ZM84,116a12,12,0,1,0,12,12A12,12,0,0,0,84,116Zm88,0a12,12,0,1,0,12,12A12,12,0,0,0,172,116Zm60,12A104,104,0,0,1,79.12,219.82L45.07,231.17a16,16,0,0,1-20.24-20.24l11.35-34.05A104,104,0,1,1,232,128Zm-16,0A88,88,0,1,0,51.81,172.06a8,8,0,0,1,.66,6.54L40,216,77.4,203.53a7.85,7.85,0,0,1,2.53-.42,8,8,0,0,1,4,1.08A88,88,0,0,0,216,128Z",
);
export const Clock = glyph(
  "M128,24A104,104,0,1,0,232,128,104.11,104.11,0,0,0,128,24Zm0,192a88,88,0,1,1,88-88A88.1,88.1,0,0,1,128,216Zm64-88a8,8,0,0,1-8,8H128a8,8,0,0,1-8-8V72a8,8,0,0,1,16,0v48h48A8,8,0,0,1,192,128Z",
);
export const MessageSquare = glyph(
  "M232.07,186.76a80,80,0,0,0-62.5-114.17A80,80,0,1,0,23.93,138.76l-7.27,24.71a16,16,0,0,0,19.87,19.87l24.71-7.27a80.39,80.39,0,0,0,25.18,7.35,80,80,0,0,0,108.34,40.65l24.71,7.27a16,16,0,0,0,19.87-19.86ZM62,159.5a8.28,8.28,0,0,0-2.26.32L32,168l8.17-27.76a8,8,0,0,0-.63-6,64,64,0,1,1,26.26,26.26A8,8,0,0,0,62,159.5Zm153.79,28.73L224,216l-27.76-8.17a8,8,0,0,0-6,.63,64.05,64.05,0,0,1-85.87-24.88A79.93,79.93,0,0,0,174.7,89.71a64,64,0,0,1,41.75,92.48A8,8,0,0,0,215.82,188.23Z",
);
export const Archive = glyph(
  "M224,48H32A16,16,0,0,0,16,64V88a16,16,0,0,0,16,16v88a16,16,0,0,0,16,16H208a16,16,0,0,0,16-16V104a16,16,0,0,0,16-16V64A16,16,0,0,0,224,48ZM208,192H48V104H208ZM224,88H32V64H224V88ZM96,136a8,8,0,0,1,8-8h48a8,8,0,0,1,0,16H104A8,8,0,0,1,96,136Z",
);
export const X = glyph(
  "M205.66,194.34a8,8,0,0,1-11.32,11.32L128,139.31,61.66,205.66a8,8,0,0,1-11.32-11.32L116.69,128,50.34,61.66A8,8,0,0,1,61.66,50.34L128,116.69l66.34-66.35a8,8,0,0,1,11.32,11.32L139.31,128Z",
);
export const Trash = glyph(
  "M216,48H176V40a24,24,0,0,0-24-24H104A24,24,0,0,0,80,40v8H40a8,8,0,0,0,0,16h8V208a16,16,0,0,0,16,16H192a16,16,0,0,0,16-16V64h8a8,8,0,0,0,0-16ZM96,40a8,8,0,0,1,8-8h48a8,8,0,0,1,8,8v8H96Zm96,168H64V64H192ZM112,104v64a8,8,0,0,1-16,0V104a8,8,0,0,1,16,0Zm48,0v64a8,8,0,0,1-16,0V104a8,8,0,0,1,16,0Z",
);
export const Ellipsis = glyph(
  "M140,128a12,12,0,1,1-12-12A12,12,0,0,1,140,128Zm56-12a12,12,0,1,0,12,12A12,12,0,0,0,196,116ZM60,116a12,12,0,1,0,12,12A12,12,0,0,0,60,116Z",
);
export const RefreshCw = glyph(
  "M224,48V96a8,8,0,0,1-8,8H168a8,8,0,0,1,0-16h28.69L182.06,73.37a79.56,79.56,0,0,0-56.13-23.43h-.45A79.52,79.52,0,0,0,69.59,72.71,8,8,0,0,1,58.41,61.27a96,96,0,0,1,135,.79L208,76.69V48a8,8,0,0,1,16,0ZM186.41,183.29a80,80,0,0,1-112.47-.66L59.31,168H88a8,8,0,0,0,0-16H40a8,8,0,0,0-8,8v48a8,8,0,0,0,16,0V179.31l14.63,14.63A95.43,95.43,0,0,0,130,222.06h.53a95.36,95.36,0,0,0,67.07-27.33,8,8,0,0,0-11.18-11.44Z",
);
export const Artifact = glyph(
  "M216,40H72A16,16,0,0,0,56,56V72H40A16,16,0,0,0,24,88V200a16,16,0,0,0,16,16H184a16,16,0,0,0,16-16V184h16a16,16,0,0,0,16-16V56A16,16,0,0,0,216,40ZM184,88v16H40V88Zm0,112H40V120H184v80Zm32-32H200V88a16,16,0,0,0-16-16H72V56H216Z",
);
// A picture or a drawing an artifact launcher opens (Phosphor Image).
export const ImageGlyph = glyph(
  "M216,40H40A16,16,0,0,0,24,56V200a16,16,0,0,0,16,16H216a16,16,0,0,0,16-16V56A16,16,0,0,0,216,40Zm0,16V158.75l-26.07-26.06a16,16,0,0,0-22.63,0l-20,20-44-44a16,16,0,0,0-22.62,0L40,149.37V56ZM40,172l52-52,80,80H40Zm176,28H194.63l-36-36,20-20L216,181.38V200ZM144,100a12,12,0,1,1,12,12A12,12,0,0,1,144,100Z",
);
export const Sliders = glyph(
  "M40,88H73a32,32,0,0,0,62,0h81a8,8,0,0,0,0-16H135a32,32,0,0,0-62,0H40a8,8,0,0,0,0,16Zm64-24A16,16,0,1,1,88,80,16,16,0,0,1,104,64ZM216,168H199a32,32,0,0,0-62,0H40a8,8,0,0,0,0,16h97a32,32,0,0,0,62,0h17a8,8,0,0,0,0-16Zm-48,24a16,16,0,1,1,16-16A16,16,0,0,1,168,192Z",
);
export const Copy = glyph(
  "M216,32H88a8,8,0,0,0-8,8V80H40a8,8,0,0,0-8,8V216a8,8,0,0,0,8,8H168a8,8,0,0,0,8-8V176h40a8,8,0,0,0,8-8V40A8,8,0,0,0,216,32ZM160,208H48V96H160Zm48-48H176V88a8,8,0,0,0-8-8H96V48H208Z",
);
export const GitCompare = glyph(
  "M112,152a8,8,0,0,0-8,8v28.69L66.34,151A8,8,0,0,1,64,145.37V95a32,32,0,1,0-16,0v50.38a23.85,23.85,0,0,0,7,17L92.69,200H64a8,8,0,0,0,0,16h48a8,8,0,0,0,8-8V160A8,8,0,0,0,112,152ZM40,64A16,16,0,1,1,56,80,16,16,0,0,1,40,64Zm168,97V110.63a23.85,23.85,0,0,0-7-17L163.31,56H192a8,8,0,0,0,0-16H144a8,8,0,0,0-8,8V96a8,8,0,0,0,16,0V67.31L189.66,105a8,8,0,0,1,2.34,5.66V161a32,32,0,1,0,16,0Zm-8,47a16,16,0,1,1,16-16A16,16,0,0,1,200,208Z",
);
export const Terminal = glyph(
  "M128,128a8,8,0,0,1-3,6.25l-40,32a8,8,0,1,1-10-12.5L107.19,128,75,102.25a8,8,0,1,1,10-12.5l40,32A8,8,0,0,1,128,128Zm48,24H136a8,8,0,0,0,0,16h40a8,8,0,0,0,0-16Zm56-96V200a16,16,0,0,1-16,16H40a16,16,0,0,1-16-16V56A16,16,0,0,1,40,40H216A16,16,0,0,1,232,56ZM216,200V56H40V200H216Z",
);
export const Globe = glyph(
  "M128,24h0A104,104,0,1,0,232,128,104.12,104.12,0,0,0,128,24Zm88,104a87.61,87.61,0,0,1-3.33,24H174.16a157.44,157.44,0,0,0,0-48h38.51A87.61,87.61,0,0,1,216,128ZM102,168H154a115.11,115.11,0,0,1-26,45A115.27,115.27,0,0,1,102,168Zm-3.9-16a140.84,140.84,0,0,1,0-48h59.88a140.84,140.84,0,0,1,0,48ZM40,128a87.61,87.61,0,0,1,3.33-24H81.84a157.44,157.44,0,0,0,0,48H43.33A87.61,87.61,0,0,1,40,128ZM154,88H102a115.11,115.11,0,0,1,26-45A115.27,115.27,0,0,1,154,88Zm52.33,0H170.71a135.28,135.28,0,0,0-22.3-45.6A88.29,88.29,0,0,1,206.37,88ZM107.59,42.4A135.28,135.28,0,0,0,85.29,88H49.63A88.29,88.29,0,0,1,107.59,42.4ZM49.63,168H85.29a135.28,135.28,0,0,0,22.3,45.6A88.29,88.29,0,0,1,49.63,168Zm98.78,45.6a135.28,135.28,0,0,0,22.3-45.6h35.66A88.29,88.29,0,0,1,148.41,213.6Z",
);
export const Brain = glyph(
  "M248,124a56.11,56.11,0,0,0-32-50.61V72a48,48,0,0,0-88-26.49A48,48,0,0,0,40,72v1.39a56,56,0,0,0,0,101.2V176a48,48,0,0,0,88,26.49A48,48,0,0,0,216,176v-1.41A56.09,56.09,0,0,0,248,124ZM88,208a32,32,0,0,1-31.81-28.56A55.87,55.87,0,0,0,64,180h8a8,8,0,0,0,0-16H64A40,40,0,0,1,50.67,86.27,8,8,0,0,0,56,78.73V72a32,32,0,0,1,64,0v68.26A47.8,47.8,0,0,0,88,128a8,8,0,0,0,0,16,32,32,0,0,1,0,64Zm104-44h-8a8,8,0,0,0,0,16h8a55.87,55.87,0,0,0,7.81-.56A32,32,0,1,1,168,144a8,8,0,0,0,0-16,47.8,47.8,0,0,0-32,12.26V72a32,32,0,0,1,64,0v6.73a8,8,0,0,0,5.33,7.54A40,40,0,0,1,192,164Zm16-52a8,8,0,0,1-8,8h-4a36,36,0,0,1-36-36V80a8,8,0,0,1,16,0v4a20,20,0,0,0,20,20h4A8,8,0,0,1,208,112ZM60,120H56a8,8,0,0,1,0-16h4A20,20,0,0,0,80,84V80a8,8,0,0,1,16,0v4A36,36,0,0,1,60,120Z",
);
export const Activity = glyph(
  "M240,128a8,8,0,0,1-8,8H204.94l-37.78,75.58A8,8,0,0,1,160,216h-.4a8,8,0,0,1-7.08-5.14L95.35,60.76,63.28,131.31A8,8,0,0,1,56,136H24a8,8,0,0,1,0-16H50.85L88.72,36.69a8,8,0,0,1,14.76.46l57.51,151,31.85-63.71A8,8,0,0,1,200,120h32A8,8,0,0,1,240,128Z",
);
export const WrapText = glyph(
  "M213.66,82.34l-56-56A8,8,0,0,0,152,24H56A16,16,0,0,0,40,40V216a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V88A8,8,0,0,0,213.66,82.34ZM160,51.31,188.69,80H160ZM200,216H56V40h88V88a8,8,0,0,0,8,8h48V216Zm-32-80a8,8,0,0,1-8,8H96a8,8,0,0,1,0-16h64A8,8,0,0,1,168,136Zm0,32a8,8,0,0,1-8,8H96a8,8,0,0,1,0-16h64A8,8,0,0,1,168,168Z",
);
export const WholeWord = glyph(
  "M227.31,73.37,182.63,28.68a16,16,0,0,0-22.63,0L36.69,152A15.86,15.86,0,0,0,32,163.31V208a16,16,0,0,0,16,16H92.69A15.86,15.86,0,0,0,104,219.31L227.31,96a16,16,0,0,0,0-22.63ZM92.69,208H48V163.31l88-88L180.69,120ZM192,108.68,147.31,64l24-24L216,84.68Z",
);
export const Rows3 = glyph(
  "M224,128a8,8,0,0,1-8,8H40a8,8,0,0,1,0-16H216A8,8,0,0,1,224,128ZM40,72H216a8,8,0,0,0,0-16H40a8,8,0,0,0,0,16ZM216,184H40a8,8,0,0,0,0,16H216a8,8,0,0,0,0-16Z",
);
export const ArrowLeft = glyph(
  "M165.66,202.34a8,8,0,0,1-11.32,11.32l-80-80a8,8,0,0,1,0-11.32l80-80a8,8,0,0,1,11.32,11.32L91.31,128Z",
);
export const Computer = glyph(
  "M224,72H208V64a24,24,0,0,0-24-24H40A24,24,0,0,0,16,64v96a24,24,0,0,0,24,24H152v8a24,24,0,0,0,24,24h48a24,24,0,0,0,24-24V96A24,24,0,0,0,224,72ZM40,168a8,8,0,0,1-8-8V64a8,8,0,0,1,8-8H184a8,8,0,0,1,8,8v8H176a24,24,0,0,0-24,24v72Zm192,24a8,8,0,0,1-8,8H176a8,8,0,0,1-8-8V96a8,8,0,0,1,8-8h48a8,8,0,0,1,8,8Zm-96,16a8,8,0,0,1-8,8H88a8,8,0,0,1,0-16h40A8,8,0,0,1,136,208Zm80-96a8,8,0,0,1-8,8H192a8,8,0,0,1,0-16h16A8,8,0,0,1,216,112Z",
);
export const PenLine = WholeWord;
export const Plug = glyph(
  "M237.66,66.34a8,8,0,0,0-11.32,0L192,100.69,155.31,64l34.35-34.34a8,8,0,1,0-11.32-11.32L144,52.69,117.66,26.34a8,8,0,0,0-11.32,11.32L112.69,44l-53,53a40,40,0,0,0,0,56.57l15.71,15.71L26.34,218.34a8,8,0,0,0,11.32,11.32l49.09-49.09,15.71,15.71a40,40,0,0,0,56.57,0l53-53,6.34,6.35a8,8,0,0,0,11.32-11.32L203.31,112l34.35-34.34A8,8,0,0,0,237.66,66.34ZM147.72,185a24,24,0,0,1-33.95,0L71,142.23a24,24,0,0,1,0-33.95l53-53L200.69,132Z",
);
export const Package = PanelRight;
export const Shield = glyph(
  "M208,40H48A16,16,0,0,0,32,56v56c0,52.72,25.52,84.67,46.93,102.19,23.06,18.86,46,25.27,47,25.53a8,8,0,0,0,4.2,0c1-.26,23.91-6.67,47-25.53C198.48,196.67,224,164.72,224,112V56A16,16,0,0,0,208,40Zm0,72c0,37.07-13.66,67.16-40.6,89.42A129.3,129.3,0,0,1,128,223.62a128.25,128.25,0,0,1-38.92-21.81C61.82,179.51,48,149.3,48,112l0-56,160,0Z",
);
export const Palette = glyph(
  "M120,40V16a8,8,0,0,1,16,0V40a8,8,0,0,1-16,0Zm72,88a64,64,0,1,1-64-64A64.07,64.07,0,0,1,192,128Zm-16,0a48,48,0,1,0-48,48A48.05,48.05,0,0,0,176,128ZM58.34,69.66A8,8,0,0,0,69.66,58.34l-16-16A8,8,0,0,0,42.34,53.66Zm0,116.68-16,16a8,8,0,0,0,11.32,11.32l16-16a8,8,0,0,0-11.32-11.32ZM192,72a8,8,0,0,0,5.66-2.34l16-16a8,8,0,0,0-11.32-11.32l-16,16A8,8,0,0,0,192,72Zm5.66,114.34a8,8,0,0,0-11.32,11.32l16,16a8,8,0,0,0,11.32-11.32ZM48,128a8,8,0,0,0-8-8H16a8,8,0,0,0,0,16H40A8,8,0,0,0,48,128Zm80,80a8,8,0,0,0-8,8v24a8,8,0,0,0,16,0V216A8,8,0,0,0,128,208Zm112-88H216a8,8,0,0,0,0,16h24a8,8,0,0,0,0-16Z",
);
export const Keyboard = glyph(
  "M224,48H32A16,16,0,0,0,16,64V192a16,16,0,0,0,16,16H224a16,16,0,0,0,16-16V64A16,16,0,0,0,224,48Zm0,144H32V64H224V192Zm-16-64a8,8,0,0,1-8,8H56a8,8,0,0,1,0-16H200A8,8,0,0,1,208,128Zm0-32a8,8,0,0,1-8,8H56a8,8,0,0,1,0-16H200A8,8,0,0,1,208,96ZM72,160a8,8,0,0,1-8,8H56a8,8,0,0,1,0-16h8A8,8,0,0,1,72,160Zm96,0a8,8,0,0,1-8,8H96a8,8,0,0,1,0-16h64A8,8,0,0,1,168,160Zm40,0a8,8,0,0,1-8,8h-8a8,8,0,0,1,0-16h8A8,8,0,0,1,208,160Z",
);
export const BotIcon = glyph(
  "M200,48H136V16a8,8,0,0,0-16,0V48H56A32,32,0,0,0,24,80V192a32,32,0,0,0,32,32H200a32,32,0,0,0,32-32V80A32,32,0,0,0,200,48Zm16,144a16,16,0,0,1-16,16H56a16,16,0,0,1-16-16V80A16,16,0,0,1,56,64H200a16,16,0,0,1,16,16Zm-52-56H92a28,28,0,0,0,0,56h72a28,28,0,0,0,0-56Zm-24,16v24H116V152ZM80,164a12,12,0,0,1,12-12h8v24H92A12,12,0,0,1,80,164Zm84,12h-8V152h8a12,12,0,0,1,0,24ZM72,108a12,12,0,1,1,12,12A12,12,0,0,1,72,108Zm88,0a12,12,0,1,1,12,12A12,12,0,0,1,160,108Z",
);
export const Play = glyph(
  "M232.4,114.49,88.32,26.35a16,16,0,0,0-16.2-.3A15.86,15.86,0,0,0,64,39.87V216.13A15.94,15.94,0,0,0,80,232a16.07,16.07,0,0,0,8.36-2.35L232.4,141.51a15.81,15.81,0,0,0,0-27ZM80,215.94V40l143.83,88Z",
);
export const Phone = glyph(
  "M176,16H80A24,24,0,0,0,56,40V216a24,24,0,0,0,24,24h96a24,24,0,0,0,24-24V40A24,24,0,0,0,176,16Zm8,200a8,8,0,0,1-8,8H80a8,8,0,0,1-8-8V40a8,8,0,0,1,8-8h96a8,8,0,0,1,8,8ZM140,60a12,12,0,1,1-12-12A12,12,0,0,1,140,60Z",
);
export const Tablet = glyph(
  "M192,24H64A24,24,0,0,0,40,48V208a24,24,0,0,0,24,24H192a24,24,0,0,0,24-24V48A24,24,0,0,0,192,24Zm8,184a8,8,0,0,1-8,8H64a8,8,0,0,1-8-8V48a8,8,0,0,1,8-8H192a8,8,0,0,1,8,8ZM140,196a12,12,0,1,1-12-12A12,12,0,0,1,140,196Z",
);
export const ArrowRight = glyph(
  "M221.66,133.66l-72,72a8,8,0,0,1-11.32-11.32L196.69,136H40a8,8,0,0,1,0-16H196.69L138.34,61.66a8,8,0,0,1,11.32-11.32l72,72A8,8,0,0,1,221.66,133.66Z",
);
export const Lightning = glyph(
  "M215.79,118.17a8,8,0,0,0-5-5.66L153.18,90.9l14.66-73.33a8,8,0,0,0-13.69-7l-112,120a8,8,0,0,0,3,13l57.63,21.61L88.16,238.43a8,8,0,0,0,13.69,7l112-120A8,8,0,0,0,215.79,118.17ZM109.37,214l10.47-52.38a8,8,0,0,0-5-9.06L62,132.71l84.62-90.66L136.16,94.43a8,8,0,0,0,5,9.06l52.8,19.8Z",
);
export const Reset = glyph(
  "M224,128a96,96,0,0,1-94.71,96H128A95.38,95.38,0,0,1,62.1,197.8a8,8,0,0,1,11-11.63A80,80,0,1,0,71.43,71.39a3.07,3.07,0,0,1-.26.25L44.59,96H72a8,8,0,0,1,0,16H24a8,8,0,0,1-8-8V56a8,8,0,0,1,16,0V85.8L60.25,60A96,96,0,0,1,224,128Z",
);
// The GitHub mark of docs/design/v2/src/brand_logos18.json, on its own 24-unit grid. Copied, not imported: an import
// would put every brand mark in the launch chunk, though only the lazy connectors page draws the others.
export function GitHub(props: React.SVGProps<SVGSVGElement>) {
  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" fill="currentColor" {...props}>
      <path d="M12 .297c-6.63 0-12 5.373-12 12 0 5.303 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.042-1.61-4.042-1.61C4.422 18.07 3.633 17.7 3.633 17.7c-1.087-.744.084-.729.084-.729 1.205.084 1.838 1.236 1.838 1.236 1.07 1.835 2.809 1.305 3.495.998.108-.776.417-1.305.76-1.605-2.665-.3-5.466-1.332-5.466-5.93 0-1.31.465-2.38 1.235-3.22-.135-.303-.54-1.523.105-3.176 0 0 1.005-.322 3.3 1.23.96-.267 1.98-.399 3-.405 1.02.006 2.04.138 3 .405 2.28-1.552 3.285-1.23 3.285-1.23.645 1.653.24 2.873.12 3.176.765.84 1.23 1.91 1.23 3.22 0 4.61-2.805 5.625-5.475 5.92.42.36.81 1.096.81 2.22 0 1.606-.015 2.896-.015 3.286 0 .315.21.69.825.57C20.565 22.092 24 17.592 24 12.297c0-6.627-5.373-12-12-12" />
    </svg>
  );
}
// Thin-stroke marks on a 16-unit grid: each draws its outline in the ink, and a closed outline (.face) also tints its
// face. A zero-length segment with round caps is a dot.
function line(className: string, kind: string, children: React.ReactNode, style?: React.CSSProperties) {
  return (
    <svg className={className} data-kind={kind} viewBox="0 0 16 16" fill="none" stroke="currentColor"
      strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" style={style}>
      {children}
    </svg>
  );
}
// A project's mark: a tone and a geometric line mark, so repos tell apart at a glance. Each tone is a theme token
// (theme.css) with its own light and dark ink.
export const tones = ["--mark-slate", "--mark-azure", "--mark-indigo", "--mark-violet", "--mark-rose", "--mark-ember",
  "--mark-amber", "--mark-moss", "--mark-jade", "--mark-cyan"];
const wave = "c1.3-1.5 2.45-1.5 3.75 0s2.45 1.5 3.75 0 2.45-1.5 3.75 0";
const marks: Record<string, React.ReactNode> = {
  ring: <><circle className="face" cx="8" cy="8" r="5.25" /><circle className="core" cx="8" cy="8" r="1.5" /></>,
  diamond: <path className="face" d="M8 2.25 13.75 8 8 13.75 2.25 8Z" />,
  hex: <path className="face" d="M8 2.25 12.98 5.13v5.75L8 13.75l-4.98-2.88V5.13Z" />,
  triangle: <path className="face" d="M8 2.75 13.5 12.5h-11Z" />,
  grid: <path d="M3 3h10v10H3ZM8 3v10M3 8h10" />,
  slash: <path d="M3.25 3.25h9.5v9.5h-9.5ZM5.75 10.25l4.5-4.5" />,
  node: <><path d="M8 3.25 3.5 11.75h9Z" />{[[8, 3.25], [3.5, 11.75], [12.5, 11.75]].map(([x, y]) =>
    <circle key={x + "," + y} className="core" cx={x} cy={y} r="1.6" />)}</>,
  orbit: <><ellipse cx="8" cy="8" rx="6" ry="2.75" transform="rotate(-30 8 8)" /><circle className="core" cx="8" cy="8" r="1.75" /></>,
  cube: <><path className="face" d="M8 2.25 13 5.1v5.8L8 13.75 3 10.9V5.1Z" /><path d="M3 5.1 8 8l5-2.9M8 8v5.75" /></>,
  bolt: <path className="face" d="M9.5 2.25 4.25 9h3.5l-1.25 4.75L11.75 7h-3.5Z" />,
  compass: <><circle cx="8" cy="8" r="5.75" /><path className="core" d="M10.6 5.4 8.9 8.9 5.4 10.6 7.1 7.1Z" /></>,
  layers: <><path className="face" d="M8 2.5 13.5 5.25 8 8 2.5 5.25Z" /><path d="M2.5 8 8 10.75 13.5 8M2.5 10.75 8 13.5l5.5-2.75" /></>,
  spark: <><path d="M8 2.25v3M8 10.75v3M2.25 8h3M10.75 8h3M3.95 3.95l2.1 2.1M9.95 9.95l2.1 2.1M12.05 3.95l-2.1 2.1M6.05 9.95l-2.1 2.1" />
    <circle className="core" cx="8" cy="8" r="1.25" /></>,
  prism: <path className="face" d="M8 2.25 13.25 10.5 8 13.75 2.75 10.5ZM8 2.25v11.5" />,
  wave: <path d={"M2.5 6" + wave + "M2.5 10.25" + wave} />,
  bracket: <><path d="M5.5 2.75H3.25v10.5H5.5M10.5 2.75h2.25v10.5H10.5" /><circle className="core" cx="8" cy="8" r="1.5" /></>,
};
export const patterns = Object.keys(marks);
// A tone's name, as the mark picker says it: "--mark-azure" is Azure.
export const toneName = (tone: string) => {
  const name = tone.replace(/^--(mark-)?/, "");
  return name.charAt(0).toUpperCase() + name.slice(1);
};
export function ProjectMark({ pattern, tone }: { pattern: string; tone: string }) {
  const known = pattern in marks ? pattern : "ring";
  return line("projectMark", known, marks[known], { ["--mark" as string]: "var(" + tone + ")" });
}
// A permission mode's glyph, by the kind the backend gives it: a shield asks, a pen accepts edits, a list plans, a
// spark decides, an eye only reads, a fast-forward never stops to ask; an agent's own mode is a ring. None is a bolt,
// which the model picker already uses for effort.
const modeMarks: Record<string, React.ReactNode> = {
  ask: <path d="M8 1.75 13 3.6v4.1c0 3.1-2.1 5.4-5 6.55C5.1 13.1 3 10.8 3 7.7V3.6Z" />,
  edits: <path d="M10.5 2.75l2.75 2.75L6 12.75H3.25V10ZM8.75 4.5l2.75 2.75" />,
  plan: <path d="M6.25 4.25h7M6.25 8h7M6.25 11.75h7M2.75 4.25h0M2.75 8h0M2.75 11.75h0" />,
  auto: <path d="M8 2.25C8.55 5.6 10.4 7.45 13.75 8 10.4 8.55 8.55 10.4 8 13.75 7.45 10.4 5.6 8.55 2.25 8 5.6 7.45 7.45 5.6 8 2.25Z" />,
  read_only: <><path d="M1.75 8S4 3.75 8 3.75 14.25 8 14.25 8 12 12.25 8 12.25 1.75 8 1.75 8Z" /><circle cx="8" cy="8" r="1.75" /></>,
  full: <path d="M2.75 3.75 7 8l-4.25 4.25M8.5 3.75 12.75 8 8.5 12.25" />,
  other: <><circle cx="8" cy="8" r="5.25" /><path d="M8 8h0" /></>,
};
export function ModeGlyph({ kind }: { kind?: string }) {
  const known = kind && kind in modeMarks ? kind : "other";
  return line("modeGlyph", known, modeMarks[known]);
}
export const Repo = ScanSearch;
export const Clone = glyph(
  "M184,64H40a8,8,0,0,0-8,8V216a8,8,0,0,0,8,8H184a8,8,0,0,0,8-8V72A8,8,0,0,0,184,64Zm-8,144H48V80H176ZM224,40V184a8,8,0,0,1-16,0V48H72a8,8,0,0,1,0-16H216A8,8,0,0,1,224,40Z",
);
export const Worktree = glyph(
  "M224,64a32,32,0,1,0-40,31v17a8,8,0,0,1-8,8H80a8,8,0,0,1-8-8V95a32,32,0,1,0-16,0v17a24,24,0,0,0,24,24h40v25a32,32,0,1,0,16,0V136h40a24,24,0,0,0,24-24V95A32.06,32.06,0,0,0,224,64ZM48,64A16,16,0,1,1,64,80,16,16,0,0,1,48,64Zm96,128a16,16,0,1,1-16-16A16,16,0,0,1,144,192ZM192,80a16,16,0,1,1,16-16A16,16,0,0,1,192,80Z",
);

// The original planet, one bit per pixel from the left edge of each row.
const planet = [
  [0, 0, 129024, 716288, 1572736, 2883520, 2097120, 720864, 1572856, 2867192, 2097144, 700392, 1572860, 2800632, 1441788, 699048, 360444, 174760, 87504, 2728, 1360, 512, 0, 0, 0, 0, 0, 0],
  [0, 0, 0, 2560, 32640, 16320, 32736, 16352, 98288, 12280, 24560, 3048, 6128, 672, 64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];
const portraits = new Map<string, string[]>();
function portraitPaths(art: string) {
  const cached = portraits.get(art);
  if (cached) return cached;
  const paths = ["", ""];
  for (let y = 0; y < 28; y++) {
    for (let x = 0; x < 28; x++) {
      const u = x - 13.5, v = y - 13.5;
      const dot = (x + y) % 2;
      let shade = 0;
      if (art === "galaxy") {
        const r = Math.hypot(u, v);
        const arm = Math.cos(2 * Math.atan2(v, u) + r * 0.66);
        if (r < 3 || (r < 12 && arm > (r - 7) / 9 - dot * 0.55))
          shade = r < 3 || (arm > 0.7 && (dot || r < 8)) ? 2 : 1;
      } else if (art === "triple") {
        for (const [cx, cy, radius] of [[9, 11, 6], [19, 18, 5], [20, 7, 3]]) {
          const dx = x - cx, dy = y - cy;
          if (Math.hypot(dx, dy) <= radius && dx + dy < radius * (0.5 + dot))
            shade = dx + dy < -dot * 3 ? 2 : 1;
        }
      } else if (art === "ringed") {
        // Tilt the orbit and hide its far side behind the globe.
        const t = u * 0.91 - v * 0.42, h = v * 0.91 + u * 0.42;
        const orbit = Math.hypot(t, h * 3);
        if (Math.hypot(u, v) < 7.6) shade = u + v < -dot * 4 ? 2 : 1;
        if (h > 0 && orbit > 8 && orbit < 10) shade = 0;
        if ((h > 0 || !shade) && orbit >= 10 && orbit < 13.5) shade = h > 0 || dot ? 2 : 1;
      } else if (art === "crescent") {
        const rim = Math.hypot(u - 5, v + 4);
        if (Math.hypot(u, v) < 10.5 && rim > 9.8) shade = rim > 12 + dot * 2 ? 2 : 1;
        if (Math.abs(x - 18) + Math.abs(y - 9) <= 1 || (x === 21 && y === 14)) shade = 2;
        if ((x === 14 && y === 12) || (x === 12 && y === 6)) shade = 1;
      } else if (art === "comet") {
        const head = Math.hypot(x - 9, y - 18);
        const t = x - 9, trail = Math.abs(y - 18 + t * t / 17 + t * 0.32);
        if (t > 0 && Math.hypot(u, v) < 13 && trail < 5 - t / 4 + dot * 2)
          shade = trail < 3 - t / 6 && (dot || trail < 0.7) ? 2 : 1;
        if (head < 5 + dot) shade = head < 3.6 ? 2 : 1;
      } else if (art === "eclipse") {
        const r = Math.hypot(u, v);
        if (r >= 7.8 && r < 10 + dot * 2 + Math.sin(8 * Math.atan2(v, u)))
          shade = r < 9 + dot * 0.6 ? 2 : 1;
        if (Math.hypot(x - 20, y - 8) < 2) shade = 2;
      } else if (art === "nebula") {
        const cloud = Math.min(
          Math.hypot(u + 6, v - 3), Math.hypot(u + 1, v + 2) - 1,
          Math.hypot(u - 2, v - 2), Math.hypot(u - 6, v + 3),
        );
        const band = Math.abs(v + u / 2 + 2 * Math.sin(u / 3));
        if (cloud < 4 + dot * 2) shade = band < 1 + dot && cloud < 3 ? 2 : 1;
        for (const [cx, cy] of [[8, 9], [18, 18], [19, 7]]) {
          const d = Math.abs(x - cx) + Math.abs(y - cy);
          if (d <= 2) shade = d <= 1 ? 2 : 0;
        }
      } else {
        shade = (planet[1][y] >> x) & 1 ? 2 : (planet[0][y] >> x) & 1;
      }
      if (shade) paths[shade - 1] += `M${x} ${y}h1v1h-1z`;
    }
  }
  portraits.set(art, paths);
  return paths;
}

export function Avatar({ profile = {} }: { profile?: Profile }) {
  if (isPhoto(profile.photo)) return <img className="avatar" src={profile.photo} alt="" draggable={false} />;
  const portrait = isPortrait(profile.portrait) ? profile.portrait : "purple";
  const art = profileArt(profile);
  if (art === "initial")
    return (
      <span className="avatar initial" data-portrait={portrait} aria-hidden="true">
        {initialOf(profile.name || "") || "N"}
      </span>
    );
  const [mid, hi] = portraitPaths(art);
  return (
    <svg
      className="avatar"
      data-art={art}
      data-portrait={portrait}
      viewBox="0 0 28 28"
      width="28"
      height="28"
      shapeRendering="crispEdges"
      aria-hidden="true"
    >
      <rect width="28" height="28" fill="var(--avatar-bg)" />
      <path d={mid} fill="var(--avatar-mid)" />
      <path d={hi} fill="var(--avatar-hi)" />
    </svg>
  );
}

// Each tool's glyph, shared by its tab, the launcher and the slash commands.
export const toolIcons: Record<string, React.ComponentType> = {
  Files: FolderOpen,
  Changes: GitCompare,
  Review: ScanSearch,
  Terminal,
  Browser: Globe,
  Traces: Activity,
  "Pull request": Worktree,
};

// The live glyphs are dot-matrix reels: every frame of a 4 by 4 matrix of 2px dots, drawn once as one strip, seen
// through a 14px slot. A loop (motion.ts) steps the strip up one frame at a time with steps(), so only a composited
// transform moves: no frame repaints, re-lays out or wakes the main thread. Each dot sits on whole pixels (0, 4, 8 and
// 12), so every frame lands crisp at 1x and 2x. Lit dots fade through two dither levels to a faint ghost grid.
type Frame = number[];
type Reel = { frames: Frame[]; tick: number };
const ghost = 0.14;
const cell = (row: number, col: number) => row * 4 + col;
function frames(count: number, draw: (k: number) => Frame) {
  return Array.from({ length: count }, (_, k) => draw(k).map((v) => Math.max(ghost, v)));
}
// Working: a lit head runs the matrix's rim with a dithered two-dot tail, the braille orbit as a square.
const rim = [[0, 0], [0, 1], [0, 2], [0, 3], [1, 3], [2, 3], [3, 3], [3, 2], [3, 1], [3, 0], [2, 0], [1, 0]]
  .map(([r, c]) => cell(r, c));
const orbit: Reel = {
  tick: 80,
  frames: frames(12, (k) => {
    const f = Array(16).fill(0);
    [1, 0.55, 0.28].forEach((v, back) => (f[rim[(k - back + 12) % 12]] = v));
    return f;
  }),
};
// Thinking: columns rise and fall as a wave travelling left to right, each crest one dither level softer at its top.
const swell: Reel = {
  tick: 100,
  frames: frames(16, (k) => {
    const f = Array(16).fill(0);
    for (let col = 0; col < 4; col++) {
      const h = Math.round(2.5 + 1.5 * Math.sin((2 * Math.PI * k) / 16 - (col * Math.PI) / 2));
      for (let row = 4 - h; row < 4; row++) f[cell(row, col)] = row === 4 - h ? 0.55 : 1;
    }
    return f;
  }),
};
// Searching: one column sweeps across and back, a dithered column behind it.
const sweep = [0, 1, 2, 3, 2, 1];
const scan: Reel = {
  tick: 110,
  frames: frames(6, (k) => {
    const f = Array(16).fill(0);
    const at = sweep[k], was = sweep[(k + 5) % 6];
    for (let row = 0; row < 4; row++) {
      f[cell(row, was)] = 0.4;
      f[cell(row, at)] = 1;
    }
    return f;
  }),
};
// Waiting: the centre pings outward to the rim and settles, slowly.
const inner = [cell(1, 1), cell(1, 2), cell(2, 1), cell(2, 2)];
const ping: Reel = {
  tick: 240,
  frames: frames(8, (k) => {
    const f = Array(16).fill(0);
    const centre = [1, 0.55, 0.28, 0, 0, 0, 0.28, 0.55][k];
    const edge = [0, 0.55, 1, 0.55, 0.28, 0, 0, 0][k];
    for (let i = 0; i < 16; i++) f[i] = inner.includes(i) ? centre : edge;
    return f;
  }),
};
// The strip: one frame under another, each dot a 2px square in the current colour.
function Strip({ reel }: { reel: Reel }) {
  const n = reel.frames.length;
  return (
    <svg viewBox={"0 0 14 " + 14 * n} shapeRendering="crispEdges" aria-hidden="true">
      {reel.frames.flatMap((f, k) =>
        f.map((v, i) => (
          <rect key={k * 16 + i} x={(i % 4) * 4} y={k * 14 + Math.floor(i / 4) * 4} width="2" height="2"
            fill="currentColor" fillOpacity={v} />
        )),
      )}
    </svg>
  );
}
function useReel(reel: Reel, still = false) {
  const slot = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const strip = slot.current?.firstElementChild;
    if (!strip || still) return;
    const n = reel.frames.length;
    return loop([{
      target: strip,
      keyframes: [{ transform: "translateY(0)" }, { transform: "translateY(-100%)" }],
      duration: n * reel.tick,
      easing: "steps(" + n + ")",
    }]);
  }, [reel, still]);
  return slot;
}
function Matrix({ reel, kind, still = false, className }: { reel: Reel; kind: string; still?: boolean; className?: string }) {
  const ref = useReel(reel, still);
  return (
    <span ref={ref} className={"spin " + (still ? "rest" : kind) + (className ? " " + className : "")} aria-hidden>
      <i className="reel">
        <Strip reel={reel} />
      </i>
    </span>
  );
}
type Sheet = { className?: string };
export const Ring = ({ still = false }: { still?: boolean }) => <Matrix reel={orbit} kind="spn-ring" still={still} />;
export const Wave = ({ className }: Sheet) => <Matrix reel={swell} kind="wave" className={className} />;
export const Dots = ({ className }: Sheet) => <Matrix reel={scan} kind="dots" className={className} />;
export const Ping = ({ className }: Sheet) => <Matrix reel={ping} kind="ping" className={className} />;
export const reels = { orbit, swell, scan, ping };

// The one line happening now shimmers: a soft band of the brightest ink glides through the words left to right, from
// just before them to just past them, so a long run never looks stalled. The words are drawn once, in a gradient of
// neutral ink clipped to them, and the band is a CSS animation of the gradient's position (theme.css .shimmer, its
// tempo --sweep): stepped at 20 fps in low power, absent under reduced motion.
export function Shimmer({ text, className }: { text: string; className?: string }) {
  return <span className={className ? className + " shimmer" : "shimmer"}>{text}</span>;
}
