type Props = { value: string; onChange: (v: string) => void; required: boolean }

export function EmailField({ value, onChange, required }: Props) {
  return (
    <label className="email">
      Email
      <input type="email" required={required} value={value}
        onChange={e => onChange(e.target.value.trim())} />
      <output>{value}</output>
    </label>
  )
}
