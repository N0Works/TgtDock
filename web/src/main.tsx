import { useEffect, useRef, useState, type FormEvent } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/public-sans/index.css";
import "./style.css";
import { LanguagePicker, LanguageProvider, useI18n } from "./i18n";
import { canCreate, loginIssue, splitBudget } from "./guidance";
import { linuxCommands, portalAddress, validAddress, validInitiator } from "./initiator";

type Location = {
  id: string;
  free: number | null;
  total: number | null;
  sparse: boolean;
  reclaim: boolean;
  read_only: boolean;
  pressure: "normal" | "warning" | "critical";
  independent: boolean;
  release_only: boolean;
  reserve: { state: "none" | "held" | "released" | "review" | "unsupported"; released?: number };
};
type Congestion = "bbr" | "reno";
const tcpNames = { bbr: "BBR", reno: "Reno" };
type Disk = {
  id: number;
  name: string;
  location: string;
  split?: { part_gib: number; count: number; locations: string[]; placement: number[] } | null;
  state: string;
  phase: string;
  connected: boolean;
  link?: { state: string; last: string } | null;
  snapshots?: { id: string; at: string; state: string; size: number; recovery: boolean }[];
  integrity?: { state: string; checked: number; at: string; baseline: boolean; stale: string | null; differences: number; offsets: number[] } | null;
  media_type: "hdd" | "ssd";
  read_pulse: "inherit" | "on" | "off";
  tcp_congestion: "inherit" | Congestion;
  size: number;
  allocated: number | null;
  ip: string;
  client: string;
  target: string;
  user: string;
};
type Optimization = {
  daily: string;
  idle_minutes: number;
  timezone: string | null;
  state: "" | "running" | "done" | "empty" | "cancelled" | "failed" | "preempted";
  apply: boolean;
  ids: number[];
  skipped: number;
  scanned: number;
  matched: number;
  reused: number;
  cache_failed: boolean;
  limited: boolean;
};
type LocalEvent = {
  kind: string;
  reason: string;
  disk: number;
  location: string;
  count: number;
  last: string;
};
type Data = {
  scan?: { id: number; checked: number; snapshot?: boolean } | null;
  previous_stop: string;
  events: { degraded: boolean; records: LocalEvent[] };
  optimization: Optimization;
  ready: boolean;
  setup_code_present: boolean;
  read_pulse_default: boolean;
  tcp_default: "host" | Congestion;
  tcp_allowed: Congestion[];
  portal: string;
  locations: Location[];
  disks: Disk[];
};
type Status = { setup: boolean; logged: boolean; windows_client?: boolean };
type Change = Record<string, unknown>;
const GiB = 2 ** 30;
function label(labels: Record<string, string>, key: string, fallback: string) {
  return Object.hasOwn(labels, key) ? labels[key] : fallback;
}
async function api<T>(op: string, params: Change = {}): Promise<T> {
  const res = await fetch("/api", {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-TgtDock": "1" },
    body: JSON.stringify({ op, ...params }),
  }).catch(() => { throw Error("network"); });
  if (res.status === 401 && op !== "login") {
    location.reload();
    throw Error("Session expired");
  }
  const body = await res.json().catch(() => null);
  if (!res.ok || !body)
    throw Error(body?.error || "invalid");
  return body;
}
function Brand() {
  return (
    <strong className="brand">
      <i aria-hidden="true" />
      TgtDock
    </strong>
  );
}
function Login({ setup, windows_client }: Status) {
  const { t, errorText } = useI18n();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [issue, setIssue] = useState<ReturnType<typeof loginIssue>>();
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const { repeat, ...data } = Object.fromEntries(new FormData(form));
    const problem = loginIssue(String(data.password), setup ? { code: String(data.code), repeat: String(repeat) } : undefined);
    setError("");
    setIssue(problem);
    if (problem) {
      const field = problem === "shortCode" ? "code" : problem === "mismatch" ? "repeat" : "password";
      form.querySelector<HTMLInputElement>(`[name=${field}]`)?.focus();
      return;
    }
    setBusy(true);
    try {
      await api("login", data);
      location.reload();
    } catch (err) {
      setError((err as Error).message);
      setBusy(false);
    }
  }
  return (
    <main className="login">
      <div className="row"><Brand /><LanguagePicker /></div>
      <form onSubmit={submit} onInput={() => { setError(""); setIssue(undefined); }}>
        <h1>{setup ? t.setup : t.signIn}</h1>
        {setup && (
          <>
            <label className="setup-code">
              {t.setupCode}
              <input name="code" type="password" required autoComplete="off" />
              <small>{t.setupHelp}</small>
            </label>
            <details>
              <summary>{t.lostCode}</summary>
              <small>{t.resetCode}</small>
            </details>
          </>
        )}
        <label>
          {setup ? t.newPassword : t.password}
          <input
            type="password"
            name="password"
            autoComplete={setup ? "new-password" : "current-password"}
            required
          />
          {setup && (
            <small>{t.passwordHelp}</small>
          )}
        </label>
        {setup && (
          <label>
            {t.repeat}
            <input type="password" name="repeat" required autoComplete="new-password" />
          </label>
        )}
        {issue && <p role="alert">{t[issue]}</p>}
        {error && <p role="alert">{errorText(error)}</p>}
        <button disabled={busy} className="primary">
          {setup ? t.createAdmin : t.signIn}
        </button>
      </form>
      {windows_client && (
        <section className="downloads" aria-labelledby="client-title">
          <h2 id="client-title">TgtDock Client <small>Windows x64</small></h2>
          <div>
            <a download href="/downloads/windows/TgtDock-Client-Setup-x64.exe">{t.installer}</a>
            <a download href="/downloads/windows/TgtDock-Client-Portable-x64.exe">{t.portable}</a>
          </div>
          <div>
            <a download href="/downloads/windows/TgtDock-Client-SHA256SUMS.txt">SHA-256</a>
            <a href="/downloads/windows/TgtDock-Client-Notices.txt" target="_blank" rel="noopener noreferrer">{t.clientNotices}</a>
          </div>
        </section>
      )}
    </main>
  );
}
function Copy({ value }: { value: string }) {
  const { t } = useI18n();
  const [notice, set] = useState<"copy" | "copied" | "selectText">("copy");
  return (
    <div className="copy">
      <code>{value}</code>
      <button
        type="button"
        onClick={async () => {
          try {
            await navigator.clipboard.writeText(value);
            set("copied");
          } catch {
            set("selectText");
          }
          setTimeout(() => set("copy"), 1800);
        }}
      >
        {t[notice]}
      </button>
    </div>
  );
}
type GuideName = keyof ReturnType<typeof useI18n>["t"]["guide"];

