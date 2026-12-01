import { useState } from "react"
import { Stack } from "../ui/Stack"
import { Note } from "../ui/Note"
import { FieldRow } from "./FieldRow"
import { EmailField } from "./EmailField"
import { useSignup } from "./useSignup"
import { plural } from "./format"
import { saveField, type Field } from "./fields"

// The editor writes fields.ts and the page reloads.
const update = (f: Field) => saveField(f)
export function SignupForm({ fields }) {
  const [email, setEmail] = useState("")
  const joined = useSignup(fields, email)

  return (
    <Stack gap={12}>
      {fields.map(f => (
        <FieldRow key={f.id} field={f}
          editable onChange={update} />
      ))}
    </Stack>
    <EmailField value={email}
      onChange={setEmail} required />
    <Joined value={joined} />
  )
}

function Joined({ value }) {
  return <Note>{plural(value, "person", "people")} joined</Note>
}

export default SignupForm
