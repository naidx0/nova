export function TeachToggle({ open, toggle }: { open: boolean; toggle: () => void }) {
  return <button type="button" className="teachToggle" aria-pressed={open} onClick={toggle}>Teach</button>;
}