function GuideImage({ name }: { name: GuideName }) {
  const { t } = useI18n();
  const { title, hint } = t.guide[name];
  const src = `/guide/${name}.png`;
  return (
    <details className="guide-image" key={name}>
      <summary>{title}</summary>
      <a href={src} target="_blank" rel="noopener noreferrer" title={t.enlarge}>
        <img src={src} loading="lazy" alt={`${title} · ${t.enlarge}`} />
      </a>
      <p>{hint}</p>
    </details>
  );
}

function WindowsInitiator() {
  const { t } = useI18n();
  return (
    <>
      <strong>{t.windows.open}</strong>
      <p>Win + R → <code>iscsicpl</code> → Enter</p>
      <p>{t.windows.startService}</p>
    </>
  );
}

function LinuxGuide({ portal, disk }: { portal: string; disk: Disk }) {
  const { t } = useI18n();
  const text = t.linux;
  const cmd = linuxCommands(portal, disk.target, disk.user);
  if (!cmd) return <p role="alert">{text.invalid}</p>;
  return (
    <>
      {disk.connected ? (
        <>
          <p>{text.verify}</p>
          <small>{t.address}</small>
          <Copy value={portal} />
          <small>IQN</small>
          <Copy value={disk.target} />
          <Copy value={cmd.check} />
          <details>
            <summary>{text.logout}</summary>
            <p>{text.unmount}</p>
            <Copy value={cmd.logout} />
            <p>{text.confirm}</p>
            <Copy value="sudo iscsiadm -m session" />
          </details>
        </>
      ) : (
        <details open>
          <summary>{text.connect}</summary>
          <ol className="connection-steps">
            <li>
              <p>{text.discover}</p>
              <Copy value={`sudo systemctl start iscsid && ${cmd.discover}`} />
              <Copy value={disk.target} />
            </li>
            <li>
              <p>{text.locate}</p>
              <Copy value={cmd.locate} />
              <p>{text.edit}</p>
              <Copy value={cmd.chap} />
              <p>{text.secret}</p>
            </li>
            <li>
              <p>{text.login}</p>
              <Copy value="sudo iscsiadm -m session" />
              <Copy value={cmd.login} />
            </li>
          </ol>
        </details>
      )}
      <details>
        <summary>{text.autoLogin}</summary>
        <p>{text.startup}</p>
        <Copy value={cmd.autoLogin} />
        <p>{text.service}</p>
        <Copy value="systemctl is-enabled open-iscsi.service" />
      </details>
      <details>
        <summary>{text.autoMount}</summary>
        <p>{text.filesystem}</p>
        <Copy value={cmd.check} />
        <GuideImage name="linux-uuid" />
        <p>{text.fstab}</p>
        <code>UUID=&lt;UUID&gt; /mnt/storage ext4 _netdev,nofail 0 0</code>
        <p>{text.mountCheck}</p>
      </details>
      <details>
        <summary>{t.help}</summary>
        <p>{text.recovery}</p>
        <Copy value={cmd.check} />
      </details>
    </>
  );
}
function DiskForm({
  locations,
  portal,
  linux,
  disk,
  save,
}: {
  locations: Location[];
  portal: string;
  linux: boolean;
  disk?: Disk;
  save: (request: Change) => void;
}) {
  const { t, bytes } = useI18n();
  const [id, setId] = useState(
    disk?.location || locations.find(canCreate)?.id,
  );
  const [size, setSize] = useState(disk ? disk.size / GiB + 1 : 64);
  const [split, setSplit] = useState(!!disk?.split);
  const [partSize, setPartSize] = useState(disk?.split?.part_gib ?? 4);
  const [paths, setPaths] = useState(disk?.split?.locations ?? (id ? [id] : []));
  const [issue, setIssue] = useState<"client" | "ip">();
  const address = portalAddress(portal);
  const location = locations.find((l) => l.id === id);
  const selected = locations.filter((l) => paths.includes(l.id));
  const available = split ? splitBudget(selected, paths.length) : location?.free;
  const over = available != null && size * GiB > available;
  const parts = (disk?.split?.count ?? 0) + Math.ceil((size - (disk?.size ?? 0) / GiB) / partSize);
  const invalid = split ? !paths.length || selected.length !== paths.length || selected.some((l) => !canCreate(l)) || parts > 4096
    : !location || !canCreate(location);
  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault();
    const { overcommit, ...fields } = Object.fromEntries(
      new FormData(e.currentTarget),
    );
    if (!disk) {
      const field = !validInitiator(String(fields.client)) ? "client"
        : !validAddress(String(fields.ip)) ? "ip" : undefined;
      setIssue(field);
      if (field) {
        e.currentTarget.querySelector<HTMLInputElement>(`[name=${field}]`)?.focus();
        return;
      }
    }
    save({
      ...fields,
      ...(!disk && split ? { location: paths[0], locations: paths, part_gib: partSize } : {}),
      action: disk ? "grow" : "create",
      id: disk?.id,
      gib: size,
      overcommit: !!overcommit,
    });
  }
  return (
    <form onSubmit={submit}>
      {!disk && (
        <>
          <label>
            {t.diskName}
            <input
              required
              name="name"
              pattern="[A-Za-z0-9_\-]{1,48}"
              placeholder={t.diskNameExample}
              title={t.diskNameHint}
            />
            <small>{t.diskNameHint}</small>
          </label>
          <label>{t.layout}
            <select value={split ? "split" : "raw"} onChange={(e) => {
              setSplit(e.target.value === "split");
              if (id) setPaths([id]);
            }}>
              <option value="raw">{t.singleImage}</option>
              <option value="split">{t.splitImage}</option>
            </select>
          </label>
          {split ? <>
            <label>{t.partSize}
              <select value={partSize} onChange={(e) => setPartSize(Number(e.target.value))}>
                {[1, 4, 16, 64].map((n) => <option key={n} value={n}>{n} GiB</option>)}
              </select>
            </label>
            <fieldset className="part-locations">
              <legend>{t.storage}</legend>
              {locations.map((l) => <label key={l.id}>
                <input type="checkbox" checked={paths.includes(l.id)} disabled={!canCreate(l) && !paths.includes(l.id)}
                  onChange={(e) => setPaths(e.target.checked ? [...paths, l.id] : paths.filter((p) => p !== l.id))} />
                {l.id} · {l.free === null ? t.states.unavailable : t.free(bytes(l.free))}
              </label>)}
              <strong>{(selected.length > 1 && selected.some((l) => !l.independent) ? t.minimumFree : t.selectedFree)(bytes(available ?? null))}</strong>
              <small>{t.splitHint}</small>
            </fieldset>
          </> : <label>
            {t.storage}
            <select
              name="location"
              value={id}
              onChange={(e) => setId(e.target.value)}
              required
            >
              {locations.map((l) => (
                <option
                  disabled={!canCreate(l)}
                  key={l.id}
                  value={l.id}
                >
                  {l.id} · {l.free === null ? t.states.unavailable : t.free(bytes(l.free))}
                </option>
              ))}
            </select>
          </label>}
        </>
      )}
      <label>
        {disk ? t.newSize : t.size} (GiB)
        <input
          required
          type="number"
          min={disk ? disk.size / GiB + 1 : 1}
          max={65536}
          value={size || ""}
          onChange={(e) => setSize(Number(e.target.value))}
        />
        {!disk && <small>{t.sizeHint}</small>}
        {split && size > (disk?.size ?? 0) / GiB && <small>{parts > 4096 ? t.partLimit : t.partSummary(parts, partSize)}</small>}
      </label>
      {over && (
        <label className="warning">
          <input required name="overcommit" type="checkbox" /> {t.overcommit}
        </label>
      )}
      {!disk ? (
        <>
          <h3>{t.authorized}</h3>
          {linux ? (
            <>
              <p>{t.linux.prerequisite}</p>
              <Copy value="sudo apt install open-iscsi" />
              <Copy value="sudo grep '^InitiatorName=' /etc/iscsi/initiatorname.iscsi" />
            </>
          ) : <WindowsInitiator />}
          <label>
            {t.initiator}
            <input
              required
              name="client"
              placeholder={linux ? "iqn.1993-08.org.debian:01:abc123" : "iqn.1991-05.com.microsoft:office-pc"}
              autoCapitalize="none"
              spellCheck={false}
              aria-invalid={issue === "client"}
              onChange={() => setIssue(undefined)}
            />
            <small>{linux ? t.linux.iqn : <><strong>{t.windows.initiator}</strong><br />{t.initiatorHint}</>}</small>
            {issue === "client" && <small role="alert">{t.invalidIqn}</small>}
          </label>
          {linux && <GuideImage name="linux-iqn" />}
          {linux && address && <Copy value={`ip -4 route get ${address}`} />}
          <label>
            {t.clientIp}
            <input required name="ip" placeholder="192.168.1.25" aria-invalid={issue === "ip"}
              onChange={() => setIssue(undefined)} />
            <small>{linux ? t.linux.address : t.ipHint}</small>
            {issue === "ip" && <small role="alert">{t.invalidIp}</small>}
          </label>
          <label>
            {t.chap}
            <input
              name="secret"
              type="password"
              required
              pattern="[a-zA-Z0-9]{12,16}"
              title={t.chapHint}
              autoComplete="new-password"
            />
            <small>
              {t.chapHint}
            </small>
          </label>
        </>
      ) : (
        <p>{disk.phase === "published"
          ? linux ? t.linux.liveGrow : t.liveGrow
          : linux ? t.linux.grow : t.expandHint}</p>
      )}
      <button
        className="primary"
        disabled={invalid}
      >
        {disk ? t.expand : t.createDisk}
      </button>
    </form>
  );
}
function Snapshots({ disk, save }: { disk: Disk; save: (request: Change) => void }) {
  const { t, bytes } = useI18n();
  const text = t.snapshots;
  const [pending, choose] = useState<{ id: string; action: "restore" | "delete" }>();
  function submit(action: string, snapshot?: string, fields?: FormData) {
    save({ action: "snapshot", request: { action, id: disk.id, snapshot,
      confirm: fields?.get("confirm"), confirm_id: fields?.get("confirm_id") } });
    choose(undefined);
  }
  return <details>
    <summary>{text.title} ({disk.snapshots?.length ?? 0})</summary>
    <p>{text.hint}</p>
    <button onClick={() => submit("create")}>{text.create}</button>
    {disk.snapshots?.map(s => {
      const ready = s.state === "ready" || s.state === "verified";
      return <section key={s.id}>
        <h4>{s.recovery ? text.recovery : text.title} · {bytes(s.size)}</h4>
        <code>{s.id}</code>
        <small>{s.at} · {label(text.states, s.state, text.states.review)}</small>
        {pending?.id === s.id ? <form onSubmit={e => {
          e.preventDefault();
          submit(pending.action, s.id, new FormData(e.currentTarget));
        }}>
          <p role="alert">{pending.action === "restore" ? text.restoreWarning : text.deleteWarning}</p>
          <label>{text.diskName}<input required name="confirm" autoComplete="off" /></label>
          <label>{text.id}<input required name="confirm_id" autoComplete="off" /></label>
          <button className="danger">{pending.action === "restore" ? text.restore : text.remove}</button>
          <button type="button" onClick={() => choose(undefined)}>{t.cancel}</button>
        </form> : <div className="row">
          {(ready || s.state === "review" || s.state === "checking") && <button onClick={() => submit("verify", s.id)}>{text.verify}</button>}
          {ready && s.size === disk.size && <button onClick={() => choose({ id: s.id, action: "restore" })}>{text.restore}…</button>}
          {s.state !== "restoring" && <button className="danger" onClick={() => choose({ id: s.id, action: "delete" })}>{text.remove}…</button>}
        </div>}
      </section>;
    })}
  </details>;
}

