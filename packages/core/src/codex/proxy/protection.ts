import { execFile } from "node:child_process"
import { isAbsolute, join } from "node:path"
import { Effect } from "effect"

// Use Windows' user-scoped OS protection. The secret never travels in arguments or environment.
export function protect(operation: "Protect" | "Unprotect", input: string) {
  return Effect.tryPromise({
    try: (signal) => {
      const root = process.env.SystemRoot
      if (process.platform !== "win32" || !root || !isAbsolute(root))
        throw new Error("Proxy credential protection is unavailable on this system.")
      const script = `
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName System.Security
        $bytes = [Convert]::FromBase64String([Console]::In.ReadToEnd())
        $output = [System.Security.Cryptography.ProtectedData]::${operation}(
          $bytes, $null, [System.Security.Cryptography.DataProtectionScope]::CurrentUser)
        [Console]::Out.Write([Convert]::ToBase64String($output))
      `
      return new Promise<string>((resolve, reject) => {
        const child = execFile(
          join(root, "System32", "WindowsPowerShell", "v1.0", "powershell.exe"),
          [
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
            Buffer.from(script, "utf16le").toString("base64"),
          ],
          {
            cwd: root,
            windowsHide: true,
            signal,
            timeout: 10_000,
            maxBuffer: 8192,
          },
          (error, stdout) =>
            error || !stdout ? reject(new Error("Proxy credential protection failed.")) : resolve(stdout),
        )
        child.stdin?.on("error", () => {})
        child.stdin?.end(input)
      })
    },
    catch: () => new Error("The operating system could not access protected proxy credentials."),
  })
}
