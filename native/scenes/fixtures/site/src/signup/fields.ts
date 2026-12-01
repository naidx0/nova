export type Field = { id: string; label: string; required?: boolean; optional?: boolean }

export const fields: Field[] = [
  { id: "email", label: "Email", required: true },
  { id: "name", label: "Name", optional: true },
  { id: "company", label: "Company", optional: true },
]

export async function saveField(f: Field) {
  await fetch("/api/fields", { method: "POST", body: JSON.stringify(f) })
}