function Details({
  data,
  disk,
  linux,
  save,
}: {
  data: Data;
  linux: boolean;
  disk: Disk;
  save: (request: Change) => void;
}) {
  const { t, bytes } = useI18n();
  const [action, setAction] = useState("");
  const canStop = ["publishing", "published", "unpublishing", "interrupted"].includes(
    disk.phase,
  );
  const tcpDefault = data.tcp_default === "host" ? t.tcpHost : tcpNames[data.tcp_default];
  const offline = disk.state === "offline";
  const waiting = disk.state === "published";
  const [address, port] = data.portal.split(":");
  const paths = disk.split?.locations ?? [disk.location];
  const readOnly = data.locations.find((l) => paths.includes(l.id) && l.read_only);
  const interrupted = ["creating", "growing", "growing_live"].includes(disk.phase);
  const onlineGrow = disk.split && disk.phase === "published" && (waiting || disk.state === "connected");
  const grow = action === "grow" ? (
    <DiskForm locations={data.locations} portal={data.portal} linux={linux} disk={disk} save={save} />
  ) : <button onClick={() => setAction("grow")}>{t.expand}</button>;
  const call = (action: string) => save({ action, id: disk.id });
  return (
    <>
      <p role="status" className={"status " + disk.state}>
        {label(t.states, disk.state, t.states.unknown)} · {t.sizeAt(bytes(disk.size), paths.join(", "))}
      </p>
      {disk.link && <p role={disk.link.state === "unresponsive" ? "alert" : undefined}>
        {label(t.link, disk.link.state, t.states.unknown)} · {t.lastContact} <time dateTime={disk.link.last}>{disk.link.last}</time>
      </p>}
      {disk.split && <p>{t.partSummary(disk.split.count, disk.split.part_gib)}
        <small>{disk.split.locations.map((id, i) => `${id}: ${disk.split!.placement[i]} GiB`).join(" · ")}</small>
      </p>}
      {readOnly && (
        <p role="alert">
          {t.readOnlyDisk(readOnly.id)}
        </p>
      )}
      {interrupted && (
        <p role="alert">
          {disk.phase === "creating" ? t.createInterrupted : t.growInterrupted}{" "}
          {t.interruptedHint}
        </p>
      )}
      {!readOnly && disk.state === "unavailable" && (
        <p role="alert">
          {t.unavailableHint}
        </p>
      )}
      {!interrupted && disk.state === "review" && (
        <p role="alert">
          {t.reviewHint(label(t.phases, disk.phase, disk.phase))}
        </p>
      )}
      {(offline || waiting || disk.state === "connected") && (
        <>
          <label>
            {t.mediaType}
            <select value={disk.media_type} onChange={(e) =>
              save({ action: "media_type", id: disk.id, mode: e.target.value })
            }>
              <option value="hdd">HDD</option>
              <option value="ssd">SSD</option>
            </select>
            {disk.connected && <small>{t.mediaReconnect}</small>}
          </label>
          <label>
            {t.readPulse}
            <select value={disk.read_pulse} onChange={(e) =>
              save({ action: "read_pulse", id: disk.id, mode: e.target.value })
            }>
              <option value="inherit">{t.pulseDefault(data.read_pulse_default)}</option>
              <option value="on">{t.pulseOn}</option>
              <option value="off">{t.pulseOff}</option>
            </select>
          </label>
          <label>
            {t.tcpCongestion}
            <select value={disk.tcp_congestion} onChange={(e) =>
              save({ action: "tcp_congestion", id: disk.id, mode: e.target.value })
            }>
              <option value="inherit">{t.tcpDefault(tcpDefault)}</option>
              {disk.tcp_congestion !== "inherit" && !data.tcp_allowed.includes(disk.tcp_congestion) && (
                <option value={disk.tcp_congestion} disabled>
                  {t.tcpUnavailable(tcpNames[disk.tcp_congestion], tcpDefault)}
                </option>
              )}
              {data.tcp_allowed.map((mode) => <option key={mode} value={mode}>{tcpNames[mode]}</option>)}
            </select>
          </label>
        </>
      )}
      {offline && !action && (
        <>
          <p>{t.publishHint}</p>
          <button className="primary" onClick={() => call("publish")}>
            {t.publish}
          </button>
        </>
      )}
      {onlineGrow && <>
        {grow}
        {action === "grow" && <button onClick={() => setAction("")}>{t.cancel}</button>}
      </>}
      {waiting && <p>{t.waiting}</p>}
      {!linux && disk.state === "connected" && <p>{t.connectedHint}</p>}
      {!waiting && disk.state !== "connected" ? (
        <details>
          <summary>{linux ? t.linux.connect : t.windowsConnection}</summary>
          <small>{t.address}</small><Copy value={data.portal} />
          <small>IQN</small><Copy value={disk.target} />
          <small>{t.chapUser}</small><Copy value={disk.user} />
        </details>
      ) : linux ? (
        <LinuxGuide portal={data.portal} disk={disk} />
      ) : (
        <details key={disk.state} open={waiting}>
          <summary>{t.windowsConnection}</summary>
          <ol className="connection-steps">
            <li><WindowsInitiator /></li>
            <li>
              <strong>{t.windows.portal}</strong>
              <p>{t.windows.portalHint}</p>
              <small>{t.address}</small>
              <Copy value={address} />
              <small>{t.port}</small>
              <Copy value={port} />
            </li>
            <li>
              <strong>{t.windows.target}</strong>
              <p>{t.windows.targetHint}</p>
              <Copy value={disk.target} />
              <p>{t.windows.reconnect}</p>
            </li>
            <li>
              <strong>{t.windows.login}</strong>
              <small>{t.windows.name}</small>
              <Copy value={disk.user} />
              <p>{t.windows.secret}</p>
            </li>
            <li>
              <strong>{t.windows.verify}</strong>
              <p>{t.windows.verifyHint}</p>
            </li>
          </ol>
        </details>
      )}
      {!linux && (waiting || disk.connected) ? (
        <details>
          <summary>{t.help}</summary>
          <p>{t.recovery}</p>
          <p>{t.helper}</p>
          {['Refresh', 'CheckLogout'].map((command) => (
            <Copy
              key={command}
              value={`.\\windows\\TgtDock.ps1 -Action ${command} -Portal ${data.portal} -Target ${disk.target}`}
            />
          ))}
        </details>
      ) : null}
      <h3>{t.authorized}</h3>
      <code>
        {disk.client}
        <br />
        {disk.ip}
      </code>
      {canStop && (
        <>
          <hr />
          {disk.connected && <p>{linux ? t.linux.confirm : t.disconnectHint}</p>}
          <button disabled={disk.connected} onClick={() => call("unpublish")}>
            {t.unpublish}
          </button>
        </>
      )}
      {offline && (
        <>
          <details>
            <summary>{t.integrity.title}</summary>
            <p>{t.integrity.hint}</p>
            {disk.integrity && <>
              <p role="status">{label(t.integrity.states, disk.integrity.state, t.integrity.states.unverified)} · {bytes(disk.integrity.checked)} / {bytes(disk.size)}
                <small>{disk.integrity.at}</small></p>
              {!!disk.integrity.differences && <p role="alert">{t.integrity.differences(disk.integrity.differences)}
                <code>{disk.integrity.offsets.map(n => n / 1048576).join(", ")}</code></p>}
              {disk.integrity.baseline && !disk.integrity.stale && <button onClick={() => call("integrity")}>{t.integrity.verify}</button>}
            </>}
            <form onSubmit={e => {
              e.preventDefault();
              save({ action: "integrity", id: disk.id, confirm: new FormData(e.currentTarget).get("confirm") });
              e.currentTarget.reset();
            }}>
              <label>{t.integrity.confirm(disk.name)}<input name="confirm" required autoComplete="off" /></label>
              <button>{t.integrity.record}</button>
            </form>
          </details>
          <Snapshots disk={disk} save={save} />
          <hr />
          {!action && (
            <div className="row">
              {grow}
              <button disabled={!!disk.snapshots?.length} className="danger" onClick={() => setAction("delete")}>
                {t.deleteDisk}
              </button>
            </div>
          )}
          {action === "grow" && grow}
          {action === "delete" && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                save({
                  action,
                  id: disk.id,
                  confirm: new FormData(e.currentTarget).get("confirm"),
                });
              }}
            >
              <label>
                {t.confirmDisk(disk.name)}
                <input name="confirm" required autoComplete="off" />
              </label>
              <button className="danger">{t.purgeDisk}</button>
            </form>
          )}
          {action && <button onClick={() => setAction("")}>{t.cancel}</button>}
        </>
      )}
    </>
  );
}
type ImageRow = {
  id: string;
  name: string;
  location: string;
  disk: string | null;
  size: number;
  allocated: number;
  group: number | null;
  quarantined: boolean;
};
type Inventory = { scanning: true } | {
  scanning?: false;
  rows: ImageRow[];
  compared: boolean;
  unavailable: string[];
  skipped: number;
};
function ImageReview({ setBusy }: { setBusy: (busy: boolean) => void }) {
  const { t, bytes, number, errorText } = useI18n();
  const [data, setData] = useState<Inventory>();
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [deleting, setDeleting] = useState("");
  const seq = useRef(0);
  async function scan(compare = false, message = "") {
    const generation = ++seq.current;
    setDeleting("");
    setNotice(message);
    setError("");
    setData(undefined);
    try {
      let result = await api<Inventory>("scan", { compare });
      while (generation === seq.current) {
        setData(result);
        if (!result.scanning) break;
        await new Promise((resolve) => setTimeout(resolve, 1200));
        if (generation !== seq.current) return;
        result = await api<Inventory>("images");
      }
    } catch (e) {
      if (generation === seq.current) {
        setData(undefined);
        setError((e as Error).message);
      }
    }
  }
  useEffect(() => {
    void scan();
    return () => { seq.current++; };
  }, []);
  async function clean(row: ImageRow, action: "quarantine" | "restore" | "purge", confirm?: string) {
    setBusy(true);
    setError("");
    setNotice("");
    try {
      await api("cleanup", { id: row.id, action, confirm });
      await scan(false, t.done[action](row.name));
    } catch (e) {
      setError((e as Error).message);
      setDeleting("");
    } finally {
      setBusy(false);
    }
  }
  const result = data && !data.scanning ? data : undefined;
  const rows = (result?.rows ?? []).filter((r) => !r.disk || r.group)
    .sort((a, b) => (a.group ?? Infinity) - (b.group ?? Infinity));
  const groups = new Set(rows.flatMap((r) => r.group ? [r.group] : [])).size;
  return (
    <div className="images">
      <p>{t.imagesHint}</p>
      <div className="row">
        {data?.scanning ? (
          <button onClick={() => scan()}>{t.stop}</button>
        ) : (
          <>
            <button className="primary" onClick={() => scan(true)}>{t.compare}</button>
            <button onClick={() => scan()}>{t.refresh}</button>
          </>
        )}
      </div>
      {notice && <p role="status">{notice}</p>}
      {error && <p role="alert">{errorText(error)}</p>}
      {!data && !error && <p role="status">{t.checking}</p>}
      {data?.scanning && <p role="status">{t.comparing}</p>}
      {result && (
        <>
          <p role="status">
            {result.compared ? t.groups(number(groups)) : t.notCompared}{" "}
            {t.counts(number(rows.filter((r) => !r.disk && !r.quarantined).length),
              number(rows.filter((r) => r.quarantined).length))}
          </p>
          {result.unavailable.length > 0 && <p role="alert">{t.notScanned(result.unavailable.join(", "))}</p>}
          {result.skipped > 0 && <small>{t.skipped(number(result.skipped))}</small>}
          {rows.map((row) => (
            <article key={row.id}>
              <strong>{row.group && `${t.group(number(row.group))} · `}{row.disk ? t.registered(row.disk) : row.quarantined ? t.held : t.orphan}</strong>
              <code>{row.location} / {row.name}</code>
              <small>{t.sizes(bytes(row.size), bytes(row.allocated))}</small>
              {!row.disk && (!row.quarantined ? (
                <button onClick={() => clean(row, "quarantine")}>{t.quarantine}</button>
              ) : deleting !== row.id ? (
                <div className="row">
                  <button onClick={() => clean(row, "restore")}>{t.restore}</button>
                  <button className="danger" onClick={() => setDeleting(row.id)}>{t.remove}</button>
                </div>
              ) : (
                <form onSubmit={(event) => {
                  event.preventDefault();
                  void clean(row, "purge", String(new FormData(event.currentTarget).get("confirm")));
                }}>
                  <label>{t.confirmImage(row.name)}
                    <input name="confirm" required autoComplete="off" spellCheck={false} />
                  </label>
                  <button className="danger">{t.purge}</button>
                  <button type="button" onClick={() => setDeleting("")}>{t.cancel}</button>
                </form>
              ))}
            </article>
          ))}
        </>
      )}
    </div>
  );
}
const clockValues = Array.from({ length: 60 }, (_, n) => String(n).padStart(2, "0"));
const browserZone = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
const zones = [...new Set([browserZone, "Asia/Seoul", "UTC", ...(Intl.supportedValuesOf?.("timeZone") ?? [])])];

