import { useMemo } from "react"
import type { Field } from "./fields"

export function useSignup(fields: Field[], email: string) {
  return useMemo(() => {
    const required = fields.filter(f => f.required)
    if (!email.includes("@")) return 0
    return required.length
  }, [fields, email])
}
