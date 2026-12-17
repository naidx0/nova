# Reads the generic credential -Target from Windows Credential Manager for scripts/release.mjs and writes its secret,
# in hex, to standard output and nowhere else: never a file, an argument or the terminal (docs/SIGNING.md). On failure
# it exits with the Win32 error CredReadW gave: 1168 when there is no such credential, 1312 when this sign-in has no
# credential store (a session over ssh with a key).
param([Parameter(Mandatory = $true)][string]$Target)
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class NovaReleaseCredential {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct Credential {
    public int Flags;
    public int Type;
    public IntPtr TargetName;
    public IntPtr Comment;
    public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten;
    public int CredentialBlobSize;
    public IntPtr CredentialBlob;
    public int Persist;
    public int AttributeCount;
    public IntPtr Attributes;
    public IntPtr TargetAlias;
    public IntPtr UserName;
  }

  [DllImport("advapi32.dll", EntryPoint = "CredReadW", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CredRead(string target, int type, int flags, out IntPtr credential);

  [DllImport("advapi32.dll")]
  static extern void CredFree(IntPtr buffer);

  const int CRED_TYPE_GENERIC = 1;

  public static int Read(string target, out byte[] blob) {
    blob = new byte[0];
    IntPtr p;
    if (!CredRead(target, CRED_TYPE_GENERIC, 0, out p)) return Marshal.GetLastWin32Error();
    try {
      Credential c = (Credential)Marshal.PtrToStructure(p, typeof(Credential));
      blob = new byte[c.CredentialBlobSize];
      if (blob.Length > 0) Marshal.Copy(c.CredentialBlob, blob, 0, blob.Length);
      return 0;
    } finally {
      CredFree(p);
    }
  }
}
'@
$blob = $null
$err = [NovaReleaseCredential]::Read($Target, [ref]$blob)
if ($err -ne 0) { exit $err }
[Console]::Out.Write([BitConverter]::ToString($blob).Replace('-', ''))
[Array]::Clear($blob, 0, $blob.Length)
exit 0