function OptimizationPanel({ job, blocked, reload }: {
  job: Optimization;
  blocked: boolean;
  reload: () => Promise<Data | undefined>;
}) {
  const { t, bytes, number, errorText } = useI18n();
  const text = t.optimization;
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const [mode, setMode] = useState(job.idle_minutes ? "idle" : job.daily ? "daily" : "off");
  const [interval, setIntervalMinutes] = useState(job.idle_minutes || 10);
  const [timezone, setTimezone] = useState(job.timezone ?? browserZone);
  const [hour, setHour] = useState(job.daily.slice(0, 2) || "04");
  const [minute, setMinute] = useState(job.daily.slice(3) || "00");
  const daily = mode === "daily" ? `${hour}:${minute}` : "";
  const idle_minutes = mode === "idle" ? interval : 0;
  const unchanged = idle_minutes === job.idle_minutes && daily === job.daily && (!daily || timezone === job.timezone);
  const zoneName = (zone: string) => zone === "Asia/Seoul" ? text.seoul : zone;
  const running = job.state === "running";
  const failed = job.state === "failed";
  async function run(op: string, params?: Change) {
    setPending(true);
    setError("");
    try {
      await api(op, params);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      await reload();
      setPending(false);
    }
  }
  return (
    <section className="optimization">
      <div className="row">
        <strong>{text.title}</strong>
        <span role="status">{job.idle_minutes ? text.idleAfter(job.idle_minutes) : job.daily ? text.daily(job.daily, zoneName(job.timezone ?? "UTC")) : text.off}</span>
      </div>
      <p>{text.scope}</p>
      {job.state && (
        <div role={failed ? "alert" : "status"}>
          {job.apply ? text.apply : text.analyze} · {text.states[job.state]}
          <small>{text.counts(number(job.ids.length), number(job.skipped))}</small>
          {job.reused > 0 && <small>{text.incremental(number(job.reused))}</small>}
          {(job.scanned > 0 || job.matched > 0) && <small>{text.bytes(bytes(job.scanned), bytes(job.matched))}</small>}
          {job.state === "done" && job.reused > 0 && !job.scanned && !job.matched && <small>{text.noData}</small>}
          {job.cache_failed && <small>{text.cacheFailed}</small>}
          {job.limited && <small>{text.limited}</small>}
        </div>
      )}
      {error && <p role="alert">{errorText(error)}</p>}
      <div className="row controls">
        {running ? (
          <button disabled={pending} onClick={() => run("canceloptimization")}>{text.stop}</button>
        ) : (
          <>
            <button disabled={pending || blocked} onClick={() => run("optimize", { apply: false })}>{text.analyze}</button>
            <button disabled={pending || blocked} onClick={() => run("optimize", { apply: true })}>{text.apply}</button>
          </>
        )}
      </div>
      <details>
        <summary>{text.schedule}</summary>
        <fieldset disabled={blocked || pending || running}>
          <div className="schedule-fields">
            <label>{text.mode}
              <select value={mode} onChange={(e) => setMode(e.target.value)}>
                <option value="off">{text.disabled}</option>
                <option value="idle">{text.idle}</option>
                <option value="daily">{text.enable}</option>
              </select>
            </label>
            {mode === "idle" && <label>{text.delay}
              <select value={interval} onChange={(e) => setIntervalMinutes(Number(e.target.value))}>
                {[1, 5, 10, 15, 30, 60].map((n) => <option key={n} value={n}>{text.minutes(n)}</option>)}
              </select>
            </label>}
          </div>
          {mode === "idle" && <p>{text.idleHint}</p>}
          {mode === "daily" && (
            <div className="schedule-fields">
              <label>{text.zone}
                <select value={timezone} onChange={(e) => setTimezone(e.target.value)}>
                  {job.timezone && !zones.includes(job.timezone) && <option>{job.timezone}</option>}
                  {zones.map((zone) => <option key={zone} value={zone}>
                    {zone === "Asia/Seoul" ? `${text.seoul} (${zone})` : zone}
                  </option>)}
                </select>
              </label>
              <fieldset>
                <legend>{text.time}</legend>
                <div className="clock">
                  <select aria-label={text.hour} value={hour} onChange={(e) => setHour(e.target.value)}>
                    {clockValues.slice(0, 24).map((value) => <option key={value}>{value}</option>)}
                  </select>
                  <span aria-hidden="true">:</span>
                  <select aria-label={text.minute} value={minute} onChange={(e) => setMinute(e.target.value)}>
                    {clockValues.map((value) => <option key={value}>{value}</option>)}
                  </select>
                </div>
              </fieldset>
            </div>
          )}
          <button disabled={unchanged} onClick={() => run("schedule", { daily, timezone, idle_minutes })}>{text.save}</button>
        </fieldset>
      </details>
    </section>
  );
}

