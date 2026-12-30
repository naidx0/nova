import {test} from "node:test"
import {execFileSync} from "node:child_process"
import {readdirSync} from "node:fs"
import {fileURLToPath} from "node:url"

test("every module of the phone parses, including the ones used only in a browser", () => {
    const dir = new URL("../web/", import.meta.url)
    for (const file of readdirSync(dir).filter(name => /\.m?js$/.test(name))) {
        execFileSync(process.execPath, ["--check", fileURLToPath(new URL(file, dir))])
    }
})
