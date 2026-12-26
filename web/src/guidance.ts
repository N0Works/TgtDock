const utf8 = new TextEncoder();

export function loginIssue(password: string, setup?: { code: string; repeat: string }) {
  if (setup && utf8.encode(setup.code.trim()).length < 16) return "shortCode";
  const bytes = utf8.encode(password).length;
  if (bytes < 12 || bytes > 128) return "passwordLength";
  if (setup && password === setup.code) return "codeReuse";
  if (setup && password !== setup.repeat) return "mismatch";
}

type Capacity = { free: number | null; independent: boolean };

export function splitBudget(selected: Capacity[], expected: number) {
  if (!expected || selected.length !== expected || selected.some((l) => l.free === null)) return null;
  const free = selected.map((l) => l.free!);
  return selected.every((l) => l.independent) ? free.reduce((a, b) => a + b) : Math.min(...free);
}

export function canCreate(l: { sparse: boolean; read_only: boolean; free: number | null; pressure: string; release_only: boolean }) {
  return l.sparse && !l.read_only && !l.release_only && l.pressure !== "critical" && l.free !== null && l.free > 64 * 2 ** 20;
}