function Dashboard() {
  const { t, bytes, errorText } = useI18n();
  const [data, setData] = useState<Data>();
  const [selected, setSelected] = useState<number | "images">();
  const [guides, setGuides] = useState<Record<number, boolean>>({});
  const [error, setError] = useState("");
  const [stale, setStale] = useState(false);
  const [busy, setBusy] = useState(false);
  const drawer = useRef<HTMLDialogElement>(null);
  const generation = useRef(0);
  async function reload() {
    const seq = ++generation.current;
    try {
      const response = await api<Data>("dashboard");
      if (seq === generation.current) {
        setData(response);
        setStale(false);
        return response;
      }
    } catch {
      if (seq === generation.current) setStale(true);
    }
  }
  useEffect(() => { void reload(); }, []);
  useEffect(() => {
    if (busy) return;
    const timer = setInterval(reload, 6000);
    return () => clearInterval(timer);
  }, [busy]);
  function open(id: number | "images") {
    setError("");
    setSelected(id);
    drawer.current?.showModal();
  }
  async function save(request: Change) {
    setBusy(true);
    setError("");
    try {
      if (request.action === "snapshot") {
        await api("snapshot", { request: request.request });
        await reload();
        return;
      }
      if (request.action === "integrity" || request.action === "cancelintegrity") {
        await api(request.action, { id: request.id, confirm: request.confirm });
        await reload();
        return;
      }
      await api("change", { request });
      const fresh = await reload();
      if (request.action === "media_type" || request.action === "read_pulse" || request.action === "tcp_congestion") return;
      const next = request.action === "create"
        ? fresh?.disks.find((d) => d.name === request.name)
        : request.action === "publish" && fresh?.disks.find((d) => d.id === request.id);
      if (next) {
        if (request.action === "create") {
          setGuides((prev) => ({ ...prev, [next.id]: !!prev[0] }));
        }
        setSelected(next.id);
        drawer.current?.scrollTo(0, 0);
        document.getElementById("panel-title")?.focus();
      } else {
        drawer.current?.close();
      }
    } catch (err) {
      setError((err as Error).message);
      await reload();
    } finally {
      setBusy(false);
    }
  }
  if (!data)
    return (
      <main>
        <LanguagePicker /> {stale ? t.retrying : t.loadingDisks}
      </main>
    );
  const disk = data.disks.find((d) => d.id === selected);
  const linux = guides[disk?.id ?? 0] ?? /^iqn\.\d{4}-\d{2}\.(org\.debian|org\.open-iscsi|com\.ubuntu):/.test(disk?.client ?? "");
  const blocked = stale || !data.ready;
  const maintenance = data.optimization.state === "running" || !!data.scan;
  const scanning = data.disks.find(d => d.id === data.scan?.id);
  const available = data.locations.some(canCreate);
  const newDisk = (
    <button className="primary" disabled={blocked || maintenance || !available} onClick={() => open(0)}>
      + {t.newDisk}
    </button>
  );
  const warning = stale ? t.stale : !data.ready ? t.engineDown : "";
  return (
    <>
      <header>
        <div className="row wrap">
          <Brand />
          <span className="server">
            {blocked ? t.checkServer : t.online} · {data.portal}
          </span>
          <LanguagePicker />
          <button
            onClick={async () => {
              try {
                await api("logout");
                location.reload();
              } catch {
                setError("Unable to sign out. Try again.");
              }
            }}
          >
            {t.signOut}
          </button>
        </div>
      </header>
      <main className="wrap">
        <div className="row heading">
          <h1>{t.title}</h1>
          {data.disks.length > 0 && newDisk}
        </div>
        {warning && <p role="alert">{warning}</p>}
        {data.previous_stop && !["clean", "first"].includes(data.previous_stop) && (
          <p role="alert">{label(t.previousStop, data.previous_stop, t.previousStop.legacy)} {t.checkWrites}</p>
        )}
        {data.events.degraded && <p role="alert">{t.eventsDegraded}</p>}
        {data.events.records.length > 0 && (
          <details className="events">
            <summary>{t.events} · {label(t.eventNames, data.events.records[0].kind, t.states.unknown)}</summary>
            <ol>
              {data.events.records.map((event) => (
                <li key={JSON.stringify([event.kind, event.disk, event.location, event.reason])}>
                  <time dateTime={event.last}>{event.last}</time>
                  <span>
                    {event.disk > 0 && `${data.disks.find((d) => d.id === event.disk)?.name ?? t.disk} #${event.disk} · `}
                    {event.location && `${event.location} · `}
                    <strong>{label(t.eventNames, event.kind, t.states.unknown)}</strong>
                    {event.reason !== "-" && ` · ${label(t.eventReasons, event.reason, t.states.unknown)}`}
                  </span>
                  <span>{t.eventCount(event.count)}</span>
                </li>
              ))}
            </ol>
          </details>
        )}
        {data.setup_code_present && (
          <div className="warning">
            {blocked || data.disks.some((d) => d.connected) ? t.clearLater : (
              <><strong>{t.clearCode}</strong> {t.clearCodeHint}</>
            )}
          </div>
        )}
        {error && selected === undefined && <p role="alert">{errorText(error)}</p>}
        <div className="table">
          <table>
            <thead>
              <tr>
                <th>{t.disk}</th>
                <th>{t.connection}</th>
                <th>{t.authorized}</th>
                <th>{t.allocated}</th>
                <th>{t.size}</th>
              </tr>
            </thead>
            <tbody>
              {data.disks.map((d) => (
                <tr key={d.id} onClick={() => open(d.id)}>
                  <td>
                    <button className="link">{d.name}</button>
                    <small>{d.split ? t.partSummary(d.split.count, d.split.part_gib) : d.location}</small>
                  </td>
                  <td className={"status " + d.state}>
                    {label(t.states, d.state, t.states.unknown)}
                    {!blocked && !maintenance && d.state === "offline" && <small>{t.nextPublish}</small>}
                    {!blocked && d.state === "published" && <small>{t.nextConnect}</small>}
                  </td>
                  <td>
                    <code>{d.ip}</code>
                  </td>
                  <td><span className="mobile-label">{t.allocated} </span>{bytes(d.allocated)}</td>
                  <td><span className="mobile-label">{t.size} </span>{bytes(d.size)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {!data.disks.length && (
            <div className="empty">
              <h2>{available ? t.empty : t.storageRequired}</h2>
              <p>{available ? t.emptyHint : t.storageRequiredHint}</p>
              {available && newDisk}
            </div>
          )}
        </div>
        <div className="row storage-heading">
          <h2>{t.storage}</h2>
          <button disabled={blocked || maintenance} onClick={() => open("images")}>{t.images}</button>
        </div>
        {data.locations.map((l) => (
          <section key={l.id}>
            <div className="row">
              <strong>{l.id}</strong>
              <span>
                {l.read_only ? t.readOnly : l.free === null
                  ? t.states.unavailable
                  : t.capacity(bytes(l.free), bytes(l.total))}
              </span>
            </div>
            {l.free !== null && l.total !== null && (
              <progress
                aria-label={t.used(l.id)}
                max={l.total}
                value={l.total - l.free}
              />
            )}
            <small>
              {l.release_only ? t.releaseOnly : l.read_only
                ? t.readOnlyHint
                : l.free === null
                  ? t.mountHint
                  : !l.sparse
                    ? t.sparseUnknown
                    : l.reclaim ? t.reclaim : t.sparseOnly}
            </small>
            {l.free !== null && l.pressure !== "normal" && (
              <p role="alert">{l.pressure === "critical" ? t.criticalSpace(l.id) : t.lowSpace(l.id)}</p>
            )}
            {l.reserve.state === "review" ? <p role="alert">{t.reserveReview}</p>
              : l.reserve.state === "unsupported" ? <small>{t.reserveUnsupported}</small> : (
              <div className="row">
                <small>{l.reserve.state === "released" ? t.reserveReleased(bytes(l.reserve.released ?? null))
                  : l.reserve.state === "held" ? t.reserveHeld : t.reserveHint}</small>
                <button disabled={stale || busy || maintenance || l.free === null ||
                  (l.reserve.state !== "held" && (l.release_only || l.free <= 96 * 2 ** 20))}
                  onClick={() => save({action: "reserve", location: l.id, release: l.reserve.state === "held"})}>
                  {l.reserve.state === "held" ? t.releaseReserve : t.makeReserve}
                </button>
              </div>
            )}
          </section>
        ))}
        <OptimizationPanel key={`${data.optimization.daily}:${data.optimization.timezone}:${data.optimization.idle_minutes}`} job={data.optimization} blocked={blocked || busy || !!data.scan} reload={reload} />
      </main>
      <dialog
        ref={drawer}
        aria-labelledby="panel-title"
        onClose={() => {
          setSelected(undefined);
          setError("");
        }}
        onCancel={(e) => {
          if (busy) e.preventDefault();
        }}
      >
        <div className="row">
          <h2 id="panel-title" tabIndex={-1}>
            {selected === "images" ? t.images : selected === 0 ? t.newDisk : disk?.name || t.diskUnavailable}
          </h2>
          <button disabled={busy} onClick={() => drawer.current?.close()}>
            {t.close}
          </button>
        </div>
        {(error || warning) && <p role="alert">{error ? errorText(error) : warning}</p>}
        {data.scan && scanning ? <div className="row">
          <p role="status">{data.scan.snapshot ? t.snapshots.working : t.integrity.title} · {scanning.name}{!data.scan.snapshot && ` · ${bytes(data.scan.checked)} / ${bytes(scanning.size)}`}</p>
          <button disabled={busy} onClick={() => save({ action: "cancelintegrity", id: scanning.id })}>{t.cancel}</button>
        </div> : maintenance && <p role="status">{t.optimization.states.running}</p>}
        <fieldset disabled={blocked || busy || maintenance}>
          {typeof selected === "number" && (selected === 0 || disk) && (
            <label>
              {t.platform}
              <select value={linux ? "linux" : "windows"} onChange={(e) => {
                const enabled = e.target.value === "linux";
                setGuides((prev) => ({ ...prev, [selected]: enabled }));
              }}>
                <option value="windows">Windows</option>
                <option value="linux">{t.linux.title}</option>
              </select>
            </label>
          )}
          {selected === "images" ? (
            <ImageReview setBusy={setBusy} />
          ) : selected === 0 ? (
            <DiskForm locations={data.locations} portal={data.portal} linux={linux} save={save} />
          ) : (
            disk && <Details disk={disk} data={data} linux={linux} save={save} />
          )}
        </fieldset>
      </dialog>
    </>
  );
}
function App() {
  const { t } = useI18n();
  const [status, set] = useState<Status>();
  const [failed, fail] = useState(false);
  useEffect(() => {
    api<Status>("status")
      .then(set)
      .catch(() => fail(true));
  }, []);
  if (failed)
    return (
      <main>
        <LanguagePicker /> {t.serverUnavailable}{" "}
        <button onClick={() => location.reload()}>{t.retry}</button>
      </main>
    );
  if (!status) return <main>{t.loading}</main>;
  return status.logged ? <Dashboard /> : <Login {...status} />;
}
createRoot(document.getElementById("root")!).render(<LanguageProvider><App /></LanguageProvider>);
