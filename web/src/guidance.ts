const utf8 = new TextEncoder();

export function loginIssue(password: string, setup?: { code: string; repeat: string }) {
  if (setup && utf8.encode(setup.code.trim()).length < 16) return "shortCode";
  const bytes = utf8.encode(password).length;
  if (bytes < 12 || bytes > 128) return "passwordLength";
  if (setup && password === setup.code) return "codeReuse";
  if (setup && password !== setup.repeat) return "mismatch";
}

export function canCreate(l: { sparse: boolean; read_only: boolean; free: number | null }) {
  // Match the server's minimum free space even when overcommit is accepted.
  return l.sparse && !l.read_only && l.free !== null && l.free > 64 * 2 ** 20;
}
